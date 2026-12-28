$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$native = Join-Path $root '.cache/native/MPC-BE-1.9.3'
$lib = Join-Path $native '_bin/lib/Release_x64'
$dev = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat'
if (!(Test-Path "$lib/Subtitles.lib")) { throw "Built native subtitle library missing: $lib/Subtitles.lib" }
if (!(Test-Path $dev)) { throw "MSVC environment missing: $dev" }
$out = Join-Path $root '.cache/subtitle-export-test'
New-Item -ItemType Directory -Force -Path $out | Out-Null
Push-Location $root
try {
    $compile = 'cl.exe /nologo /std:c++17 /EHsc /MT /DUNICODE /D_UNICODE /DNDEBUG /DNOMINMAX /D_HAS_STD_BYTE=0 /I"{0}\..\vctools\atlmfc\include" /I"{0}\include" /I"{0}\src" tests\subtitle_export.cpp /Fo"{1}\subtitle_export.obj" /Fe"{1}\subtitle_export.exe" /link /LIBPATH:"{0}\..\vctools\atlmfc\lib\x64" /LIBPATH:"{2}" Subtitles.lib DSUtil.lib BaseClasses.lib zlib.lib' -f $native,$out,$lib
    & cmd.exe /d /c ('call "{0}" -arch=amd64 -host_arch=amd64 >nul && {1}' -f $dev,$compile)
    if ($LASTEXITCODE) { throw 'Subtitle export fixture failed to compile or link' }
    & "$out/subtitle_export.exe" $out
    if ($LASTEXITCODE) { throw 'Subtitle export fixture failed' }
} finally { Pop-Location }
