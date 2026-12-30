param([Parameter(Mandatory)][string]$Source)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$original = Join-Path $root 'MPC-BE-1.9.3/src/apps/mplayerc'
$app = Join-Path $Source 'src/apps/mplayerc'
if ((Resolve-Path $app).Path -eq (Resolve-Path $original).Path) { throw 'Build in a copy of the upstream archive.' }
& "$root/native/native_profile_overlay.ps1" -Source $Source -Root $root
& "$PSScriptRoot/overlay-vobsub.ps1" -Source $Source -Root $root
& "$PSScriptRoot/overlay-audio-origin.ps1" -Source $Source -Root $root
function Write-OverlayFile($name, $value) {
    if ($name -in @('mplayerc.cpp','MainFrm.cpp','PlayerPlaylistBar.cpp','PlayerCaptureDialog.cpp',
                     'PlayerSubresyncBar.cpp','PlayerYtDlp.cpp','FGManager.cpp','FGManagerBDA.cpp')) {
        $value = $value -replace '(?i)(#include "stdafx\.h")', ('$1' + "`n#include ""alerts.h""")
        $value = $value -replace '\bAfxMessageBox\(', 'canopy_notice(' -replace '\bMessageBoxW\(', 'canopy_message('
    }
    $path = Join-Path $app $name
    # MSVC reads unmarked files in the system code page. Mark UTF-8 for
    # native labels too, including track names and the DVD audio separator.
    $bom = $name -like 'catalog*.cpp' -or
        ($value -cmatch '[^\x00-\x7F]' -and (Test-Path -LiteralPath "$root/native/$name"))
    if (!(Test-Path $path) -or [IO.File]::ReadAllText($path) -cne $value -or
        ($bom -and [IO.File]::ReadAllBytes($path)[0] -ne 0xef)) {
        [IO.File]::WriteAllText($path, $value, [Text.UTF8Encoding]::new($bom))
    }
}
# These two static libraries can report a malformed subtitle, shader compiler
# or renderer initialization failure before the graph is available.
foreach ($rel in 'Subtitles/STS.cpp','filters/renderer/VideoRenderers/PixelShaderCompiler.cpp','filters/renderer/VideoRenderers/AllocatorCommon.cpp') {
    $target = Join-Path $Source "src/$rel"
    $include = [IO.Path]::GetRelativePath((Split-Path -Parent $target), "$app/alerts.h").Replace('\','/')
    $body = [IO.File]::ReadAllText("$root/MPC-BE-1.9.3/src/$rel")
    $body = $body.Replace('#include "stdafx.h"', "#include ""stdafx.h""`n#include ""$include""")
    $body = $body.Replace('AfxMessageBox(', 'canopy_notice(').Replace('MessageBoxW(', 'canopy_message(')
    if ([IO.File]::ReadAllText($target) -cne $body) {
        [IO.File]::WriteAllText($target, $body, [Text.UTF8Encoding]::new($true))
    }
}
# Prefer the built-in low-latency presenter even when a third-party renderer
# happens to be registered. Load() still honors an explicit profile choice.
$videoSettings = [IO.File]::ReadAllText("$original/VideoSettings.cpp")
$first = $videoSettings.IndexOf('HRESULT hr = CheckFilterCLSID(CLSID_MPCVR);')
$last = $videoSettings.IndexOf('bExclusiveFullscreen = false;', $first)
if ($first -lt 0 -or $last -le $first -or
    !$videoSettings.Substring($first, $last - $first).Contains('iVideoRenderer = VIDRNDT_EVR_CP;') -or
    !$videoSettings.Contains('profile.ReadInt(IDS_R_VIDEO, IDS_RS_VIDEORENDERER, iVideoRenderer);')) {
    throw 'Unexpected video renderer defaults'
}
Write-OverlayFile 'VideoSettings.cpp' ($videoSettings.Remove($first, $last - $first).Insert($first,
    "iVideoRenderer = VIDRNDT_EVR_CP;`n`t"))
# The custom EVR presenter sleeps for almost a frame while paused. Let the
# clock interrupt that wait without flushing queued samples.
$evr = 'src/filters/renderer/VideoRenderers/EVRAllocatorPresenter'
foreach ($ext in 'h','cpp') {
    $file = "$evr.$ext"
    $body = [IO.File]::ReadAllText("$root/MPC-BE-1.9.3/$file")
    if ($ext -eq 'h') {
        $body = $body.Replace('enum RENDER_STATE {', "CAMEvent m_resumePresentation;`n`t`tenum RENDER_STATE {")
    } else {
        foreach ($callback in 'OnClockStart','OnClockRestart') {
            $start = $body.IndexOf("CEVRAllocatorPresenter::$callback(")
            if ($start -lt 0) { throw "Missing EVR clock callback $callback" }
            $end = $body.IndexOf('m_ModeratedClockLast = -1;', $start)
            if ($end -lt 0) { throw "Missing EVR clock reset in $callback" }
            $body = $body.Insert($body.IndexOf(';', $end) + 1,
                "`n`tif (m_resumePresentation) m_resumePresentation.Set();")
        }
        $body = $body.Replace('g_hNewSegmentEvent };', "g_hNewSegmentEvent, m_resumePresentation };`n" +
            "`tconst DWORD eventCount = m_resumePresentation ? 4 : 3;")
        $body = $body.Replace('std::size(hEvts), hEvts, FALSE, std::max(NextSleepTime',
            'eventCount, hEvts, FALSE, std::max(NextSleepTime')
        $body = $body -replace 'case WAIT_TIMEOUT :(?=\r?\n)', "case WAIT_OBJECT_0 + 3:`n`t`t`tcase WAIT_TIMEOUT :"
        # With external vsync, Paint queues a surface for the compositor.
        # Submit the first adjacent sample as soon as playback resumes. Limit
        # the lead to one video frame, capped at 42 ms for low-rate material.
        # Rapid toggles must never advance a second frame ahead of the clock.
        # Keep the original sample timestamps, subtitle clock and drop checks.
        $body = $body.Replace('int NextSleepTime = 1;', "bool resuming = false;`n`tint NextSleepTime = 1;")
        $body = $body -replace '(dwObject = WaitForMultipleObjects\(eventCount,[^;]+;)', ('$1' + "`n`t`tif (dwObject != WAIT_TIMEOUT) resuming = dwObject == WAIT_OBJECT_0 + 3;")
        $body = $body.Replace('if (bStepForward) {', "if (bStepForward) {`n`t`t`t`t`t`t`tresuming = false;")
        $margin = 'm_LastSampleOffset = SyncOffset;'
        $lead = @'
const LONGLONG resumeLead =
                                    resuming && !bVSyncCorrection && !bForcePaint &&
                                    !m_bSignaledStarvation && !m_nStepCount && g_dRate == 1.0 &&
                                    m_LastSampleTime > 0 && nsSampleTime > m_LastSampleTime &&
                                    TimePerFrame > 0 && nsSampleTime - m_LastSampleTime <= TimePerFrame + TimePerFrameMargin
                                    ? std::min(TimePerFrame, 420000LL) : 0;
                                m_LastSampleOffset = SyncOffset;
'@
        if (!$body.Contains($margin)) { throw 'Missing EVR presentation margin' }
        $body = $body.Replace($margin, $lead)
        $body = $body.Replace('SyncOffset < TimePerFrameMargin1)', 'SyncOffset < TimePerFrameMargin1 + resumeLead)')
        $body = $body.Replace('(int)(SyncOffset/10000 - 2)', '(int)((SyncOffset - resumeLead)/10000 - 2)')
        foreach ($anchor in 'resuming = dwObject', 'TimePerFrameMargin1 + resumeLead', 'SyncOffset - resumeLead',
                            'bool resuming = false', 'resuming = false;') {
            $expected = if ($anchor -eq 'resuming = false;') { 2 } else { 1 }
            if ([regex]::Matches($body, [regex]::Escape($anchor)).Count -ne $expected) {
                throw "Unexpected EVR resume logic at $anchor"
            }
        }
        if (!$body.Contains('case WAIT_OBJECT_0 + 3:') -or !$body.Contains('g_hNewSegmentEvent, m_resumePresentation') -or
            !$body.Contains('WaitForMultipleObjects(eventCount,')) {
            throw 'Missing EVR presentation wait'
        }
    }
    if ([IO.File]::ReadAllText("$Source/$file") -cne $body) {
        [IO.File]::WriteAllText("$Source/$file", $body, [Text.UTF8Encoding]::new($true))
    }
}
foreach ($name in 'PlayerCaptureDialog.cpp','PlayerYtDlp.cpp') {
    Write-OverlayFile $name ([IO.File]::ReadAllText("$original/$name"))
}
# The quality picker needs the video prefix of the combined video/audio menu.
$yt = [IO.File]::ReadAllText("$original/PlayerYtDlp.h")
Write-OverlayFile 'PlayerYtDlp.h' ($yt.Replace('UINT GetFormatsCount() const;', 'UINT GetFormatsCount() const;
    UINT GetVideoFormatCount() const { return static_cast<UINT>(mVideoFormats.size()); }'))
# Keep the graph's availability check, the settings list and the aggregated
# renderer creation on the same registration-free COM path.
Write-OverlayFile 'mpcvr.h' ([IO.File]::ReadAllText("$root/native/mpcvr.h"))
$graph = [IO.File]::ReadAllText("$original/FGManager.cpp")
$video = [IO.File]::ReadAllText("$original/PPageVideo.cpp")
$file = 'src/filters/renderer/VideoRenderers/MPCVRAllocatorPresenter.cpp'
$presenter = [IO.File]::ReadAllText("$root/MPC-BE-1.9.3/$file")
$create = 'HRESULT hr = m_pMPCVR.CoCreateInstance(CLSID_MPCVR, GetOwner());'
if (!$graph.Contains('CheckFilterCLSID(clsidVR)') -or !$video.Contains('CheckFilterCLSID(CLSID_MPCVR)') -or
    !$video.Contains('pBF.CoCreateInstance(clsid)') -or !$presenter.Contains($create)) {
    throw 'Unexpected MPC Video Renderer activation path'
}
$include = "#include <clsids.h>`n#include ""mpcvr.h"""
$graph = $graph.Replace('#include <clsids.h>', $include).Replace('CheckFilterCLSID(clsidVR)', 'canopy_check_renderer(clsidVR)')
Write-OverlayFile 'FGManager.cpp' $graph
$video = $video.Replace('#include <clsids.h>', $include).Replace('CheckFilterCLSID(CLSID_MPCVR)', 'canopy_check_renderer(CLSID_MPCVR)')
$video = $video.Replace('pBF.CoCreateInstance(clsid)', 'MpcVrScope scope(clsid); pBF.CoCreateInstance(clsid)')
Write-OverlayFile 'PPageVideo.cpp' ($video + "`nHRESULT canopy_renderer(int type) { return IsRendererAvailable(type); }`n")
$presenter = $presenter.Replace('#include <clsids.h>', "#include <clsids.h>`n#include ""../../../apps/mplayerc/mpcvr.h""")
$presenter = $presenter.Replace($create, "MpcVrScope scope(CLSID_MPCVR);`n`t$create")
if ([IO.File]::ReadAllText("$Source/$file") -cne $presenter) {
    [IO.File]::WriteAllText("$Source/$file", $presenter, [Text.UTF8Encoding]::new($true))
}
& "$PSScriptRoot/identity.ps1" -Root $root -App $app -Original $original
$catalog = @(Get-ChildItem "$root/native/catalog*.cpp" -File | ForEach-Object { $_.Name })
$adapters = @('mpcvr.cpp','resync.cpp','capture.cpp','shaders.cpp','file_info.cpp','track_styles.cpp','pan_scan.cpp','tuner.cpp','graph_reports.cpp','active_filters.cpp','alerts.cpp','crash_report.cpp','save_copy.cpp','open_media.cpp','navigation.cpp')
Write-OverlayFile 'active_filters.h' ([IO.File]::ReadAllText("$root/native/active_filters.h"))
foreach ($name in @('host.cpp','player_keys.h','audio_processing.h','alerts.h','crash_report.h','bridge.h','bridge.cpp','jump_targets.inc','interface_style.inc','options.h','options.cpp','catalog.h','settings_dialogs.h','folder_actions.h') + $catalog + $adapters) {
    Write-OverlayFile $name ([IO.File]::ReadAllText("$root/native/$name"))
}
& "$PSScriptRoot/overlay-crash.ps1" -Original $original -App $app -Root $root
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
    friend struct CanopyTrackStyles;
public:
    unsigned canopyEditors = 0;
    int canopyStream = -1;
    unsigned long long canopyFontRevision = 1;
    unsigned long long canopyRevision = 1;')
Write-OverlayFile 'PlayerSubresyncBar.h' $bar
# Share the WIC image chosen by MPC-BE, including its program-directory fallback.
$view = [IO.File]::ReadAllText("$original/PlayerChildView.h")
$view = $view.Replace('DECLARE_DYNAMIC(CChildView)', 'DECLARE_DYNAMIC(CChildView)
    friend struct CanopyBridge;
    unsigned canopyLogoRevision = 0;
    bool canopyBlankLogo = false;')
Write-OverlayFile 'PlayerChildView.h' $view
$view = [IO.File]::ReadAllText("$original/PlayerChildView.cpp")
$view = $view.Replace('// load internal logo', '// load internal logo
        canopyBlankLogo = (s.nLogoId == IDF_LOGO0);')
$view = $view -replace '(void CChildView::LoadLogo\(\)\s*\{[^}]+?CAutoLock cAutoLock\(&m_csLogo\);)', '$1
    ++canopyLogoRevision;
    canopyBlankLogo = false;'
if (!$view.Contains('++canopyLogoRevision') -or !$view.Contains('canopyBlankLogo = (')) { throw 'Missing native logo selection' }
Write-OverlayFile 'PlayerChildView.cpp' $view
$bar = [IO.File]::ReadAllText("$original/PlayerSubresyncBar.cpp")
$bar = & "$PSScriptRoot/overlay-resync.ps1" -Bar $bar
Write-OverlayFile 'PlayerSubresyncBar.cpp' $bar
# Reuse the graph metadata collectors without creating the MFC property sheet.
foreach ($page in 'PPageFileInfoDetails','PPageFileInfoClip','PPageFileInfoRes') {
    $header = [IO.File]::ReadAllText("$original/$page.h")
    $macro = "DECLARE_DYNAMIC(C$page)"
    if (!$header.Contains($macro)) { throw "Unexpected metadata collector: $page" }
    Write-OverlayFile "$page.h" ($header.Replace($macro, "$macro`n    friend struct CanopyFileInfo;"))
}
$header = [IO.File]::ReadAllText("$original/MainFrm.h")
$external = 'std::list<ISubStream*> m_ExternalSubstreams;'
if (!$header.Contains($external)) { throw 'Missing external subtitle list' }
$header = $header.Replace('#pragma once', "#pragma once`n#include <map>")
$header = $header.Replace($external, "$external`n    std::map<ISubStream*, CStringW> canopySubtitlePaths;`n    CStringW canopyDvsSubtitlePath;")
$header = $header.Replace('void ShowTrayIcon(bool fShow);', 'void ShowTrayIcon(bool fShow); void OnPlayerSize(UINT nType);')
$header = $header.Replace('DECLARE_DYNAMIC(CMainFrame)', 'DECLARE_DYNAMIC(CMainFrame) friend struct CanopyFileInfo; friend struct CanopyLibrary; friend struct CanopyTrackStyles; friend struct CanopyTuner; friend struct CanopyPanScan; friend struct ActiveFilters; friend struct CanopyThumbnails; friend struct CanopySaveCopy; friend struct CanopySaveSubtitle; friend struct CanopyOpenMedia; friend struct CanopyNavigation;')
Write-OverlayFile 'MainFrm.h' ($header -replace '(class CMainFrame : [^\r\n]+\s*\{)', '$1 friend struct CanopyBridge; friend struct CanopyDisplay; friend struct CanopyCues; friend struct CanopyShaders; friend struct CanopyCapture; friend struct CatalogGeneral; friend void catalog_general(struct Catalog&); friend struct CatalogAV; friend void catalog_av(struct Catalog&); friend void catalog_network(struct Catalog&);')
$header = [IO.File]::ReadAllText("$original/mplayerc.h")
Write-OverlayFile 'mplayerc.h' ($header.Replace('virtual BOOL InitInstance();','virtual BOOL InitInstance(); virtual int Run() override;'))
$cpp = [IO.File]::ReadAllText("$original/mplayerc.cpp")
$cpp = $cpp.Replace('if (m_s.nCLSwitches & CLSW_UNREGEXT) {', 'if (m_s.nCLSwitches & CLSW_UNREGEXT) {
        if (IsUserAdmin()) {
            extern bool canopy_unregister_stream_formats();
            canopy_unregister_stream_formats();
        }')
$cpp = $cpp -replace '(?m)^\s*\{ID_LANGUAGE_(?!ENGLISH).+?,\s*$',''
$cpp = $cpp -replace 'pFrame->ShowWindow\(.+?;','pFrame->ShowWindow(SW_HIDE);'
$cpp = $cpp.Replace('pFrame->SetDefaultFullscreenState();','').Replace('SendCommandLine(m_pMainWnd->m_hWnd);','').Replace('pFrame->SetFocus();','')
$cpp = $cpp.Replace('m_pWnd->SendMessageW(WM_COMMAND, wc.cmd);','canopy_queue(wc.cmd);')
$cpp = $cpp.Replace('void CRemoteCtrlClient::ExecuteCommand(', "BOOL canopy_queue(UINT);`nvoid CRemoteCtrlClient::ExecuteCommand(")
# Keep WinLIRC framing state on the client that owns the socket.
$settingsHeader = [IO.File]::ReadAllText("$original/AppSettings.h")
$settingsHeader = $settingsHeader.Replace('bUpdaterAutoCheck;', "bUpdaterAutoCheck;`n`tbool bInstallOnExit = false;")
$settingsHeader = $settingsHeader.Replace('CString m_addr;', 'CString m_addr;
    CStringA m_canopyLine;
    bool m_canopyDiscard = false;')
$beginRemote = $cpp.IndexOf('void CRemoteCtrlClient::Connect(CString addr)')
$endRemote = $cpp.IndexOf('BOOL canopy_queue(UINT);' + "`nvoid CRemoteCtrlClient::ExecuteCommand(")
if ($beginRemote -lt 0 -or $endRemote -le $beginRemote -or
    [regex]::Matches($settingsHeader, 'CStringA m_canopyLine;').Count -ne 1) {
    throw 'Unexpected WinLIRC client layout'
}
Write-OverlayFile 'AppSettings.h' $settingsHeader
$cpp = $cpp.Substring(0, $beginRemote) + [IO.File]::ReadAllText("$root/native/winlirc.inc") + "`n" + $cpp.Substring($endRemote)
# The elevated formats command also uses the GPUI settings window.
$cpp = $cpp -replace '(?s)if \(m_s.nCLSwitches & CLSW_ADMINOPTION\) \{.*?\r?\n\t\}', @'
if (m_s.nCLSwitches & CLSW_ADMINOPTION) {
        m_bRunAdmin = true;
        commandHelpExit = 1;
        if (m_s.iAdminOption == IDD_PPAGEFORMATS) {
            m_s.LoadFormats(true);
            m_s.iMultipleInst = m_s.GetMultiInst();
            HMONITOR display = nullptr;
            if ((m_s.nCLSwitches & CLSW_MONITOR) && m_s.iMonitor > 0) {
                CMonitors monitors;
                if (m_s.iMonitor <= monitors.GetCount()) display = monitors.GetMonitor(m_s.iMonitor - 1);
            }
            extern int canopy_run_formats(CAppSettings&, HMONITOR);
            commandHelpExit = canopy_run_formats(m_s, display);
        }
        return FALSE;
    }
'@
# The early GPUI editor persists only changed associations to a fresh profile.
$cpp = $cpp -replace 'if \(m_bRunAdmin\) \{\s*m_s.SaveFormats\(\);\s*\} else \{', 'if (!m_bRunAdmin) {'
if (!$cpp.Contains('if (!m_bRunAdmin) {') -or !$cpp.Contains('commandHelpExit = canopy_run_formats(')) {
    throw 'Unexpected MPC-BE administrator profile route'
}
if ($cpp.Contains('CPPageSheet options(')) { throw 'Unexpected legacy options entry point' }
$cpp = $cpp -replace '(?s)void CMPlayerCApp::OnAppAbout\(\).*?\r?\n\}', "void CMPlayerCApp::OnAppAbout() { extern BOOL canopy_queue(UINT); canopy_queue(ID_APP_ABOUT); }"
# Honor saved preferences and interval checks, including when a file or
# fullscreen mode was requested at startup. GPUI owns
# the network task, notification and manual release link.
$updateCondition = 'if (m_s.bUpdaterAutoCheck && m_s.slFiles.empty() && !m_s.fLaunchfullscreen) {'
if ([regex]::Matches($cpp, [regex]::Escape($updateCondition)).Count -ne 1) { throw 'Unexpected MPC-BE startup update condition' }
$cpp = $cpp.Replace($updateCondition, 'if (m_s.bUpdaterAutoCheck) {')
$cpp = $cpp.Replace('#include "UpdateChecker.h"', '#include <ctime>')
$cpp = $cpp.Replace('UpdateChecker::IsTimeToAutoUpdate(m_s.nUpdaterDelay, m_s.tUpdaterLastCheck)', 'm_s.tUpdaterLastCheck <= std::time(nullptr) - m_s.nUpdaterDelay * 86400')
$cpp = $cpp.Replace('UpdateChecker::CheckForUpdate(true);', 'extern BOOL canopy_queue(UINT); canopy_queue(0x10016);')
if ($cpp.Contains('UpdateChecker::') -or !$cpp.Contains('canopy_queue(0x10016);')) {
    throw 'Unexpected MPC-BE automatic update route'
}
$cpp = & "$PSScriptRoot/overlay-help.ps1" -Cpp $cpp -Original $original -App $app -Root $root
$cpp = $cpp.Replace('#include "stdafx.h"', "#include `"stdafx.h`"`n#include `"crash_report.h`"")
$cpp = $cpp -replace '(BOOL CMPlayerCApp::InitInstance\(\)\s*\{)', '$1 canopy_crash_check(m_lpCmdLine); canopy_check_alert(m_lpCmdLine); canopy_crash_start();'
$crashPlacement = 'pFrame->SetDefaultWindowRect((m_s.nCLSwitches & CLSW_MONITOR) ? m_s.iMonitor : 0, !SysVersion::IsWin10orLater());'
if ([regex]::Matches($cpp, [regex]::Escape($crashPlacement)).Count -ne 1) { throw 'Missing crash display anchor' }
$cpp = $cpp.Replace($crashPlacement, $crashPlacement + ' canopy_crash_display(pFrame->GetSafeHwnd());')
# The GPUI Settings window owns Save As. Keep MPC-BE's registry serialization,
# releasing the key and value buffer on all error and exception paths.
$start = $cpp.IndexOf('static bool ExportRegistryKey(')
$end = $cpp.IndexOf('void CMPlayerCApp::ExportSettings()')
$next = $cpp.IndexOf('void CMPlayerCApp::PreProcessCommandLine()')
if ($start -lt 0 -or $end -lt $start -or $next -lt $end) { throw 'Missing profile export hooks' }
$writer = $cpp.Substring($start, $end - $start)
$writer = $writer.Replace('HKEY hKey = nullptr;', 'CRegKey hKey;').Replace('RegOpenKeyExW(hKeyRoot, keyName, 0, KEY_READ, &hKey)', 'hKey.Open(hKeyRoot, keyName, KEY_READ)').Replace('RegCloseKey(hKey);', '')
$writer = $writer.Replace('BYTE* data = DNew BYTE[maxValueDataLen];', 'std::vector<BYTE> bytes(maxValueDataLen + sizeof(WCHAR)); BYTE* data = bytes.data();').Replace('delete [] data;', '')
$writer = $writer -replace '(?s)default:\s*\{\s*CString msg;.*?return false;', 'default: return false;'
$rest = $cpp.Substring($next)
$cpp = $cpp.Substring(0, $start) + "#include <filesystem>" + [Environment]::NewLine
$cpp += $writer + [IO.File]::ReadAllText("$root/native/profile_export.inc") + $rest
Write-OverlayFile 'mplayerc.cpp' $cpp
# The hidden dock still provides shader data. Forward any nested edit commands.
$editor = [IO.File]::ReadAllText("$original/ShaderEditorDlg.cpp")
$editor = $editor.Replace('#include "ShaderNewDlg.h"', '')
$editor = $editor -replace '(?s)(void CShaderEditorDlg::(?:NewShader|DeleteShader)\(\))\s*\{.*?\r?\n\}', '$1 { extern BOOL canopy_queue(UINT); canopy_queue(ID_VIEW_SHADEREDITOR); }'
Write-OverlayFile 'ShaderEditorDlg.cpp' $editor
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
# Check at each launch by default. An existing profile can disable checks
# or retain its daily interval. Installation is a separate opt-in.
$cpp = $cpp.Replace('bUpdaterAutoCheck = false;', "bUpdaterAutoCheck = true;`n`tbInstallOnExit = false;")
$cpp = $cpp.Replace('nUpdaterDelay = 7;', 'nUpdaterDelay = 0;')
$cpp = $cpp.Replace('nUpdaterDelay, 1, 365', 'nUpdaterDelay, 0, 365')
foreach ($method in 'ReadBool','WriteBool') {
    $marker = "profile.$method(IDS_R_UPDATER, IDS_RS_UPDATER_AUTO_CHECK, bUpdaterAutoCheck);"
    if (!$cpp.Contains($marker)) { throw "Missing updater $method" }
    $cpp = $cpp.Replace($marker, "$marker`n`tprofile.$method(IDS_R_UPDATER, L`"InstallOnExit`", bInstallOnExit);")
}
# A new profile starts with a consistent Canopy palette. ReadBool still
# honors DarkDialogs=0 in existing MPC-BE and MPC-REDUX profiles.
$cpp = $cpp.Replace('bDarkDialogs = false;', 'bDarkDialogs = true;')
$cpp = $cpp -replace '(addcmd\(ID_VIEW_FULLSCREEN_2,\s+IDS_AG_FULLSCREEN_2,\s+VK_RETURN, )FALT', '$1 0'
$cpp = $cpp.Replace('std::vector<ACCEL> Accel(wmcmds.size());', $reserve.Replace('COMMANDS','wmcmds') + "`n    std::vector<ACCEL> Accel(wmcmds.size());")
$dualAudio = 'profile.ReadBool(IDS_R_AUDIO, IDS_RS_DUALAUDIOOUTPUT, fDualAudioOutput);'
$cpp = $cpp.Replace($dualAudio, $dualAudio + ' if (fDualAudioOutput) { extern void canopy_distinct_audio_outputs(CAppSettings&); canopy_distinct_audio_outputs(*this); }')
Write-OverlayFile 'AppSettings.cpp' $cpp
# The GPUI surface owns fullscreen transitions, including launch preferences.
$main = [IO.File]::ReadAllText("$original/MainFrm.cpp")
Write-OverlayFile 'display_mode.inc' ([IO.File]::ReadAllText("$root/native/display_mode.inc"))
$main = & "$PSScriptRoot/overlay-display.ps1" -Main $main
# Reuse the native keyframe and DVD title/timecode logic. GPUI presents
# the captured image, so the MFC preview window must remain hidden.
$previewPopup = 'if \(!m_wndPreView\.IsWindowVisible\(\)\) \{\s*m_wndPreView\.ShowWindow\(SW_SHOWNOACTIVATE\);\s*\}'
if ([regex]::Matches($main, $previewPopup).Count -ne 1) { throw 'Unexpected native seek preview popup' }
$main = $main -creplace $previewPopup, '// Thumbnail is presented on the GPUI timeline.'
# An explicit Matroska attachment can pump messages while connecting pins.
# Never scan a newly opened graph or return a provider from another item.
$renderSub = 'HRESULT hr = pGBS->RenderSubFile(fname);'
if ([regex]::Matches($main, [regex]::Escape($renderSub)).Count -ne 1) { throw 'Unexpected native MKS loader' }
$main = $main.Replace($renderSub, @"
            const auto graph = m_pGB;
            const auto selected = [&]() -> UINT {
                if (!actualStream || m_wndPlaylistBar.m_pls.empty()) return 0;
                auto item = m_wndPlaylistBar.GetCur();
                return item ? item->m_id : 0;
            };
            const auto itemId = selected();
            HRESULT hr = pGBS->RenderSubFile(fname);
            if (graph.p != m_pGB.p || itemId != selected()) return false;
"@)
$main = $main -creplace '(size_t c = m_pSubStreams.size\(\);\s*AddTextPassThruFilter\(\);)', '$1
                if (graph.p != m_pGB.p || itemId != selected()) return false;'
if ([regex]::Matches($main, 'itemId != selected\(\)').Count -ne 2) { throw 'Unexpected MKS renderer handoff' }
# Native tracks can be reordered during autoload. Associate the file with
# the live stream instead of its index, including bitmap and Matroska subs.
$paths = @{
    'm_ExternalSubstreams.emplace_back(r);' = 'canopySubtitlePaths[r] = fname;'
    'InsertSubStream(&m_pSubStreams, CComQIPtr<ISubStream>(pTPTF));' = @'
                // AddTextPassThruFilter scans the whole graph. Only the
                // connected Matroska source can identify the provider's file.
                if (CComQIPtr<IFileSourceFilter> source = pBF) {
                    WCHAR* file = nullptr;
                    if (SUCCEEDED(source->GetCurFile(&file, nullptr)) && file) {
                        const auto extension = wcsrchr(file, L'.');
                        if (extension && !_wcsicmp(extension, L".mks")) {
                            canopySubtitlePaths[m_pSubStreams.back().p] = file;
                        }
                    }
                    CoTaskMemFree(file);
                }
'@
    'm_ExternalSubstreams.clear();' = 'canopySubtitlePaths.clear(); canopyDvsSubtitlePath.Empty();'
    'if (pSubStreamOld == pSubStream.p) {' = @'
            if (auto node = canopySubtitlePaths.extract(pSubStreamOld); !node.empty()) {
                node.key() = pSubStreamNew;
                canopySubtitlePaths.insert(std::move(node));
            }
'@
}
foreach ($anchor in $paths.Keys) {
    if (!$main.Contains($anchor)) { throw "Missing subtitle registration: $anchor" }
    $main = $main.Replace($anchor, "$anchor`n" + $paths[$anchor])
}
# Only the visible GPUI window owns minimize and restore transitions. Move
# the original pause/resume block intact so resizes of the clipped video
# owner cannot consume the flag. MPC-BE clears it when it opens a new graph.
$start = $main.IndexOf('if (nType == SIZE_MINIMIZED', $main.IndexOf('void CMainFrame::OnSize('))
$end = $main.IndexOf('if (nType == SIZE_RESTORED || nType == SIZE_MINIMIZED', $start)
$pause = $main.Substring($start, $end - $start)
if (!$pause.Contains('s.bPauseMinimizedVideo') -or !$pause.Contains('m_bWasPausedOnMinimizedVideo = false;')) {
    throw 'Missing native minimize handling'
}
$main = $main.Remove($start, $pause.Length)
$main += @"

void CMainFrame::OnPlayerSize(UINT nType)
{
    const auto& s = AfxGetAppSettings();
    $pause
}
"@
# The GPUI flybar reads the same settings. Never create the topmost MFC
# popup or its polling timer, even when a saved profile pins the bar.
$main = $main -replace '(?s)void CMainFrame::CreateFlyBar\(\)\s*\{.*?\r?\n\}', 'void CMainFrame::CreateFlyBar() {}'
if ($main.Contains('m_wndFlyBar.Create(') -or !$main.Contains('void CMainFrame::CreateFlyBar() {}')) { throw 'Unexpected native flybar creation path' }
# Only the GPUI surface owns a taskbar entry. Avoid registering the original
# toolbar or sending progress updates for the clipped video owner.
$main = $main -replace '(?s)HRESULT CMainFrame::CreateThumbnailToolbar\(\)\s*\{.*?\r?\n\}', 'HRESULT CMainFrame::CreateThumbnailToolbar() { return S_FALSE; }'
if ($main.Contains('ThumbBarAddButtons(') -or !$main.Contains('CreateThumbnailToolbar() { return S_FALSE; }')) { throw 'Unexpected native thumbnail toolbar' }
$main = $main.Replace('if (s.fUseSybresync) {', 'if (s.fUseSybresync || m_wndSubresyncBar.canopyEditors) {')
$main = $main.Replace('if (AfxGetAppSettings().fUseSybresync) {', 'if (AfxGetAppSettings().fUseSybresync || m_wndSubresyncBar.canopyEditors) {')
$main = $main -replace '(?m)if \(s\.fLaunchfullscreen && !([^\r\n]+)\) \{\s*ToggleFullscreen\(true, true\);\s*\}', ''
# Keyboard, mouse, remote and WM_COMMAND share this handler. Retain the
# native DVD cycle, which includes an Off step.
$cycleStart = $main.IndexOf('nID -= ID_STREAM_SUB_NEXT;')
if ($cycleStart -lt 0) { throw 'Missing subtitle shortcut handler' }
$cycleEnd = $main.IndexOf('if (GetPlaybackMode() == PM_DVD && m_pDVDI && m_pDVDC)', $cycleStart)
if ($cycleEnd -le $cycleStart -or
    !$main.Substring($cycleStart, $cycleEnd - $cycleStart).Contains('std::vector<Stream> MixSS')) {
    throw 'Unexpected native subtitle shortcut handler'
}
$fileCycle = @'
nID -= ID_STREAM_SUB_NEXT;
    if (GetPlaybackMode() == PM_FILE) {
        extern int canopy_cycle_subtitle(CMainFrame*, bool, CString&, bool&);
        CString name, message;
        bool splitter = false;
        const int result = canopy_cycle_subtitle(this, nID == 0, name, splitter);
        if (result < 0) {
            m_OSD.DisplayMessage(OSD_TOPLEFT, L"Could not switch subtitles.");
        } else if (result > 0) {
            if (splitter && !m_pDVS && m_pCAP) m_pCAP->Invalidate();
            if (splitter && StartsWith(name, L"Subtitle - ")) name = name.Mid(11);
            if (name.IsEmpty()) name = L"Unnamed track";
            message.Format(ResStr(IDS_SUBTITLE_STREAM), name.GetString());
            m_OSD.DisplayMessage(OSD_TOPLEFT, message);
        }
        return;
    }

'@
$main = $main.Remove($cycleStart, $cycleEnd - $cycleStart).Insert($cycleStart, $fileCycle)
# Retain native frame-rate detection, including the filter-pin fallback.
$main = $main -replace '(?s)CGoToDlg dlg\(m_wndSeekBar.GetPos\(\), dur, .*?SeekTo\(dlg.m_time\);', 'extern void canopy_goto(REFERENCE_TIME, REFERENCE_TIME, double); canopy_goto(m_wndSeekBar.GetPos(), dur, atpf > 0 ? 1.0 / atpf : 0);'
if (!$main.Contains('canopy_goto(m_wndSeekBar.GetPos()')) { throw 'Missing native Go To rate detection' }
# A native menu or remote must not unclip the old frame or open a hidden dock bar.
$main = $main -replace '(?s)(void CMainFrame::OnFileOpenDevice\(\).*?ID_FILE_CLOSEMEDIA\);)\s*SetForegroundWindow\(\);\s*ShowWindow\(SW_SHOW\);', '$1'
# Keep OnFileOpenDevice's loaded digital capture and HideNavigation checks.
# Its automatic show must never toggle an already open GPUI Channels window.
$deviceNavigation = 'm_wndNavigationBar\.m_navdlg\.UpdateElementList\(\);\s*ShowControlBarInternal\(&m_wndNavigationBar, !s\.fHideNavigation\);'
if ([regex]::Matches($main, $deviceNavigation).Count -ne 1) { throw 'Unexpected device navigation handler' }
$main = $main -replace $deviceNavigation, 'extern BOOL canopy_queue(UINT); canopy_queue(0x10018);'
$main = $main.Replace('SendMessageW(WM_COMMAND, wc.cmd)', 'canopy_queue(wc.cmd)')
# OnNavigateMenuItem receives command IDs. The stock Up case tests the string resource instead.
$main = $main.Replace('case IDS_AG_DVD_MENU_UP:', 'case ID_NAVIGATE_MENU_UP:')
# Explorer and a second invocation send WM_COPYDATA to the native frame.
# Keep its parser, filters and local playlist rules. Let the GPUI player
# resolve managed sources, and notify it when a native open supersedes one.
$main = $main.Replace('bool fSetForegroundWindow = false;', @'
extern bool canopy_forward_launch();
    if (canopy_forward_launch()) return 0;
    const bool launchFullscreen = (s.nCLSwitches & (CLSW_FULLSCREEN | CLSW_ADD)) == CLSW_FULLSCREEN;
    bool fSetForegroundWindow = false;
'@)
$main = $main -replace 'if \(fSetForegroundWindow && !\(s\.nCLSwitches & CLSW_NOFOCUS\)\) \{\s*SetForegroundWindow\(\);\s*\}', @'
if (fSetForegroundWindow) {
        extern BOOL canopy_queue(UINT);
        canopy_queue(launchFullscreen ? 0x10015 : 0x10003);
        if (!(s.nCLSwitches & CLSW_NOFOCUS)) canopy_queue(0x10008);
    }
'@
if ([regex]::Matches($main, 'if \(canopy_forward_launch\(\)\)').Count -ne 1 -or
    [regex]::Matches($main, 'canopy_queue\(launchFullscreen').Count -ne 1) {
    throw 'Unexpected MPC-BE command line handler'
}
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
foreach ($name in 'save-copy','thumbnails','save-subtitle') {
    $main = & "$PSScriptRoot/overlay-$name.ps1" -Main $main -Original $original -App $app -Root $root
}
$routes = @{
    OnHelpHomepage = 'ID_HELP_HOMEPAGE'
    OnHelpCheckForUpdate = 'ID_HELP_CHECKFORUPDATE'
    OnBossKey = 'ID_BOSS'
    OnViewNavigation = 'ID_VIEW_NAVIGATION'
    OnFileOpenDirectory = 'ID_FILE_OPENDIRECTORY'
    OnFileOpenDVD = 'ID_FILE_OPENDVD'
    OnFileOpenIso = 'ID_FILE_OPENISO'
    OnFileSaveImage = 'ID_FILE_SAVE_IMAGE'
    OnFileSaveThumbnails = 'ID_FILE_SAVE_THUMBNAILS'
    OnMenuAfterPlayback = 'ID_MENU_AFTERPLAYBACK'
    OnMenuFilters = 'ID_MENU_FILTERS'
    OnMenuPlayerShort = 'ID_MENU_PLAYER_SHORT'
    OnMenuPlayerLong = 'ID_MENU_PLAYER_LONG'
    OnMenuNavAudioOptions = 'ID_AUDIO_OPTIONS'
    OnMenuNavSubtitleOptions = 'ID_SUBTITLES_OPTIONS'
    OnMenuNavAudio = 'ID_MENU_AUDIOLANG'
    OnMenuNavSubtitle = 'ID_MENU_SUBTITLELANG'
    OnMenuNavJumpTo = 'ID_MENU_JUMPTO'
    OnFileOpenMedia = 'ID_FILE_OPENFILEURL'
    OnFileOpenQuick = 'ID_FILE_OPENFILE'
    OnFileLoadSubtitle = 'ID_FILE_LOAD_SUBTITLE'
    OnFileLoadAudio = 'ID_FILE_LOAD_AUDIO'
    OnSelectShaders = 'ID_SHADERS_SELECT'
    OnMenuSubtitlesStyle = 'ID_SUBTITLES_STYLES'
    OnTunerScan = 'ID_NAVIGATE_TUNERSCAN'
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
# Preserve indexed disc commands for remote clients without exposing the native owner.
$main = $main -replace '(?s)(void CMainFrame::OnFileOpenCD\(UINT nID\).*?ID_FILE_CLOSEMEDIA\);)\s*SetForegroundWindow\(\);\s*ShowWindow\(SW_SHOW\);', '$1'
$main = $main -replace '(?s)(void CMainFrame::OnFileOpenCD\(UINT nID\).*?m_wndPlaylistBar.Open\(sl, true\);)\s*OpenCurPlaylistItem\(\);', '$1 if (OpenCurPlaylistItem()) canopy_queue(0x10003);'
# The native filter menu contains both filters and individual pins.
# Resolve a pin to its owning filter before translating to a snapshot index.
$main = $main -replace '(?s)void CMainFrame::OnPlayFilters\(UINT nID\)\s*\{.*?\r?\n\}', @'
void CMainFrame::OnPlayFilters(UINT nID)
{
    extern BOOL canopy_queue(UINT);
    const size_t slot = nID - ID_FILTERS_SUBITEM_START;
    if (m_pGB && slot < m_pparray.size()) {
        CComQIPtr<IBaseFilter> target(m_pparray[slot]);
        if (!target) {
            CComQIPtr<IPin> pin(m_pparray[slot]);
            PIN_INFO info{};
            if (pin && SUCCEEDED(pin->QueryPinInfo(&info))) target.Attach(info.pFilter);
        }
        CComPtr<IEnumFilters> enumerator;
        if (target && SUCCEEDED(m_pGB->EnumFilters(&enumerator))) {
            CComPtr<IBaseFilter> filter;
            for (UINT i=0; i<65536 && enumerator->Next(1,&filter,nullptr)==S_OK; ++i) {
                if (filter.IsEqualObject(target)) { canopy_queue(0x20000+i); return; }
                filter.Release();
            }
        }
    }
    canopy_queue(ID_MENU_FILTERS);
}
'@
# The tray menu has its own GPUI window. Only an explicit restore should
# resume a video that was paused when the player was minimized.
$main = $main.Replace('std::size(tnid.szTip), L"MPC-BE"', 'std::size(tnid.szTip), L"MPC-REDUX"')
$main = $main -replace 'Shell_NotifyIconW\(NIM_ADD, &tnid\);\s*m_bTrayIcon = true;', 'm_bTrayIcon = !!Shell_NotifyIconW(NIM_ADD, &tnid);'
# File closure belongs to the graph. Retire the corresponding GPUI stream,
# then apply the requested window action to the visible player.
$main = $main -replace '(else if \(s\.bCloseFileAfterPlayback\) \{\s*ExitFullScreen\(\);\s*SendMessageW\(WM_COMMAND, ID_FILE_CLOSEMEDIA\);)', '$1 canopy_queue(0x10011);'
$main = $main -replace '(else if \(s\.bCloseFileAfterPlaybackAndMinimize\) \{\s*ExitFullScreen\(\);\s*SendMessageW\(WM_COMMAND, ID_FILE_CLOSEMEDIA\);)\s*ShowWindow\(SW_MINIMIZE\);', '$1 canopy_queue(0x10010);'
if (!$main.Contains('canopy_queue(0x10010)') -or !$main.Contains('canopy_queue(0x10011)')) { throw 'Missing close after playback routes' }
$main = $main -replace '(?s)(LRESULT CMainFrame::OnNotifyIcon\(.*?case WM_RBUTTONDOWN: \{).*?break;\s*\}', '$1 extern void canopy_tray_menu(); canopy_tray_menu(); break; }'
$main = $main -replace '(?s)(LRESULT CMainFrame::OnRestore\(WPARAM wParam, LPARAM lParam\))\s*\{.*?\r?\n\}', '$1 { extern BOOL canopy_queue(UINT); canopy_queue(0x10008); return 0; }'
if (!$main.Contains('extern void canopy_tray_menu(); canopy_tray_menu();')) { throw 'Missing native tray menu route' }
# Persisted floating docks must not appear when the hidden frame is restored.
$main = $main.Replace('pBar->LoadState(this);','pBar->ShowWindow(SW_HIDE);')
$main = $main.Replace('pBar->SaveState();','/* GPUI tool windows do not change the legacy dock profile. */')
$main = $main -replace '(void CMainFrame::ShowControlBarInternal\(CControlBar\* pBar, BOOL bShow\)\s*\{)', '$1 if (bShow && dynamic_cast<CPlayerBar*>(pBar)) return;'
$main = $main.Replace('ResStr(IDS_RECENT_FILES_QUESTION)', 'L"Clear the playback history? Your media files will be kept."')
# Retire the last presented frame before potentially blocking graph cleanup.
$main = $main.Replace('CanopyThumbnails::closing(this);', @'
extern void canopy_hide_video(HWND);
    canopy_hide_video(GetSafeHwnd());
    CanopyThumbnails::closing(this); mpc_active_close();
'@)
# Preserve the native preset math. The item after the final preset opens the editor.
$main = $main -replace '(?s)CPnSPresetsDlg dlg;.*?s\.SaveSettings\(\);\s*\}\s*return;\s*\}', 'extern BOOL canopy_queue(UINT); canopy_queue(0x10004); return; } if ((INT_PTR)nID >= s.m_pnspresets.GetCount()) return;'
$main = $main.Replace('#include "MediaTypesDlg.h"', "#include ""BaseGraph.h""`n#include ""active_filters.h""`nvoid canopy_graph_report(IGraphBuilderDeadEnd*);")
$main = $main.Replace('CMediaTypesDlg(pGBDE, GetModalParent()).DoModal();','canopy_graph_report(pGBDE);')
if ([regex]::Matches($main,'canopy_graph_report\(pGBDE\)').Count -ne 3) { throw 'Unrecognized graph error paths' }
$main = $main -replace '(?s)(void CMainFrame::DoTunerScan\(TunerScanData\* pTSD\))\s*\{.*?\r?\n\}', '$1 { extern void canopy_scan(TunerScanData*); canopy_scan(pTSD); }'
$bda = [IO.File]::ReadAllText("$original/FGManagerBDA.cpp")
$bda = $bda.Replace('::SendMessageW(hWnd, WM_TUNER_NEW_CHANNEL, 0, (LPARAM)(LPCWSTR)Channel.ToString());','extern void canopy_tuner_channel(CDVBChannel&); canopy_tuner_channel(Channel);')
Write-OverlayFile 'FGManagerBDA.cpp' $bda
# Do not persist the private HTTP endpoints used by downloads and archives.
$main = $main.Replace('void CMainFrame::OnFavoritesQuickAdd()', "#include ""session_library.inc""`nvoid CMainFrame::OnFavoritesQuickAdd()")
$main = $main.Replace('AddFavorite(true, false);','if (CanopyLibrary::supported(this)) AddFavorite(true, false);')
$main = $main -replace '(?s)if \(bShowDialog\) \{\s*CFavoriteAddDlg dlg.*?\} else \{\s*sesInfo.Title = descList.front\(\);\s*\}', 'if (bShowDialog || descList.empty()) { canopy_queue(ID_FAVORITES_ADD); return; } sesInfo.Title = descList.front();'
$main = $main -replace 'if \(s.bKeepHistory\) \{(\s*// read file position from history)', 'if (s.bKeepHistory && CanopyLibrary::history_allowed(m_SessionInfo.Path)) {$1'
$main = $main -replace '(void CMainFrame::SaveHistory\(\)\s*\{)', '$1 if (!CanopyLibrary::history_allowed(m_SessionInfo.Path)) return;'
# Preserve the selected item when MediaInfo is requested from the backing playlist.
$playlist = [IO.File]::ReadAllText("$original/PlayerPlaylistBar.cpp")
$loadFiles = 'void CPlaylistItem::AutoLoadFiles()'
if (!$playlist.Contains($loadFiles)) { throw 'Subtitle search insertion point missing' }
Write-OverlayFile 'subtitle_search.inc' ([IO.File]::ReadAllText("$root/native/subtitle_search.inc"))
$playlist = $playlist.Replace($loadFiles, '#include "subtitle_search.inc"' + [Environment]::NewLine + $loadFiles)
$playlist = $playlist.Replace('CString sCurrentPath;', 'CString sCurrentPath; UINT canopyItem = 0;')
$playlist = $playlist.Replace('sCurrentPath = pli.m_fi.GetPath();','sCurrentPath = pli.m_fi.GetPath(); canopyItem = pli.m_id;')
$playlist = $playlist -replace '(?s)case M_MEDIAINFO:\s*\{.*?\}\s*break;', 'case M_MEDIAINFO: { extern BOOL canopy_queue(UINT); if (canopyItem < 0x40000000) canopy_queue(0x40000000 | canopyItem); } break;'
$playlist = & "$PSScriptRoot/overlay-save-playlist.ps1" -Playlist $playlist -Original $original -App $app -Root $root
$playlist = & "$PSScriptRoot/overlay-playlist-tabs.ps1" -Playlist $playlist -Original $original -App $app -Root $root
Write-OverlayFile 'PlayerPlaylistBar.cpp' $playlist
# Use MPC-BE's URL, DVD, Blu-ray and path formatting before Win32 mnemonic escaping.
$recentLabel = [regex]::Match($main, '(?s)void CMainFrame::SetupRecentFilesSubMenu\(\).*?(CString str\(session\.Path\);.*?)str\.Replace\(L"&", L"&&"\);')
if (!$recentLabel.Success -or !$recentLabel.Groups[1].Value.Contains('bRecentFilesMenuEllipsis')) { throw 'Missing native Recent files formatter' }
$library = [IO.File]::ReadAllText("$root/native/session_library.inc")
$labelBody = $recentLabel.Groups[1].Value -replace '\b(IsDVDStartFile|IsBDStartFile|IsBDPlsFile)\(', 'owner->$1('
Write-OverlayFile 'session_library.inc' ($library.Replace('/* MPC_RECENT_LABEL */', $labelBody))
# Reuse MPC's checked-state logic for both groups of After playback actions.
$after = [regex]::Match($main, '(?s)void CMainFrame::OnUpdateAfterplayback\(CCmdUI\* pCmdUI\)\s*\{.*?\r?\n\}').Value
if (!$after.Contains('SetMenuRadioCheck(pCmdUI, bChecked);')) { throw 'Missing native playback completion checks' }
$main += "`n" + $after.Replace('void CMainFrame::OnUpdateAfterplayback(CCmdUI* pCmdUI)', 'extern "C" int mpc_after_playback_checked(UINT id)').Replace('pCmdUI->m_nID','id').Replace('SetMenuRadioCheck(pCmdUI, bChecked);','return bChecked;')
# In these routes only Windows shell pickers may still be modal. Throw if
# a source refresh reintroduces an application-owned dialog or message box.
foreach ($name in 'MainFrm.cpp','PlayerPlaylistBar.cpp','PlayerSubresyncBar.cpp','ShaderEditorDlg.cpp','mplayerc.cpp') {
    $body = if ($name -eq 'MainFrm.cpp') { $main } else { [IO.File]::ReadAllText("$app/$name") }
    if ($body -match '(?m)(?<!\bfd)(?<!\bfileSaveDialog)\.DoModal\(|\b(?:CPPageSheet|CComPropertySheet|CDarkPropertySheet|CPlaylistNameDlg|CShaderNewDlg)\s+\w+') {
        throw "Unported dialog in $name near $($Matches[0])"
    }
}
Write-OverlayFile 'MainFrm.cpp' $main
# Keep the original status messages below the GPUI title.
$osd = [IO.File]::ReadAllText("$original/OSD.cpp")
$osd = $osd.Replace('//m_MemDC.BeginPath();','rectMessages.OffsetRect(0, ScaleY(50));')
$osd = $osd.Replace('m_MainWndRect.top + 10, rectMessages.Width()', 'm_MainWndRect.top + 10 + ScaleY(50), rectMessages.Width()')
Write-OverlayFile 'OSD.cpp' $osd
$project = [IO.File]::ReadAllText("$original/mpc-be.vcxproj")
$project = $project.Replace('<ClCompile Include="WindowsUserChoice.cpp" />','')
$project = $project.Replace('<ClCompile Include="AboutDlg.cpp" />','<ClCompile Include="host.cpp" /><ClCompile Include="bridge.cpp" /><ClCompile Include="options.cpp" /><ClCompile Include="AboutDlg.cpp" />')
foreach ($dialog in 'UpdateChecker','PlaylistNameDlg','ShaderNewDlg','AboutDlg','GoToDlg','FavoriteOrganizeDlg','PPageSheet','PPageFileMediaInfo','MediaTypesDlg','TunerScanDlg','ShaderCombineDlg','PnSPresetsDlg','FavoriteAddDlg','HistoryDlg','PPageFileInfoSheet','CmdLineHelpDlg','SaveTaskDlg','SaveFFmpegDialog','ThumbsTaskDlg','SaveImageDialog','SaveTextFileDialog','OpenDlg') {
    $project = $project.Replace('<ClCompile Include="' + $dialog + '.cpp" />','')
}
$entries = ($catalog + $adapters | ForEach-Object { '<ClCompile Include="' + $_ + '" />' }) -join ''
$project = $project.Replace('<ClCompile Include="host.cpp" />', $entries + '<ClCompile Include="host.cpp" />')
$lib = "$root/target/x86_64-pc-windows-msvc/release/canopy.lib"
$libs = (Get-Content "$root/.cache/rust-libs.txt" -Raw).Trim()
# The MFC application owns the manifest and statically links the CRT.
$libs = ($libs.Split(';') | Where-Object { $_ -ne 'gpui.lib' -and $_ -notlike '/defaultlib:*' }) -join ';'
$project = $project.Replace('<AdditionalDependencies>libgcc.a;',"<AdditionalDependencies>$lib;$libs;libgcc.a;")
Write-OverlayFile 'mpc-be.vcxproj' $project

