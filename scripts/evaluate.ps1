$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
if (!(Test-Path Cargo.toml)) { 0; exit 0 }
$results = cargo test --workspace --locked --lib --tests -- --format pretty 2>&1
if ($LASTEXITCODE -ne 0) { $results | Out-Host; throw 'Test suite failed' }
$count = 0
foreach ($area in 'timeline','appearance','hotkeys','settings','subtitles','torrent','playback','icons') {
    if ($results -match "^test (.*::)?$area(::|_).* \.\.\. ok$") { $count++ }
}
$count
