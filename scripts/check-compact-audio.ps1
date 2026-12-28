# Exercise the production geometry helpers on a hidden HWND, without starting the player.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dev = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat'
$atl = Join-Path $root '.cache/native/vctools/atlmfc/include'
if (!(Test-Path -LiteralPath "$atl/atltypes.h")) {
    throw 'Missing ATL headers. Prepare the native dependencies with scripts/native-build.ps1 -PrepareOnly.'
}

$hostCode = [IO.File]::ReadAllText("$root/native/host.cpp")
$settings = [IO.File]::ReadAllText("$root/native/catalog_general.cpp")
$start = $hostCode.IndexOf('static bool wasPlaying')
$end = $hostCode.IndexOf('extern "C" void mpc_zoom_window(')
$drag = [regex]::Match($hostCode, '(?ms)^static bool adjust_drag\(.*?^\}')
$current = [regex]::Match($settings, '(?ms)^    static CString currentSize\(.*?^    \}')
if ($start -lt 0 -or $end -le $start -or !$drag.Success -or !$current.Success) {
    throw 'Compact audio geometry or current size anchors changed'
}
$fixture = $hostCode.Substring($start, $end - $start) + $drag.Value + "`nstruct CatalogGeneral {`n" + $current.Value + "`n};`n"
$out = Join-Path $root ('.cache/compact-audio-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $out | Out-Null
Push-Location $root
try {
    [IO.File]::WriteAllText("$out/geometry.inc", $fixture)
    $compile = 'cl.exe /nologo /std:c++20 /utf-8 /EHsc /MT /DUNICODE /D_UNICODE /I"{0}" /I"{1}" tests\compact_audio.cpp user32.lib /Fo"{0}\compact_audio.obj" /Fe"{0}\compact_audio.exe"' -f $out,$atl
    & cmd.exe /d /c ('call "{0}" -arch=amd64 -host_arch=amd64 >nul && {1}' -f $dev,$compile)
    if ($LASTEXITCODE) { throw 'Compact audio test failed to compile' }
    & "$out/compact_audio.exe"
    if ($LASTEXITCODE) { throw 'Compact audio geometry regression' }
} finally {
    Pop-Location
    foreach ($file in 'geometry.inc','compact_audio.obj','compact_audio.exe') {
        $path = Join-Path $out $file
        if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path }
    }
    [IO.Directory]::Delete($out)
}
