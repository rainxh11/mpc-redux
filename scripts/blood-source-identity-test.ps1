$ErrorActionPreference = 'Stop'
Set-Location (Split-Path -Parent $PSScriptRoot)
$base = (New-Item -ItemType Directory -Force -Path (Join-Path $env:TEMP ('blood-build-source-identity-' + [guid]::NewGuid().ToString('N')))).FullName
foreach ($item in @(@('source-a','redux_identity_a'),@('source-b','redux_identity_b'))) {
    $source = Join-Path $base $item[0]
    New-Item -ItemType Directory -Force $source | Out-Null
    'Package { name: "redux", ffi: Ffi { symbols: ["redux_*"] } }' | Set-Content -Encoding utf8 (Join-Path $source 'package.blood')
    @("@export(`"$($item[1])`")",'pub fn identity() -> i32 { 41 }') | Set-Content -Encoding utf8 (Join-Path $source 'identity.blood')
}
if (-not $env:BLOOD_DB) { throw 'Set BLOOD_DB to a private location outside the checkout' }
$tempRoot = Join-Path ([IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($env:BLOOD_DB))) ('source-identity-' + [guid]::NewGuid().ToString('N'))
if (-not $env:REDUX_FFMPEG) { throw 'Set REDUX_FFMPEG to the intended SDK' }
$env:REDUX_TEST_FFMPEG = Join-Path $env:REDUX_FFMPEG 'bin/ffmpeg.exe'
$env:REDUX_TEST_FFPROBE = Join-Path $env:REDUX_FFMPEG 'bin/ffprobe.exe'
$env:RUSTC_WRAPPER = ''
$workspaceA = Join-Path $base 'workspace-a'
$workspaceB = Join-Path $base 'workspace-b'
foreach ($entry in @(@($workspaceA,'source-a'),@($workspaceB,'source-b'))) {
    $workspace = $entry[0]
    New-Item -ItemType Directory -Force -Path (Join-Path $workspace 'scripts'),(Join-Path $workspace 'crates/blood-ui'),(Join-Path $workspace 'blood') | Out-Null
    Copy-Item -LiteralPath (Join-Path $base "$($entry[1])/package.blood"),(Join-Path $base "$($entry[1])/identity.blood") -Destination (Join-Path $workspace 'blood') -Force
    Copy-Item -LiteralPath scripts/blood-static.ps1,scripts/blood-env.ps1,scripts/blood-clang.rs -Destination (Join-Path $workspace 'scripts') -Force
    'test "identity works" { assert(identity() == 41) }' | Set-Content -Encoding utf8 (Join-Path $workspace 'blood/identity_tests.blood')
}
$exe = Join-Path $base 'build-script-test.exe'
& rustc --edition 2024 crates/blood-ui/build.rs -o $exe
if ($LASTEXITCODE) { throw 'Could not compile build script' }
$out = Join-Path $base 'shared-target-output'
New-Item -ItemType Directory -Force $out | Out-Null
$env:REDUX_FFMPEG | Set-Content -Encoding utf8 (Join-Path $out 'ffmpeg.path')
$env:OUT_DIR = $out
$env:TARGET = 'x86_64-pc-windows-msvc'
$env:CARGO_FEATURE_BACKEND = '1'
$env:BLOOD_DB = Join-Path $tempRoot 'shared-db'
function Invoke-Compiled([string]$Workspace, [string]$Label, [bool]$ExpectSuccess) {
    $env:CARGO_MANIFEST_DIR = Join-Path $Workspace 'crates/blood-ui'
    $env:REDUX_BLOOD_INPUTS = & ./scripts/blood-digest.ps1 -Source (Join-Path $Workspace 'blood')
    & $exe *> (Join-Path $base "$Label.log")
    $code = $LASTEXITCODE
    if (($code -eq 0) -ne $ExpectSuccess) { Get-Content (Join-Path $base "$Label.log"); throw "$Label unexpected exit $code" }
}
Invoke-Compiled $workspaceA 'compiled-a' $true
$aSymbols = & llvm-nm.exe --defined-only --extern-only (Join-Path $out 'redux_blood.lib')
if (!($aSymbols -match ' T redux_identity_a$') -or ($aSymbols -match ' T redux_identity_b$')) { throw 'A archive has wrong symbols' }
Invoke-Compiled $workspaceB 'compiled-b-shared' $false
if (!(Select-String -Quiet -Path (Join-Path $base 'compiled-b-shared.log') -Pattern 'different workspace root')) { throw 'Missing wrong-root rejection' }
if (Test-Path (Join-Path $out 'redux_blood.lib')) { throw 'Rejected archive was retained' }
$env:BLOOD_DB = Join-Path $tempRoot 'b-db'
Invoke-Compiled $workspaceB 'compiled-b-isolated' $true
$bSymbols = & llvm-nm.exe --defined-only --extern-only (Join-Path $out 'redux_blood.lib')
if (!($bSymbols -match ' T redux_identity_b$') -or ($bSymbols -match ' T redux_identity_a$')) { throw 'B archive has wrong symbols' }
$copy = Join-Path $base 'same-bytes-copy'
New-Item -ItemType Directory -Force $copy | Out-Null
Copy-Item -LiteralPath (Join-Path $workspaceA 'blood/package.blood'),(Join-Path $workspaceA 'blood/identity.blood'),(Join-Path $workspaceA 'blood/identity_tests.blood') -Destination $copy -Force
$d1 = & ./scripts/blood-digest.ps1 -Source (Join-Path $workspaceA 'blood')
$d2 = & ./scripts/blood-digest.ps1 -Source $copy
if ($d1 -eq $d2) { throw 'Identical bytes in distinct checkout roots have identical digest' }
Write-Host 'Compiled script switched roots, rejected shared wrong-root DB, and built correct isolated A/B archives; path-sensitive digest passed.'

# Exercise the same guarded invocation used for native tests, check and lint.
. ./scripts/blood-env.ps1
$build = $base
$source = Join-Path $workspaceA 'blood'
$env:BLOOD_DB = Join-Path $tempRoot 'guards-db'
$tokens = $null; $errors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseFile((Resolve-Path scripts/blood-static.ps1).ProviderPath, [ref]$tokens, [ref]$errors)
$guard = $ast.Find({param($n) $n -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq 'Invoke-Blood'}, $true)
if (!$guard -or $errors.Count) { throw 'Cannot load Blood invocation guard' }
. ([scriptblock]::Create($guard.Extent.Text))
$verbs = @(@('test','--engine','native'),@('check'),@('lint'))
Push-Location $source
try { foreach ($verb in $verbs) { Invoke-Blood "baseline $($verb[0])" $verb } } finally { Pop-Location }
$source = Join-Path $workspaceB 'blood'
Push-Location $source
try {
    foreach ($verb in $verbs) {
        $caught = $false
        try { Invoke-Blood "wrong root $($verb[0])" $verb } catch { if ($_.Exception.Message -notmatch 'different workspace root') { throw }; $caught = $true }
        if (!$caught) { throw "Wrong-root $($verb[0]) accepted" }
        Write-Host "Rejected wrong-root $($verb[0])"
    }
} finally { Pop-Location }
