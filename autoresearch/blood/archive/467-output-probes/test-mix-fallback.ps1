# Test-only source injection into a disposable checkout, never the working tree.
param([Parameter(Mandatory)][string]$Snapshot,[Parameter(Mandatory)][string]$Workspace)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath $Workspace).Path
$snap=(Resolve-Path -LiteralPath $Snapshot).Path
$scratch=Join-Path $root '.temp'
if(!$snap.StartsWith($scratch+'\',[StringComparison]::OrdinalIgnoreCase) -or $snap -eq $root){throw 'Choose a clean snapshot under .temp'}
for($node=Get-Item -LiteralPath $snap; $node; $node=$node.Parent) {
    if($node.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Redirected directory'}
}
if(!$env:BLOOD_DB -or !$env:REDUX_FFMPEG -or !$env:CARGO_TARGET_DIR){throw 'Prepare independent build and compiler directories first'}
$env:TEMP=$env:TMP=$env:TMPDIR=(New-Item -ItemType Directory -Force -Path "$snap/.temp").FullName
$env:MPC_REDUX_CONFIG_DIR=(New-Item -ItemType Directory -Force -Path "$snap/.temp/profile").FullName
$env:REDUX_BLOOD_INPUTS=& "$snap/scripts/blood-digest.ps1"
$env:PATH="$env:REDUX_FFMPEG\bin;$env:PATH"
$proof=$scratch
$tag='independent'
Set-Location -LiteralPath $snap

$f=Join-Path $snap 'crates/blood-ui/src/audio_output.rs'
$code=Get-Content -LiteralPath $f -Raw
$fmt='let fmt = WAVEFORMATEX { wFormatTag: 1, nChannels: 2, nSamplesPerSec: 48_000, nAvgBytesPerSec: 192_000, nBlockAlign: 4, wBitsPerSample: 16, cbSize: 0 };'
$unsupported='let fmt = WAVEFORMATEX { wFormatTag: 6, nChannels: 1, nSamplesPerSec: 8_000, nAvgBytesPerSec: 8_000, nBlockAlign: 1, wBitsPerSample: 8, cbSize: 0 };'
$success='PcmFormat::stereo16()'
$hook='    mod polling_tests {'
foreach($old in @($fmt,$hook)){if($code.Split($old,[StringSplitOptions]::None).Count -ne 2){throw "Not unique $old"}}
$code=$code.Replace($fmt,$unsupported)
$code=[regex]::Replace($code,'(?m)^                    PcmFormat::stereo16\(\)\s*\r?$', '                    panic!("negative control unexpectedly admitted 8 kHz A-law")')
if(!$code.Contains('negative control unexpectedly')){throw 'Missing initialization guard'}
$extra=Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'mix-test.rs')
$code=$code.Replace($hook, $extra + [Environment]::NewLine + '    #[cfg(test)]' + [Environment]::NewLine + $hook)
[IO.File]::WriteAllText($f,$code)
$log="$proof/$tag-mix.log"
& cargo test --locked -j 2 -p mpc-blood-ui --features backend --lib -- real_mix_experiment --test-threads=1 --nocapture *> $log
$rc=$LASTEXITCODE
Get-Content $log -Tail 22 |ForEach-Object{$_.Substring(0,[Math]::Min(205,$_.Length))}
if($rc){exit $rc}
if(@(Select-String -LiteralPath $log -Pattern 'NEGOTIATED\|event=').Count -ne 4){throw 'Missing negotiated stream checks'}
if(!(Select-String -LiteralPath $log -Pattern 'test result: ok. 1 passed; 0 failed' -Quiet)){throw 'No successful test'}
exit 0
