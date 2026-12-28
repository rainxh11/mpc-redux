param([string]$Source = '.cache/native/MPC-BE-1.9.3/src/apps/mplayerc')
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dev = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat'
$atl = Join-Path $root '.cache/native/vctools/atlmfc'
function Block([string]$source, [string]$first, [string]$after) {
    $start = $source.IndexOf($first); if ($start -lt 0) { throw "Missing anchor $first" }
    $end = $source.IndexOf($after, $start); if ($end -le $start) { throw "Missing anchor $after" }
    return $source.Substring($start, $end - $start)
}
$sourcePath = Join-Path $root $Source
$header = [IO.File]::ReadAllText((Join-Path $sourcePath 'AppSettings.h'))
$cpp = [IO.File]::ReadAllText((Join-Path $sourcePath 'mplayerc.cpp'))
$types = Block $header 'class CRemoteCtrlClient : public CAsyncSocket' 'class CFiltersPrioritySettings'
$methods = Block $cpp 'CRemoteCtrlClient::CRemoteCtrlClient()' 'void CMPlayerCApp::OnHelpShowcommandlineswitches()'
$out = Join-Path $root ('.cache/winlirc-test-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $out | Out-Null
Push-Location $root
try {
    [IO.File]::WriteAllText("$out/winlirc_types.inc", $types)
    [IO.File]::WriteAllText("$out/winlirc_methods.inc", $methods)
    $compile = 'cl.exe /nologo /std:c++20 /utf-8 /EHsc /MT /DUNICODE /D_UNICODE /I"{0}" /I"{1}\include" tests\winlirc.cpp /Fo"{0}\winlirc.obj" /Fe"{0}\winlirc.exe" /link /LIBPATH:"{1}\lib\x64"' -f $out,$atl
    & cmd.exe /d /c ('call "{0}" -arch=amd64 -host_arch=amd64 >nul && {1}' -f $dev,$compile)
    if ($LASTEXITCODE) { throw 'WinLIRC fixture failed to compile' }
    & "$out/winlirc.exe"
    if ($LASTEXITCODE) { throw 'WinLIRC regression' }
} finally {
    Pop-Location
    foreach ($file in 'winlirc_types.inc','winlirc_methods.inc','winlirc.obj','winlirc.exe') { $path = Join-Path $out $file; if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path } }
    [IO.Directory]::Delete($out)
}
