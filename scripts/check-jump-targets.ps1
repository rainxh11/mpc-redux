$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dev = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat'
New-Item -ItemType Directory -Force -Path "$root/.cache" | Out-Null
Push-Location $root
try {
    $compile = 'cl.exe /nologo /std:c++20 /EHsc /MT /DUNICODE /D_UNICODE /I. tests\jump_targets.cpp /Fo.cache\jump_targets.obj /Fe.cache\jump_targets.exe'
    & cmd.exe /d /c ('call "{0}" -arch=amd64 -host_arch=amd64 >nul && {1}' -f $dev,$compile)
    if ($LASTEXITCODE) { throw 'Jump targets fixture failed to compile' }
    & .\.cache\jump_targets.exe
    if ($LASTEXITCODE) { throw 'Jump targets fixture failed' }
} finally { Pop-Location }
