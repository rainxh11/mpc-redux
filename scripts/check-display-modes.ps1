$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$native = [IO.File]::ReadAllText("$root/MPC-BE-1.9.3/src/apps/mplayerc/MainFrm.cpp").Replace("`r`n", "`n")
$native = & "$PSScriptRoot/overlay-display.ps1" -Main $native
$auto = $native.IndexOf('void CMainFrame::AutoChangeMonitorMode()')
$autoEnd = $native.IndexOf('bool CMainFrame::GetCurDispMode(', $auto)
if ($autoEnd -le $auto) { throw 'Missing native rate selection' }
$rules = $native.IndexOf('auto it = std::find_if(s.fullScreenModes.res.cbegin()', $auto)
$rulesEnd = $native.IndexOf("`n`t}`n}`n`nbool CMainFrame::GetCurDispMode", $rules)
$set = $native.IndexOf('void CMainFrame::SetDispMode(')
$setEnd = $native.IndexOf('void CMainFrame::MoveVideoWindow(', $set)
if ($auto -lt 0 -or $rules -le $auto -or $rulesEnd -le $rules -or $set -lt 0 -or $setEnd -le $set) {
    throw 'Native display mode anchors changed'
}
$cache = Join-Path $root '.cache'
New-Item -ItemType Directory -Force -Path $cache | Out-Null
$selection = "void CMainFrame::SelectRule(const CAppSettings& s, const CString& strFullScreenMonitor, const CString& strFullScreenMonitorID, double dFPS) {`n" + $native.Substring($rules, $rulesEnd - $rules) + "`n}`n"
[IO.File]::WriteAllText((Join-Path $cache 'display_mode_selection_fixture.inc'), $selection)
[IO.File]::WriteAllText((Join-Path $cache 'display_mode_set_fixture.inc'), $native.Substring($auto, $autoEnd - $auto) + $native.Substring($set, $setEnd - $set))
$hostCode = [IO.File]::ReadAllText("$root/native/host.cpp")
$begin = $hostCode.IndexOf('extern "C" void mpc_align(')
$end = $hostCode.IndexOf("`n}", $begin)
if ($begin -lt 0 -or $end -le $begin) { throw 'Missing GPUI alignment function' }
[IO.File]::WriteAllText((Join-Path $cache 'display_mode_align_fixture.inc'), $hostCode.Substring($begin, $end - $begin + 2))
$dev = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat'
Push-Location $root
try {
    $compile = 'cl.exe /nologo /std:c++20 /EHsc /MT /DUNICODE /D_UNICODE /I.cache tests\display_modes.cpp /Fo.cache\display_modes.obj /Fe.cache\display_modes.exe'
    & cmd.exe /d /c ('call "{0}" -arch=amd64 -host_arch=amd64 >nul && {1}' -f $dev,$compile)
    if ($LASTEXITCODE) { throw 'Display mode fixture failed to compile' }
    & .\.cache\display_modes.exe
    if ($LASTEXITCODE) { throw 'Display mode fixture failed' }
} finally { Pop-Location }
