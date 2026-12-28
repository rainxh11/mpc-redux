$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dev = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat'
New-Item -ItemType Directory -Force -Path "$root/.cache" | Out-Null
Push-Location $root
try {
    $compile = 'cl.exe /nologo /std:c++20 /EHsc /MT /DUNICODE /D_UNICODE /I. tests\player_keys_boundaries.cpp user32.lib /Fo.cache\player_keys_boundaries.obj /Fe.cache\player_keys_boundaries.exe'
    & cmd.exe /d /c ('call "{0}" -arch=amd64 -host_arch=amd64 >nul && {1}' -f $dev,$compile)
    if ($LASTEXITCODE) { throw 'Accelerator boundary fixture failed to compile' }
    & .\.cache\player_keys_boundaries.exe
    if ($LASTEXITCODE) { throw 'Accelerator boundary fixture failed' }
} finally { Pop-Location }
