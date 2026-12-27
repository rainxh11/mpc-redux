# Run from PowerShell 7 after scripts/build.ps1. No installation or elevation.
[CmdletBinding()]
param(
    [ValidateRange(1,128)][int]$Jobs = 4,
    [switch]$Fixture,
    [switch]$CheckUI
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$target = Join-Path $PSScriptRoot 'target'
$release = Join-Path $root 'target/player'
$output = Join-Path $root 'target/setup'
$work = Join-Path $target 'package'
if ($Fixture) {
    $work = Join-Path $target 'test-package'
    $output = Join-Path $work 'output'
}
New-Item -ItemType Directory -Force -Path $work | Out-Null
if (-not (Test-Path -LiteralPath "$root/.cache/native/MPC-BE-1.9.3/src/apps/mplayerc/res/canopy.ico" -PathType Leaf)) {
    throw 'Missing player icon. Run scripts/build.ps1 first.'
}
if ($Fixture) {
    $release = Join-Path $work 'fixture'
    New-Item -ItemType Directory -Force -Path $release | Out-Null
    # Inert stand-in, deliberately not a launchable PE file.
    [IO.File]::WriteAllBytes("$release/MPC-REDUX.exe", [byte[]]::new(74MB))
    Copy-Item -LiteralPath "$root/MPC-BE-1.9.3/LICENSE.txt" -Destination "$release/MPC-BE-LICENSE.txt"
    foreach ($family in 'Geist','JetBrainsMono') {
        New-Item -ItemType Directory -Force -Path "$release/fonts/$family" | Out-Null
        Copy-Item "$root/ui-design-system/FontPlan/fonts/$family/*.txt" "$release/fonts/$family"
    }
} else {
    $player = Get-Item -LiteralPath "$release/MPC-REDUX.exe"
    if ($player.VersionInfo.ProductName -ne 'MPC-REDUX' -or $player.VersionInfo.OriginalFilename -ne 'MPC-REDUX.exe') {
        throw 'Expected an MPC-REDUX player build. Run scripts/build.ps1 first.'
    }
}
$binary = Join-Path $target 'x86_64-pc-windows-msvc/release/mpc-redux-setup.exe'
$wrapper = $env:RUSTC_WRAPPER
$payload = $env:SETUP_PAYLOAD
$metadata = $env:SETUP_MANIFEST
$ui = $env:SETUP_UI_VERIFICATION
Push-Location $PSScriptRoot
try {
    # Windows compiler wrappers can exceed the command-line limit with GPUI.
    $env:RUSTC_WRAPPER = ''
    $env:SETUP_PAYLOAD = Join-Path $work 'MPC-REDUX.tar.zst'
    $env:SETUP_MANIFEST = Join-Path $work 'release-manifest.json'
    $options = @('--target-dir',$target,'--locked','--release','-j',$Jobs)
    cargo run @options --bin pack-release -- $release $env:SETUP_PAYLOAD $env:SETUP_MANIFEST
    if ($LASTEXITCODE) { throw 'Packaging or archive extraction verification failed.' }
    cargo build @options --features gui --bin mpc-redux-setup
    if ($LASTEXITCODE) { throw 'Setup build failed.' }
    $check = Start-Process -FilePath $binary -ArgumentList @('--verify', ('"' + $env:SETUP_MANIFEST + '"')) -WindowStyle Hidden -Wait -PassThru
    if ($check.ExitCode -ne 0) { throw 'Embedded archive verification failed.' }
    New-Item -ItemType Directory -Force -Path $output | Out-Null
    $version = (Get-Content -Raw -LiteralPath $env:SETUP_MANIFEST | ConvertFrom-Json).version
    if ($version -notmatch '^\d+\.\d+\.\d+(-[A-Za-z0-9.-]+)?$') { throw 'Invalid release version.' }
    if (!$Fixture -and $player.VersionInfo.ProductVersion -ne $version) {
        throw "Player version $($player.VersionInfo.ProductVersion) differs from setup $version. Rebuild the player before packaging."
    }
    $name = if ($Fixture) { 'MPC-REDUX-Fixture.exe' } else { "MPC-REDUX-$version-setup.exe" }
    $setup = Join-Path $output $name
    Copy-Item -LiteralPath $binary -Destination $setup -Force
    Copy-Item -LiteralPath $env:SETUP_MANIFEST -Destination $output -Force
    $hash = (Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText("$setup.sha256", "$hash  $name`n")
    Write-Output "Verified $setup"
    Write-Output "SHA256 $hash"

    if ($CheckUI) {
        # Keep the test build separate from the verified output above.
        cargo build @options --features visual-verification --bin mpc-redux-setup
        if ($LASTEXITCODE) { throw 'UI test build failed.' }
        $env:SETUP_UI_VERIFICATION = Join-Path $work ("ui-" + [Guid]::NewGuid().ToString('N'))
        $test = Start-Process -FilePath $binary -WindowStyle Hidden -PassThru
        if (-not $test.WaitForExit(180000)) {
            $test.Kill()
            throw 'UI checks timed out.'
        }
        if ($test.ExitCode -ne 0 -or !(Test-Path -LiteralPath "$env:SETUP_UI_VERIFICATION/ui-checks-passed.txt")) {
            throw "UI checks failed. See $env:SETUP_UI_VERIFICATION"
        }
        Write-Output "UI checks passed in $env:SETUP_UI_VERIFICATION"
    }
} finally {
    $env:RUSTC_WRAPPER = $wrapper
    $env:SETUP_PAYLOAD = $payload
    $env:SETUP_MANIFEST = $metadata
    $env:SETUP_UI_VERIFICATION = $ui
    Pop-Location
}
