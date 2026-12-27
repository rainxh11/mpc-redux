#Requires -Version 5.1
#Requires -Modules @{ ModuleName = 'BuildHelpers'; ModuleVersion = '2.0.1' }
#Requires -Modules @{ ModuleName = 'Pester'; ModuleVersion = '5.2.0' }

# Scoop's template tests recursively inspect every file. Stage only the bucket
# so they do not impose Scoop formatting rules on the player source tree.
$testDir = Join-Path ([IO.Path]::GetTempPath()) ('mpc-redux-scoop-tests-' + [Guid]::NewGuid())
$previousCI = $env:CI
try {
    New-Item -ItemType Directory -Path (Join-Path $testDir 'bucket') -Force | Out-Null
    Copy-Item "$PSScriptRoot/../bucket/*.json" (Join-Path $testDir 'bucket')
    Copy-Item "$PSScriptRoot/*.ps1" $testDir
    Copy-Item "$PSScriptRoot/../Scoop-Bucket.Tests.ps1" $testDir
    $env:CI = 'false'
    $pesterConfig = New-PesterConfiguration -Hashtable @{
        Run = @{ Path = $testDir; PassThru = $true }
        Output = @{ Verbosity = 'Detailed' }
    }
    $result = Invoke-Pester -Configuration $pesterConfig
    if ($result.Result -ne 'Passed' -or $result.PassedCount -lt 1) {
        throw 'Scoop bucket validation failed.'
    }
} finally {
    $env:CI = $previousCI
    Remove-Item -LiteralPath $testDir -Recurse -Force -ErrorAction SilentlyContinue
}
