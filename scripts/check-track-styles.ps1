$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$cache = Join-Path $root '.cache'
New-Item -ItemType Directory -Force -Path $cache | Out-Null
$header = [IO.File]::ReadAllText("$root/MPC-BE-1.9.3/src/Subtitles/STS.h")
$first = $header.IndexOf('class STSStyle')
$last = $header.IndexOf('class CSTSStyleMap', $first)
if ($first -lt 0 -or $last -le $first) { throw 'STSStyle declaration anchors changed' }
$decl = $header.Substring($first, $last - $first)
$font = $decl.IndexOf("`tSTSStyle& operator =")
if ($font -lt 0) { throw 'STSStyle declaration end anchor changed' }
$decl = $decl.Substring(0, $font) + "};`n"
$source = [IO.File]::ReadAllText("$root/MPC-BE-1.9.3/src/Subtitles/STS.cpp")
$first = $source.IndexOf('STSStyle::STSStyle()')
$last = $source.IndexOf('STSStyle& STSStyle::operator =', $first)
if ($first -lt 0 -or $last -le $first) { throw 'STSStyle implementation anchors changed' }
[IO.File]::WriteAllText((Join-Path $cache 'track_styles_model.inc'), $decl + $source.Substring($first, $last - $first))
$bridge = [IO.File]::ReadAllText("$root/native/track_styles.cpp")
$bridge = [regex]::Replace($bridge, '(?m)^#include "[^"]+"\s*\r?\n', '')
[IO.File]::WriteAllText((Join-Path $cache 'track_styles_bridge.inc'), $bridge)
$dev = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat'
Push-Location $root
try {
    $compile = 'cl.exe /nologo /std:c++20 /EHsc /MT /DUNICODE /D_UNICODE /I.cache tests\track_styles.cpp /Fo.cache\track_styles.obj /Fe.cache\track_styles.exe'
    & cmd.exe /d /c ('call "{0}" -arch=amd64 -host_arch=amd64 >nul && {1}' -f $dev,$compile)
    if ($LASTEXITCODE) { throw 'Track styles fixture failed to compile' }
    & .\.cache\track_styles.exe
    if ($LASTEXITCODE) { throw 'Track styles fixture failed' }
} finally { Pop-Location }
