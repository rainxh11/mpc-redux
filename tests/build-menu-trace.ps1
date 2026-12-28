<#
Review before use. Builds the trace from the frozen export without using its
target or native-cache junctions for writes. This script never downloads tools,
does not stage the production player, and refuses to reuse its output directory.
Copied backend library hashes prove copy integrity, not their original provenance.
#>
param(
    [Parameter(Mandatory)][string]$ExportRoot,
    [ValidateRange(1, 8)][int]$Jobs = 4,
    [switch]$QueueTrace
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$cache = Join-Path $root '.cache'
$export = (Resolve-Path -LiteralPath $ExportRoot).Path
$expected = [IO.Path]::GetFullPath((Join-Path $cache 'release0122-src'))
if ($export -ine $expected) { throw 'ExportRoot must be the frozen .cache/release0122-src directory' }
foreach ($path in @($cache, $export, (Join-Path $export 'src'), (Join-Path $export '.cache'))) {
    $item = Get-Item -LiteralPath $path -Force
    if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) { throw "Unsafe reparse point: $path" }
}
$work = Join-Path $cache 'menu-trace-player'
if (Test-Path -LiteralPath $work) { throw "Refusing to reuse existing output: $work" }
if (Test-Path -LiteralPath (Join-Path $cache 'menu-trace-overlay-backup')) {
    throw 'Existing trace overlay must be reviewed and restored before this script can apply its own.'
}
$shared = Join-Path $root '.cache/native'
$nativeSource = Join-Path $shared 'MPC-BE-1.9.3'
$msys = Join-Path $shared 'msys'
$vctools = Join-Path $shared 'vctools'
$msbuild = 'C:/Program Files (x86)/Microsoft Visual Studio/2022/BuildTools/MSBuild/Current/Bin/amd64/MSBuild.exe'
foreach ($path in @($nativeSource, "$msys/mingw/bin/gcc.exe", "$vctools/bin/Hostx64/x64/cl.exe", "$vctools/atlmfc/lib/x64/mfcs140.lib", $msbuild)) {
    if (!(Test-Path -LiteralPath $path)) { throw "Required preinstalled input missing: $path" }
}
function Check([string]$name) { if ($LASTEXITCODE -ne 0) { throw "$name failed with exit code $LASTEXITCODE" } }
function Hash([string]$path) { (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash }

# The private app overlay is restored from the frozen export after copying.
# Shared generated sources may belong to an independently active feature.
Push-Location $root
try {
    $tagHash = (& git rev-parse 'v0.1.22:native/host.cpp').Trim(); Check 'Reading tag'
} finally { Pop-Location }

$names = @('CARGO_TARGET_DIR','CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS','RUSTC_WRAPPER','MPCBE_MSYS','MPCBE_MINGW','NUMBER_OF_PROCESSORS','MPCBE_BUILD_JOBS','_CL_')
$oldEnv = @{}
foreach ($name in $names) { $oldEnv[$name] = [Environment]::GetEnvironmentVariable($name, 'Process') }
$overlayApplied = $false
$queueOverlayApplied = $false
try {
    New-Item -ItemType Directory -Path $work | Out-Null
    $native = Join-Path $work 'native-source'
    # /XJ avoids traversing any unexpected junction within the source. No
    # hardlinks are created. Logs, intermediates and binary outputs are ours.
    & robocopy $nativeSource $native /E /XJ /COPY:DAT /DCOPY:DAT /R:1 /W:1 /XD _obj /XF '*.obj' '*.pdb' '*.ipdb' '*.iobj' /NFL /NDL /NJH /NJS /NP
    if ($LASTEXITCODE -ge 8) { throw "Native source copy failed: $LASTEXITCODE" }
    & (Join-Path $export 'scripts/overlay.ps1') $native
    if (-not $?) { throw 'Frozen private native overlay failed' }
    Push-Location $root
    try {
        $copiedHost = (& git hash-object '--path=native/host.cpp' (Join-Path $native 'src/apps/mplayerc/host.cpp')).Trim(); Check 'Hashing copied host'
        if ($copiedHost -ne $tagHash) { throw 'Copied host.cpp does not match v0.1.22' }
    } finally { Pop-Location }

    # Compare the copy with the live source twice; concurrent changes cause a
    # failure. Validate both backend outputs and bundled lib64 link inputs.
    $sourceLibs = Join-Path $nativeSource '_bin/lib/Release_x64'
    $libs = @(Get-ChildItem -LiteralPath $sourceLibs -Filter '*.lib' -File)
    if ($libs.Count -lt 20) { throw 'Expected backend library set is incomplete' }
    $libs += @(Get-ChildItem -LiteralPath (Join-Path $nativeSource 'lib64') -Recurse -File | Where-Object { $_.Extension -in '.lib', '.a' })
    $hashes = foreach ($lib in $libs) {
        $relative = [IO.Path]::GetRelativePath($nativeSource, $lib.FullName)
        $copy = Join-Path $native $relative
        if (!(Test-Path -LiteralPath $copy -PathType Leaf)) { throw "Missing copied library: $relative" }
        $before = Hash $lib.FullName
        $copied = Hash $copy
        $after = Hash $lib.FullName
        if ($before -ne $copied -or $after -ne $before) { throw "Library changed or copy mismatch: $relative" }
        [pscustomobject]@{ Path = $relative; SHA256 = $copied }
    }
    $hashes | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $work 'backend-sha256.json') -Encoding utf8

    $env:CARGO_TARGET_DIR = Join-Path $work 'cargo-target'
    New-Item -ItemType Directory -Path $env:CARGO_TARGET_DIR -Force | Out-Null
    # Seed immutable release dependencies, not the shared top-level staticlib.
    # Cargo must rebuild the trace crate into this independent target.
    foreach ($part in @('release', 'x86_64-pc-windows-msvc/release')) {
        $seed = Join-Path $root ('target/' + $part)
        if (Test-Path -LiteralPath $seed -PathType Container) {
            & robocopy $seed (Join-Path $env:CARGO_TARGET_DIR $part) /E /XJ /COPY:DAT /DCOPY:DAT /R:1 /W:1 /XF canopy.lib /NFL /NDL /NJH /NJS /NP
            if ($LASTEXITCODE -ge 8) { throw "Rust dependency copy failed: $LASTEXITCODE" }
        }
    }
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = '-C target-feature=+crt-static'
    $env:RUSTC_WRAPPER = ''
    & (Join-Path $PSScriptRoot 'menu-trace-overlay.ps1') -Action Apply
    $overlayApplied = $true
    Push-Location $export
    try {
        $cargoOutput = & cargo rustc --locked -j $Jobs --lib --features native --target x86_64-pc-windows-msvc --release -- --print native-static-libs 2>&1
        $cargoExit = $LASTEXITCODE
        $cargoOutput | ForEach-Object { "$_" } | Set-Content -LiteralPath (Join-Path $work 'cargo-build.log') -Encoding utf8
        if ($cargoExit -ne 0) { throw "Rust build failed: $cargoExit; see cargo-build.log" }
        $line = @($cargoOutput | Where-Object { "$_" -match 'native-static-libs: ' } | Select-Object -Last 1)
        if ($line.Count -ne 1) { throw 'Cargo did not report native static libraries' }
        $rustLibs = (("$($line[0])" -replace '^.*native-static-libs: ', '').Trim() -split '\s+' | Where-Object { $_ -ne 'gpui.lib' -and $_ -notlike '/defaultlib:*' } | Select-Object -Unique) -join ';'
    } finally { Pop-Location }
    & (Join-Path $PSScriptRoot 'menu-trace-overlay.ps1') -Action Restore
    $overlayApplied = $false

    $rustLib = Join-Path $env:CARGO_TARGET_DIR 'x86_64-pc-windows-msvc/release/canopy.lib'
    if (!(Test-Path -LiteralPath $rustLib -PathType Leaf)) { throw 'Isolated canopy.lib missing' }
    $project = Join-Path $native 'src/apps/mplayerc/mpc-be.vcxproj'
    $projectText = [IO.File]::ReadAllText($project)
    $pattern = '<AdditionalDependencies>[^;<]*[\\/]canopy\.lib;[^<]*?libgcc\.a;'
    if ([regex]::Matches($projectText, $pattern).Count -ne 1) { throw 'Unexpected native project dependencies' }
    $replacement = '<AdditionalDependencies>' + $rustLib + ';' + $rustLibs + ';libgcc.a;'
    $projectText = [regex]::Replace($projectText, $pattern, [System.Text.RegularExpressions.MatchEvaluator]{ param($m) $replacement })
    [IO.File]::WriteAllText($project, $projectText, [Text.UTF8Encoding]::new($false))
    if ($projectText.Contains((Join-Path $root 'target/x86_64-pc-windows-msvc/release/canopy.lib'))) { throw 'Project still references shared canopy.lib' }

    $env:MPCBE_MSYS = $msys
    $env:MPCBE_MINGW = Join-Path $msys 'mingw'
    $env:NUMBER_OF_PROCESSORS = "$Jobs"
    $env:MPCBE_BUILD_JOBS = "$Jobs"
    $env:_CL_ = "/MP$Jobs"
    if ($QueueTrace) {
        & (Join-Path $PSScriptRoot 'menu-queue-trace-overlay.ps1') -Action Apply
        $queueOverlayApplied = $true
    }
    $solutionDir = $native.Replace('\', '/') + '/'
    $toolDir = $vctools.Replace('\', '/') + '/'
    & $msbuild $project /nologo /m:1 /nodeReuse:false /p:Configuration=Release /p:Platform=x64 /p:BuildProjectReferences=false "/p:SolutionDir=$solutionDir" "/p:VCToolsInstallDir=$toolDir" '/consoleloggerparameters:Verbosity=minimal' "/flp:LogFile=$work/msbuild.log;Verbosity=normal"
    Check 'Isolated app project build'
    $built = Join-Path $native '_bin/mpc-be_x64/mpc-be64.exe'
    if (!(Test-Path -LiteralPath $built -PathType Leaf)) { throw 'Expected isolated executable missing' }
    $player = Join-Path $work 'target/player'
    New-Item -ItemType Directory -Path $player -Force | Out-Null
    Copy-Item -LiteralPath $built -Destination (Join-Path $player 'MPC-REDUX.exe')
    if ((Hash $built) -ne (Hash (Join-Path $player 'MPC-REDUX.exe'))) { throw 'Executable copy hash mismatch' }
    Write-Host "Trace player: $player/MPC-REDUX.exe"
} finally {
    try {
        if ($queueOverlayApplied) { & (Join-Path $PSScriptRoot 'menu-queue-trace-overlay.ps1') -Action Restore }
        if ($overlayApplied) { & (Join-Path $PSScriptRoot 'menu-trace-overlay.ps1') -Action Restore }
    } finally {
        foreach ($name in $names) { [Environment]::SetEnvironmentVariable($name, $oldEnv[$name], 'Process') }
    }
}
