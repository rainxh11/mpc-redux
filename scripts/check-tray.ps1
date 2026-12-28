# Exercise the actual tray helpers using fake window and display APIs only.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dev = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat'
$code = [IO.File]::ReadAllText("$root/native/host.cpp")
$start = $code.IndexOf('static POINT trayAnchor;')
$end = $code.IndexOf('static void align_surfaces(', $start)
if ($start -lt 0 -or $end -le $start) { throw 'Tray helper anchors changed' }
$out = Join-Path $root ('.cache/tray-test-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $out | Out-Null
Push-Location $root
try {
    [IO.File]::WriteAllText("$out/tray.inc", $code.Substring($start, $end - $start))
    $compile = 'cl.exe /nologo /std:c++20 /utf-8 /EHsc /MT /DUNICODE /D_UNICODE /I"{0}" tests\tray.cpp /Fo"{0}\tray.obj" /Fe"{0}\tray.exe"' -f $out
    & cmd.exe /d /c ('call "{0}" -arch=amd64 -host_arch=amd64 >nul && {1}' -f $dev,$compile)
    if ($LASTEXITCODE) { throw 'Tray fixture failed to compile' }
    & "$out/tray.exe"
    if ($LASTEXITCODE) { throw 'Tray regression check failed' }
} finally {
    Pop-Location
    foreach ($file in 'tray.inc','tray.obj','tray.exe') {
        $path = Join-Path $out $file
        if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path }
    }
    [IO.Directory]::Delete($out)
}
