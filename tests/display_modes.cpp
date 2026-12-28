// Runs extracted MPC-BE display-mode decisions against in-process doubles.
// No Windows headers or real display APIs are linked into this fixture.
#include <algorithm>
#include <cstdlib>
#include <cmath>
#include <iostream>
#include <map>
#include <string>
#include <vector>

using BOOL = int;
using LONG = long;
constexpr BOOL FALSE = 0, TRUE = 1;
constexpr int MLS_LOADED = 2, State_Running = 2, TIMER_DM_AUTOCHANGING = 7;
constexpr unsigned CDS_FULLSCREEN = 4, CDS_UPDATEREGISTRY = 1, CDS_NORESET = 0x10000000;
constexpr unsigned DM_PELSWIDTH = 1, DM_PELSHEIGHT = 2, DM_BITSPERPEL = 4;
constexpr unsigned DM_DISPLAYFREQUENCY = 8, DM_DISPLAYFLAGS = 16;
constexpr LONG DISP_CHANGE_SUCCESSFUL = 0;

struct CString : std::wstring {
    using std::wstring::wstring;
    using std::wstring::operator=;
    bool IsEmpty() const { return empty(); }
    operator const wchar_t*() const { return c_str(); }
};
struct Size {
    int cx = 0, cy = 0;
    bool operator==(const Size&) const = default;
};
struct dispmode {
    Size size;
    int bpp = 0, freq = 0, dmDisplayFlags = 0;
    bool bValid = true;
};
struct fpsmode {
    bool bValid = true, bChecked = true;
    double vfr_from = 0, vfr_to = 0;
    dispmode dmFSRes;
};
struct fullScreenRes {
    CString monitorId;
    std::vector<fpsmode> dmFullscreenRes;
};
struct CAppSettings {
    struct { int bEnabled = 1; bool bApplyDefault = false; std::vector<fullScreenRes> res; } fullScreenModes;
    bool fRestoreResAfterExit = true;
    int iDMChangeDelay = 0;
    CString strFullScreenMonitor = L"Current", strFullScreenMonitorID;
};
static CAppSettings settings;
static CAppSettings& AfxGetAppSettings() { return settings; }
struct DEVMODEW {
    unsigned dmSize = 0, dmPelsWidth = 0, dmPelsHeight = 0, dmBitsPerPel = 0;
    unsigned dmDisplayFrequency = 0, dmDisplayFlags = 0, dmFields = 0;
};
struct DisplayCall { std::wstring name; bool hasMode; DEVMODEW mode; unsigned flags; };
static std::vector<DisplayCall> calls;
static std::map<std::wstring, dispmode> liveModes;
static LONG changeResult = DISP_CHANGE_SUCCESSFUL;
static LONG ChangeDisplaySettingsExW(const wchar_t* name, DEVMODEW* mode, void*, unsigned flags, void*) {
    calls.push_back({name ? name : L"", mode != nullptr, mode ? *mode : DEVMODEW{}, flags});
    if (name && mode && changeResult == DISP_CHANGE_SUCCESSFUL && liveModes.contains(name)) {
        liveModes[name] = {{int(mode->dmPelsWidth), int(mode->dmPelsHeight)}, int(mode->dmBitsPerPel),
                           int(mode->dmDisplayFrequency), int(mode->dmDisplayFlags)};
    }
    return changeResult;
}
struct FakeMonitor { CString name, id; bool connected = true; };
using HMONITOR = FakeMonitor*;
struct FakeWindow { HMONITOR monitor = nullptr; bool valid = true; };
using HWND = FakeWindow*;
static std::vector<HMONITOR> monitors;
static HWND playerWindow = nullptr;
static HWND canopy_player_window() { return playerWindow; }
constexpr int MONITOR_DEFAULTTONEAREST = 2;
static BOOL IsWindow(HWND window) { return window && window->valid; }
static HMONITOR MonitorFromWindow(HWND window, int) { return window ? window->monitor : nullptr; }
struct MONITORINFO { unsigned size; };
static BOOL GetMonitorInfoW(HMONITOR monitor, MONITORINFO*) { return monitor && monitor->connected; }
struct App { void* m_pMainWnd = nullptr; };
static App app;
static App* AfxGetApp() { return &app; }
struct CMonitor {
    HMONITOR monitor = nullptr;
    void Attach(HMONITOR value) { monitor = value; }
    void GetName(CString& name) { if (monitor) name = monitor->name; else name = L"FAKE_CURRENT"; }
    void GetDeviceId(CString& id) { if (monitor) id = monitor->id; else id = L""; }
    operator HMONITOR() const { return monitor; }
};
struct CMonitors {
    static CMonitor GetNearestMonitor(void*) { return {}; }
    int GetCount() const { return int(monitors.size()); }
    CMonitor GetMonitor(int i) const { return {monitors.at(i)}; }
};

using REFERENCE_TIME = long long;
constexpr int CLSID_MPCVRAllocatorPresenter = 1, S_OK = 0;
constexpr int PICT_BOTTOM_FIELD = 1, PICT_TOP_FIELD = 2;
static int g_nFrameType = 0;
struct IExFilterConfig {
    bool doubleRate = false;
    int Flt_GetBool(const char*, bool* value) { *value = doubleRate; return S_OK; }
};
template<class T> using CComQIPtr = T*;

struct CMainFrame {
    int m_eMediaLoadState = MLS_LOADED, state = State_Running, pauses = 0, timerMs = 0;
    bool currentAvailable = true, forceRegistry = false, m_bAudioOnly = false;
    int autoChanges = 0;
    HWND hwnd = nullptr;
    dispmode current{{1920, 1080}, 32, 60, 0};
    bool GetCurDispMode(dispmode& out, const CString& name) {
        auto it = liveModes.find(name);
        out = it == liveModes.end() ? current : it->second;
        return currentAvailable;
    }
    HWND GetSafeHwnd() const { return hwnd; }
    double m_dMediaInfoFPS = 0, interval = 0;
    int m_clsidCAP = 0;
    struct { IExFilterConfig* p = nullptr; } m_pCAP;
    double GetAvgTimePerFrame(BOOL) { ++autoChanges; return interval; }
    void AutoChangeMonitorMode();
    int GetMediaState() const { return state; }
    void OnPlayPause() { ++pauses; state = 1; }
    void SetTimer(int timer, int delay, void*) { if (timer == TIMER_DM_AUTOCHANGING) timerMs = delay; }
    bool CanSwitchD3DFS() const { return forceRegistry; }
    void SetDispMode(const dispmode&, const CString&, BOOL = FALSE);
    void SelectRule(const CAppSettings&, const CString&, const CString&, double);
};
#include "display_mode_selection_fixture.inc"
static CMainFrame* mainFrame = nullptr;
static CMainFrame* AfxGetMainWnd() { return mainFrame; }
#define DYNAMIC_DOWNCAST(type, value) (value)
#include "../native/display_mode.inc"
#include "display_mode_set_fixture.inc"

static bool wasFullscreen, matchRateOnEntry, minimized;
static int alignments;
static bool IsIconic(HWND) { return minimized; }
static void position_player(HWND, bool, bool fullscreen) {
    if (!minimized) wasFullscreen = fullscreen;
}
static void align_surfaces(HWND, bool, bool) { ++alignments; }
#include "display_mode_align_fixture.inc"

static void require(bool value, const char* message) {
    if (!value) { std::cerr << "FAIL: " << message << '\n'; std::exit(1); }
}
static dispmode mode(int hz) { return {{1920, 1080}, 32, hz, 0}; }
static fpsmode rule(double from, double to, int hz, bool valid = true, bool checked = true) {
    return {valid, checked, from, to, mode(hz)};
}
static void reset() {
    settings = {}; calls.clear(); changeResult = DISP_CHANGE_SUCCESSFUL;
    liveModes.clear(); monitors.clear(); playerWindow = nullptr; mainFrame = nullptr;
    canopyFullscreen = false; CanopyDisplay::changed.clear(); g_nFrameType = 0;
}

int main() {
    {
        reset(); CMainFrame frame; FakeMonitor monitor{L"DISPLAY_1", L"ID_A"};
        FakeWindow ui{&monitor}; mainFrame = &frame; playerWindow = &ui; monitors = {&monitor};
        minimized = true; matchRateOnEntry = false;
        mpc_align(&ui, 1, 1);
        require(alignments == 1 && !canopyFullscreen && !matchRateOnEntry,
                "minimized player hides its video owner without consuming pending entry");
        minimized = false;
        mpc_align(&ui, 1, 1);
        require(frame.autoChanges == 0 && matchRateOnEntry && canopyFullscreen,
                "no-rate command applies only to one fullscreen entry");
        mpc_align(&ui, 1, 0);
        mpc_align(&ui, 1, 1);
        mpc_align(&ui, 1, 1);
        require(frame.autoChanges == 1 && alignments == 5,
                "normal fullscreen entry matches once and keeps both windows aligned");
        mpc_align(&ui, 1, 0);
    }
    {
        reset(); CMainFrame frame;
        settings.fullScreenModes.res = {{L"other", {rule(20, 30, 40)}},
            {L"target", {rule(20, 30, 41, false), rule(20, 30, 42, true, false),
                         rule(23, 25, 48), rule(24, 26, 50)}}};
        frame.SelectRule(settings, L"DISPLAY_2", L"target", 24);
        require(calls.size() == 1 && calls[0].mode.dmDisplayFrequency == 48 && calls[0].name == L"DISPLAY_2",
                "first valid checked matching rule on selected monitor wins");
        for (double fps : {23.0, 25.0}) {
            calls.clear(); frame.SelectRule(settings, L"DISPLAY_2", L"target", fps);
            require(calls.size() == 1 && calls[0].mode.dmDisplayFrequency == 48, "FPS endpoints are inclusive");
        }
        calls.clear(); frame.SelectRule(settings, L"DISPLAY_2", L"target", 22.999);
        require(calls.empty(), "outside matching ranges does not switch");
        frame.SelectRule(settings, L"DISPLAY_2", L"missing", 24);
        require(calls.empty(), "missing monitor does not switch");
    }
    {
        reset(); CMainFrame frame;
        frame.SetDispMode(mode(60), L"DISPLAY_1");
        require(calls.empty() && frame.pauses == 0 && frame.timerMs == 0, "unchanged mode is ignored");
        settings.fullScreenModes.bEnabled = 0;
        frame.SetDispMode(mode(24), L"DISPLAY_1");
        require(calls.empty(), "disabled automatic mode does not switch");
        settings.fullScreenModes.bEnabled = 1; frame.currentAvailable = false;
        frame.SetDispMode(mode(24), L"DISPLAY_1");
        require(calls.empty(), "failed current mode query does not switch");
    }
    for (int delay = 0; delay <= 9; ++delay) {
        reset(); CMainFrame frame; settings.iDMChangeDelay = delay;
        frame.SetDispMode(mode(24), L"Current");
        require(calls.size() == 1 && calls[0].name == L"FAKE_CURRENT" && calls[0].flags == CDS_FULLSCREEN,
                "restore option uses temporary fullscreen mode on current monitor");
        require(calls[0].mode.dmFields == (DM_PELSWIDTH | DM_PELSHEIGHT | DM_BITSPERPEL | DM_DISPLAYFREQUENCY | DM_DISPLAYFLAGS)
                && calls[0].mode.dmDisplayFrequency == 24, "requested mode reaches fake API");
        require(frame.pauses == (delay != 0) && frame.timerMs == delay * 1000,
                "running playback pauses and waits the configured seconds");
    }
    {
        reset(); CMainFrame frame; frame.state = 1; settings.iDMChangeDelay = 4;
        frame.SetDispMode(mode(24), L"DISPLAY_1");
        require(calls.size() == 1 && frame.pauses == 0 && frame.timerMs == 0, "paused playback is not resumed by timer");
        reset(); CMainFrame unloaded; unloaded.m_eMediaLoadState = 0; settings.iDMChangeDelay = 4;
        unloaded.SetDispMode(mode(24), L"DISPLAY_1");
        require(calls.size() == 1 && unloaded.pauses == 0 && unloaded.timerMs == 0, "unloaded player is not paused");
    }
    for (int forced = 0; forced != 2; ++forced) {
        reset(); CMainFrame frame; settings.fRestoreResAfterExit = forced != 0;
        frame.SetDispMode(mode(24), L"DISPLAY_1", forced);
        require(calls.size() == 2 && calls[0].flags == (CDS_UPDATEREGISTRY | CDS_NORESET)
                && calls[1].name.empty() && !calls[1].hasMode && calls[1].flags == 0,
                "permanent or forced change updates registry then applies");
    }
    {
        reset(); CMainFrame frame; settings.fRestoreResAfterExit = false; changeResult = -1;
        frame.SetDispMode(mode(24), L"DISPLAY_1");
        require(calls.size() == 1, "failed registry change is not applied");
    }
    {
        reset(); CMainFrame frame; FakeMonitor a{L"DISPLAY_1", L"ID_A"}, b{L"DISPLAY_2", L"ID_B"};
        FakeWindow chrome{&a}, hidden{&a}; frame.hwnd = &hidden; mainFrame = &frame; playerWindow = &chrome;
        monitors = {&a, &b};
        // The visible player moves while the native playback frame remains on A.
        chrome.monitor = &b;
        require(canopy_fullscreen_monitor() == &b, "current monitor follows visible player, not hidden frame");
        playerWindow = nullptr;
        require(canopy_fullscreen_monitor() == &a, "missing visible player falls back to native frame");
        playerWindow = &chrome;
        settings.strFullScreenMonitor = L"DISPLAY_OLD"; settings.strFullScreenMonitorID = L"ID_B";
        require(canopy_fullscreen_monitor() == &b, "saved physical ID follows remapped display name");
        settings.strFullScreenMonitor = L"DISPLAY_1";
        require(canopy_fullscreen_monitor() == &b, "saved name does not override a different physical ID");
        settings.strFullScreenMonitorID = L"DISCONNECTED";
        require(canopy_fullscreen_monitor() == nullptr, "disconnected physical target is not redirected");
        settings.fullScreenModes.bApplyDefault = true;
        settings.fullScreenModes.res = {{L"ID_B", {rule(0, 0, 50)}}};
        canopy_display_sync(&chrome, true, false);
        canopy_display_sync(&chrome, false, true);
        require(calls.empty(), "disconnected target cannot change fallback display at exit");
    }
    {
        reset(); CMainFrame frame; FakeMonitor a{L"DISPLAY_1", L"ID_A"}, b{L"DISPLAY_2", L"ID_B"};
        FakeWindow chrome{&a}; frame.hwnd = &chrome; mainFrame = &frame; playerWindow = &chrome;
        monitors = {&a, &b};
        liveModes[L"DISPLAY_1"] = mode(60); liveModes[L"DISPLAY_2"] = mode(60);
        settings.fullScreenModes.bApplyDefault = true;
        settings.fullScreenModes.res = {{L"ID_A", {rule(0, 0, 50)}}, {L"ID_B", {rule(0, 0, 48)}}};
        canopy_display_sync(&chrome, true, true);
        require(frame.autoChanges == 1 && calls.empty(), "normal entry matches media rate once");
        canopy_display_sync(&chrome, true, true);
        require(frame.autoChanges == 1 && calls.empty(), "repeated fullscreen sync is not an entry edge");
        // Exit is reported after GPUI restored the window on another monitor.
        chrome.monitor = &b;
        canopy_display_sync(&chrome, false, true);
        require(calls.size() == 1 && calls[0].name == L"DISPLAY_1" && calls[0].mode.dmDisplayFrequency == 50,
                "exit applies the fullscreen display default, not the restored window monitor");
        canopy_display_sync(&chrome, false, true);
        require(calls.size() == 1, "repeated windowed sync is not an exit edge");
        calls.clear(); canopy_display_sync(&chrome, true, false);
        require(frame.autoChanges == 1 && calls.empty(), "no-rate-match entry skips automatic switching");
        canopy_display_sync(&chrome, false, false);
        require(calls.size() == 1 && calls[0].name == L"DISPLAY_2" && calls[0].mode.dmDisplayFrequency == 48,
                "no-rate-match exit still applies configured default");
        calls.clear(); frame.m_bAudioOnly = true;
        canopy_display_sync(&chrome, true, true);
        require(frame.autoChanges == 1, "audio-only entry does not match refresh rate");
        settings.fullScreenModes.bApplyDefault = false;
        canopy_display_sync(&chrome, false, true);
        require(calls.empty(), "disabled default does not switch at exit");
        frame.m_bAudioOnly = false; frame.m_eMediaLoadState = 0;
        canopy_display_sync(&chrome, true, true);
        require(frame.autoChanges == 1, "idle entry does not match refresh rate");
        canopy_display_sync(&chrome, false, true);
        settings.fullScreenModes.bEnabled = 2;
        canopy_display_sync(&chrome, true, true); canopy_display_sync(&chrome, false, true);
        require(frame.autoChanges == 1 && calls.empty(), "before-playback mode does not switch on transitions");
        settings.fullScreenModes.bEnabled = 1; settings.fullScreenModes.bApplyDefault = true;
        settings.fullScreenModes.res[1].dmFullscreenRes[0].bChecked = false;
        canopy_display_sync(&chrome, true, false); canopy_display_sync(&chrome, false, false);
        require(calls.empty(), "unchecked default does not switch at exit");
        settings.fullScreenModes.res[1].dmFullscreenRes[0].bChecked = true;
        settings.fullScreenModes.res[1].dmFullscreenRes[0].dmFSRes.bValid = false;
        canopy_display_sync(&chrome, true, false); canopy_display_sync(&chrome, false, false);
        require(calls.empty(), "invalid default does not switch at exit");
        b.connected = false;
        canopy_display_sync(&chrome, true, false); canopy_display_sync(&chrome, false, false);
        require(calls.empty(), "disconnected fullscreen display does not switch at exit");
    }
    {
        reset(); CMainFrame frame; FakeMonitor a{L"DISPLAY_1", L"ID_A"}, b{L"DISPLAY_2", L"ID_B"};
        FakeWindow chrome{&a}; frame.hwnd = &chrome; mainFrame = &frame; playerWindow = &chrome;
        monitors = {&a, &b}; liveModes[L"DISPLAY_1"] = mode(60); liveModes[L"DISPLAY_2"] = mode(75);
        settings.fullScreenModes.res = {{L"ID_A", {rule(0,0,60), rule(23,25,24), rule(49,51,50)}}};
        frame.m_dMediaInfoFPS = 23.976;
        frame.interval = 1.0 / 25;
        canopy_display_sync(&chrome, true, true);
        require(liveModes[L"DISPLAY_1"].freq == 24 && frame.autoChanges == 0,
                "entry uses MediaInfo before querying filter pins");
        canopy_display_sync(&chrome, false, true);
        frame.m_dMediaInfoFPS = 0;
        g_nFrameType = PICT_TOP_FIELD;
        canopy_display_sync(&chrome, true, true);
        require(liveModes[L"DISPLAY_1"].freq == 50, "interlaced 25 fps uses a 50 Hz rule");
        canopy_display_sync(&chrome, false, true);
        frame.m_clsidCAP = CLSID_MPCVRAllocatorPresenter;
        IExFilterConfig renderer;
        renderer.doubleRate = true;
        frame.m_pCAP.p = &renderer;
        g_nFrameType = 0;
        liveModes[L"DISPLAY_1"] = mode(60);
        canopy_display_sync(&chrome, true, true);
        require(liveModes[L"DISPLAY_1"].freq == 50, "MPC Video Renderer double rate overrides progressive flag");
        canopy_display_sync(&chrome, false, true);
        CanopyDisplay::restore(frame);
        require(liveModes[L"DISPLAY_1"].freq == 60, "native entry/exit changes retain original mode");
        changeResult = -1;
        frame.SetDispMode(mode(24), L"DISPLAY_1");
        require(CanopyDisplay::changed.empty(), "failed change is never queued for restoration");
        changeResult = DISP_CHANGE_SUCCESSFUL;
        frame.SetDispMode(mode(24), L"DISPLAY_1");
        frame.SetDispMode(mode(48), L"DISPLAY_1");
        // The GPUI window is on A while a fullscreen exit changes B.
        frame.SetDispMode(mode(50), L"DISPLAY_2");
        require(CanopyDisplay::changed.size() == 2, "one original mode is retained per changed monitor");
        calls.clear(); CanopyDisplay::restore(frame);
        require(liveModes[L"DISPLAY_1"].freq == 60 && liveModes[L"DISPLAY_2"].freq == 75,
                "restore returns each changed monitor to its own original mode");
        require(calls.size() == 4 && CanopyDisplay::changed.empty(), "restore applies each mode once and clears records");
        CanopyDisplay::remember(L"DISPLAY_2", mode(75)); b.connected = false; monitors = {&a};
        calls.clear(); CanopyDisplay::restore(frame);
        require(calls.empty(), "disconnected monitor is not restored onto another display");
    }
    std::cout << "Display mode regression checks passed (fake display APIs only)\n";
}
