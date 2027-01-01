param([int]$Jobs = 4, [switch]$RustOnly, [ValidateSet('Native','Blood')][string]$Backend = 'Native')
$ErrorActionPreference = 'Stop'
if ($Backend -eq 'Blood') {
    & "$PSScriptRoot/build-blood.ps1" -Jobs $Jobs -RustOnly:$RustOnly
    return
}
Push-Location (Split-Path -Parent $PSScriptRoot)
$wrapper = $env:RUSTC_WRAPPER
$env:RUSTC_WRAPPER = ''
$previous = $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS
try {
    New-Item -ItemType Directory -Force .cache | Out-Null
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = '-C target-feature=+crt-static'
    $output = cargo rustc --locked -j $Jobs --lib --features native --target x86_64-pc-windows-msvc --release -- --print native-static-libs 2>&1 | Tee-Object -FilePath .cache/rust-build.log | ForEach-Object { Write-Host $_; "$_" }
    if ($LASTEXITCODE) { throw 'Rust staticlib build failed.' }
    $line = $output | Where-Object { $_ -match 'native-static-libs: ' } | Select-Object -Last 1
    if ($line) {
        (($line -replace '^.*native-static-libs: ', '').Trim() -split '\s+' | Select-Object -Unique) -join ';' | Set-Content .cache/rust-libs.txt
    }
    if (!(Test-Path .cache/rust-libs.txt)) { throw 'Cargo did not report native dependencies.' }
    if ($RustOnly) { return }
    & "$PSScriptRoot/native-build.ps1" -Jobs $Jobs -OverlayScript "$PSScriptRoot/overlay.ps1"
    $out = ".cache/native/MPC-BE-1.9.3/_bin/mpc-be_x64"
    New-Item -ItemType Directory -Force target/player | Out-Null
    $info = (Get-Item "$out/mpc-be64.exe").VersionInfo
    if ($info.ProductName -ne 'MPC-REDUX' -or $info.OriginalFilename -ne 'MPC-REDUX.exe') {
        throw 'Expected the MPC-REDUX version resources. Check the native overlay.'
    }
    & "$PSScriptRoot/stage-player.ps1" -Binary "$out/mpc-be64.exe"
    Copy-Item MPC-BE-1.9.3/LICENSE.txt target/player/MPC-BE-LICENSE.txt
    foreach ($family in 'Geist','JetBrainsMono') {
        $licenses = "target/player/fonts/$family"
        New-Item -ItemType Directory -Force $licenses | Out-Null
        Copy-Item "ui-design-system/FontPlan/fonts/$family/*.txt" $licenses -Force
    }
    if (Test-Path "$out/Shaders") { Copy-Item "$out/Shaders" target/player -Recurse -Force }
    if (Test-Path "$out/Shaders11") { Copy-Item "$out/Shaders11" target/player -Recurse -Force }
    Write-Host "Player at $((Resolve-Path target/player/MPC-REDUX.exe).Path)"
} finally {
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = $previous
    $env:RUSTC_WRAPPER = $wrapper
    Pop-Location
}

