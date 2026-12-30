#include "stdafx.h"
#include "mplayerc.h"
#include "MainFrm.h"
#include "bridge.h"
#include "crash_report.h"
#include "Misc.h"
#include "player_keys.h"
#include <deque>
#include <ctime>
#include <atomic>
#include <shellapi.h>
#include <string>
#include <vector>
#include <algorithm>
extern "C" void mpc_movie_size(int*, int*);
extern "C" bool mpc_has_tv_tuner();
static CRect startup, lastNormal;

extern "C" int canopy_run();
extern "C" void canopy_release_catalog();
extern bool canopy_formats_closed();

extern "C" int mpc_update_checked() {
    auto& settings = AfxGetAppSettings();
    settings.tUpdaterLastCheck = std::time(nullptr);
    return settings.bUpdaterAutoCheck && settings.bInstallOnExit;
}

// The video is an owner, not a child. Hiding or destroying its GPUI popup
// does not remove the last presented frame from the desktop.
void canopy_hide_video(HWND frame) {
    if (frame && IsWindowVisible(frame)) {
        SetWindowPos(frame, nullptr, 0, 0, 0, 0, SWP_HIDEWINDOW | SWP_NOACTIVATE |
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER);
    }
}

int CMPlayerCApp::Run() {
    // GPUI owns the STA message pump. Graph events, MFC timers and window
    // messages continue on the same thread as InitInstance.
    int status = canopy_run();
    canopy_hide_video(static_cast<HWND>(mpc_frame_hwnd()));
    canopy_formats_closed();
    canopy_release_catalog();
    if (m_pMainWnd && IsWindow(m_pMainWnd->GetSafeHwnd())) {
        m_pMainWnd->SendMessage(WM_CLOSE);
    }
    // MFC returns the last dispatched wParam (often IDCANCEL after a dialog).
    // The GPUI event loop owns the process status. Always run profile cleanup.
    if (!lastNormal.IsRectEmpty()) {
        m_s.szLastWindowSize = lastNormal.Size();
        m_s.ptLastWindowPos = lastNormal.TopLeft();
    }
    ExitInstance();
    canopy_crash_stop();
    return status;
}

static std::deque<UINT> pending;
static std::atomic<HWND> chrome{nullptr};
static bool playbackChanged = false;
// MFC receives raw remote, global media and WinLIRC commands on this STA.
BOOL canopy_queue(UINT command) {
    // Execute transport commands on the input message itself. Never overtake
    // earlier work (e.g. opening another item or a multi-command binding).
    if (pending.empty() && chrome &&
        (command == ID_PLAY_PLAYPAUSE || command == ID_PLAY_PLAY || command == ID_PLAY_PAUSE)) {
        if (command == ID_PLAY_PLAYPAUSE) mpc_toggle_playback();
        else mpc_command(command);
        playbackChanged = true;
        return TRUE;
    }
    pending.push_back(command);
    return TRUE;
}

static bool editing = false;
static bool menuKeys = false;
static bool playlistKeys = false;
static bool explorerKeys = false;
static bool multiRow = false;
extern "C" void mpc_hide_cursor(HWND ui) {
    if (GetCapture() == ui) return;
    POINT point;
    if (GetCursorPos(&point) && WindowFromPoint(point)==ui && GetForegroundWindow()==ui) SetCursor(nullptr);
}
HWND canopy_player_window() { return chrome; }

// WM_ACTIVATEAPP describes a switch between applications. A GPUI tool
// taking keyboard focus inside this process must not end fullscreen.
static DWORD activatingThread = 0;
static ULONGLONG activationDeadline = 0;
static bool switched_on_player_display() {
    if (!activationDeadline) return false;
    // The incoming thread may not have activated its window yet. Give it
    // the same 200 ms as OnActivateApp without blocking the GPUI thread.
    GUITHREADINFO info = {sizeof(info)};
    if (!GetGUIThreadInfo(activatingThread, &info) || !info.hwndActive) {
        if (GetTickCount64() >= activationDeadline) activationDeadline = 0;
        return false;
    }
    activationDeadline = 0;
    DWORD pid = 0;
    if (!GetWindowThreadProcessId(info.hwndActive, &pid) || pid == GetCurrentProcessId()) return false;
    return MonitorFromWindow(chrome, MONITOR_DEFAULTTONEAREST)
        == MonitorFromWindow(info.hwndActive, MONITOR_DEFAULTTONEAREST);
}

extern "C" int mpc_next_command() {
    if (canopy_formats_closed()) return 0x10000;
    if (playbackChanged) {
        playbackChanged = false;
        return 0x10013; // Refresh the overlay without replaying the command.
    }
    if (pending.empty()) return switched_on_player_display() ? 0x10012 : 0;
    int id = pending.front();
    pending.pop_front();
    return id;
}

extern "C" void mpc_editing(int active, int playlist, int explorer, int multiple) {
    editing = active != 0;
    playlistKeys = playlist != 0;
    explorerKeys = explorer != 0;
    multiRow = multiple != 0;
}

extern "C" void mpc_menu_keys(int active) { menuKeys = active != 0; }

// The native frame has no focused list control in GPUI. Give its local keys
// to the visible list before consulting playback accelerators.
static bool playlist_key(WPARAM key, int mods) {
    if (!playlistKeys || (mods & FALT)) return false;
    if (mods == FCONTROL) {
        return key == 'C' || (!explorerKeys && (key == 'A' || key == 'I' || key == 'V'));
    }
    if (mods & FCONTROL) return false;
    switch (key) {
        case VK_UP: case VK_DOWN: case VK_HOME: case VK_END:
        case VK_PRIOR: case VK_NEXT: return multiRow;
        case VK_RETURN: case VK_APPS: return !mods;
        case VK_DELETE: return !explorerKeys;
        case VK_F2: return !explorerKeys && !mods;
        case VK_BACK: return explorerKeys && !mods;
        default: return false;
    }
}

extern "C" int mpc_key(int index, int* active, int* original, wchar_t* name, size_t size) {
    const auto& commands = AfxGetAppSettings().wmcmds;
    if (index < 0 || size_t(index) >= commands.size()) return 0;
    auto c = commands[index];
    *active = player_keys::packed(c);
    c.Restore();
    *original = player_keys::packed(c);
    wcsncpy_s(name, size, c.GetName().GetString(), _TRUNCATE);
    return c.cmd;
}

// Resolve a key without executing it. Explicit bindings precede the single
// IME alias appended by HandlerForCreateAcceleratorTable for the first Space.
extern "C" int mpc_key_command(int key, int mods) {
    if (key == VK_RETURN && !mods) return ID_VIEW_FULLSCREEN_2;
    if (key == VK_RETURN && mods == FALT) return 0;
    return player_keys::resolve(AfxGetAppSettings().wmcmds, key, mods, false);
}

extern "C" int mpc_character_command(int unit, int mods) {
    return player_keys::resolve(AfxGetAppSettings().wmcmds, unit, mods, true);
}

// Commit confirmed conflicts and the replacement as a single table.
extern "C" int mpc_bind(int id, int packed, const int* clear, size_t count) {
    auto& settings = AfxGetAppSettings();
    auto commands = settings.wmcmds;
    auto set = [&](int command, int value) {
        for (auto& c : commands) {
            if (c.cmd != command) continue;
            if (c.cmd == ID_VIEW_FULLSCREEN_2) return false;
            c.key = LOWORD(value);
            c.fVirt = FVIRTKEY | FNOINVERT | (HIWORD(value) & (FALT | FSHIFT | FCONTROL));
            return true;
        }
        return false;
    };
    if (LOWORD(packed) == VK_RETURN && !(HIWORD(packed) & (FCONTROL | FSHIFT))) return 0;
    if (count > commands.size() || !set(id, packed)) return 0;
    for (size_t i = 0; i < count; ++i) {
        if (clear[i] == id || !set(clear[i], 0)) return 0;
    }
    std::vector<ACCEL> table(commands.begin(), commands.end());
    HACCEL next = HandlerForCreateAcceleratorTable(table);
    if (!next) return 0;
    settings.wmcmds.swap(commands);
    HACCEL old = settings.hAccel;
    AfxGetMainFrame()->m_hAccelTable = settings.hAccel = next;
    if (old) DestroyAcceleratorTable(old);
    return 1;
}

extern "C" int mpc_reset_bindings(const int* ids, size_t count) {
    auto& settings = AfxGetAppSettings();
    auto commands = settings.wmcmds;
    if (!ids || !count || count > commands.size()) return 0;
    for (auto& cmd : commands) {
        if (std::find(ids,ids+count,cmd.cmd) == ids+count) continue;
        cmd.Restore();
        if (cmd.cmd == ID_VIEW_FULLSCREEN_2) {
            cmd.key = VK_RETURN;
            cmd.fVirt = FVIRTKEY | FNOINVERT;
        } else if (cmd.key == VK_RETURN && !(cmd.fVirt & (FCONTROL | FSHIFT))) {
            cmd.key = 0;
        }
    }
    std::vector<ACCEL> table(commands.begin(), commands.end());
    HACCEL next = HandlerForCreateAcceleratorTable(table);
    if (!next) return 0;
    AfxGetMyApp()->UnregisterHotkeys();
    settings.wmcmds.swap(commands);
    HACCEL old = settings.hAccel;
    AfxGetMainFrame()->m_hAccelTable = settings.hAccel = next;
    if (old) DestroyAcceleratorTable(old);
    AfxGetMyApp()->RegisterHotkeys();
    return 1;
}

extern "C" int mpc_remote(int index, int* media, int* original, int* repeat,
                           wchar_t* alias, size_t size) {
    const auto& commands = AfxGetAppSettings().wmcmds;
    if (index < 0 || size_t(index) >= commands.size()) return 0;
    auto c = commands[index];
    *media = c.appcmd;
    *repeat = c.rmrepcnt;
    wcsncpy_s(alias, size, CStringW(c.rmcmd).GetString(), _TRUNCATE);
    c.Restore();
    *original = c.appcmd;
    return 1;
}

// Off is separate from MPC-BE's DISCONNECTED, CONNECTED and CONNECTING.
// All calls, including socket notifications, run on the player thread.
extern "C" int mpc_winlirc_status() {
    auto& s = AfxGetAppSettings();
    return s.bWinLirc ? s.WinLircClient.GetStatus() : -1;
}

extern "C" void mpc_winlirc_reconnect() {
    auto& s = AfxGetAppSettings();
    if (!s.bWinLirc) return;
    s.WinLircClient.DisConnect();
    s.WinLircClient.Connect(s.strWinLircAddr);
}

extern "C" int mpc_set_remote(int id, int field, int value, const wchar_t* alias) {
    for (auto& c : AfxGetAppSettings().wmcmds) {
        if (c.cmd != id) continue;
        if (field == 0) {
            AfxGetMyApp()->UnregisterHotkeys();
            c.appcmd = value;
            AfxGetMyApp()->RegisterHotkeys();
        } else if (field == 1 && alias) {
            CStringA name(alias);
            if (name.GetLength() > 125 || CStringW(name) != alias) return 0;
            c.rmcmd = name;
        } else if (field == 2) {
            c.rmrepcnt = value;
        } else {
            return 0;
        }
        return 1;
    }
    return 0;
}

// The containing frame has extra non-client area beyond the video. Its
// original desktop-height limit would cut off the movie in fullscreen.
static LRESULT CALLBACK frame_proc(HWND hwnd, UINT msg, WPARAM w, LPARAM l, UINT_PTR id, DWORD_PTR) {
    // MFC rejects disabled dock commands before invoking their handlers.
    // The GPUI windows can show an empty state even without a capture source.
    if (msg == WM_COMMAND && !l) {
        // Private command for the GPUI playlist header and automation clients.
        if (LOWORD(w) == 50442) return canopy_queue(0x10007);
        if (LOWORD(w) == 50443) return canopy_queue(0x10009);
        switch (LOWORD(w)) {
            case ID_VIEW_FULLSCREEN: case ID_VIEW_FULLSCREEN_2:
            case ID_VIEW_SUBRESYNC: case ID_VIEW_PLAYLIST:
            case ID_VIEW_CAPTURE: case ID_VIEW_SHADEREDITOR:
            case ID_VIEW_NAVIGATION: case ID_NAVIGATE_TUNERSCAN: case ID_SHADERS_SELECT:
            case ID_MENU_FILTERS: case ID_SUBTITLES_STYLES:
                return canopy_queue(LOWORD(w));
        }
    }
    if (msg == WM_NCDESTROY) RemoveWindowSubclass(hwnd, frame_proc, id);
    LRESULT result = DefSubclassProc(hwnd, msg, w, l);
    if (msg == WM_GETMINMAXINFO) {
        auto limits = reinterpret_cast<MINMAXINFO*>(l);
        limits->ptMaxTrackSize = { GetSystemMetrics(SM_CXVIRTUALSCREEN) + 4096,
                                   GetSystemMetrics(SM_CYVIRTUALSCREEN) + 4096 };
        limits->ptMinTrackSize = { 1, 1 };
    }
    return result;
}

// Clip the native frame to its video view. The transparent GPUI window
// immediately above it is the sole visible caption and input surface.
// Persist the GPUI rectangle. The clipped video owner's dimensions include
// the hidden caption, playlist, and toolbar and must never become the next size.

static bool wasPlaying = false, wasFullscreen = false;
static bool fullscreenMovedMonitor = false;
extern HMONITOR canopy_fullscreen_monitor();
extern void canopy_display_sync(HWND, bool, bool);
static bool matchRateOnEntry = true, displayChanged = false;
extern "C" void mpc_prepare_fullscreen(int matchRate) { matchRateOnEntry = matchRate != 0; }
static CSize movie;

// Audio-only playback in "Hide video area" mode still needs a real GPUI
// caption and transport. Preserve the normal client height at its original
// DPI while the user moves the compact window or changes its width.
static struct AudioWindow {
    int requested = 0;
    int normal = 0;
    UINT dpi = 0;

    bool sizeWindow(HWND ui, CRect& rect) {
        if (!requested && !normal) return true;
        CRect client;
        const UINT current = GetDpiForWindow(ui);
        if (!current || !GetClientRect(ui, &client) || client.IsRectEmpty()) return false;
        if (!normal) {
            normal = client.Height();
            dpi = current;
        }
        const int border = rect.Height() - client.Height();
        const int restored = MulDiv(normal, current, dpi) + border;
        int height = requested ? MulDiv(requested, current, 96) + border : restored;
        if (rect.Height() != height) {
            MONITORINFO monitor = {sizeof(monitor)};
            if (!GetMonitorInfoW(MonitorFromWindow(ui, MONITOR_DEFAULTTONEAREST), &monitor)) return false;
            const CRect area(monitor.rcWork);
            height = std::min<int>(height, area.Height());
            const int top = std::clamp<int>(rect.top, area.top, area.bottom - height);
            if (rect.Height() != height &&
                (!SetWindowPos(ui, nullptr, rect.left, top, rect.Width(), height, SWP_NOACTIVATE | SWP_NOZORDER)
                 || !GetWindowRect(ui, &rect))) return false;
        }
        // The caller saves the normal rectangle, never the temporary height.
        if (requested) rect.bottom = rect.top + restored;
        else normal = 0;
        return true;
    }
} audioWindow;

extern "C" int mpc_audio_height(int clientDip) {
    audioWindow.requested = AfxGetAppSettings().nAudioWindowMode == 2 ? clientDip : 0;
    return audioWindow.requested;
}

bool canopy_audio_compact() { return audioWindow.normal != 0; }

static double fit_scale(const CAppSettings& s, CSize video, const CRect& area) {
    double factor = s.nAutoFitFactor==33 ? 1./3 : s.nAutoFitFactor==67 ? 2./3 : s.nAutoFitFactor/100.;
    double scale = factor * std::min(double(area.Width())/video.cx,double(area.Height())/video.cy);
    return s.nPlaybackWindowMode == PLAYBACKWND_FITSCREENLARGER ? std::min(1.,scale) : scale;
}

// GPUI retains a DPI-dependent non-client border. Zoom measures client pixels.
static CSize video_window_size(HWND ui, const CRect& outer, CSize video, double scale) {
    CRect client;
    GetClientRect(ui, &client);
    return CSize(int(video.cx * scale), int(video.cy * scale)) + (outer.Size() - client.Size());
}

static void resize_player(HWND ui, CSize size, const CRect& area, CPoint center) {
    size.cx = std::clamp<LONG>(size.cx,1,area.Width());
    size.cy = std::clamp<LONG>(size.cy,1,area.Height());
    SetWindowPos(ui,nullptr,std::clamp<LONG>(center.x-size.cx/2,area.left,area.right-size.cx),
        std::clamp<LONG>(center.y-size.cy/2,area.top,area.bottom-size.cy),size.cx,size.cy,SWP_NOACTIVATE|SWP_NOZORDER);
}

static void position_player(HWND ui, bool playing, bool fullscreen) {
    auto& s = AfxGetAppSettings();
    CRect rect;
    GetWindowRect(ui, &rect);
    if (rect.IsRectEmpty() || IsIconic(ui)) return;
    bool initial = startup.IsRectEmpty();
    bool transition = playing != wasPlaying;
    if (initial) {
        auto size = s.nStartupWindowMode == STARTUPWND_REMLAST ? s.szLastWindowSize :
            s.nStartupWindowMode == STARTUPWND_SPECIFIED ? s.szSpecifiedWndSize : rect.Size();
        if (size.cx <= 0 || size.cy <= 0) size = rect.Size();
        CPoint pos = s.bRememberWindowPos ? s.ptLastWindowPos : rect.CenterPoint() - CSize(size.cx/2, size.cy/2);
        CRect proposed(pos, size);
        MONITORINFO m = {sizeof(m)};
        GetMonitorInfoW(MonitorFromRect(&proposed, MONITOR_DEFAULTTONEAREST), &m);
        CRect area(m.rcWork);
        size.cx = std::clamp<LONG>(size.cx, 1L, area.Width());
        size.cy = std::clamp<LONG>(size.cy, 1L, area.Height());
        pos.x = std::clamp<LONG>(pos.x, area.left, area.right - size.cx);
        pos.y = std::clamp<LONG>(pos.y, area.top, area.bottom - size.cy);
        startup = CRect(pos,size);
        if (startup != rect) {
            SetWindowPos(ui,nullptr,pos.x,pos.y,size.cx,size.cy,SWP_NOZORDER|SWP_NOACTIVATE);
            GetWindowRect(ui,&rect);
        }
        lastNormal = rect;
    }
    if (!fullscreen) fullscreenMovedMonitor = false;
    // GPUI updates its display metadata on WM_DISPLAYCHANGE, but the borderless
    // window still has the old pixel bounds. Refit outside the message callback.
    const bool refit = displayChanged;
    displayChanged = false;
    if (fullscreen && (refit || (!wasFullscreen && s.strFullScreenMonitor != L"Current"))) {
        const auto previous = MonitorFromWindow(ui, MONITOR_DEFAULTTONEAREST);
        MONITORINFO target = {sizeof(target)};
        const auto screen = canopy_fullscreen_monitor();
        if (GetMonitorInfoW(screen ? screen : previous, &target)) {
            CRect monitor(target.rcMonitor);
            if (!monitor.IsRectEmpty() && monitor != rect)
                SetWindowPos(ui,nullptr,monitor.left,monitor.top,monitor.Width(),monitor.Height(),SWP_NOZORDER|SWP_NOACTIVATE);
            if (!wasFullscreen) fullscreenMovedMonitor = previous != MonitorFromWindow(ui, MONITOR_DEFAULTTONEAREST);
        }
    }
    // A direct audio-to-video playlist transition need not pass through idle.
    const bool windowed = !fullscreen && !IsZoomed(ui);
    if (transition || (windowed && audioWindow.normal && !audioWindow.requested)) {
        int w=0,h=0;
        mpc_movie_size(&w,&h);
        movie = CSize(w,h);
    }
    if (windowed && audioWindow.sizeWindow(ui, rect)) {
        if (!audioWindow.requested && transition && ((playing && s.nPlaybackWindowMode && movie.cx>0 && movie.cy>0)
                           || (!playing && s.bResetWindowAfterClosingFile))) {
            MONITORINFO m = {sizeof(m)};
            GetMonitorInfoW(MonitorFromWindow(ui, MONITOR_DEFAULTTONEAREST), &m);
            CRect area(m.rcWork);
            CSize size = startup.Size();
            if (playing) {
                double scale = s.nAutoScaleFactor / 100.;
                if (s.nPlaybackWindowMode == PLAYBACKWND_FITSCREEN || s.nPlaybackWindowMode == PLAYBACKWND_FITSCREENLARGER) {
                    scale = fit_scale(s,movie,area);
                }
                size = video_window_size(ui, rect, movie, scale);
            }
            resize_player(ui,size,area,rect.CenterPoint());
            GetWindowRect(ui,&rect);
        }
        if (!wasFullscreen) lastNormal=rect;
    }
    wasFullscreen=fullscreen;
    wasPlaying=playing;
}

// Commands that refer to the top-level playback window target GPUI, not
// the clipped MFC video owner. Dimensions are physical pixels on this monitor.
extern "C" void mpc_zoom_window(HWND ui, int command) {
    if (!IsWindow(ui) || IsIconic(ui)) return;
    if (IsZoomed(ui)) ShowWindow(ui, SW_RESTORE);
    CRect rect;
    GetWindowRect(ui, &rect);
    bool primary = command == ID_WINDOW_TO_PRIMARYSCREEN;
    HMONITOR monitor = primary ? MonitorFromPoint({0,0}, MONITOR_DEFAULTTOPRIMARY)
                               : MonitorFromWindow(ui, MONITOR_DEFAULTTONEAREST);
    MONITORINFO info = {sizeof(info)};
    if (!GetMonitorInfoW(monitor,&info)) return;
    CRect area(info.rcWork);
    CSize size = rect.Size();
    if (!primary) {
        int x=0,y=0;
        mpc_movie_size(&x,&y);
        if (x<=0 || y<=0) return;
        double scale = 1;
        if (command == ID_VIEW_ZOOM_50) scale = 0.5;
        if (command == ID_VIEW_ZOOM_200) scale = 2;
        if (command == ID_VIEW_ZOOM_AUTOFIT) {
            scale = fit_scale(AfxGetAppSettings(),CSize(x,y),area);
        }
        size = video_window_size(ui, rect, CSize(x,y), scale);
    }
    resize_player(ui,size,area,primary ? area.CenterPoint() : rect.CenterPoint());
}

static bool adjust_drag(HWND hwnd, UINT msg, WPARAM edge, LPARAM param) {
    auto& s=AfxGetAppSettings();
    CRect r(*reinterpret_cast<RECT*>(param));
    if (msg==WM_MOVING && s.bSnapToDesktopEdges) {
        MONITORINFO m={sizeof(m)};
        GetMonitorInfoW(MonitorFromRect(&r,MONITOR_DEFAULTTONEAREST),&m);
        int gap = MulDiv(10,GetDpiForWindow(hwnd),96);
        auto delta=[gap](int a,int b) {return abs(a)<gap ? a : abs(b)<gap ? b : 0;};
        r.OffsetRect(delta(m.rcWork.left-r.left,m.rcWork.right-r.right),
                     delta(m.rcWork.top-r.top,m.rcWork.bottom-r.bottom));
    } else if (msg == WM_SIZING && audioWindow.requested) {
        // Horizontal resizing still works. Never stretch the compact controls
        // to the aspect ratio of a previously playing video.
        CRect current;
        if (!GetWindowRect(hwnd, &current)) return false;
        r.top = current.top;
        r.bottom = current.bottom;
    } else if (msg==WM_SIZING && movie.cx>0 && movie.cy>0 &&
               (s.bLimitWindowProportions != (GetKeyState(VK_CONTROL)<0))) {
        CRect current, client;
        if (!GetWindowRect(hwnd, &current) || !GetClientRect(hwnd, &client)) return false;
        const CSize frame = current.Size() - client.Size();
        const bool left = edge == WMSZ_TOPLEFT || edge == WMSZ_BOTTOMLEFT;
        const bool top = edge == WMSZ_TOPLEFT || edge == WMSZ_TOPRIGHT;
        const bool corner = left || top || edge == WMSZ_BOTTOMRIGHT;
        // A mostly vertical pull on a corner must also resize the player.
        // Apply the aspect ratio to the video, excluding the invisible frame.
        if (edge == WMSZ_TOP || edge == WMSZ_BOTTOM ||
            (corner && abs(r.Height() - current.Height()) > abs(r.Width() - current.Width()))) {
            const int width = frame.cx + MulDiv(r.Height() - frame.cy, movie.cx, movie.cy);
            if (left) r.left = r.right - width;
            else r.right = r.left + width;
        } else {
            const int height = frame.cy + MulDiv(r.Width() - frame.cx, movie.cy, movie.cx);
            if (top) r.top = r.bottom - height;
            else r.bottom = r.top + height;
        }
    } else return false;
    *reinterpret_cast<RECT*>(param)=r;
    return true;
}

// Window regions are relative to each HWND's outer rectangle. Both surfaces
// must end at the GPUI client edge, even when its controls are transparent.
static constexpr int playerRadius = 12; // DIP, matches the border in panels.rs
struct PlayerClip {
    HWND window = nullptr;
    CRect bounds{0, 0, 0, 0};
    int radius = -1;

    void apply(HWND hwnd, const CRect& rect, int r, bool video) {
        if (window == hwnd && bounds == rect && radius == r) return;
        HRGN region = nullptr;
        if (r) {
            // GDI's rounded rectangle omits the last column and row.
            region = CreateRoundRectRgn(rect.left, rect.top, rect.right + 1, rect.bottom + 1,
                                        2 * r - 1, 2 * r - 1);
        } else if (video) {
            region = CreateRectRgnIndirect(&rect);
        }
        // A null region restores the full GPUI window when maximized/fullscreen.
        if (!region && (r || video)) return;
        if (!SetWindowRgn(hwnd, region, TRUE)) {
            if (region) DeleteObject(region);
            return;
        }
        window = hwnd;
        bounds = rect;
        radius = r;
    }
};
static PlayerClip uiClip, videoClip;

// Capture the notification area click before the next GPUI tick. Do not
// make the player an owner of this popup: minimizing an owner hides its tools.
static POINT trayAnchor;
void canopy_tray_menu() {
    if (GetCursorPos(&trayAnchor)) canopy_queue(0x10019);
}

extern "C" void mpc_restore_player(HWND ui) {
    if (!IsWindow(ui)) return;
    if (IsIconic(ui)) ShowWindow(ui, SW_RESTORE);
    else if (!IsWindowVisible(ui)) ShowWindow(ui, SW_SHOW);
    SetForegroundWindow(ui);
}

static CRect tray_bounds(const CRect& work, POINT anchor, int rows, int dpi) {
    const auto dip = [dpi](int value) { return MulDiv(value, dpi, 96); };
    const int margin = std::min({dip(8), work.Width() / 4, work.Height() / 4});
    CRect area(work);
    area.DeflateRect(margin, margin);
    const int width = std::min(area.Width(), dip(336));
    const int height = std::min({area.Height(), dip(620), dip(14 + 34 * std::clamp(rows, 1, 32))});
    const int x = std::clamp<int>(anchor.x - width / 2, area.left, area.right - width);
    const int y = anchor.y - height >= area.top ? anchor.y - height : anchor.y;
    const int top = std::clamp<int>(y, area.top, area.bottom - height);
    return CRect(x, top, x + width, top + height);
}

extern "C" int mpc_present_tray(HWND popup, int rows) {
    if (!IsWindow(popup) || !chrome || popup == chrome) return 0;
    POINT anchor = trayAnchor;
    wchar_t test[2]{};
    const bool secondary = GetEnvironmentVariableW(L"MPC_TEST_SECONDARY", test, 2) == 1 && test[0] == L'1';
    const auto monitor = secondary ? MonitorFromWindow(chrome, MONITOR_DEFAULTTONEAREST)
                                   : MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST);
    MONITORINFO info = {sizeof(info)};
    if (!GetMonitorInfoW(monitor, &info) || IsRectEmpty(&info.rcWork)) return 0;
    if (secondary) {
        if (info.dwFlags & MONITORINFOF_PRIMARY) return 0;
        anchor = {info.rcWork.right, info.rcWork.bottom};
    }
    // Move while hidden first. WM_DPICHANGED can adjust the initial bounds
    // when the notification area and player are on different displays.
    const CRect work(info.rcWork);
    if (MonitorFromWindow(popup, MONITOR_DEFAULTTONEAREST) != monitor &&
        !SetWindowPos(popup, nullptr, work.left, work.top, 160, 160,
                      SWP_NOZORDER | SWP_NOACTIVATE)) return 0;
    const int dpi = GetDpiForWindow(popup);
    if (!dpi) return 0;
    const auto rect = tray_bounds(work, anchor, rows, dpi);
    if (!SetWindowPos(popup, HWND_TOPMOST, rect.left, rect.top, rect.Width(), rect.Height(),
                      SWP_NOACTIVATE | SWP_NOOWNERZORDER)) return 0;
    PlayerClip clip;
    clip.apply(popup, CRect(0, 0, rect.Width(), rect.Height()), MulDiv(10, dpi, 96), false);
    ShowWindow(popup, SW_SHOW);
    SetForegroundWindow(popup);
    return GetForegroundWindow() == popup;
}

static void align_surfaces(HWND ui, bool visible, bool fullscreen) {
    canopy_crash_display(ui);
    auto* player = AfxGetMainFrame();
    HWND frame = player ? player->GetSafeHwnd() : nullptr;
    HWND video = static_cast<HWND>(mpc_video_hwnd());
    if (!frame || !IsWindow(ui)) return;
    if (IsIconic(ui) || !IsWindowVisible(ui)) {
        canopy_hide_video(frame);
        return;
    }
    CRect target, window, outer, view;
    if (!GetClientRect(ui, &target) || target.IsRectEmpty() || !GetWindowRect(ui, &window)) return;
    MapWindowPoints(ui, nullptr, reinterpret_cast<POINT*>(&target), 2);
    const int radius = fullscreen || IsZoomed(ui) ? 0 : MulDiv(playerRadius, GetDpiForWindow(ui), 96);
    uiClip.apply(ui, target - window.TopLeft(), radius, false);
    // A resize can arrive during graph teardown, before the next GPUI poll.
    if (!visible || !video || player->GetLoadState() != MLS_LOADED ||
            (audioWindow.requested && !fullscreen && !IsZoomed(ui))) {
        canopy_hide_video(frame);
        return;
    }
    GetWindowRect(frame, &outer);
    GetWindowRect(video, &view);
    const int l = view.left - outer.left, t = view.top - outer.top;
    const int w = target.right - target.left, h = target.bottom - target.top;
    videoClip.apply(frame, CRect(l, t, l+w, t+h), radius, true);
    const bool showing = !IsWindowVisible(frame);
    if (!EqualRect(&target, &view) || showing) {
        if (SetWindowPos(frame, ui, target.left-l, target.top-t,
            w+l+outer.right-view.right, h+t+outer.bottom-view.bottom,
            SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER) && showing) {
            // Graph setup skips positioning while the frame is hidden. Switching
            // episodes in fullscreen can also leave the size unchanged (no WM_SIZE).
            player->MoveVideoWindow(false, true);
            player->RepaintVideo(true);
        }
    }
}

extern "C" void mpc_align(HWND ui, int visible, int fullscreen) {
    if (!IsWindowVisible(ui)) {
        canopy_hide_video(static_cast<HWND>(mpc_frame_hwnd()));
        return;
    }
    const bool entering = fullscreen && !wasFullscreen;
    position_player(ui, visible != 0, fullscreen != 0);
    if (!IsIconic(ui)) {
        canopy_display_sync(ui, fullscreen != 0, matchRateOnEntry);
        if (entering) matchRateOnEntry = true;
    }
    // The native video owner must still be hidden when GPUI is minimized.
    align_surfaces(ui, visible != 0, fullscreen != 0);
}

// Clipping away the invisible non-client margin also removes its resize
// handles. Keep the native sizing loop reachable just inside the painted edge.
static int resize_hit(HWND hwnd, LPARAM point) {
    CPoint p(static_cast<short>(LOWORD(point)), static_cast<short>(HIWORD(point)));
    CRect client;
    if (!ScreenToClient(hwnd, &p) || !GetClientRect(hwnd, &client) || !client.PtInRect(p)) return 0;
    const UINT dpi = GetDpiForWindow(hwnd);
    const int edge = MulDiv(6, dpi, 96), corner = MulDiv(16, dpi, 96);
    const int right = client.right - 1 - p.x, bottom = client.bottom - 1 - p.y;
    if (p.y < corner && p.x < corner) return HTTOPLEFT;
    if (p.y < corner && right < corner) return HTTOPRIGHT;
    if (bottom < corner && p.x < corner) return HTBOTTOMLEFT;
    if (bottom < corner && right < corner) return HTBOTTOMRIGHT;
    if (p.x < edge) return HTLEFT;
    if (right < edge) return HTRIGHT;
    if (bottom < edge) return HTBOTTOM;
    if (p.y < edge) return HTTOP;
    return 0;
}

// GPUI captures the mouse on button down. Once the player recognizes a drag,
// follow that same capture, including right-button drags which the standard
// Windows caption move loop cannot handle. Never pump messages inside GPUI.
static struct {
    UINT button = 0;
    CPoint anchor{0, 0};
} playerMove;

extern "C" void mpc_begin_move(int x, int y, int right) {
    if (!chrome || GetCapture() != chrome || wasFullscreen) return;
    playerMove.anchor = CPoint(x, y);
    playerMove.button = right ? MK_RBUTTON : MK_LBUTTON;
}

static void move_player(HWND hwnd, LPARAM point) {
    CPoint p(static_cast<short>(LOWORD(point)), static_cast<short>(HIWORD(point)));
    CRect window;
    if (!GetWindowRect(hwnd, &window)) return;
    if (IsZoomed(hwnd)) {
        // Keep the same relative grab point when restoring a maximized player.
        CRect before, after;
        GetClientRect(hwnd, &before);
        ClientToScreen(hwnd, &p);
        ShowWindow(hwnd, SW_RESTORE);
        ScreenToClient(hwnd, &p);
        GetClientRect(hwnd, &after);
        GetWindowRect(hwnd, &window);
        playerMove.anchor.x = MulDiv(playerMove.anchor.x, after.Width(), before.Width());
        playerMove.anchor.y = MulDiv(playerMove.anchor.y, after.Height(), before.Height());
    }
    window.OffsetRect(p - playerMove.anchor);
    adjust_drag(hwnd, WM_MOVING, 0, reinterpret_cast<LPARAM>(&window));
    SetWindowPos(hwnd, nullptr, window.left, window.top, 0, 0,
                 SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE | SWP_NOOWNERZORDER);
    SetCursor(LoadCursorW(nullptr, IDC_SIZEALL));
}

// GPUI handles OLE drops. Older shell clients can also send WM_DROPFILES.
// Copy each batch on the STA and keep its place in the command queue.
static std::deque<std::vector<std::wstring>> drops;
static void queue_drop(HDROP drop) {
    struct Guard {
        HDROP handle;
        ~Guard() { DragFinish(handle); }
    } guard{drop};
    std::vector<std::wstring> paths;
    const UINT count = DragQueryFileW(drop, 0xffffffff, nullptr, 0);
    for (UINT i = 0; i < count; ++i) {
        UINT n = DragQueryFileW(drop, i, nullptr, 0);
        if (!n) continue;
        std::wstring path(n + 1, L'\0');
        if (DragQueryFileW(drop, i, path.data(), n + 1) != n) continue;
        path.resize(n);
        paths.push_back(std::move(path));
    }
    if (!paths.empty()) {
        drops.push_back(std::move(paths));
        pending.push_back(0x10002);
    }
}

extern "C" void mpc_take_drop(void* context, mpc_path_visitor visitor) {
    if (drops.empty()) return;
    auto batch = std::move(drops.front());
    drops.pop_front();
    for (const auto& path : batch) visitor(context, path.data(), path.size());
}

static bool prevent_minimize() {
    return fullscreenMovedMonitor && AfxGetAppSettings().fPreventMinimize;
}

extern "C" void mpc_minimize_window(HWND hwnd) {
    if (!prevent_minimize()) ShowWindowAsync(hwnd, SW_MINIMIZE);
}

// GPUI hit-tests controls, but translates Shift+wheel to horizontal scrolling.
// Keep the original axis and chord for the duration of that input callback.
struct MouseMessage {
    UINT message;
    WPARAM buttons;
};
static MouseMessage mouseInput{};

extern "C" void mpc_volume_wheel(int32_t fallback) {
    // GPUI can remap Shift+wheel to the horizontal axis. Preserve the original
    // Windows direction and let the toolbar apply its current volume step.
    if (mouseInput.message == WM_MOUSEHWHEEL) return;
    const int delta = mouseInput.message == WM_MOUSEWHEEL
        ? GET_WHEEL_DELTA_WPARAM(mouseInput.buttons) : fallback;
    if (delta) mpc_command(delta > 0 ? ID_VOLUME_UP : ID_VOLUME_DOWN);
}

extern "C" int mpc_mouse(int action, int flags) {
    auto& s = AfxGetAppSettings();
    if (action == 0) return s.bMouseEasyMove;
    if (action == MOUSE_CLICK_RIGHT) return s.nMouseRightClick ? s.nMouseRightClick : ID_MENU_PLAYER_LONG;
    if (action == MOUSE_CLICK_LEFT && !s.bMouseLeftClickOpenRecent && (flags & 0x10000)) return 0;
    if (mouseInput.message) {
        flags = GET_KEYSTATE_WPARAM(mouseInput.buttons);
        if (mouseInput.message == WM_MOUSEWHEEL || mouseInput.message == WM_MOUSEHWHEEL) {
            const short delta = GET_WHEEL_DELTA_WPARAM(mouseInput.buttons);
            if (!delta) return 0;
            action = mouseInput.message == WM_MOUSEWHEEL
                ? (delta > 0 ? MOUSE_WHEEL_UP : MOUSE_WHEEL_DOWN)
                : (delta < 0 ? MOUSE_WHEEL_LEFT : MOUSE_WHEEL_RIGHT);
        }
    }
    return AssignedMouseToCmd(action, flags);
}

// Explorer posts thumbnail commands to the window with WS_EX_APPWINDOW.
// Only accept the buttons that the Rust toolbar successfully published.
extern bool canopy_taskbar_image(HWND, bool, UINT, UINT);
static const UINT taskbarCreated = RegisterWindowMessageW(L"TaskbarButtonCreated");
static uint32_t taskbarEpoch = 0, taskbarButtons = 0;
extern "C" uint32_t mpc_taskbar_epoch() { return taskbarEpoch; }
extern "C" void mpc_taskbar_buttons(uint32_t enabled) { taskbarButtons = enabled; }
extern "C" int mpc_taskbar_light() {
    DWORD light = 0, size = sizeof(light);
    return RegGetValueW(HKEY_CURRENT_USER,
        L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
        L"SystemUsesLightTheme", RRF_RT_REG_DWORD, nullptr, &light, &size) == ERROR_SUCCESS && light;
}

static LRESULT CALLBACK input_proc(HWND hwnd, UINT msg, WPARAM w, LPARAM l, UINT_PTR id, DWORD_PTR) {
    if (msg == WM_DESTROY || (msg == WM_WINDOWPOSCHANGING &&
            (reinterpret_cast<WINDOWPOS*>(l)->flags & SWP_HIDEWINDOW))) {
        canopy_hide_video(static_cast<HWND>(mpc_frame_hwnd()));
    }
    if (playerMove.button && (msg == WM_CAPTURECHANGED || msg == WM_CANCELMODE ||
            msg == WM_KILLFOCUS || msg == WM_NCDESTROY || msg == WM_LBUTTONUP ||
            msg == WM_RBUTTONUP || (msg == WM_MOUSEMOVE && !(w & playerMove.button)))) {
        playerMove.button = 0;
        SetCursor(LoadCursorW(nullptr, IDC_ARROW));
    }
    if (msg == WM_SETCURSOR && playerMove.button) {
        SetCursor(LoadCursorW(nullptr, IDC_SIZEALL));
        return TRUE;
    }
    if (msg == WM_MOUSEMOVE && (w & (MK_LBUTTON | MK_RBUTTON))) {
        const auto result = playerMove.button ? 0 : DefSubclassProc(hwnd, msg, w, l);
        if ((w & playerMove.button) && GetCapture() == hwnd) move_player(hwnd, l);
        return result;
    }
    if (msg == WM_MOVING) SetCursor(LoadCursorW(nullptr, IDC_SIZEALL));
    // A GPUI caption button consumes left presses, including non-client ones.
    // Route the actual sizing border directly to Windows, even over Close.
    if ((msg == WM_NCLBUTTONDOWN || msg == WM_NCLBUTTONDBLCLK) &&
            w >= HTLEFT && w <= HTBOTTOMRIGHT) {
        return DefWindowProcW(hwnd, msg, w, l);
    }
    if ((taskbarCreated && msg == taskbarCreated) || msg == WM_SETTINGCHANGE || msg == WM_DPICHANGED) {
        ++taskbarEpoch;
        taskbarButtons = 0;
    }
    if (msg == WM_DWMSENDICONICTHUMBNAIL || msg == WM_DWMSENDICONICLIVEPREVIEWBITMAP) {
        const bool live = msg == WM_DWMSENDICONICLIVEPREVIEWBITMAP;
        RECT client = {};
        if (live) ::GetClientRect(hwnd, &client);
        if (canopy_taskbar_image(hwnd, live, live ? client.right : HIWORD(l),
                live ? client.bottom : LOWORD(l))) return 0;
    }
    if (msg == WM_COMMAND && HIWORD(w) == THBN_CLICKED && !l) {
        const UINT button = LOWORD(w);
        if (!AfxGetAppSettings().fUseWin7TaskBar || button < IDTB_BUTTON1 || button > IDTB_BUTTON5 ||
            !(taskbarButtons & (1u << (button - IDTB_BUTTON1)))) return 0;
        switch (button) {
            case IDTB_BUTTON1: return canopy_queue(ID_PLAY_STOP);
            case IDTB_BUTTON2: return canopy_queue(ID_PLAY_PLAYPAUSE);
            case IDTB_BUTTON3: return canopy_queue(ID_NAVIGATE_SKIPBACK);
            case IDTB_BUTTON4: return canopy_queue(ID_NAVIGATE_SKIPFORWARD);
            case IDTB_BUTTON5:
                mpc_restore_player(hwnd);
                return canopy_queue(ID_VIEW_FULLSCREEN);
        }
    }
    if (msg == WM_MOUSEWHEEL || msg == WM_MOUSEHWHEEL || msg == WM_MBUTTONUP || msg == WM_XBUTTONUP) {
        const auto previous = mouseInput;
        mouseInput = {msg, w};
        const auto result = DefSubclassProc(hwnd, msg, w, l);
        mouseInput = previous;
        return result;
    }
    if (msg == WM_ACTIVATEAPP) {
        activatingThread = static_cast<DWORD>(l);
        activationDeadline = !w && wasFullscreen ? GetTickCount64() + 200 : 0;
    }
    if (msg == WM_SYSCOMMAND && (w & 0xfff0) == SC_MINIMIZE && prevent_minimize()) return 0;
    if (msg == WM_SIZE && hwnd == chrome) {
        // Use the same native graph state and pause flag for taskbar, caption,
        // keyboard and tray transitions, irrespective of the initiating control.
        if (auto frame = AfxGetMainFrame(); frame && IsWindow(frame->GetSafeHwnd())) {
            frame->OnPlayerSize(static_cast<UINT>(w));
            if (w == SIZE_MINIMIZED && frame->m_bTrayIcon && IsIconic(hwnd)) {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
    if (msg == WM_NCHITTEST && !IsZoomed(hwnd) && (GetWindowLongPtr(hwnd, GWL_STYLE) & WS_THICKFRAME)) {
        if (int hit = resize_hit(hwnd, l)) return hit;
    }
    if (msg == WM_DISPLAYCHANGE && hwnd == chrome) displayChanged = true;
    if (msg == WM_WINDOWPOSCHANGED && hwnd == chrome) {
        const auto flags = reinterpret_cast<WINDOWPOS*>(l)->flags;
        const auto result = DefSubclassProc(hwnd, msg, w, l);
        // Stay in sync during the modal move/resize loop. Region changes also
        // send WM_WINDOWPOSCHANGED, but with both NOMOVE and NOSIZE set.
        if ((flags & (SWP_NOMOVE | SWP_NOSIZE)) != (SWP_NOMOVE | SWP_NOSIZE)) {
            align_surfaces(hwnd, wasPlaying, !(GetWindowLongPtr(hwnd, GWL_STYLE) & WS_THICKFRAME));
        }
        return result;
    }
    if (msg == WM_DROPFILES) {
        queue_drop(reinterpret_cast<HDROP>(w));
        return 0;
    }
    if (msg == WM_PASTE && !editing) {
        if (!playlistKeys || !explorerKeys) {
            pending.push_back(playlistKeys ? 0x10017 : ID_ADDTOPLAYLISTROMCLIPBOARD);
        }
        return 0;
    }
    if ((msg == WM_MOVING || msg == WM_SIZING) && adjust_drag(hwnd,msg,w,l)) return TRUE;
    if (msg == WM_NCDESTROY) {
        taskbarButtons = 0;
        activationDeadline = 0;
        RemoveWindowSubclass(hwnd, input_proc, id);
        chrome = nullptr;
        uiClip = {};
        videoClip = {};
    }
    if (!editing && msg == WM_APPCOMMAND && GET_APPCOMMAND_LPARAM(l)) {
        // The original handler filters duplicate OEM events and dispatches
        // every matching assignment. The build overlay routes those commands
        // back to the player queue rather than the hidden frame's controls.
        if (auto frame = AfxGetMainFrame(); frame && IsWindow(frame->GetSafeHwnd())) {
            return frame->SendMessageW(msg, w, l);
        }
    }
    static player_keys::Presses presses;
    static player_keys::Presses menuPresses;
    if (msg == WM_KILLFOCUS || msg == WM_NCDESTROY) {
        presses.reset();
        menuPresses.reset();
    }
    if (msg == WM_KEYUP || msg == WM_SYSKEYUP) menuPresses.release(l);
    if ((msg == WM_KEYUP || msg == WM_SYSKEYUP) && presses.release(l)) return 0;
    if (msg == WM_CHAR || msg == WM_SYSCHAR) {
        if (presses.handled(l)) return 0;
        if (menuPresses.handled(l)) return DefSubclassProc(hwnd, msg, w, l);
        if (!editing) {
            const int mods = GetKeyState(VK_MENU) < 0 ? FALT : 0;
            if (const int command = mpc_character_command(static_cast<int>(w), mods)) {
                presses.down(l, true);
                canopy_queue(command);
                return 0;
            }
        }
    }
    if (msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN) {
        presses.down(l, false);
        if (editing) return DefSubclassProc(hwnd, msg, w, l);
        const auto mods = ((GetKeyState(VK_CONTROL) < 0) ? FCONTROL : 0)
            | ((GetKeyState(VK_SHIFT) < 0) ? FSHIFT : 0)
            | ((GetKeyState(VK_MENU) < 0 || (msg == WM_SYSKEYDOWN && (l & (1LL<<29)))) ? FALT : 0);
        if (msg == WM_KEYDOWN && player_keys::menu_navigation(menuKeys, static_cast<int>(w), mods)) {
            menuPresses.down(l, true);
            return DefSubclassProc(hwnd, msg, w, l);
        }
        // CMainFrame::PreTranslateMessage gives channel navigation priority
        // over seeking while an analog TV tuner is attached.
        if (msg == WM_KEYDOWN && (w == VK_LEFT || w == VK_RIGHT) && mpc_has_tv_tuner()) {
            presses.down(l, true);
            pending.push_back(w == VK_LEFT ? ID_NAVIGATE_SKIPBACK : ID_NAVIGATE_SKIPFORWARD);
            return 0;
        }
        if (w == VK_RETURN && (mods == FALT || (!mods && (l & (1LL << 30))))) {
            presses.down(l, true);
            return 0;
        }
        if (msg == WM_KEYDOWN && playlist_key(w, mods)) {
            return DefSubclassProc(hwnd, msg, w, l);
        }
        if (const int command = mpc_key_command(static_cast<int>(w), mods)) {
            presses.down(l, true);
            canopy_queue(command);
            return 0;
        }
    }
    return DefSubclassProc(hwnd, msg, w, l);
}

extern "C" int mpc_attach(HWND ui) {
    // Finalize both windows while hidden. Changing the owner after the first
    // show races Explorer's registration of the player's taskbar button.
    HWND frame = static_cast<HWND>(mpc_frame_hwnd());
    if (!frame || !SetWindowSubclass(frame, frame_proc, 2, 0)) return 0;
    SetWindowLongPtr(frame, GWL_EXSTYLE, (GetWindowLongPtr(frame, GWL_EXSTYLE) &
        ~WS_EX_APPWINDOW) | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE);
    SetWindowLongPtr(ui, GWL_EXSTYLE, (GetWindowLongPtr(ui, GWL_EXSTYLE) &
        ~WS_EX_TOOLWINDOW) | WS_EX_APPWINDOW);
    SetWindowLongPtr(ui, GWLP_HWNDPARENT, reinterpret_cast<LONG_PTR>(frame));
    if (GetWindow(ui, GW_OWNER) != frame) return 0;
    chrome = ui;
    // Pin the complete owner chain according to the saved always-on-top mode.
    mpc_restore_on_top();
    for (int kind : { ICON_SMALL, ICON_BIG }) {
        const int size = GetSystemMetrics(kind == ICON_SMALL ? SM_CXSMICON : SM_CXICON);
        auto icon = LoadImageW(AfxGetInstanceHandle(), MAKEINTRESOURCEW(IDR_MAINFRAME),
            IMAGE_ICON, size, size, LR_SHARED);
        if (icon) SendMessageW(ui, WM_SETICON, kind, reinterpret_cast<LPARAM>(icon));
    }
    if (!SetWindowSubclass(ui, input_proc, 1, 0)) return 0;
    DragAcceptFiles(ui, TRUE);
    return 1;
}
