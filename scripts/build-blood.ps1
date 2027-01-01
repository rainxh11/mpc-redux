# Experimental standalone Windows x64 player. Never modify the staged native
# executable, MFC overlay, or native Cargo build environment.
param([ValidateRange(1,32)][int]$Jobs=4, [switch]$RustOnly, [switch]$DebugBuild)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
$before = @{}
foreach ($key in 'RUSTC_WRAPPER','CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS','REDUX_FFMPEG','REDUX_BLOOD_INPUTS') {
    $before[$key] = [Environment]::GetEnvironmentVariable($key)
}
try {
    $env:RUSTC_WRAPPER = ''
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = ''
    $pinnedSdk = [IO.Path]::GetFullPath((Join-Path $root '.cache/blood-decode/ffmpeg/ffmpeg-8.1.2-full_build-shared'))
    if (!$env:REDUX_FFMPEG -or [IO.Path]::GetFullPath($env:REDUX_FFMPEG).TrimEnd('\', '/') -eq $pinnedSdk.TrimEnd('\', '/')) {
        $env:REDUX_FFMPEG = & "$PSScriptRoot/blood-codecs.ps1"
    }
    $profile = if ($DebugBuild) { 'dev' } else { 'release' }
    $target = 'x86_64-pc-windows-msvc'
    $what = if ($RustOnly) { @('--lib') } else { @('--bin', 'MPC-REDUX-Blood') }
    # An edit between Blood compilation and Rust linking can otherwise stage a
    # player using two revisions of the same ABI, even if no symbol changed.
    for ($attempt = 1; $attempt -le 3; ++$attempt) {
        $env:REDUX_BLOOD_INPUTS = & "$PSScriptRoot/blood-digest.ps1"
        & cargo build --locked -j $Jobs --profile $profile --features blood-backend --target $target @what
        $code = $LASTEXITCODE
        if ($env:REDUX_BLOOD_INPUTS -eq (& "$PSScriptRoot/blood-digest.ps1")) {
            if ($code) { throw 'Experimental player build failed.' }
            break
        }
        if ($attempt -eq 3) { throw 'Backend sources kept changing during compilation. No player was staged.' }
        Write-Warning 'Blood sources changed during compilation. Rebuilding the static archive and player.'
    }
    if ($RustOnly) { return }
    $dir = if ($DebugBuild) { 'debug' } else { 'release' }
    $exe = "target/$target/$dir/MPC-REDUX-Blood.exe"
    $info = (Get-Item -LiteralPath $exe).VersionInfo
    if ($info.ProductName -ne 'MPC-REDUX Blood (experimental)' -or $info.OriginalFilename -ne 'MPC-REDUX-Blood.exe') {
        throw 'Experimental version resources are missing.'
    }
    $stage = 'target/player-blood'
    New-Item -ItemType Directory -Force -Path $stage | Out-Null
    $imports = & llvm-readobj.exe --coff-imports $exe
    if ($LASTEXITCODE -or !$imports -or ($imports -match 'Name: .*(blood|redux).*\.dll')) {
        throw 'Failed to verify static Blood linkage.'
    }
    . "$PSScriptRoot/blood-codecs.ps1" -FunctionsOnly
    foreach ($lib in 'avformat','avdevice','avfilter','avcodec','avutil','swscale','swresample') {
        $dll = @(Get-ChildItem -Path "$env:REDUX_FFMPEG/bin/$lib-*.dll" -File)
        if ($dll.Count -ne 1) { throw "Expected one $lib runtime in REDUX_FFMPEG/bin" }
        $hash = Get-BloodVerifiedHash $dll[0].FullName -AllowSparse
        Copy-BloodRuntimeFile -Source $dll[0].FullName -Destination (Join-Path $stage $dll[0].Name) -ExpectedHash $hash -AllowSparse
    }
    Copy-Item -LiteralPath "$env:REDUX_FFMPEG/LICENSE" -Destination "$stage/FFmpeg-LICENSE.txt" -Force
    Copy-Item -LiteralPath MPC-BE-1.9.3/LICENSE.txt -Destination "$stage/MPC-BE-LICENSE.txt" -Force
    Copy-Item -LiteralPath licenses/mpc-video-renderer/LICENSE.txt -Destination "$stage/MPC-Video-Renderer-LICENSE.txt" -Force
    Copy-Item -LiteralPath licenses/mpc-video-renderer/NOTICE.txt -Destination "$stage/MPC-Video-Renderer-NOTICE.txt" -Force
    foreach ($family in 'Geist','JetBrainsMono') {
        $licenses = "$stage/fonts/$family"
        New-Item -ItemType Directory -Force $licenses | Out-Null
        Copy-Item "ui-design-system/FontPlan/fonts/$family/*.txt" $licenses -Force
    }
    foreach ($folder in 'Shaders','Shaders11') {
        $dest = "$stage/$folder"
        New-Item -ItemType Directory -Force -Path $dest | Out-Null
        Copy-Item "MPC-BE-1.9.3/distrib/$folder/*.hlsl" -Destination $dest -Force
    }
    Copy-Item -LiteralPath $exe -Destination $stage -Force
    Write-Host "Experimental player at $((Resolve-Path "$stage/MPC-REDUX-Blood.exe").Path)"
} finally {
    foreach ($pair in $before.GetEnumerator()) { [Environment]::SetEnvironmentVariable($pair.Key, $pair.Value, 'Process') }
    Pop-Location
}
