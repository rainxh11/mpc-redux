$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$bridge = [IO.File]::ReadAllText("$root/native/bridge.cpp")
$start = $bridge.IndexOf('    static int external_languages(')
$end = $bridge.IndexOf('    static int open(', $start)
if ($start -lt 0 -or $end -le $start) { throw 'Subtitle collector anchors changed' }
$native = [IO.File]::ReadAllText("$root/MPC-BE-1.9.3/src/apps/mplayerc/MainFrm.cpp")
$nativeStart = $native.IndexOf('int CMainFrame::GetSubtitleTrackIdx()')
$nativeEnd = $native.IndexOf('REFERENCE_TIME CMainFrame::GetPos()', $nativeStart)
if ($nativeStart -lt 0 -or $nativeEnd -le $nativeStart) { throw 'Native subtitle getter anchors changed' }
$cache = Join-Path $root '.cache'
New-Item -ItemType Directory -Force -Path $cache | Out-Null
[IO.File]::WriteAllText((Join-Path $cache 'subtitle_collector_fixture.inc'), $bridge.Substring($start, $end - $start))
[IO.File]::WriteAllText((Join-Path $cache 'subtitle_getter_fixture.inc'), $native.Substring($nativeStart, $nativeEnd - $nativeStart))
$dev = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat'
Push-Location $root
try {
    $compile = 'cl.exe /nologo /std:c++20 /EHsc /MT /DUNICODE /D_UNICODE /I.cache tests\subtitle_tracks.cpp /Fo.cache\subtitle_tracks.obj /Fe.cache\subtitle_tracks.exe'
    & cmd.exe /d /c ('call "{0}" -arch=amd64 -host_arch=amd64 >nul && {1}' -f $dev,$compile)
    if ($LASTEXITCODE) { throw 'Subtitle fixture failed to compile' }
    & .\.cache\subtitle_tracks.exe
    if ($LASTEXITCODE) { throw 'Subtitle fixture failed' }
} finally { Pop-Location }
