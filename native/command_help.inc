// Inserted in mplayerc.cpp. InitInstance handles help before the playback frame
// exists. A running player uses its existing GPUI loop via the command queue.
extern "C" int canopy_start_help(LPCWSTR warning, size_t length, uintptr_t monitor);
static int commandHelpExit = -1;

void CMPlayerCApp::ShowCmdlnSwitches() const
{
    CStringW warning;
    if (m_s.nCLSwitches & CLSW_UNRECOGNIZEDSWITCH) {
        warning = ResStr(IDS_UNKNOWN_SWITCH);
        warning += GetCommandLineW();
    }
    // No frame exists yet. Match SetDefaultWindowRect's preference for a
    // restorable window over the one-based /monitor selection.
    HMONITOR monitor = nullptr;
    if (m_s.bRememberWindowPos) {
        const CRect saved(m_s.ptLastWindowPos, m_s.szLastWindowSize);
        monitor = MonitorFromRect(&saved, MONITOR_DEFAULTTONULL);
        if (!monitor) monitor = MonitorFromPoint(m_s.ptLastWindowPos, MONITOR_DEFAULTTONULL);
    }
    if (!monitor && (m_s.nCLSwitches & CLSW_MONITOR) && m_s.iMonitor > 0) {
        CMonitors monitors;
        if (m_s.iMonitor <= monitors.GetCount()) monitor = monitors.GetMonitor(m_s.iMonitor - 1);
    }
    commandHelpExit = canopy_start_help(warning.GetString(), warning.GetLength(),
                                       reinterpret_cast<uintptr_t>(monitor));
}

using CommandHelpVisitor = void (*)(void*, LPCWSTR, size_t);

extern "C" int mpc_command_help(void* context, CommandHelpVisitor visit)
{
    try {
        if (!visit) return 0;
        CStringW usage = ResStr(IDS_CMD_USAGE);
        usage.Replace(L"mpc-be.exe", L"MPC-REDUX.exe");
        visit(context, usage.GetString(), usage.GetLength());
        for (int id = IDS_CMD_PATHNAME; id <= IDS_CMD_RESET; ++id) {
            const auto line = ResStr(id);
            visit(context, line.GetString(), line.GetLength());
        }

        // CAppSettings::ParseCommandLine accepts these additional switches
        // and compatibility aliases outside the original help string table.
        static constexpr LPCWSTR additional[] = {
            L"-\tRead media from standard input",
            L"/unregvid /unregaud\tLegacy aliases for /unregall",
            L"/nofocus\tDo not request foreground focus when opening media",
            L"/standby\tPut the computer to sleep after playback",
            L"/hibernate\tHibernate the computer after playback",
            L"/logoff\tSign out after playback",
            L"/lock\tLock the computer after playback",
            L"/adminoption N\tOpen settings for administrative configuration",
            L"/slave HWND\tConnect to the controlling application's window handle",
            L"/pns \"name\"\tApply a Pan & Scan preset by name",
            L"/webport N\tUse port 1 to 65535 for the web server, or 0 to disable it",
            L"/debug\tEnable debug information",
            L"/nominidump\tDisable crash minidumps for this run",
        };
        for (LPCWSTR line : additional) visit(context, line, wcslen(line));
        return 1;
    } catch (...) {
        return 0;
    }
}
