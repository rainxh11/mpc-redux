# Check a saved libtest --list against the actual area selectors, without running Cargo.
param(
    [Parameter(Mandatory)][string]$ListPath,
    [string]$RunnerPath = (Join-Path $PSScriptRoot 'test-blood.ps1'),
    [switch]$AllowMissingSummary
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$tokens = $null; $errors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseFile((Resolve-Path -LiteralPath $RunnerPath).ProviderPath, [ref]$tokens, [ref]$errors)
if ($errors.Count) { throw "Runner parse error: $($errors[0])" }
$conversion = @($ast.FindAll({ param($n) $n -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -ceq 'ConvertTo-TestFilters' }, $true))
if ($conversion.Count -ne 1) { throw 'Expected exactly one selector conversion function' }
. ([scriptblock]::Create($conversion[0].Extent.Text))
$commands = @($ast.FindAll({ param($n) $n -is [System.Management.Automation.Language.CommandAst] -and $n.GetCommandName() -ceq 'Test-Backend' }, $true))
if (!$commands.Count) { throw 'No backend area selectors found' }
$filters = @()
foreach ($command in $commands) {
    if ($command.CommandElements.Count -lt 3) { throw 'Invalid backend selector call' }
    try { $modules = @($command.CommandElements[1].SafeGetValue()) } catch { throw 'Backend selectors must be static literal arrays' }
    if (!$modules.Count -or @($modules | Where-Object { $_ -isnot [string] -or $_.Length -eq 0 }).Count) { throw 'Invalid backend selector' }
    $filters += ConvertTo-TestFilters $modules
}
$names = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
$summary = $null
foreach ($line in Get-Content -LiteralPath $ListPath) {
    if ($line -cmatch '^([^\s:]+(?:::[^\s:]+)*): test$') {
        if (!$names.Add($Matches[1])) { throw "Duplicate listed test: $($Matches[1])" }
    } elseif ($line -cmatch '^(\d+) tests?, 0 benchmarks?$') {
        if ($null -ne $summary) { throw 'Duplicate list summary' }
        $summary = [int]$Matches[1]
    } elseif ($line -cnotmatch '^\s*$') { throw "Invalid list line: $line" }
}
if (!$names.Count) { throw 'Empty test list' }
if ($null -eq $summary -and !$AllowMissingSummary) { throw 'Missing test list summary' }
if ($null -ne $summary -and $summary -ne $names.Count) { throw 'Test list summary count mismatch' }
$missing = @($names | Where-Object {
    $name = $_
    !@($filters | Where-Object { $name.Contains($_) }).Count
} | Sort-Object)
if ($missing.Count) { throw "Unselected tests ($($missing.Count)):`n$($missing -join "`n")" }
Write-Host "Covered $($names.Count) listed tests using $($filters.Count) area filters."
