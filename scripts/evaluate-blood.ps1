# Fixed integrated check for the single Blood backend experiment.
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    $areas = 'transport','playlist','subtitles','audio','video','settings','decode','link','player','legacy'
    $score = 0
    foreach ($area in $areas) {
        if (!(Test-Path -LiteralPath scripts/test-blood.ps1)) { continue }
        & pwsh -NoProfile -File scripts/test-blood.ps1 -Area $area 2>&1 | Out-Host
        if ($LASTEXITCODE -eq 0) { $score++ }
        else { [Console]::Error.WriteLine("Failed area $area") }
    }
    $score
} finally { Pop-Location }
