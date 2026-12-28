<# Build the Windows input test executable without staging it as the player. #>
param([ValidateRange(1,8)][int]$Jobs = 6, [ValidateSet('ole','magnet','http','files')][string]$Case)
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    & "$PSScriptRoot/build.ps1" -RustOnly -Jobs $Jobs
    $source = Join-Path (Get-Location) '.cache/native/MPC-BE-1.9.3'
    try {
        & "$PSScriptRoot/native-build.ps1" -Jobs $Jobs -OverlayScript "$PSScriptRoot/../tests/input-overlay.ps1"
        Copy-Item "$source/_bin/mpc-be_x64/mpc-be64.exe" .cache/input-test.exe -Force
    } finally {
        # Native builds reuse the generated source tree. Leave the regular
        # host ready for the next incremental player build, even on failure.
        if (Test-Path "$source/src/apps/mplayerc/host.cpp") {
            & "$PSScriptRoot/overlay.ps1" $source
        }
    }
    $options = @()
    if ($Case) { $options += @('--case', $Case) }
    python -B -u "$PSScriptRoot/check-input.py" @options
    if ($LASTEXITCODE) { throw 'Windows input checks failed.' }
} finally {
    Pop-Location
}
