# Builds only the isolated fixture and the actual crash IPC source in a temp directory.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
$vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (!$vs) { throw 'MSVC x64 build tools are required for this fixture' }
$vcvars = Join-Path $vs 'VC/Auxiliary/Build/vcvars64.bat'
$temp = Join-Path ([IO.Path]::GetTempPath()) ('mpc-crash-test-' + [guid]::NewGuid())
New-Item -ItemType Directory -Path $temp | Out-Null
try {
    Copy-Item -LiteralPath "$root/native/crash_report.cpp", "$root/native/crash_report.h", "$root/tests/crash_ipc_fixture.cpp" -Destination $temp
    [IO.File]::WriteAllText((Join-Path $temp 'stdafx.h'), "#pragma once`n#include <windows.h>`n#include <cwchar>`n#include <cstdlib>`n", [Text.UTF8Encoding]::new($false))
    $build = 'call "' + $vcvars + '" >nul && cl.exe /nologo /std:c++17 /EHsc /W4 /DUNICODE /D_UNICODE /DCANOPY_CRASH_WAIT_MS=1200 crash_report.cpp crash_ipc_fixture.cpp /Fe:crash_ipc_fixture.exe user32.lib'
    Push-Location $temp
    try {
        & cmd.exe /d /s /c $build
        if ($LASTEXITCODE -ne 0) { throw "Fixture compile failed: $LASTEXITCODE" }
        & python -B "$root/scripts/test-crash-ipc.py" "$temp/crash_ipc_fixture.exe"
        if ($LASTEXITCODE -ne 0) { throw "Fixture test failed: $LASTEXITCODE" }
    } finally { Pop-Location }
} finally { Remove-Item -LiteralPath $temp -Recurse -Force }
