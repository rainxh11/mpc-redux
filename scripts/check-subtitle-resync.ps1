$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$bridge = [IO.File]::ReadAllText("$root/native/resync.cpp")
$ready = $bridge.IndexOf('    static bool ready(')
$list = $bridge.IndexOf('    static uint64_t list(', $ready)
if ($ready -lt 0 -or $list -le $ready) { throw 'Cue provider validation anchors changed' }
$start = $bridge.IndexOf('    static bool number(')
$end = $bridge.IndexOf("`n};", $start)
if ($start -lt 0 -or $end -le $start) { throw 'Cue editing anchors changed' }
$native = [IO.File]::ReadAllText("$root/MPC-BE-1.9.3/src/apps/mplayerc/PlayerSubresyncBar.cpp")
$overlay = & "$PSScriptRoot/overlay-resync.ps1" -Bar $native
$set = $overlay.IndexOf('void CPlayerSubresyncBar::SetSubtitle(')
$reload = $overlay.IndexOf('void CPlayerSubresyncBar::ReloadSubtitle()', $set)
if ($set -lt 0 -or $reload -le $set) { throw 'Native stream selection anchors changed' }
$vob = [IO.File]::ReadAllText("$root/MPC-BE-1.9.3/src/Subtitles/VobSubFile.cpp")
$first = $vob.IndexOf('STDMETHODIMP_(int) CVobSubFile::GetStream()')
$last = $vob.IndexOf('STDMETHODIMP CVobSubFile::Reload()', $first)
if ($first -lt 0 -or $last -le $first) { throw 'VobSub language selection anchors changed' }
$nativeStart = $native.IndexOf('void CPlayerSubresyncBar::GetCheck(')
$nativeEnd = $native.IndexOf('void CPlayerSubresyncBar::FormatTime(', $nativeStart)
if ($nativeStart -lt 0 -or $nativeEnd -le $nativeStart) { throw 'Native timing anchors changed' }
$previewStart = $overlay.IndexOf('void CPlayerSubresyncBar::UpdatePreview()')
$previewEnd = $overlay.IndexOf('void CPlayerSubresyncBar::UpdateStrings()', $previewStart)
if ($previewStart -lt 0 -or $previewEnd -le $previewStart) { throw 'Native preview anchors changed' }
$cache = Join-Path $root '.cache'
New-Item -ItemType Directory -Force -Path $cache | Out-Null
[IO.File]::WriteAllText((Join-Path $cache 'subtitle_resync_fixture.inc'),
    $bridge.Substring($ready, $list - $ready) + $bridge.Substring($start, $end - $start))
[IO.File]::WriteAllText((Join-Path $cache 'subtitle_provider_fixture.inc'), $overlay.Substring($set, $reload - $set))
[IO.File]::WriteAllText((Join-Path $cache 'subtitle_vobsub_fixture.inc'), $vob.Substring($first, $last - $first))
[IO.File]::WriteAllText((Join-Path $cache 'subtitle_timing_fixture.inc'), $native.Substring($nativeStart, $nativeEnd - $nativeStart))
$preview = $overlay.Substring($previewStart, $previewEnd - $previewStart).Replace('CPlayerSubresyncBar::UpdatePreview()', 'CPlayerSubresyncBar::RealUpdatePreview()')
[IO.File]::WriteAllText((Join-Path $cache 'subtitle_preview_fixture.inc'), $preview)
$dev = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat'
Push-Location $root
try {
    $compile = 'cl.exe /nologo /std:c++20 /EHsc /MT /DUNICODE /D_UNICODE /I.cache tests\subtitle_resync.cpp /Fo.cache\subtitle_resync.obj /Fe.cache\subtitle_resync.exe'
    & cmd.exe /d /c ('call "{0}" -arch=amd64 -host_arch=amd64 >nul && {1}' -f $dev,$compile)
    if ($LASTEXITCODE) { throw 'Subtitle resync fixture failed to compile' }
    & .\.cache\subtitle_resync.exe
    if ($LASTEXITCODE) { throw 'Subtitle resync fixture failed' }
} finally { Pop-Location }
