$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$native = Join-Path $root '.cache/native/MPC-BE-1.9.3'
$dev = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat'
$code = [IO.File]::ReadAllText("$native/src/apps/mplayerc/mplayerc.cpp")
$start = $code.IndexOf('static const CString GetHiveName(')
$end = $code.IndexOf('extern "C" int mpc_export_settings(')
if ($start -lt 0 -or $end -le $start) { throw 'Build the overlaid Windows player before checking registry export.' }
$out = Join-Path $root '.cache/profile-export-test'
New-Item -ItemType Directory -Path $out -Force | Out-Null
Push-Location $root
try {
    [IO.File]::WriteAllText("$out/profile_writer.inc", $code.Substring($start, $end - $start))
    $compile = 'cl.exe /nologo /std:c++20 /utf-8 /EHsc /MT /DUNICODE /D_UNICODE /DNDEBUG /DNOMINMAX /I"{0}\..\vctools\atlmfc\include" /I"{1}" tests\profile_export.cpp /Fo"{1}\profile_export.obj" /Fe"{1}\profile_export.exe" /link /LIBPATH:"{0}\..\vctools\atlmfc\lib\x64"' -f $native,$out
    & cmd.exe /d /c ('call "{0}" -arch=amd64 -host_arch=amd64 >nul && {1}' -f $dev,$compile)
    if ($LASTEXITCODE) { throw 'Profile export fixture did not compile' }
    & "$out/profile_export.exe" "$out/export.reg"
    if ($LASTEXITCODE) { throw 'Profile export fixture failed' }
    $data = [IO.File]::ReadAllText("$out/export.reg")
    foreach ($entry in 'Windows Registry Editor Version 5.00', '[HKEY_CURRENT_USER\Software\MPC-BE]',
            '"Example"="日本語 \"quoted\" C:\\Folder"', '[HKEY_CURRENT_USER\Software\MPC-BE\Audio]',
            '"Volume"=dword:00000026', '"Binary"=hex:02,17,fe') {
        if (!$data.Contains($entry)) { throw "Missing registry entry $entry" }
    }
    Write-Output 'Verified the registry header, sections, Unicode strings, escaping, binary data and DWORDs.'
} finally { Pop-Location }
