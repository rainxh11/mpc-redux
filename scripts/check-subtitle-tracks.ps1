$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$overlay = [IO.File]::ReadAllText("$root/scripts/overlay.ps1")
if (!$overlay.Contains("'m_ExternalSubstreams.clear();' = 'canopySubtitlePaths.clear(); canopyDvsSubtitlePath.Empty();'")) {
    throw 'DVS origin is not cleared with graph subtitle state'
}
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
$mksStart = $overlay.IndexOf('                if (CComQIPtr<IFileSourceFilter> source = pBF)')
$mksEnd = $overlay.IndexOf("'@", $mksStart)
if ($mksStart -lt 0 -or $mksEnd -le $mksStart) { throw 'MKS source check anchors changed' }
[IO.File]::WriteAllText((Join-Path $cache 'subtitle_mks_fixture.inc'), $overlay.Substring($mksStart, $mksEnd - $mksStart))
$wrapperStart = $bridge.IndexOf('int32_t mpc_load_subtitle(')
$wrapperEnd = $bridge.IndexOf('int32_t mpc_set_subtitle_delay(', $wrapperStart)
if ($wrapperStart -lt 0 -or $wrapperEnd -le $wrapperStart) { throw 'Subtitle load wrapper anchors changed' }
[IO.File]::WriteAllText((Join-Path $cache 'subtitle_load_wrapper_fixture.inc'), $bridge.Substring($wrapperStart, $wrapperEnd - $wrapperStart))
$dev = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat'
Push-Location $root
try {
    $compile = 'cl.exe /nologo /std:c++20 /EHsc /MT /DUNICODE /D_UNICODE /I.cache tests\subtitle_tracks.cpp /Fo.cache\subtitle_tracks.obj /Fe.cache\subtitle_tracks.exe'
    & cmd.exe /d /c ('call "{0}" -arch=amd64 -host_arch=amd64 >nul && {1}' -f $dev,$compile)
    if ($LASTEXITCODE) { throw 'Subtitle fixture failed to compile' }
    & .\.cache\subtitle_tracks.exe
    if ($LASTEXITCODE) { throw 'Subtitle fixture failed' }
} finally { Pop-Location }
