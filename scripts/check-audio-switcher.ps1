$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$native = Join-Path $root '.cache/native/MPC-BE-1.9.3'
$lib = Join-Path $native '_bin/lib/Release_x64'
$dev = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat'
if (!(Test-Path "$lib/AudioSwitcher.lib")) { throw "Built native audio library missing: $lib/AudioSwitcher.lib" }
if (!(Test-Path $dev)) { throw "MSVC environment missing: $dev" }
$out = Join-Path $root '.cache/audio-switcher-test'
New-Item -ItemType Directory -Force -Path $out | Out-Null
$paths = foreach ($dir in 'original', '外部') {
    $folder = New-Item -ItemType Directory -Force -Path "$out/$dir"
    $path = Join-Path $folder.FullName 'shared audio.wav'
    & ffmpeg -v error -y -f lavfi -i anullsrc=r=48000:cl=stereo -t 1 -c:a pcm_s16le $path
    if ($LASTEXITCODE) { throw 'Could not generate WAV fixture' }
    $path
}
Push-Location $root
try {
    $compile = 'cl.exe /nologo /std:c++17 /EHsc /MT /DUNICODE /D_UNICODE /DNDEBUG /D_WIN32_WINNT=0x0A00 /DNOMINMAX /D_HAS_STD_BYTE=0 /I"{0}\..\vctools\atlmfc\include" /I"{0}\include" /I"{0}\src" /I"{0}\src\ExtLib\ffmpeg" tests\audio_switcher.cpp /Fo"{1}\audio_switcher.obj" /Fe"{1}\audio_switcher.exe" /link /LTCG /LIBPATH:"{0}\..\vctools\atlmfc\lib\x64" /LIBPATH:"{2}" AudioSwitcher.lib AudioTools.lib DSUtil.lib BaseClasses.lib ffmpeg.lib libsoxr.lib zlib.lib strmiids.lib shlwapi.lib ole32.lib winmm.lib dxguid.lib /LIBPATH:"{0}\..\msys\mingw\mpcbe_libs\lib64" libucrt.lib libgcc.a libmingwex.a' -f $native,$out,$lib
    & cmd.exe /d /c ('call "{0}" -arch=amd64 -host_arch=amd64 >nul && {1}' -f $dev,$compile)
    if ($LASTEXITCODE) { throw 'Audio switcher fixture failed to compile or link' }
    & "$out/audio_switcher.exe" @paths
    if ($LASTEXITCODE) { throw 'Audio switcher fixture failed' }
} finally {
    Pop-Location
}
