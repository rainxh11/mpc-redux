param([Parameter(Mandatory)][string]$Source)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$original = Join-Path $root 'MPC-BE-1.9.3/src/apps/mplayerc'
$app = Join-Path $Source 'src/apps/mplayerc'
if ((Resolve-Path $app).Path -eq (Resolve-Path $original).Path) { throw 'Build in a copy of the upstream archive.' }
function Write-OverlayFile($name, $value) {
    $path = Join-Path $app $name
    if (!(Test-Path $path) -or [IO.File]::ReadAllText($path) -cne $value) {
        [IO.File]::WriteAllText($path, $value, [Text.UTF8Encoding]::new($false))
    }
}
& "$PSScriptRoot/identity.ps1" -Root $root -App $app -Original $original
foreach ($name in 'host.cpp','bridge.h','bridge.cpp','options.h','options.cpp') {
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
$header = [IO.File]::ReadAllText("$original/MainFrm.h")
Write-OverlayFile 'MainFrm.h' ($header -replace '(class CMainFrame : [^\r\n]+\s*\{)', '$1 friend struct CanopyBridge;')
$header = [IO.File]::ReadAllText("$original/mplayerc.h")
Write-OverlayFile 'mplayerc.h' ($header.Replace('virtual BOOL InitInstance();','virtual BOOL InitInstance(); virtual int Run() override;'))
$cpp = [IO.File]::ReadAllText("$original/mplayerc.cpp")
$cpp = $cpp -replace '(?m)^\s*\{ID_LANGUAGE_(?!ENGLISH).+?,\s*$',''
$cpp = $cpp -replace 'pFrame->ShowWindow\(.+?;','pFrame->ShowWindow(SW_HIDE);'
$cpp = $cpp.Replace('pFrame->SetDefaultFullscreenState();','').Replace('SendCommandLine(m_pMainWnd->m_hWnd);','').Replace('pFrame->SetFocus();','')
$cpp = $cpp.Replace('m_pWnd->SendMessageW(WM_COMMAND, wc.cmd);','canopy_queue(wc.cmd);')
$cpp = $cpp.Replace('void CRemoteCtrlClient::ExecuteCommand(', "BOOL canopy_queue(UINT);`nvoid CRemoteCtrlClient::ExecuteCommand(")
$cpp = $cpp.Replace('ShutDown(2);', "m_nStatus = DISCONNECTED;`n    ShutDown(2);")
Write-OverlayFile 'mplayerc.cpp' $cpp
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
$main = $main -replace '(?m)if \(s\.fLaunchfullscreen && !([^\r\n]+)\) \{\s*ToggleFullscreen\(true, true\);\s*\}', ''
$main = $main.Replace('SendMessageW(WM_COMMAND, wc.cmd)', 'canopy_queue(wc.cmd)')
$main = $main.Replace('LRESULT CMainFrame::OnAppCommand(', "BOOL canopy_queue(UINT);`nLRESULT CMainFrame::OnAppCommand(")
Write-OverlayFile 'MainFrm.cpp' $main
# Keep the original status messages below the GPUI title.
$osd = [IO.File]::ReadAllText("$original/OSD.cpp")
$osd = $osd.Replace('//m_MemDC.BeginPath();','rectMessages.OffsetRect(0, ScaleY(50));')
$osd = $osd.Replace('m_MainWndRect.top + 10, rectMessages.Width()', 'm_MainWndRect.top + 10 + ScaleY(50), rectMessages.Width()')
Write-OverlayFile 'OSD.cpp' $osd
$project = [IO.File]::ReadAllText("$original/mpc-be.vcxproj")
$project = $project.Replace('<ClCompile Include="AboutDlg.cpp" />','<ClCompile Include="host.cpp" /><ClCompile Include="bridge.cpp" /><ClCompile Include="options.cpp" /><ClCompile Include="AboutDlg.cpp" />')
$lib = "$root/target/x86_64-pc-windows-msvc/release/canopy.lib"
$libs = (Get-Content "$root/.cache/rust-libs.txt" -Raw).Trim()
# The MFC application owns the manifest and statically links the CRT.
$libs = ($libs.Split(';') | Where-Object { $_ -ne 'gpui.lib' -and $_ -notlike '/defaultlib:*' }) -join ';'
$project = $project.Replace('<AdditionalDependencies>libgcc.a;',"<AdditionalDependencies>$lib;$libs;libgcc.a;")
Write-OverlayFile 'mpc-be.vcxproj' $project

