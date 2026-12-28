$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/../src/update-helper.ps1" -Library
$temp = Join-Path ([IO.Path]::GetTempPath()) ('mpc-update-test-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $temp | Out-Null
try {
    $source = Join-Path $temp 'source'; $target = Join-Path $temp 'target'
    New-Item -ItemType Directory -Path $source,$target | Out-Null
    foreach ($name in $payload) {
        $file = Join-Path $source $name
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $file) | Out-Null
        [IO.File]::WriteAllText($file, "new $name")
    }
    [IO.File]::WriteAllText((Join-Path $target 'MPC-REDUX.exe'), 'old player')
    [IO.File]::WriteAllText((Join-Path $target 'personal.ini'), 'keep me')
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    Add-Type -AssemblyName System.IO.Compression
    $zip = Join-Path $temp 'payload.zip'
    $archive = [IO.Compression.ZipFile]::Open($zip, [IO.Compression.ZipArchiveMode]::Create)
    try { foreach ($name in $payload) { [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, (Join-Path $source $name), $name) | Out-Null } } finally { $archive.Dispose() }
    $hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash
    $work = Join-Path $temp 'work'; New-Item -ItemType Directory -Path $work | Out-Null
    try { Install-Portable $zip ('0' * 64) $target $work; throw 'bad hash accepted' } catch { if ($_.Exception.Message -eq 'bad hash accepted') { throw } }
    if ([IO.File]::ReadAllText((Join-Path $target 'MPC-REDUX.exe')) -ne 'old player') { throw 'Hash failure changed target' }
    $malicious = Join-Path $temp 'malicious.zip'
    $badArchive = [IO.Compression.ZipFile]::Open($malicious, [IO.Compression.ZipArchiveMode]::Create)
    try { [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($badArchive, (Join-Path $source 'MPC-REDUX.exe'), '../outside.exe') | Out-Null } finally { $badArchive.Dispose() }
    $badWork = Join-Path $temp 'bad-work'; New-Item -ItemType Directory -Path $badWork | Out-Null
    $badHash = (Get-FileHash -LiteralPath $malicious -Algorithm SHA256).Hash
    try { Install-Portable $malicious $badHash $target $badWork; throw 'unsafe ZIP accepted' } catch { if ($_.Exception.Message -eq 'unsafe ZIP accepted') { throw } }
    if (Test-Path -LiteralPath (Join-Path $temp 'outside.exe')) { throw 'Unsafe ZIP escaped staging' }
    try { Get-ReleaseFile 'https://example.invalid/payload.zip' (Join-Path $temp 'bad-download') 100; throw 'Untrusted host accepted' } catch { if ($_.Exception.Message -eq 'Untrusted host accepted') { throw } }
    New-Item -ItemType Directory -Path (Join-Path $target 'MPC-BE-LICENSE.txt') | Out-Null
    try { Install-Portable $zip $hash $target $work; throw 'broken target accepted' } catch { if ($_.Exception.Message -eq 'broken target accepted') { throw } }
    if ([IO.File]::ReadAllText((Join-Path $target 'MPC-REDUX.exe')) -ne 'old player') { throw 'Rollback failed' }
    Remove-Item -LiteralPath (Join-Path $target 'MPC-BE-LICENSE.txt')
    $work2 = Join-Path $temp 'work2'; New-Item -ItemType Directory -Path $work2 | Out-Null
    Install-Portable $zip $hash $target $work2
    if ([IO.File]::ReadAllText((Join-Path $target 'MPC-REDUX.exe')) -ne 'new MPC-REDUX.exe') { throw 'Upgrade failed' }
    if ([IO.File]::ReadAllText((Join-Path $target 'personal.ini')) -ne 'keep me') { throw 'Personal file changed' }
    $managedRoot = Join-Path $temp 'scoop-root'
    $managedVersion = Join-Path $managedRoot 'apps/mpc-redux/1.2.3'
    $managedCurrent = Join-Path $managedRoot 'apps/mpc-redux/current'
    New-Item -ItemType Directory -Force -Path $managedVersion,$managedCurrent | Out-Null
    [IO.File]::WriteAllText((Join-Path $managedVersion 'MPC-REDUX.exe'), 'fake')
    [IO.File]::WriteAllText((Join-Path $managedCurrent 'MPC-REDUX.exe'), 'fake')
    [IO.File]::WriteAllText((Join-Path $managedCurrent 'manifest.json'), '{}')
    if (!(Find-Scoop (Join-Path $managedVersion 'MPC-REDUX.exe') $managedRoot '') -or (Find-Scoop (Join-Path $target 'MPC-REDUX.exe') $managedRoot '')) { throw 'Scoop detection failed' }
    $powershell = Join-Path $env:SystemRoot 'System32/WindowsPowerShell/v1.0/powershell.exe'
    $child = Start-Process -FilePath $powershell -ArgumentList '-NoProfile', '-NonInteractive', '-Command', 'Start-Sleep -Seconds 2' -PassThru -WindowStyle Hidden
    $processPath = $child.Path; $processStarted = $child.StartTime.ToFileTimeUtc()
    try { Wait-Player $child.Id ($processStarted + 1) $processPath; throw 'Wrong process identity accepted' } catch { if ($_.Exception.Message -eq 'Wrong process identity accepted') { throw } }
    Wait-Player $child.Id $processStarted $processPath
    if (!$child.HasExited) { throw 'Wait returned while player was running' }
    Wait-Player 2147483647 $processStarted $processPath # Already exited before helper startup
    $fake = Join-Path $temp 'scoop.ps1'; $env:MPC_FAKE_LOG = Join-Path $temp 'calls.txt'
    @'
Add-Content -LiteralPath $env:MPC_FAKE_LOG -Value ($args -join ' ')
if ($env:MPC_FAKE_FAIL -eq '1') { exit 3 }
exit 0
'@ | Set-Content -LiteralPath $fake
    Invoke-ScoopUpdate $fake $false
    $calls = @(Get-Content -LiteralPath $env:MPC_FAKE_LOG)
    if ($calls.Count -ne 2 -or $calls[0] -ne 'update' -or $calls[1] -ne 'update mpc-redux') { throw 'Wrong Scoop command sequence' }
    Remove-Item -LiteralPath $env:MPC_FAKE_LOG
    $env:MPC_FAKE_FAIL = '1'
    try { Invoke-ScoopUpdate $fake $false; throw 'Scoop failure accepted' } catch { if ($_.Exception.Message -eq 'Scoop failure accepted') { throw } }
    if (@(Get-Content -LiteralPath $env:MPC_FAKE_LOG).Count -ne 1) { throw 'Second Scoop command ran after failure' }
    'Offline updater fixtures passed'
} finally {
    Remove-Item Env:MPC_FAKE_LOG,Env:MPC_FAKE_FAIL -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $temp -Recurse -Force -ErrorAction SilentlyContinue
}
