$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dev = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat'
$atl = Join-Path $root '.cache/native/vctools/atlmfc'
function Block([string]$source, [string]$first, [string]$after) {
    $start = $source.IndexOf($first); if ($start -lt 0) { throw "Missing anchor $first" }
    $end = $source.IndexOf($after, $start); if ($end -le $start) { throw "Missing anchor $after" }
    return $source.Substring($start, $end - $start)
}
$cpp = [IO.File]::ReadAllText("$root/native/catalog_formats.cpp")
$types = Block $cpp 'HANDLE formatsEditor' 'CString openFormatEditor('
$methods = Block $cpp 'int canopy_run_formats(' 'void catalog_formats('
$out = Join-Path $root ('.cache/formats-test-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $out | Out-Null
Push-Location $root
try {
    [IO.File]::WriteAllText("$out/formats.inc", $types + $methods)
    $compile = 'cl.exe /nologo /std:c++20 /utf-8 /EHsc /MT /DUNICODE /D_UNICODE /I"{0}" /I"{1}\include" tests\formats.cpp /Fo"{0}\formats.obj" /Fe"{0}\formats.exe" /link /LIBPATH:"{1}\lib\x64"' -f $out,$atl
    & cmd.exe /d /c ('call "{0}" -arch=amd64 -host_arch=amd64 >nul && {1}' -f $dev,$compile)
    if ($LASTEXITCODE) { throw 'Formats fixture failed to compile' }
    & "$out/formats.exe"
    if ($LASTEXITCODE) { throw 'Formats regression' }
} finally {
    Pop-Location
    foreach ($file in 'formats.inc','formats.obj','formats.exe') { $path = Join-Path $out $file; if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path } }
    [IO.Directory]::Delete($out)
}
