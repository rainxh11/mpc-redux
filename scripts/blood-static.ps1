# Build only the Blood COFF archive. Run in a child PowerShell process.
param(
    [string]$Source = (Join-Path $PSScriptRoot '../blood'),
    [string]$Out = (Join-Path $PSScriptRoot '../.cache/blood-build'),
    [string]$Package = 'redux',
    [string]$TestFile,
    [switch]$Verify
)
. "$PSScriptRoot/blood-env.ps1"
$ErrorActionPreference = 'Stop'
function Assert-Exit([string]$Step) {
    if ($LASTEXITCODE -ne 0) { throw "$Step failed with code $LASTEXITCODE" }
}
# Blood can exit successfully after falling back to a different checkout stored
# in its database. Treat that warning as a failure for every source operation.
function Invoke-Blood([string]$Step, [string[]]$BloodArguments) {
    $log = Join-Path $build ('blood-output-' + [guid]::NewGuid().ToString('N') + '.log')
    try {
        & blood @BloodArguments *> $log
        $exit = $LASTEXITCODE
        $wrongRoot = $false
        Get-Content -LiteralPath $log | ForEach-Object {
            Write-Host $_
            if ($_ -match 'belongs to workspace|using its checkout root') { $wrongRoot = $true }
        }
        if ($wrongRoot) { throw "$Step refused: Blood selected a different workspace root for $source" }
        if ($exit -ne 0) { throw "$Step failed with code $exit" }
    } finally {
        if (Test-Path -LiteralPath $log) { Remove-Item -LiteralPath $log }
    }
}
$source = (Resolve-Path -LiteralPath $Source).Path
$build = (New-Item -ItemType Directory -Force -Path $Out).FullName
$env:REDUX_BLOOD_OUT = $build
$wrapper = Join-Path $build 'blood-clang.exe'
$wrapperSource = Join-Path $PSScriptRoot 'blood-clang.rs'
if (!(Test-Path -LiteralPath $wrapper) -or (Get-Item $wrapperSource).LastWriteTimeUtc -gt (Get-Item $wrapper).LastWriteTimeUtc) {
    & rustc --edition 2024 $wrapperSource -o $wrapper
    Assert-Exit 'Build Blood compiler adapter'
}
$env:BLOOD_CC = $wrapper
$env:REDUX_CODEC_ADAPTER = $null
if (Test-Path -LiteralPath "$source/codecs/decode.c") {
    if (!$env:REDUX_FFMPEG) { $env:REDUX_FFMPEG = & "$PSScriptRoot/blood-codecs.ps1" }
    $env:Path = "$env:REDUX_FFMPEG/bin;$env:Path"
    $objects = foreach ($unit in Get-ChildItem -LiteralPath "$source/codecs" -File -Filter '*.c') {
        $object = "$build/redux_$($unit.BaseName).obj"
        & $env:REDUX_CLANG -std=c11 -O2 -fms-runtime-lib=dll -c $unit.FullName -I "$env:REDUX_FFMPEG/include" -o $object
        Assert-Exit "Compile $($unit.Name)"
        $object
    }
    $env:REDUX_CODEC_ADAPTER = "$build/redux_codec.lib"
    & llvm-lib.exe "/OUT:$env:REDUX_CODEC_ADAPTER" @objects
    Assert-Exit 'Archive FFmpeg ABI adapter'
    Set-Content -LiteralPath "$build/ffmpeg.path" -Value $env:REDUX_FFMPEG
}
Push-Location $source
try {
    if ($TestFile) {
        Invoke-Blood "Blood tests for $TestFile" @('test','--engine','native',$TestFile)
        return
    }
    if ($Verify) {
        Invoke-Blood 'Blood tests' @('test','--engine','native')
        Invoke-Blood 'Blood check' @('check')
        Invoke-Blood 'Blood lint' @('lint')
    }
    # A fresh output name forces the final link step even on a warm object cache.
    # The DLL only validates the compiler's reference link. Never ship it or its
    # import library. The Rust target consumes the separately generated archive.
    $archive = Join-Path $build 'redux_blood.lib'
    $temp = Join-Path $build ('codegen-' + [guid]::NewGuid().ToString('N'))
    if (Test-Path -LiteralPath $archive) { Remove-Item -LiteralPath $archive }
    try {
        Invoke-Blood 'Blood code generation' @('build',$Package,'--emit','cdylib','--release','--emit-header',"$build/redux_blood.h",'-o',"$temp.dll")
        if (!(Test-Path -LiteralPath $archive)) { throw 'Blood did not produce a COFF archive.' }
        $names = & llvm-nm.exe --defined-only --extern-only $archive
        Assert-Exit 'Read COFF symbols'
        if (!($names -match ' T blood_last_trap_code$') -or !($names -match ' T redux_')) {
            throw 'Archive lacks the Blood runtime or backend exports.'
        }
    } catch {
        if (Test-Path -LiteralPath $archive) { Remove-Item -LiteralPath $archive }
        throw
    } finally {
        foreach ($file in "$temp.dll","$temp.lib","$temp.exp") {
            if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file }
        }
    }
} finally { Pop-Location }
