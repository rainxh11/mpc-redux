$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$overlay = [IO.File]::ReadAllText("$root/scripts/overlay.ps1")
if (!$overlay.Contains("'m_ExternalSubstreams.clear();' = 'canopySubtitlePaths.clear(); canopyDvsSubtitlePath.Empty();'")) {
    throw 'DVS origin is not cleared with graph subtitle state'
}
$bridge = [IO.File]::ReadAllText("$root/native/bridge.cpp")
$trackStart = $bridge.IndexOf('    struct Track {')
$trackEnd = $bridge.IndexOf('    static CMainFrame* frame(', $trackStart)
if ($trackStart -lt 0 -or $trackEnd -le $trackStart) { throw 'Subtitle track structure anchors changed' }
$start = $bridge.IndexOf('    static int external_languages(')
$end = $bridge.IndexOf('    static int open(', $start)
if ($start -lt 0 -or $end -le $start) { throw 'Subtitle collector anchors changed' }
$native = [IO.File]::ReadAllText("$root/MPC-BE-1.9.3/src/apps/mplayerc/MainFrm.cpp")
$nativeStart = $native.IndexOf('int CMainFrame::GetSubtitleTrackIdx()')
$nativeEnd = $native.IndexOf('REFERENCE_TIME CMainFrame::GetPos()', $nativeStart)
if ($nativeStart -lt 0 -or $nativeEnd -le $nativeStart) { throw 'Native subtitle getter anchors changed' }
$cache = Join-Path $root '.cache'
New-Item -ItemType Directory -Force -Path $cache | Out-Null
[IO.File]::WriteAllText((Join-Path $cache 'subtitle_track_fixture.inc'), $bridge.Substring($trackStart, $trackEnd - $trackStart))
[IO.File]::WriteAllText((Join-Path $cache 'subtitle_collector_fixture.inc'), $bridge.Substring($start, $end - $start))
[IO.File]::WriteAllText((Join-Path $cache 'subtitle_getter_fixture.inc'), $native.Substring($nativeStart, $nativeEnd - $nativeStart))
$oracleFunction = $native.IndexOf('void CMainFrame::SelectSubtilesAMStream(')
$oracleStart = $native.IndexOf('if (GetPlaybackMode() == PM_FILE && m_pDVS)', $oracleFunction)
$oracleEnd = $native.IndexOf('if ((GetPlaybackMode() == PM_FILE ||', $oracleStart)
if ($oracleFunction -lt 0 -or $oracleStart -lt 0 -or $oracleEnd -le $oracleStart) { throw 'Native DVS selector anchors changed' }
[IO.File]::WriteAllText((Join-Path $cache 'subtitle_dvs_native_fixture.inc'), $native.Substring($oracleStart, $oracleEnd - $oracleStart))
# Compare the actual MPC-BE file shortcut's mixed-stream ordering with
# the production bridge, stopping before the native renderer side effects.
$cycle = $native.IndexOf('void CMainFrame::OnStreamSub(UINT nID)')
$dvsCycleStart = $native.IndexOf('int subcount = GetStreamCount(2);', $cycle)
$dvsChoice = $native.IndexOf('iSelected = (iSelected + (nID == 0 ? 1 : subcount - 1)) % subcount;', $dvsCycleStart)
if ($cycle -lt 0 -or $dvsCycleStart -le $cycle -or $dvsChoice -le $dvsCycleStart) { throw 'Missing native DVS cycle algorithm' }
$dvsAlgorithm = $native.Substring($dvsCycleStart, $dvsChoice - $dvsCycleStart + 'iSelected = (iSelected + (nID == 0 ? 1 : subcount - 1)) % subcount;'.Length)
[IO.File]::WriteAllText((Join-Path $cache 'subtitle_dvs_cycle_native_fixture.inc'), $dvsAlgorithm)
$mix = $native.IndexOf('int splcnt', $cycle)
$choice = $native.IndexOf('int nNewStream2 = MixSS[', $mix)
$stop = $native.IndexOf(';', $choice)
if ($cycle -lt 0 -or $mix -le $cycle -or $choice -le $mix -or $stop -le $choice) { throw 'Missing native cycle algorithm' }
$algorithm = $native.Substring($mix, $stop - $mix + 1)
$algorithm = $algorithm.Replace('CComQIPtr<IBaseFilter> pBF = pSS.p;', 'const auto& pBF = m_pMainSourceFilter;')
$algorithm = $algorithm.Replace('CComPtr<ISubStream>', 'ISubStream*').Replace('return;', 'return -1;')
$header = [IO.File]::ReadAllText("$root/MPC-BE-1.9.3/src/apps/mplayerc/MainFrm.h")
$stream = [regex]::Match($header, '(?s)struct Stream \{.*?\};').Value
if (!$stream.Contains('int  Num') -or !$algorithm.Contains('ss.Num++')) { throw 'Native stream ordering changed' }
[IO.File]::WriteAllText((Join-Path $cache 'subtitle_cycle_native_fixture.inc'), $stream + [Environment]::NewLine + $algorithm)
$selectStart = $bridge.IndexOf('    static bool switch_splitter(')
$selectEnd = $bridge.IndexOf('    static int load_sub(', $selectStart)
if ($selectStart -lt 0 -or $selectEnd -le $selectStart) { throw 'Subtitle selector anchors changed' }
[IO.File]::WriteAllText((Join-Path $cache 'subtitle_selector_fixture.inc'), $bridge.Substring($selectStart, $selectEnd - $selectStart))
$attachEnd = $bridge.IndexOf('    static int delay(', $selectEnd)
if ($attachEnd -le $selectEnd) { throw 'Subtitle attachment anchors changed' }
[IO.File]::WriteAllText((Join-Path $cache 'subtitle_attachment_fixture.inc'), $bridge.Substring($selectEnd, $attachEnd - $selectEnd))
$mksStart = $overlay.IndexOf('                if (CComQIPtr<IFileSourceFilter> source = pBF)')
$mksEnd = $overlay.IndexOf("'@", $mksStart)
if ($mksStart -lt 0 -or $mksEnd -le $mksStart) { throw 'MKS source check anchors changed' }
[IO.File]::WriteAllText((Join-Path $cache 'subtitle_mks_fixture.inc'), $overlay.Substring($mksStart, $mksEnd - $mksStart))
$selectWrapperStart = $bridge.IndexOf('int32_t mpc_select_subtitle_track(')
$selectWrapperEnd = $bridge.IndexOf('int32_t mpc_load_subtitle(', $selectWrapperStart)
if ($selectWrapperStart -lt 0 -or $selectWrapperEnd -le $selectWrapperStart) { throw 'Subtitle selection wrapper anchors changed' }
[IO.File]::WriteAllText((Join-Path $cache 'subtitle_selection_wrappers_fixture.inc'), $bridge.Substring($selectWrapperStart, $selectWrapperEnd - $selectWrapperStart))
$wrapperStart = $bridge.IndexOf('int32_t mpc_load_subtitle(')
$wrapperEnd = $bridge.IndexOf('int32_t mpc_set_subtitle_delay(', $wrapperStart)
if ($wrapperStart -lt 0 -or $wrapperEnd -le $wrapperStart) { throw 'Subtitle load wrapper anchors changed' }
[IO.File]::WriteAllText((Join-Path $cache 'subtitle_load_wrapper_fixture.inc'), $bridge.Substring($wrapperStart, $wrapperEnd - $wrapperStart))
$dev = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat'
Push-Location $root
try {
    $compile = 'cl.exe /nologo /std:c++17 /EHsc /MT /DUNICODE /D_UNICODE /I.cache tests\subtitle_tracks.cpp /Fo.cache\subtitle_tracks.obj /Fe.cache\subtitle_tracks.exe'
    & cmd.exe /d /c ('call "{0}" -arch=amd64 -host_arch=amd64 >nul && {1}' -f $dev,$compile)
    if ($LASTEXITCODE) { throw 'Subtitle fixture failed to compile' }
    & .\.cache\subtitle_tracks.exe
    if ($LASTEXITCODE) { throw 'Subtitle fixture failed' }
    $atl = Join-Path $root '.cache/native/vctools/atlmfc'
    $compile = 'cl.exe /nologo /std:c++17 /utf-8 /EHsc /MT /DUNICODE /D_UNICODE /I.cache /I"{0}\include" tests\subtitle_attachment.cpp /Fo.cache\subtitle_attachment.obj /Fe.cache\subtitle_attachment.exe /link /LIBPATH:"{0}\lib\x64"' -f $atl
    & cmd.exe /d /c ('call "{0}" -arch=amd64 -host_arch=amd64 >nul && {1}' -f $dev,$compile)
    if ($LASTEXITCODE) { throw 'Subtitle attachment fixture failed to compile' }
    & .\.cache\subtitle_attachment.exe
    if ($LASTEXITCODE) { throw 'Subtitle attachment fixture failed' }
} finally { Pop-Location }
