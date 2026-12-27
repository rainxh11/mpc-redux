# Build the real command and icon helpers against a disposable classes root.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$app = "$root/.cache/native/MPC-BE-1.9.3/src/apps/mplayerc"
$source = [IO.File]::ReadAllText("$app/PPageFormats.cpp")
$fixture = foreach ($pair in @(
    @('CString CPPageFormats::GetEnqueueCommand()', 'bool CPPageFormats::IsRegistered('),
    @('static int CanopyIconId(', 'bool CPPageFormats::RegisterApp()')
)) {
    $first = $source.IndexOf($pair[0])
    $last = $source.IndexOf($pair[1], $first)
    $source.Substring($first, $last - $first)
}
$dev = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat'
Push-Location $root
try {
    $fixture | Set-Content -Encoding utf8 .cache/formats_fixture.inc
    $compile = 'cl.exe /nologo /std:c++20 /EHsc /MT /DUNICODE /D_UNICODE /I.cache /I.cache\native\vctools\atlmfc\include /I.cache\native\MPC-BE-1.9.3\src\apps\mplayerc tests\folder_actions.cpp /Fo.cache\folder_actions.obj /Fe.cache\folder_actions.exe /link advapi32.lib /LIBPATH:.cache\native\vctools\atlmfc\lib\x64'
    & cmd.exe /d /c ('call "{0}" -arch=amd64 -host_arch=amd64 >nul && {1}' -f $dev,$compile)
    if ($LASTEXITCODE) { throw 'Folder action fixture failed to compile' }
    $scratch = 'Software\MPC-REDUX-Test-' + [guid]::NewGuid().ToString('N')
    [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($scratch).Dispose()
    try {
        & .\.cache\folder_actions.exe $scratch
        if ($LASTEXITCODE) { throw 'Folder action fixture failed' }
    } finally {
        [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKeyTree($scratch)
    }
    Write-Host 'Verified folder commands, ownership, removal and embedded icon selection.'
} finally {
    Pop-Location
}
