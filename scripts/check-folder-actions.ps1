# Build the real command and icon helpers against a disposable classes root.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$app = "$root/.cache/native/MPC-BE-1.9.3/src/apps/mplayerc"
$source = [IO.File]::ReadAllText("$app/PPageFormats.cpp")
$first = $source.IndexOf('CString CPPageFormats::GetEnqueueCommand()')
$last = $source.IndexOf('static HKEY FileRegistrationRoot()', $first)
if ($first -lt 0 -or $last -le $first) { throw 'Missing player shell helpers' }
$fixture = $source.Substring($first, $last - $first)
$fixture += [regex]::Matches($source, '(?m)^static constexpr auto registered(?:AppName|Key)\s*= [^;]+;').Value -join [Environment]::NewLine
if ($fixture -match 'HKEY_|Reg(?:Create|Set|Delete)|#include') { throw 'Unexpected registry access in generated helpers' }
$handlers = [IO.File]::ReadAllText("$app/file_associations.inc")
if ($handlers -match 'HKEY_(?:CLASSES_ROOT|LOCAL_MACHINE|CURRENT_USER|USERS|CURRENT_CONFIG)') {
    throw 'File association handlers must use the injected registration root'
}
$dev = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat'
Push-Location $root
try {
    $fixture | Set-Content -Encoding utf8 .cache/formats_fixture.inc
    $groups = Get-Content "$app/MediaFormats.cpp" | Where-Object { $_ -match '^\s*emplace_back\(L"' }
    $extensions = foreach ($group in $groups) {
        if ($group -notmatch 'ResStr\(\w+\),\s*L"([^"]+)"(?:,\s*(T\w+))?[,)]') {
            throw "Unknown format declaration $group"
        }
        $type = if ($Matches[2]) { $Matches[2] } else { 'TVideo' }
        foreach ($extension in $Matches[1].Split(' ')) {
            '    { L".' + $extension + '", ' + $type + ' },'
        }
    }
    if ($groups.Count -ne 55) { throw "Review $($groups.Count) format groups" }
    $extensions | Set-Content -Encoding utf8 .cache/default_formats.inc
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
    Write-Host 'Verified file and folder commands, Open with, capabilities, ownership, removal and embedded icon selection.'
} finally {
    Pop-Location
}
