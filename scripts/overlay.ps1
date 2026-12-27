param([Parameter(Mandatory)][string]$Source)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$original = Join-Path $root 'MPC-BE-1.9.3/src/apps/mplayerc'
$app = Join-Path $Source 'src/apps/mplayerc'
if ((Resolve-Path $app).Path -eq (Resolve-Path $original).Path) { throw 'Build in a copy of the upstream archive.' }
function Write-OverlayFile($name, $value) {
    $path = Join-Path $app $name
    # MSVC otherwise interprets the nested section delimiter in the system ANSI code page.
    $bom = $name -like 'catalog*.cpp'
    if (!(Test-Path $path) -or [IO.File]::ReadAllText($path) -cne $value -or
        ($bom -and [IO.File]::ReadAllBytes($path)[0] -ne 0xef)) {
        [IO.File]::WriteAllText($path, $value, [Text.UTF8Encoding]::new($bom))
    }
}
& "$PSScriptRoot/identity.ps1" -Root $root -App $app -Original $original
$catalog = @(Get-ChildItem "$root/native/catalog*.cpp" -File | ForEach-Object { $_.Name })
$adapters = @('resync.cpp','capture.cpp','shaders.cpp','file_info.cpp')
foreach ($name in @('host.cpp','bridge.h','bridge.cpp','options.h','options.cpp','catalog.h') + $catalog + $adapters) {
    Write-OverlayFile $name ([IO.File]::ReadAllText("$root/native/$name"))
}
# Use the exact labels and enum indices compiled by the upstream filter page.
$filterMap = @{
    SOURCE_FILTER = @('Source filters','SrcFilters')
    VIDEO_DECODER = @('Video decoders','VideoFilters')
    AUDIO_DECODER = @('Audio decoders','AudioFilters')
}
$rows = foreach ($line in [IO.File]::ReadLines("$original/PPageInternalFilters.cpp")) {
    if ($line -match '^\s*\{L("[^"]+"),\s*(SOURCE_FILTER|VIDEO_DECODER|AUDIO_DECODER),\s*(\w+),') {
        $kind = $filterMap[$Matches[2]]
        'BOOL_OPT("{0}", {1}, {2}[{3}]),' -f $kind[0], $Matches[1], $kind[1], $Matches[3]
    }
}
if (!$rows) { throw 'Missing native filter descriptors' }
Write-OverlayFile 'filters.inc' ($rows -join [Environment]::NewLine)
# Use MPC-BE's timing anchors and interpolation directly in the GPUI editor.
$bar = [IO.File]::ReadAllText("$original/PlayerSubresyncBar.h")
$bar = $bar.Replace('DECLARE_DYNAMIC(CPlayerSubresyncBar)', 'DECLARE_DYNAMIC(CPlayerSubresyncBar)
    friend struct CanopyCues;
public:
    unsigned canopyEditors = 0;
    unsigned long long canopyRevision = 1;')
Write-OverlayFile 'PlayerSubresyncBar.h' $bar
$bar = [IO.File]::ReadAllText("$original/PlayerSubresyncBar.cpp")
$bar = $bar -replace '(void CPlayerSubresyncBar::(?:ResetSubtitle|UpdatePreview)\(\)\s*\{)', '$1 ++canopyRevision;'
$bar = $bar.Replace('m_sts.Empty();','m_sts.Empty(); m_subtimes.clear();')
$bar = $bar -replace '(bool CPlayerSubresyncBar::ShiftSubtitle\([^\r\n]*\)\s*\{)', '$1 if (nItem < 0 || size_t(nItem) >= m_sts.GetCount()) return false;'
Write-OverlayFile 'PlayerSubresyncBar.cpp' $bar
# Reuse the graph metadata collectors without creating the MFC property sheet.
foreach ($page in 'PPageFileInfoDetails','PPageFileInfoClip','PPageFileInfoRes') {
    $header = [IO.File]::ReadAllText("$original/$page.h")
    $macro = "DECLARE_DYNAMIC(C$page)"
    if (!$header.Contains($macro)) { throw "Unexpected metadata collector: $page" }
    Write-OverlayFile "$page.h" ($header.Replace($macro, "$macro`n    friend struct CanopyFileInfo;"))
}
$header = [IO.File]::ReadAllText("$original/MainFrm.h")
$header = $header.Replace('DECLARE_DYNAMIC(CMainFrame)', 'DECLARE_DYNAMIC(CMainFrame) friend struct CanopyFileInfo; friend struct CanopyLibrary;')
Write-OverlayFile 'MainFrm.h' ($header -replace '(class CMainFrame : [^\r\n]+\s*\{)', '$1 friend struct CanopyBridge; friend struct CanopyCues; friend struct CanopyShaders; friend struct CanopyCapture; friend struct CatalogGeneral; friend void catalog_general(struct Catalog&); friend struct CatalogAV; friend void catalog_av(struct Catalog&); friend void catalog_network(struct Catalog&);')
$header = [IO.File]::ReadAllText("$original/mplayerc.h")
Write-OverlayFile 'mplayerc.h' ($header.Replace('virtual BOOL InitInstance();','virtual BOOL InitInstance(); virtual int Run() override;'))
$cpp = [IO.File]::ReadAllText("$original/mplayerc.cpp")
$cpp = $cpp -replace '(?m)^\s*\{ID_LANGUAGE_(?!ENGLISH).+?,\s*$',''
$cpp = $cpp -replace 'pFrame->ShowWindow\(.+?;','pFrame->ShowWindow(SW_HIDE);'
$cpp = $cpp.Replace('pFrame->SetDefaultFullscreenState();','').Replace('SendCommandLine(m_pMainWnd->m_hWnd);','').Replace('pFrame->SetFocus();','')
$cpp = $cpp.Replace('m_pWnd->SendMessageW(WM_COMMAND, wc.cmd);','canopy_queue(wc.cmd);')
$cpp = $cpp.Replace('void CRemoteCtrlClient::ExecuteCommand(', "BOOL canopy_queue(UINT);`nvoid CRemoteCtrlClient::ExecuteCommand(")
$cpp = $cpp.Replace('ShutDown(2);', "m_nStatus = DISCONNECTED;`n    ShutDown(2);")
# The elevated formats command also uses the GPUI settings window.
$cpp = $cpp -replace '(?s)if \(m_s.nCLSwitches & CLSW_ADMINOPTION\) \{.*?\r?\n\t\}', @'
if (m_s.nCLSwitches & CLSW_ADMINOPTION) {
        // Save the full profile because all settings are editable in GPUI.
        m_s.nCLSwitches |= CLSW_NEW;
        extern BOOL canopy_queue(UINT);
        canopy_queue(0x10000);
    }
'@
if ($cpp.Contains('CPPageSheet options(')) { throw 'Unexpected legacy options entry point' }
$cpp = $cpp -replace '(?s)void CMPlayerCApp::OnAppAbout\(\).*?\r?\n\}', "void CMPlayerCApp::OnAppAbout() { extern BOOL canopy_queue(UINT); canopy_queue(ID_APP_ABOUT); }"
Write-OverlayFile 'mplayerc.cpp' $cpp
$video = [IO.File]::ReadAllText("$original/PPageVideo.cpp")
Write-OverlayFile 'PPageVideo.cpp' ($video + "`nHRESULT canopy_renderer(int type) { return IsRendererAvailable(type); }`n")
# Use the actual Windows and Media Center choices from the linked page.
$accel = [IO.File]::ReadAllText("$original/PPageAccelTbl.cpp")
$accel += @'

extern "C" int mpc_media_key(int i, int* value, const wchar_t** label) {
    if (i < 0 || size_t(i) >= std::size(g_CommandList)) return 0;
    *value = g_CommandList[i].appcmd;
    *label = g_CommandList[i].cmdname;
    return 1;
}
'@
# Normalize imported and edited profiles before either accelerator table is built.
$reserve = @'
    for (auto& command : COMMANDS) {
        const int mods = command.fVirt & (FCONTROL | FALT | FSHIFT);
        if (command.cmd == ID_VIEW_FULLSCREEN_2) {
            command.key = VK_RETURN;
            command.fVirt = FVIRTKEY | FNOINVERT;
        } else if (command.key == VK_RETURN && (!mods || mods == FALT)) {
            command.key = 0;
            command.fVirt = FVIRTKEY | FNOINVERT;
        }
    }
'@
$accel = $accel.Replace('s.wmcmds = m_wmcmds;', $reserve.Replace('COMMANDS','m_wmcmds') + "`n    s.wmcmds = m_wmcmds;")
Write-OverlayFile 'PPageAccelTbl.cpp' $accel
$cpp = [IO.File]::ReadAllText("$original/AppSettings.cpp")
$cpp = $cpp -replace '(addcmd\(ID_VIEW_FULLSCREEN_2,\s+IDS_AG_FULLSCREEN_2,\s+VK_RETURN, )FALT', '$1 0'
$cpp = $cpp.Replace('std::vector<ACCEL> Accel(wmcmds.size());', $reserve.Replace('COMMANDS','wmcmds') + "`n    std::vector<ACCEL> Accel(wmcmds.size());")
Write-OverlayFile 'AppSettings.cpp' $cpp
# The GPUI surface owns fullscreen transitions, including launch preferences.
$main = [IO.File]::ReadAllText("$original/MainFrm.cpp")
$main = $main.Replace('if (s.fUseSybresync) {', 'if (s.fUseSybresync || m_wndSubresyncBar.canopyEditors) {')
$main = $main.Replace('if (AfxGetAppSettings().fUseSybresync) {', 'if (AfxGetAppSettings().fUseSybresync || m_wndSubresyncBar.canopyEditors) {')
$main = $main -replace '(?m)if \(s\.fLaunchfullscreen && !([^\r\n]+)\) \{\s*ToggleFullscreen\(true, true\);\s*\}', ''
# Retain native frame-rate detection, including the filter-pin fallback.
$main = $main -replace '(?s)CGoToDlg dlg\(m_wndSeekBar.GetPos\(\), dur, .*?SeekTo\(dlg.m_time\);', 'extern void canopy_goto(REFERENCE_TIME, REFERENCE_TIME, double); canopy_goto(m_wndSeekBar.GetPos(), dur, atpf > 0 ? 1.0 / atpf : 0);'
if (!$main.Contains('canopy_goto(m_wndSeekBar.GetPos()')) { throw 'Missing native Go To rate detection' }
# A native menu or remote must not unclip the old frame or open a hidden dock bar.
$main = $main -replace '(?s)(void CMainFrame::OnFileOpenDevice\(\).*?ID_FILE_CLOSEMEDIA\);)\s*SetForegroundWindow\(\);\s*ShowWindow\(SW_SHOW\);', '$1'
$main = $main.Replace('SendMessageW(WM_COMMAND, wc.cmd)', 'canopy_queue(wc.cmd)')
$main = $main.Replace('LRESULT CMainFrame::OnAppCommand(', "BOOL canopy_queue(UINT);`nLRESULT CMainFrame::OnAppCommand(")
$main = $main -replace '(?s)void CMainFrame::ShowOptions\(int idPage\).*?\r?\n\}', @'
void CMainFrame::ShowOptions(int idPage)
{
    extern BOOL canopy_queue(UINT);
    canopy_queue(idPage == CPPageAudio::IDD ? ID_AUDIO_OPTIONS :
                 idPage == CPPageSubtitles::IDD ? ID_SUBTITLES_OPTIONS : ID_VIEW_OPTIONS);
}
'@
if ($main.Contains('CPPageSheet options(')) { throw 'Unexpected legacy options entry point' }
# The native command map also receives WM_COMMAND, web and remote inputs.
# Use the same GPUI path as the configurable keyboard table.
$routes = @{
    OnFileProperties = 'ID_FILE_PROPERTIES'
    OnMenuRecentFiles = 'ID_MENU_RECENT_FILES'
    OnMenuFavorites = 'ID_MENU_FAVORITES'
    OnFavoritesAdd = 'ID_FAVORITES_ADD'
    OnFavoritesOrganize = 'ID_FAVORITES_ORGANIZE'
    OnShowHistory = 'ID_SHOW_HISTORY'
}
foreach ($route in $routes.GetEnumerator()) {
    $signature = "void CMainFrame::$($route.Key)()"
    $pattern = '(?s)' + [regex]::Escape($signature) + '\s*\{.*?\r?\n\}'
    if ($main -notmatch $pattern) { throw "Missing command handler $signature" }
    $main = $main -replace $pattern, "$signature { extern BOOL canopy_queue(UINT); canopy_queue($($route.Value)); }"
}
# Do not persist the private HTTP endpoints used by downloads and archives.
$main = $main.Replace('void CMainFrame::OnFavoritesQuickAdd()', "#include ""session_library.inc""`nvoid CMainFrame::OnFavoritesQuickAdd()")
$main = $main.Replace('AddFavorite(true, false);','if (CanopyLibrary::supported(this)) AddFavorite(true, false);')
$main = $main -replace '(?s)if \(bShowDialog\) \{\s*CFavoriteAddDlg dlg.*?\} else \{\s*sesInfo.Title = descList.front\(\);\s*\}', 'if (bShowDialog || descList.empty()) { canopy_queue(ID_FAVORITES_ADD); return; } sesInfo.Title = descList.front();'
$main = $main -replace 'if \(s.bKeepHistory\) \{(\s*// read file position from history)', 'if (s.bKeepHistory && !CanopyLibrary::private_url(m_SessionInfo.Path)) {$1'
$main = $main -replace '(void CMainFrame::SaveHistory\(\)\s*\{)', '$1 if (CanopyLibrary::private_url(m_SessionInfo.Path)) return;'
# Preserve the selected item when MediaInfo is requested from the backing playlist.
$playlist = [IO.File]::ReadAllText("$original/PlayerPlaylistBar.cpp")
$playlist = $playlist.Replace('CString sCurrentPath;', 'CString sCurrentPath; UINT canopyItem = 0;')
$playlist = $playlist.Replace('sCurrentPath = pli.m_fi.GetPath();','sCurrentPath = pli.m_fi.GetPath(); canopyItem = pli.m_id;')
$playlist = $playlist -replace '(?s)case M_MEDIAINFO:\s*\{.*?\}\s*break;', 'case M_MEDIAINFO: { extern BOOL canopy_queue(UINT); if (canopyItem < 0x40000000) canopy_queue(0x40000000 | canopyItem); } break;'
Write-OverlayFile 'PlayerPlaylistBar.cpp' $playlist
Write-OverlayFile 'session_library.inc' ([IO.File]::ReadAllText("$root/native/session_library.inc"))
Write-OverlayFile 'MainFrm.cpp' $main
# Keep the original status messages below the GPUI title.
$osd = [IO.File]::ReadAllText("$original/OSD.cpp")
$osd = $osd.Replace('//m_MemDC.BeginPath();','rectMessages.OffsetRect(0, ScaleY(50));')
$osd = $osd.Replace('m_MainWndRect.top + 10, rectMessages.Width()', 'm_MainWndRect.top + 10 + ScaleY(50), rectMessages.Width()')
Write-OverlayFile 'OSD.cpp' $osd
$project = [IO.File]::ReadAllText("$original/mpc-be.vcxproj")
$project = $project.Replace('<ClCompile Include="AboutDlg.cpp" />','<ClCompile Include="host.cpp" /><ClCompile Include="bridge.cpp" /><ClCompile Include="options.cpp" /><ClCompile Include="AboutDlg.cpp" />')
$entries = ($catalog + $adapters | ForEach-Object { '<ClCompile Include="' + $_ + '" />' }) -join ''
$project = $project.Replace('<ClCompile Include="host.cpp" />', $entries + '<ClCompile Include="host.cpp" />')
$lib = "$root/target/x86_64-pc-windows-msvc/release/canopy.lib"
$libs = (Get-Content "$root/.cache/rust-libs.txt" -Raw).Trim()
# The MFC application owns the manifest and statically links the CRT.
$libs = ($libs.Split(';') | Where-Object { $_ -ne 'gpui.lib' -and $_ -notlike '/defaultlib:*' }) -join ';'
$project = $project.Replace('<AdditionalDependencies>libgcc.a;',"<AdditionalDependencies>$lib;$libs;libgcc.a;")
Write-OverlayFile 'mpc-be.vcxproj' $project

