param([Parameter(Mandatory)][string]$Binary)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$target = Join-Path $root 'target/player/MPC-REDUX.exe'
$id = [Guid]::NewGuid().ToString('N')
$pending = Join-Path $root ".cache/staging-$id.exe"
$previous = Join-Path $root ".cache/previous-$id.exe"
# A running Windows process can keep its image mapped. Retain that image
# in the build cache while publishing the next executable under its usual name.
Copy-Item -LiteralPath $Binary -Destination $pending
if (Test-Path -LiteralPath $target) {
    [IO.File]::Replace($pending, $target, $previous)
    try { [IO.File]::Delete($previous) }
    catch [IO.IOException] { Write-Host "Running build retained at $previous" }
    catch [UnauthorizedAccessException] { Write-Host "Running build retained at $previous" }
} else {
    [IO.File]::Move($pending, $target)
}
