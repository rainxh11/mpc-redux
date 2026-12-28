// Included in MainFrm.cpp. The visible GPUI window can be on a different
// monitor from the hidden playback frame, particularly before the first open.
#include <atomic>
#include <mutex>
extern HWND canopy_player_window();

static std::atomic<bool> canopyFullscreen{false};

static CMonitor canopy_current_monitor()
{
    HWND ui = canopy_player_window();
    CMonitor monitor;
    if (!IsWindow(ui)) {
        auto* frame = AfxGetMainWnd();
        if (!frame) return monitor;
        ui = frame->GetSafeHwnd();
    }
    monitor.Attach(MonitorFromWindow(ui, MONITOR_DEFAULTTONEAREST));
    return monitor;
}

// Match the saved name and physical monitor. A Windows display number may
// change after docking. Don't move to an unrelated device using its old name.
HMONITOR canopy_fullscreen_monitor()
{
    const auto& s = AfxGetAppSettings();
    if (s.strFullScreenMonitor == L"Current") return canopy_current_monitor();
    HMONITOR byId = nullptr;
    CMonitors monitors;
    for (int i = 0; i < monitors.GetCount(); ++i) {
        CMonitor monitor = monitors.GetMonitor(i);
        CString name, id;
        monitor.GetName(name);
        monitor.GetDeviceId(id);
        if (!s.strFullScreenMonitorID.IsEmpty() && id != s.strFullScreenMonitorID) continue;
        if (name == s.strFullScreenMonitor) return monitor;
        if (!s.strFullScreenMonitorID.IsEmpty() && !byId) byId = monitor;
    }
    return byId;
}

static bool canopy_display_identity(HMONITOR handle, CString& name, CString& id)
{
    MONITORINFO info = { sizeof(info) };
    if (!handle || !GetMonitorInfoW(handle, &info)) return false;
    CMonitor monitor;
    monitor.Attach(handle);
    monitor.GetName(name);
    monitor.GetDeviceId(id);
    return !name.IsEmpty() && !id.IsEmpty();
}

struct CanopyDisplay {
    // A "Current" selection at process startup need not refer to the monitor
    // used later. Remember only displays the player actually changed.
    struct Previous { CString name, id; dispmode mode; };
    inline static std::vector<Previous> changed;
    inline static std::mutex lock;

    static void remember(const CString& name, const dispmode& mode)
    {
        // On exit the GPUI window may already be back on a different screen.
        // Use the device actually changed by SetDispMode, never the new location.
        CMonitors monitors;
        CString id;
        for (int i = 0; i < monitors.GetCount(); ++i) {
            CString actual, candidate;
            if (canopy_display_identity(monitors.GetMonitor(i), actual, candidate) && name == actual) {
                id = candidate;
                break;
            }
        }
        if (id.IsEmpty()) return;
        std::lock_guard<std::mutex> guard(lock);
        for (const auto& old : changed) if (name == old.name && id == old.id) return;
        changed.push_back({ name, id, mode });
    }

    static void restore(CMainFrame& frame)
    {
        std::vector<Previous> saved;
        {
            std::lock_guard<std::mutex> guard(lock);
            saved.swap(changed);
        }
        CMonitors monitors;
        for (int i = 0; i < monitors.GetCount(); ++i) {
            CString name, id;
            if (!canopy_display_identity(monitors.GetMonitor(i), name, id)) continue;
            for (const auto& old : saved) {
                if (old.name == name && old.id == id)
                    frame.SetDispMode(old.mode, name, TRUE);
            }
        }
    }

    static void transition(CMainFrame& frame, bool entering, bool matchRate, HMONITOR screen)
    {
        const auto& modes = AfxGetAppSettings().fullScreenModes;
        if (modes.bEnabled != 1) return;
        if (entering) {
            if (matchRate && frame.m_eMediaLoadState == MLS_LOADED && !frame.m_bAudioOnly)
                frame.AutoChangeMonitorMode();
            return;
        }
        if (!modes.bApplyDefault) return;
        // An unplugged explicit target must not apply its default to the
        // fallback display where Windows placed the player.
        if (AfxGetAppSettings().strFullScreenMonitor != L"Current")
            screen = canopy_fullscreen_monitor();
        CString name, id;
        if (!canopy_display_identity(screen, name, id)) return;
        for (const auto& group : modes.res) {
            if (group.monitorId != id || group.dmFullscreenRes.empty()) continue;
            const auto& rule = group.dmFullscreenRes.front();
            if (rule.bChecked && rule.dmFSRes.bValid) frame.SetDispMode(rule.dmFSRes, name);
            return;
        }
    }
};

void canopy_display_sync(HWND ui, bool fullscreen, bool matchRate)
{
    static HMONITOR previous = nullptr;
    // Publish the edge before invoking display APIs, which can send synchronous
    // size messages. Exiting GPUI fullscreen already restored the window bounds.
    const bool changed = canopyFullscreen.exchange(fullscreen) != fullscreen;
    if (fullscreen) previous = MonitorFromWindow(ui, MONITOR_DEFAULTTONEAREST);
    if (!changed) return;
    auto* frame = DYNAMIC_DOWNCAST(CMainFrame, AfxGetMainWnd());
    if (frame) CanopyDisplay::transition(*frame, fullscreen, matchRate, previous);
    if (!fullscreen) previous = nullptr;
}
