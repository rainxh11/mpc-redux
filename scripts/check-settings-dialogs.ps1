# Exercise native catalog dispatch with hidden HWNDs and mocked dialog providers.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dev = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat'
$atl = Join-Path $root '.cache/native/vctools/atlmfc'
if (!(Test-Path -LiteralPath "$atl/include/atlstr.h")) {
    throw 'Missing ATL headers. Prepare the native dependencies with scripts/native-build.ps1 -PrepareOnly.'
}

$out = Join-Path $root ('.cache/settings-dialogs-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $out | Out-Null
Push-Location $root
try {
    # The fixture supplies the MFC types. Include the production catalog.cpp unchanged.
    foreach ($header in 'stdafx.h','MainFrm.h') {
        [IO.File]::WriteAllText("$out/$header", '')
    }
    $compile = 'cl.exe /nologo /std:c++20 /utf-8 /EHsc /MT /DUNICODE /D_UNICODE /I"{0}" /I"{1}\include" tests\settings_dialogs.cpp user32.lib ole32.lib uuid.lib /Fo"{0}\settings_dialogs.obj" /Fe"{0}\settings_dialogs.exe" /link /LIBPATH:"{1}\lib\x64"' -f $out,$atl
    & cmd.exe /d /c ('call "{0}" -arch=amd64 -host_arch=amd64 >nul && {1}' -f $dev,$compile)
    if ($LASTEXITCODE) { throw 'Settings dialog test failed to compile' }
    & "$out/settings_dialogs.exe"
    if ($LASTEXITCODE) { throw 'Settings dialog regression' }
} finally {
    Pop-Location
    foreach ($file in 'stdafx.h','MainFrm.h','settings_dialogs.obj','settings_dialogs.exe') {
        $path = Join-Path $out $file
        if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path }
    }
    [IO.Directory]::Delete($out)
}
