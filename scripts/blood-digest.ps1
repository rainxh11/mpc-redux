# Cargo compares modification times. A source copied in from another checkout
# can retain a timestamp older than the last build, even when its bytes differ.
param([string]$Source = (Join-Path $PSScriptRoot '../blood'))
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath $Source).Path
$hash = [Security.Cryptography.IncrementalHash]::CreateHash('SHA256')
try {
    # A shared Cargo target must rerun build.rs when an identical snapshot moves
    # to another checkout, even when all source bytes and timestamps match.
    $hash.AppendData([Text.Encoding]::UTF8.GetBytes($root))
    $hash.AppendData([byte[]]@(0))
    $inputs = @(Get-ChildItem -LiteralPath $root -Recurse -File |
        Where-Object Extension -In '.blood','.c','.h','.lock' | Sort-Object FullName -CaseSensitive)
    if (!$inputs.Count) { throw "No backend sources in $root" }
    foreach ($file in $inputs) {
        $name = [IO.Path]::GetRelativePath($root, $file.FullName).Replace('\','/')
        $hash.AppendData([Text.Encoding]::UTF8.GetBytes($name))
        $hash.AppendData([byte[]]@(0))
        $hash.AppendData([Security.Cryptography.SHA256]::HashData([IO.File]::ReadAllBytes($file.FullName)))
    }
    [Convert]::ToHexString($hash.GetHashAndReset())
} finally { $hash.Dispose() }
