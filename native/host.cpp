#include "stdafx.h"
#include "mplayerc.h"
#include "MainFrm.h"
#include "bridge.h"
#include "Misc.h"
#include <deque>

extern "C" int canopy_run();

int CMPlayerCApp::Run() {
    // GPUI owns the STA message pump. Graph events, MFC timers and window
    // messages continue on the same thread as InitInstance.
    int status = canopy_run();
    if (m_pMainWnd && IsWindow(m_pMainWnd->GetSafeHwnd())) {
        m_pMainWnd->SendMessage(WM_CLOSE);
    }
    // MFC returns the last dispatched wParam (often IDCANCEL after a dialog).
    // The GPUI event loop owns the process status. Always run profile cleanup.
    ExitInstance();
    return status;
}

static std::deque<UINT> pending;
// MFC receives raw remote, global media and WinLIRC commands on this STA.
BOOL canopy_queue(UINT command) {
    pending.push_back(command);
    return TRUE;
}

static bool editing = false;
static HWND chrome = nullptr;

extern "C" int mpc_next_command() {
    if (pending.empty()) return 0;
    int id = pending.front();
    pending.pop_front();
    return id;
}

extern "C" void mpc_editing(int active) { editing = active != 0; }

extern "C" int mpc_key(int index, int* active, int* original, wchar_t* name, size_t size) {
    const auto& commands = AfxGetAppSettings().wmcmds;
    if (index < 0 || size_t(index) >= commands.size()) return 0;
    auto c = commands[index];
    *active = c.key | ((c.fVirt & (FALT | FSHIFT | FCONTROL)) << 16);
    c.Restore();
    *original = c.key | ((c.fVirt & (FALT | FSHIFT | FCONTROL)) << 16);
    wcsncpy_s(name, size, c.GetName().GetString(), _TRUNCATE);
    return c.cmd;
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
extern "C" void mpc_align(HWND ui, int visible) {
    HWND frame = static_cast<HWND>(mpc_frame_hwnd());
    HWND video = static_cast<HWND>(mpc_video_hwnd());
    if (!frame || !video || !IsWindow(ui)) return;
    if (chrome != ui) {
        chrome = ui;
        SetWindowSubclass(frame, frame_proc, 2, 0);
        SetWindowLongPtr(frame, GWL_EXSTYLE, (GetWindowLongPtr(frame, GWL_EXSTYLE) & ~WS_EX_APPWINDOW) | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE);
        // An owned window needs APPWINDOW for its own taskbar and Alt+Tab entry.
        SetWindowLongPtr(ui, GWL_EXSTYLE, GetWindowLongPtr(ui, GWL_EXSTYLE) | WS_EX_APPWINDOW);
        SetWindowLongPtr(ui, GWLP_HWNDPARENT, reinterpret_cast<LONG_PTR>(frame));
    }
    if (!visible || IsIconic(ui) || !IsWindowVisible(ui)) {
        if (IsWindowVisible(frame)) ShowWindow(frame, SW_HIDE);
        return;
    }
    RECT target, outer, view;
    GetClientRect(ui, &target);
    MapWindowPoints(ui, nullptr, reinterpret_cast<POINT*>(&target), 2);
    GetWindowRect(frame, &outer);
    GetWindowRect(video, &view);
    const int l = view.left - outer.left, t = view.top - outer.top;
    const int w = target.right - target.left, h = target.bottom - target.top;
    if (!EqualRect(&target, &view) || !IsWindowVisible(frame)) {
        HRGN clip = CreateRectRgn(l, t, l+w, t+h);
        if (!SetWindowRgn(frame, clip, FALSE)) DeleteObject(clip);
        SetWindowPos(frame, ui, target.left-l, target.top-t,
            w+l+outer.right-view.right, h+t+outer.bottom-view.bottom,
            SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER);
    }
}

static LRESULT CALLBACK input_proc(HWND hwnd, UINT msg, WPARAM w, LPARAM l, UINT_PTR id, DWORD_PTR) {
    if (msg == WM_NCDESTROY) {
        RemoveWindowSubclass(hwnd, input_proc, id);
        chrome = nullptr;
    }
    if (!editing && (msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN || msg == WM_APPCOMMAND)) {
        const bool app = msg == WM_APPCOMMAND;
        const auto mods = ((GetKeyState(VK_CONTROL) < 0) ? FCONTROL : 0)
            | ((GetKeyState(VK_SHIFT) < 0) ? FSHIFT : 0)
            | ((GetKeyState(VK_MENU) < 0 || (msg == WM_SYSKEYDOWN && (l & (1LL<<29)))) ? FALT : 0);
        if (!app && w == VK_RETURN && mods == FALT) return 0;
        if (!app && w == VK_RETURN && !mods) {
            if (!(l & (1LL<<30))) pending.push_back(ID_VIEW_FULLSCREEN);
            return 0;
        }
        for (auto& c : AfxGetAppSettings().wmcmds) {
            if (app ? c.appcmd && c.appcmd == GET_APPCOMMAND_LPARAM(l)
                    : c.key && c.key == (w == VK_PROCESSKEY ? VK_SPACE : w) && (c.fVirt & (FALT | FSHIFT | FCONTROL)) == mods) {
                pending.push_back(c.cmd);
                return app ? TRUE : 0;
            }
        }
    }
    return DefSubclassProc(hwnd, msg, w, l);
}

extern "C" int mpc_attach(HWND ui) {
    for (int kind : { ICON_SMALL, ICON_BIG }) {
        const int size = GetSystemMetrics(kind == ICON_SMALL ? SM_CXSMICON : SM_CXICON);
        auto icon = LoadImageW(AfxGetInstanceHandle(), MAKEINTRESOURCEW(IDR_MAINFRAME),
            IMAGE_ICON, size, size, LR_SHARED);
        if (icon) SendMessageW(ui, WM_SETICON, kind, reinterpret_cast<LPARAM>(icon));
    }
    return SetWindowSubclass(ui, input_proc, 1, 0);
}
