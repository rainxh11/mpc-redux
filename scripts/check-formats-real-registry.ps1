$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dev = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat'
$atl = Join-Path $root '.cache/native/vctools/atlmfc'
function Block([string]$source, [string]$first, [string]$after) {
    $start = $source.IndexOf($first)
    if ($start -lt 0) { throw "Missing source anchor: $first" }
    $end = $source.IndexOf($after, $start + 1)
    if ($end -le $start) { throw "Missing source anchor: $after" }
    $source.Substring($start, $end - $start)
}
$out = Join-Path $root ('.cache/formats-real-registry-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $out | Out-Null
try {
    $profile = [IO.File]::ReadAllText("$root/MPC-BE-1.9.3/src/DSUtil/Profile.cpp")
    $utils = [IO.File]::ReadAllText("$root/MPC-BE-1.9.3/src/DSUtil/Utils.cpp")
    $formats = [IO.File]::ReadAllText("$root/native/catalog_formats.cpp")
    $code = (Block $utils 'bool StrToInt32(const wchar_t*' 'bool StrToInt32(const char*') +
        (Block $profile 'void CProfile::InitIni()' 'bool CProfile::StoreSettingsTo(') +
        (Block $profile 'bool CProfile::ReadBool(' 'bool CProfile::ReadInt(const wchar_t* section, const wchar_t* entry, int& value,') +
        (Block $profile 'bool CProfile::ReadString(' 'bool CProfile::ReadBinaryOld(') +
        (Block $profile 'bool CProfile::WriteBool(' 'bool CProfile::WriteUInt(') +
        (Block $profile 'bool CProfile::WriteString(' 'bool CProfile::WriteBinaryOld(') +
        (Block $profile 'void CProfile::Flush(' 'void CProfile::Clear()')
    [IO.File]::WriteAllText("$out/profile.inc", $code)
    [IO.File]::WriteAllText("$out/formats.inc", (Block $formats 'HANDLE formatsEditor' 'CString openFormatEditor(') + (Block $formats 'int canopy_run_formats(' 'void catalog_formats('))
    Push-Location $root
    try {
        $compile = 'cl.exe /nologo /std:c++20 /utf-8 /EHsc /MT /DUNICODE /D_UNICODE /DNDEBUG /DNOMINMAX /I"{0}" /I"{1}\include" tests\formats_real_registry.cpp /Fo"{0}\fixture.obj" /Fe"{0}\fixture.exe" /link /LIBPATH:"{1}\lib\x64" shlwapi.lib ole32.lib' -f $out,$atl
        & cmd.exe /d /c ('call "{0}" -arch=amd64 -host_arch=amd64 >nul && {1}' -f $dev,$compile)
        if ($LASTEXITCODE) { throw 'Registry fixture failed to compile' }
        & "$out/fixture.exe"
        if ($LASTEXITCODE) { throw 'Registry fixture failed' }
    } finally { Pop-Location }
} finally {
    $resolved = (Resolve-Path -LiteralPath $out).Path
    $cache = [IO.Path]::GetFullPath((Join-Path $root '.cache')) + [IO.Path]::DirectorySeparatorChar
    if (!$resolved.StartsWith($cache, [StringComparison]::OrdinalIgnoreCase)) { throw "Refusing cleanup outside workspace cache: $resolved" }
    Remove-Item -LiteralPath $resolved -Recurse -Force
}
