# Exercise the production audio load wrapper with an in-memory DirectShow graph.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dev = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat'
$atl = Join-Path $root '.cache/native/vctools/atlmfc'
if (!(Test-Path -LiteralPath "$atl/include/atlstr.h")) {
    throw 'Missing ATL headers. Prepare the native dependencies with scripts/native-build.ps1 -PrepareOnly.'
}

function Get-FixtureBlock([string]$source, [string]$first, [string]$after) {
    $start = $source.IndexOf($first)
    if ($start -lt 0) { throw "Missing fixture anchor $first" }
    $end = $source.IndexOf($after, $start)
    if ($end -le $start) { throw "Missing fixture anchor $after" }
    return $source.Substring($start, $end - $start)
}
$bridge = [IO.File]::ReadAllText("$root/native/bridge.cpp")
$header = [IO.File]::ReadAllText("$root/native/bridge.h")
$load = Get-FixtureBlock $bridge '    static bool activate_audio(' '    static int video_framing('
$wrapper = Get-FixtureBlock $bridge 'void mpc_load_audio(' 'double mpc_playback_menu('
$graph = [IO.File]::ReadAllText("$root/MPC-BE-1.9.3/src/apps/mplayerc/BaseGraph.h")
$types = Get-FixtureBlock $graph 'interface __declspec(uuid("4EBE052F-' '// private use only'
$types += (Get-FixtureBlock $header 'enum mpc_audio_load {' '};') + '};'

$out = Join-Path $root ('.cache/audio-load-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $out | Out-Null
Push-Location $root
try {
    [IO.File]::WriteAllText("$out/audio_types.inc", $types)
    [IO.File]::WriteAllText("$out/audio_load.inc", $load)
    [IO.File]::WriteAllText("$out/audio_wrapper.inc", $wrapper)
    $compile = 'cl.exe /nologo /std:c++20 /utf-8 /EHsc /MT /DUNICODE /D_UNICODE /I"{0}" /I"{1}\include" tests\audio_load.cpp shlwapi.lib ole32.lib /Fo"{0}\audio_load.obj" /Fe"{0}\audio_load.exe" /link /LIBPATH:"{1}\lib\x64"' -f $out,$atl
    & cmd.exe /d /c ('call "{0}" -arch=amd64 -host_arch=amd64 >nul && {1}' -f $dev,$compile)
    if ($LASTEXITCODE) { throw 'Audio load fixture failed to compile' }
    & "$out/audio_load.exe"
    if ($LASTEXITCODE) { throw 'Audio load regression' }
} finally {
    Pop-Location
    foreach ($file in 'audio_types.inc','audio_load.inc','audio_wrapper.inc','audio_load.obj','audio_load.exe') {
        $path = Join-Path $out $file
        if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path }
    }
    [IO.Directory]::Delete($out)
}
