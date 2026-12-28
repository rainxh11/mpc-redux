$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$native = Join-Path $root '.cache/native/MPC-BE-1.9.3'
$lib = Join-Path $native '_bin/lib/Release_x64'
$dev = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat'
if (!(Test-Path "$lib/Subtitles.lib")) { throw "Built native subtitle library missing: $lib/Subtitles.lib" }
if (!(Test-Path $dev)) { throw "MSVC environment missing: $dev" }
$out = Join-Path $root '.cache/vobsub-test'
New-Item -ItemType Directory -Force -Path $out | Out-Null
$options = [IO.File]::ReadAllText("$root/native/options.cpp")
$start = $options.IndexOf('template<class Invalidate>')
$end = $options.IndexOf('struct Choice', $start)
if ($start -lt 0 -or $end -le $start) { throw 'Forced subtitle helper anchors changed' }
[IO.File]::WriteAllText((Join-Path $out 'forced_subtitles_fixture.inc'), $options.Substring($start, $end - $start))
Push-Location $root
try {
    $compile = 'cl.exe /nologo /std:c++17 /EHsc /MT /DUNICODE /D_UNICODE /DNDEBUG /DNOMINMAX /D_HAS_STD_BYTE=0 /I"{0}\..\vctools\atlmfc\include" /I"{0}\include" /I"{0}\src" /I"{1}" tests\vobsub.cpp /Fo"{1}\vobsub.obj" /Fe"{1}\vobsub.exe" /link /LIBPATH:"{0}\..\vctools\atlmfc\lib\x64" /LIBPATH:"{2}" Subtitles.lib SubPic.lib DSUtil.lib BaseClasses.lib zlib.lib' -f $native,$out,$lib
    $rust = Join-Path $root 'target/x86_64-pc-windows-msvc/release/canopy.lib'
    $compile += ' "' + $rust + '" ' + ((Get-Content .cache/rust-libs.txt -Raw).Trim().Split(';') -ne 'gpui.lib' -join ' ')
    & cmd.exe /d /c ('call "{0}" -arch=amd64 -host_arch=amd64 >nul && {1}' -f $dev,$compile)
    if ($LASTEXITCODE) { throw 'VobSub fixture failed to compile or link' }
    & "$out/vobsub.exe" $out
    if ($LASTEXITCODE) { throw 'VobSub fixture failed' }
    $rar = Get-Command rar.exe -ErrorAction SilentlyContinue
    if (!$rar) { Write-Warning 'Skipping packed VobSub fixture because rar.exe is unavailable.'; return }
    $packed = Join-Path $out 'packed.part2.rar'
    if (Test-Path -LiteralPath $packed) { Remove-Item -LiteralPath $packed }
    Copy-Item -LiteralPath "$out/sample.idx" -Destination "$out/packed.part2.idx"
    & $rar.Source a -idq -ep $packed "$out/sample.sub"
    if ($LASTEXITCODE) { throw 'Could not create the packed VobSub fixture' }
    & "$out/vobsub.exe" $out packed
    if ($LASTEXITCODE) { throw 'Packed VobSub check failed' }
    $previous = $env:MPC_TEST_VOBSUB
    try {
        $env:MPC_TEST_VOBSUB = $out
        foreach ($test in 'private_multifile_subtitles_download_during_playback', 'private_subtitles_after_completed_video') {
            cargo test --locked -p mpc-stream --lib "torrent::$test" -- --exact --nocapture
            if ($LASTEXITCODE) { throw "Torrent companion loading failed in $test" }
        }
    } finally { $env:MPC_TEST_VOBSUB = $previous }
} finally { Pop-Location }
