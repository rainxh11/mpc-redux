$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dev = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat'
New-Item -ItemType Directory -Force -Path "$root/.cache" | Out-Null
Push-Location $root
try {
    $compile = 'cl.exe /nologo /std:c++20 /EHsc /MT /DUNICODE /D_UNICODE /I. tests\player_keys.cpp user32.lib /Fo.cache\player_keys.obj /Fe.cache\player_keys.exe'
    & cmd.exe /d /c ('call "{0}" -arch=amd64 -host_arch=amd64 >nul && {1}' -f $dev,$compile)
    if ($LASTEXITCODE) { throw 'Player keys fixture failed to compile' }
    & .\.cache\player_keys.exe
    if ($LASTEXITCODE) { throw 'Player keys fixture failed' }
} finally { Pop-Location }
