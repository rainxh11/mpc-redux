#include "stdafx.h"
#include "MainFrm.h"
#include "catalog.h"
#include "mplayerc.h"
#include "PPageFormats.h"
#include "WicUtils.h"
#include "DSUtil/SysVersion.h"

extern HWND canopy_player_window();
extern bool canopy_audio_compact();
extern BOOL canopy_queue(UINT);

struct CatalogGeneral {
    static void logo(CMainFrame* f) { if (f) f->m_wndView.LoadLogo(); }
    static void title(CMainFrame* f) { if (f) f->UpdateWindowTitle(); }

    static void preview(CMainFrame* f, int v) { if (f) f->m_wndPreView.SetRelativeSize(v); }
    static void font(CMainFrame* f) { if (f) f->m_wndPlaylistBar.ScaleFont(); }
    static void toolbar(CMainFrame* f) {
        if (!f) return;
        f->m_wndToolBar.ScaleToolbar(); f->RecalcLayout();
        f->m_OSD.UpdateButtonImages();
    }
    static void redrawOsd(CMainFrame* f) { if (f && f->m_OSD) f->m_OSD.OnDrawWnd(); }
    static CString location(CMainFrame* f, SettingsLocation dest) {
        if (AfxGetProfile().GetSettingsLocation() == dest) return CString();
        if (!f) return CString(L"The player is unavailable.");
        f->m_wndPlaylistBar.TDeleteAllPlaylists();
        const bool ok = AfxGetMyApp()->ChangeSettingsLocation(dest);
        f->m_wndPlaylistBar.TSaveAllPlaylists();
        return ok ? CString() : CString(L"Could not change the settings location.");
    }
    static void reset(CMainFrame* f) { if (f) f->m_wndPlaylistBar.TDeleteAllPlaylists(); }
    static CString currentSize(CAppSettings& s) {
        if (s.nStartupWindowMode != STARTUPWND_SPECIFIED)
            return CString(L"Choose Specified size for Startup window size first.");
        // host.cpp restores the outer GPUI rectangle. The clipped MFC frame
        // includes hidden controls, and GPUI removes WS_THICKFRAME in fullscreen.
        const HWND ui = canopy_player_window();
        if (!IsWindow(ui)) return CString(L"The player window is unavailable.");
        if (IsIconic(ui) || IsZoomed(ui) || !(GetWindowLongPtr(ui, GWL_STYLE) & WS_THICKFRAME))
            return CString(L"Restore the player to a normal window and try again.");
        if (canopy_audio_compact())
            return CString(L"Close the audio file or show the video area before copying the window size.");
        CRect rect;
        if (!GetWindowRect(ui, &rect)) return CString(L"Could not read the player window size.");
        // The profile loader rejects the entire pair if either value is out of range.
        if (rect.Width() < 300 || rect.Width() > 3840 || rect.Height() < 200 || rect.Height() > 2160)
            return CString(L"Resize the player to 300–3840 pixels wide and 200–2160 pixels high.");
        s.szSpecifiedWndSize = rect.Size();
        return CString();
    }
};

void catalog_general(Catalog& c)
{
    auto& s = c.s;
    auto& d = c.defaults;
    auto* f = c.frame;
#define BOOL_ROW(id, label, member) c.toggle(L"general." id, L##label, s.member, d.member, [&s](bool v) { s.member = v; return CString(); })
#define NUM_ROW(id, label, member, lo, hi) c.number(L"general." id, L##label, s.member, d.member, lo, hi, [&s](int v) { s.member = v; return CString(); })
#define COLOR_ROW(id, label, member) c.color(L"general." id, L##label, s.member, d.member, [&s](COLORREF v) { s.member = v; return CString(); })
    c.group = L"Player";
    c.choice(L"general.instances", L"Multiple instances", s.iMultipleInst, d.iMultipleInst,
        {L"Force a single process", L"Use same process for every file", L"New process for every file"}, [&s](int v) { if (s.iMultipleInst != v && CPPageFormats::ShellExtExists()) { CRegKey key; if (ERROR_SUCCESS == key.Create(HKEY_CURRENT_USER, shellExtKeyName)) { key.SetDWORDValue(IDS_RS_MULTIINST, v); key.Close(); } if (ERROR_SUCCESS == key.Create(HKEY_LOCAL_MACHINE, shellExtKeyName)) key.SetDWORDValue(IDS_RS_MULTIINST, v); } s.iMultipleInst = v; return CString(); });
    c.choice(L"general.topmost", L"Always on top", s.iOnTop, d.iOnTop,
        {L"Never", L"Always", L"While playing", L"While playing video"}, [f](int mode) {
            if (!f) return CString(L"The player window is unavailable.");
            f->SetAlwaysOnTop(mode);
            return CString();
        });
    c.choice(L"general.title", L"Title bar text", s.iTitleBarTextStyle, d.iTitleBarTextStyle,
        {L"None", L"File name", L"Title", L"Full path"}, [&s, f](int v) { s.iTitleBarTextStyle = v; CatalogGeneral::title(f); return CString(); });
    c.choice(L"general.seektext", L"Playback header", s.iSeekBarTextStyle, d.iSeekBarTextStyle,
        {L"None", L"File name", L"File name and title", L"Full path"}, [&s](int v) { s.iSeekBarTextStyle = v; return CString(); })
        .help = L"Choose the text above the video. The title appears below the file name when available.";
    c.toggle(L"general.tray", L"Show tray icon", s.bTrayIcon, d.bTrayIcon, [&s,f](bool v) { s.bTrayIcon = v; if(f) f->ShowTrayIcon(v); return CString(); });
    c.toggle(L"general.priority", L"Above normal process priority", s.dwPriority != NORMAL_PRIORITY_CLASS, d.dwPriority != NORMAL_PRIORITY_CLASS, [&s](bool v) {
        DWORD priority = v ? ABOVE_NORMAL_PRIORITY_CLASS : NORMAL_PRIORITY_CLASS;
        if (!SetPriorityClass(GetCurrentProcess(), priority)) return CString(L"Could not change process priority.");
        s.dwPriority = priority; return CString();
    });
    BOOL_ROW(L"zoom", "Remember pan and scan zoom", bSavePnSZoom);
    BOOL_ROW(L"hidecd", "Hide optical drives submenu", bHideCDROMsSubMenu);
    if (AfxGetProfile().UsesRedux()) {
        auto& profile = c.action(L"general.profile_toml", L"User profile configuration", false, []() { return CString(); });
        profile.disabled = L"Current location";
        profile.help = L"%USERPROFILE%\\.mpc-redux\\config.toml";
    } else {
        c.action(L"general.profile_registry", L"Store settings in the registry", true, [f]() { return CatalogGeneral::location(f, SETS_REGISTRY); }).disabled = AfxGetProfile().GetSettingsLocation() == SETS_REGISTRY ? L"Current location" : L"";
        c.action(L"general.profile_user", L"Store settings in a user profile INI file", true, [f]() { return CatalogGeneral::location(f, SETS_USERPROFILE); }).disabled = AfxGetProfile().GetSettingsLocation() == SETS_USERPROFILE ? L"Current location" : L"";
        c.action(L"general.profile_program", L"Store settings in an INI file beside the player", true, [f]() { return CatalogGeneral::location(f, SETS_PROGRAMDIR); }).disabled = AfxGetProfile().GetSettingsLocation() == SETS_PROGRAMDIR ? L"Current location" : L"";
    }
    c.action(L"general.export", L"Export settings", false, []() {
        return CString(L"Choose a destination in Settings first.");
    }).help = AfxGetProfile().UsesRedux()
        ? L"Save a TOML backup of your player settings, appearance and downloads."
        : AfxGetProfile().GetSettingsLocation() == SETS_REGISTRY
        ? L"Save the native MPC-BE registry settings to a .reg file. Appearance and downloads are stored separately."
        : L"Save a copy of the native MPC-BE profile to an .ini file. Appearance and downloads are stored separately.";
    c.group = L"History";
    BOOL_ROW(L"urltitle", "Show web page titles in recent files", bRecentFilesShowUrlTitle);
    NUM_ROW(L"recentcount", "Recent files in menu", iRecentFilesNumber, APP_RECENTFILES_MIN, APP_RECENTFILES_MAX);
    c.number(L"general.historylimit", L"Maximum history entries", static_cast<int>(s.nHistoryEntriesMax), static_cast<int>(d.nHistoryEntriesMax), 100, 900, [&s](int v) {
        if (v % 100) return CString(L"Enter a multiple of 100.");
        auto& h = AfxGetMyApp()->m_HistoryFile;
        if (static_cast<unsigned>(v) < h.GetSessionsCount()) return CString(L"Use the matching Reduce history action to confirm removal of older entries.");
        s.nHistoryEntriesMax = v; h.SetMaxCount(v); return CString();
    });
    const auto count = AfxGetMyApp()->m_HistoryFile.GetSessionsCount();
    for (unsigned limit = 100; limit < count && limit <= 900; limit += 100) {
        CString id, label;
        id.Format(L"general.trim%u", limit);
        label.Format(L"Reduce history to %u entries", limit);
        c.action(id, label, true, [&s,limit]() {
            s.nHistoryEntriesMax = limit;
            AfxGetMyApp()->m_HistoryFile.TrunkFile(limit);
            canopy_queue(0x1001a);
            return CString();
        }).help = L"Keeps the newest entries and discards older history.";
    }
    c.action(L"general.clearhistory", L"Clear history", true, []() {
        if (!AfxGetMyApp()->m_HistoryFile.Clear()) return CString(L"Could not clear history.");
        AfxGetAppSettings().strLastOpenFile.Empty();
        canopy_queue(0x1001a);
        return CString();
    });
    c.group = L"Interface";
    BOOL_ROW(L"dark", "Use dark theme", bUseDarkTheme).help = L"Use the dark player interface and enable its theme controls.";
    const CString themeDisabled = s.bUseDarkTheme ? L"" : L"Turn on Use dark theme first.";
    auto& darkMenu = BOOL_ROW(L"darkmenu", "Dark menus", bDarkMenu);
    darkMenu.help = L"Use dark colors for player menus when the dark theme is active.";
    darkMenu.disabled = themeDisabled;
    auto& darkTitle = BOOL_ROW(L"darktitle", "Dark title bar", bDarkTitle);
    darkTitle.help = L"Use a dark window title bar when the dark theme is active.";
    darkTitle.disabled = themeDisabled;
    auto& darkDialogs = BOOL_ROW(L"darkdialogs", "Dark dialogs", bDarkDialogs);
    darkDialogs.help = L"Use the selected palette in Settings, About and other player dialogs. Turn off for light dialogs.";
    darkDialogs.disabled = themeDisabled;
    auto& brightness = NUM_ROW(L"brightness", "Theme brightness", nThemeBrightness, 0, 100);
    brightness.help = L"Adjust the brightness of dark interface colors.";
    brightness.disabled = themeDisabled;
    auto& red = NUM_ROW(L"red", "Theme red", nThemeRed, 0, 255);
    red.help = L"Adjust the red component of dark interface colors.";
    red.disabled = themeDisabled;
    auto& green = NUM_ROW(L"green", "Theme green", nThemeGreen, 0, 255);
    green.help = L"Adjust the green component of dark interface colors.";
    green.disabled = themeDisabled;
    auto& blue = NUM_ROW(L"blue", "Theme blue", nThemeBlue, 0, 255);
    blue.help = L"Adjust the blue component of dark interface colors.";
    blue.disabled = themeDisabled;
    auto& face = COLOR_ROW(L"face", "Theme face color", clrFaceABGR);
    face.help = L"Choose the face color used by player controls such as the volume control.";
    face.disabled = themeDisabled;
    auto& outline = COLOR_ROW(L"outline", "Theme outline color", clrOutlineABGR);
    outline.help = L"Choose the outline color used by player controls such as the volume control.";
    outline.disabled = themeDisabled;
    auto& resetTheme = c.action(L"general.resetthemecolors", L"Reset theme colors", false, [&s]() {
        // Match CPPageInterface::OnClickClrDefault, independent of profile defaults.
        s.nThemeBrightness = 15;
        s.nThemeRed = s.nThemeGreen = s.nThemeBlue = 255;
        s.clrFaceABGR = 0x00ffffff;
        s.clrOutlineABGR = 0x00868686;
        return CString();
    });
    resetTheme.help = L"Restore theme brightness, color channels, face and outline to their default values.";
    resetTheme.disabled = themeDisabled;
    BOOL_ROW(L"taskbar", "Taskbar thumbnail controls", fUseWin7TaskBar);
    BOOL_ROW(L"tooltip", "Show time tooltip", fUseTimeTooltip);
    c.choice(L"general.tooltipposition", L"Time tooltip position", s.nTimeTooltipPosition, d.nTimeTooltipPosition, {L"Above", L"Below"}, [&s](int v) { s.nTimeTooltipPosition = v; return CString(); });

    BOOL_ROW(L"smartonline", "Seek preview for online media", bSmartSeekOnline);
    c.number(L"general.smartsize", L"Seek preview size (%)", s.iSmartSeekSize, d.iSmartSeekSize, 5, 30, [&s, f](int v) { s.iSmartSeekSize = v; CatalogGeneral::preview(f, v); return CString(); });
    c.choice(L"general.smartvr", L"Seek preview renderer", s.iSmartSeekVR, d.iSmartSeekVR, {L"EVR", L"EVR Custom Presenter"}, [&s](int v) { s.iSmartSeekVR = v; return CString(); });

    BOOL_ROW(L"flybar", "Show flybar", fFlybar).help = L"Move the pointer to the top of fullscreen or compact video for window controls, settings and file properties. Use the lock to keep them visible.";
    c.number(L"general.playlistfont", L"Playlist font size (%)", s.iPlsFontPercent, d.iPlsFontPercent, 100, 200, [&s, f](int v) { s.iPlsFontPercent = v; CatalogGeneral::font(f); return CString(); }).help = L"Scales playlist titles, durations and row height together.";
    c.choice(L"general.toolbarsize", L"Toolbar size", (s.iToolbarSize - 24) / 4, (d.iToolbarSize - 24) / 4, {L"24", L"28", L"32", L"36", L"40", L"44", L"48"}, [&s, f](int v) { s.iToolbarSize = 24 + v * 4; CatalogGeneral::toolbar(f); return CString(); });
    c.group = L"Logo";
    c.toggle(L"general.logoexternal", L"Use external logo", s.bLogoExternal, d.bLogoExternal, [&s, f](bool v) { s.bLogoExternal = v; CatalogGeneral::logo(f); return CString(); });
    c.choice(L"general.logoid", L"Built-in logo", s.nLogoId == IDF_LOGO1 ? 1 : 0, d.nLogoId == IDF_LOGO1 ? 1 : 0, {L"None", L"MPC-REDUX"}, [&s, f](int v) { s.nLogoId = v ? IDF_LOGO1 : IDF_LOGO0; CatalogGeneral::logo(f); return CString(); }).help = L"Used on the Open media screen when no external or program folder logo is available.";
    c.text(L"general.logopath", L"External logo file", s.strLogoFileName, d.strLogoFileName, [&s, f](CString v) {
        if (!v.IsEmpty()) {
            CComPtr<IWICBitmap> image;
            if (FAILED(WicLoadImage(&image, true, v.GetString()))) return CString(L"Choose an image that Windows can open.");
        }
        s.strLogoFileName = v; CatalogGeneral::logo(f); return CString();
    }).help = L"Choose an image and turn on Use external logo to show it on the Open media screen.";
    c.group = L"On-screen display";
    c.choice(L"general.osdmono", L"Monospace font", s.strOSDFont.CompareNoCase(L"Consolas") == 0, 0,
        {L"JetBrains Mono", L"Consolas"}, [&s, f](int v) {
            s.strOSDFont = v ? L"Consolas" : L"JetBrainsMono Nerd Font Mono";
            CatalogGeneral::redrawOsd(f);
            return CString();
        });
    c.number(L"general.osdopacity", L"OSD transparency", s.nOSDTransparent, d.nOSDTransparent, 0, 255, [&s, f](int v) { s.nOSDTransparent = v; CatalogGeneral::redrawOsd(f); return CString(); });
    COLOR_ROW(L"osdfontcolor", "OSD font color", clrFontABGR).help = L"Reset to follow the player text color.";
    COLOR_ROW(L"osdgradient1", "OSD gradient start", clrGrad1ABGR).help = L"Reset to follow the player surface color.";
    COLOR_ROW(L"osdgradient2", "OSD gradient end", clrGrad2ABGR).help = L"Reset to follow the player surface color.";
    c.group = L"Window size";
    NUM_ROW(L"width", "Specified window width", szSpecifiedWndSize.cx, 300, 3840);
    NUM_ROW(L"height", "Specified window height", szSpecifiedWndSize.cy, 200, 2160);
    c.action(L"general.currentsize", L"Use current window size", false, [&s]() {
        return CatalogGeneral::currentSize(s);
    }).help = L"Copy the player window's width and height for the next startup.";
    c.choice(L"general.scale", L"Video scale", s.nAutoScaleFactor == 50 ? 0 : s.nAutoScaleFactor == 200 ? 2 : 1, d.nAutoScaleFactor == 50 ? 0 : d.nAutoScaleFactor == 200 ? 2 : 1,
        {L"50%", L"100%", L"200%"}, [&s](int v) { static const int scales[] = {50, 100, 200}; s.nAutoScaleFactor = scales[v]; return CString(); });
    c.group = L"Advanced";
    c.action(L"general.resetjumps", L"Reset seek distances", false, [&s, &d]() {
        s.nJumpDistS = d.nJumpDistS;
        s.nJumpDistM = d.nJumpDistM;
        s.nJumpDistL = d.nJumpDistL;
        return CString();
    }).help = L"Restore the default small, medium and large jumps.";
    c.action(L"general.reset", L"Reset settings and playlists on exit", true, [&s, f]() { s.bResetSettings = true; CatalogGeneral::reset(f); return CString(); }).help = L"Deletes saved playlists and resets settings when the player exits.";
#undef BOOL_ROW
#undef NUM_ROW
#undef COLOR_ROW
}
