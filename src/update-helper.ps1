param([string]$Version, [string]$Executable, [int]$PlayerId, [long]$Started, [switch]$Library)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2

$payload = @('MPC-REDUX.exe', 'MPC-BE-LICENSE.txt', 'fonts/Geist/OFL.txt', 'fonts/JetBrainsMono/OFL.txt', 'fonts/JetBrainsMono/Nerd-Fonts-LICENSE.txt')

function Find-Scoop([string]$exe, [string]$userRoot, [string]$globalRoot) {
    if (!(Test-Path -LiteralPath $exe -PathType Leaf)) { return $null }
    $actual = (Get-Item -LiteralPath $exe).FullName
    foreach ($candidate in @(@($userRoot, $false), @($globalRoot, $true))) {
        if (!$candidate[0]) { continue }
        $app = Join-Path $candidate[0] 'apps/mpc-redux'
        $current = Join-Path $app 'current/MPC-REDUX.exe'
        # Resolve junctions, and insist on a Scoop manifest so ordinary copies
        # near a Scoop directory cannot be mistaken for managed installs.
        if (!(Test-Path -LiteralPath (Join-Path $app 'current/manifest.json')) -or !(Test-Path -LiteralPath $current)) { continue }
        $resolvedExe = (Get-Item -LiteralPath $exe).FullName
        $resolvedCurrent = (Get-Item -LiteralPath $current).FullName
        $exeParent = (Get-Item -LiteralPath (Split-Path -Parent $resolvedExe)).FullName
        $currentParent = (Get-Item -LiteralPath (Split-Path -Parent $resolvedCurrent)).FullName
        if ($exeParent -ieq $currentParent -and $actual -ieq $resolvedCurrent) { return @{ Global = $candidate[1] } }
        $versionDir = Split-Path -Leaf $exeParent
        if ($versionDir -match '^\d+\.\d+\.\d+$' -and $exeParent -ieq (Join-Path $app $versionDir)) { return @{ Global = $candidate[1] } }
    }
    return $null
}

function Invoke-ScoopUpdate([string]$scoop, [bool]$global) {
    $powershell = Join-Path $env:SystemRoot 'System32/WindowsPowerShell/v1.0/powershell.exe'
    & $powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File $scoop update
    if ($LASTEXITCODE -ne 0) { throw 'scoop update failed' }
    if ($global) { & $powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File $scoop update mpc-redux --global } else { & $powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File $scoop update mpc-redux }
    if ($LASTEXITCODE -ne 0) { throw 'scoop update mpc-redux failed' }
}

function Assert-OrdinaryPath([string]$path) {
    if (Test-Path -LiteralPath $path) {
        $item = Get-Item -LiteralPath $path -Force
        if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Reparse point: $path" }
    }
}

function Install-Portable([string]$zip, [string]$expectedHash, [string]$target, [string]$work) {
    if ($expectedHash -notmatch '^[0-9a-fA-F]{64}$' -or (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ine $expectedHash) { throw 'Archive checksum mismatch' }
    Assert-OrdinaryPath $target
    $stage = Join-Path $work 'stage'; $backup = Join-Path $work 'backup'
    New-Item -ItemType Directory -Path $stage,$backup | Out-Null
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [IO.Compression.ZipFile]::OpenRead($zip)
    try {
        $seen = @{}; $total = 0L
        foreach ($entry in $archive.Entries) {
            $name = $entry.FullName
            if ($name -cnotin $payload -or $seen.ContainsKey($name) -or $entry.Length -le 0 -or $entry.Length -gt 200MB) { throw "Unexpected ZIP entry: $name" }
            $seen[$name] = $true; $total += $entry.Length
            if ($total -gt 250MB) { throw 'ZIP payload too large' }
            $dest = Join-Path $stage $name
            New-Item -ItemType Directory -Force -Path (Split-Path -Parent $dest) | Out-Null
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $dest)
        }
        if ($seen.Count -ne $payload.Count) { throw 'Incomplete ZIP payload' }
    } finally { $archive.Dispose() }
    $installed = New-Object 'System.Collections.Generic.List[string]'
    $backedUp = New-Object 'System.Collections.Generic.List[string]'
    try {
        foreach ($name in $payload) {
            $dest = Join-Path $target $name
            $parent = Split-Path -Parent $dest
            $cursor = $target
            $parts = $name -split '/'
            for ($index = 0; $index -lt $parts.Count - 1; $index++) {
                $part = $parts[$index]
                $cursor = Join-Path $cursor $part
                Assert-OrdinaryPath $cursor
                if (!(Test-Path -LiteralPath $cursor)) { New-Item -ItemType Directory -Path $cursor | Out-Null }
            }
            Assert-OrdinaryPath $dest
            if (Test-Path -LiteralPath $dest) {
                if (!(Test-Path -LiteralPath $dest -PathType Leaf)) { throw "Not a file: $dest" }
                $saved = Join-Path $backup $name
                New-Item -ItemType Directory -Force -Path (Split-Path -Parent $saved) | Out-Null
                Move-Item -LiteralPath $dest -Destination $saved
                $backedUp.Add($name)
            }
            Move-Item -LiteralPath (Join-Path $stage $name) -Destination $dest
            $installed.Add($name)
        }
    } catch {
        foreach ($name in $installed) { Remove-Item -LiteralPath (Join-Path $target $name) -Force -ErrorAction SilentlyContinue }
        foreach ($name in $backedUp) { Move-Item -LiteralPath (Join-Path $backup $name) -Destination (Join-Path $target $name) -Force -ErrorAction Continue }
        throw
    }
}

function Get-ReleaseFile([string]$url, [string]$destination, [long]$limit) {
    Add-Type -AssemblyName System.Net.Http
    $handler = New-Object Net.Http.HttpClientHandler
    $handler.AllowAutoRedirect = $false
    $client = New-Object Net.Http.HttpClient($handler)
    $client.Timeout = [TimeSpan]::FromMinutes(5)
    $client.DefaultRequestHeaders.UserAgent.ParseAdd('MPC-REDUX-Updater')
    try {
        for ($i = 0; $i -lt 5; $i++) {
            $uri = [Uri]$url
            if ($uri.Scheme -cne 'https' -or $uri.Host -cnotin @('github.com','objects.githubusercontent.com','release-assets.githubusercontent.com')) { throw 'Untrusted download redirect' }
            $response = $client.GetAsync($uri, [Net.Http.HttpCompletionOption]::ResponseHeadersRead).GetAwaiter().GetResult()
            if ([int]$response.StatusCode -in @(301,302,303,307,308)) {
                $url = ([Uri]::new($uri, $response.Headers.Location)).AbsoluteUri; $response.Dispose(); continue
            }
            $response.EnsureSuccessStatusCode() | Out-Null
            if ($response.Content.Headers.ContentLength -gt $limit) { throw 'Download too large' }
            $stream = $response.Content.ReadAsStreamAsync().GetAwaiter().GetResult()
            $output = [IO.File]::Open($destination, [IO.FileMode]::CreateNew)
            try {
                $buffer = New-Object byte[] 65536; $size = 0L
                while (($n = $stream.Read($buffer, 0, $buffer.Length)) -gt 0) {
                    $size += $n; if ($size -gt $limit) { throw 'Download too large' }
                    $output.Write($buffer, 0, $n)
                }
            } finally { $output.Dispose(); $stream.Dispose(); $response.Dispose() }
            return
        }
        throw 'Too many redirects'
    } finally { $client.Dispose(); $handler.Dispose() }
}

function Wait-Player([int]$processId, [long]$started, [string]$exe) {
    # A quick exit can beat PowerShell startup. A live, reused PID must
    # still pass both the creation time and executable checks.
    $player = Get-Process -Id $processId -ErrorAction SilentlyContinue
    if (!$player) { return }
    if ($player.StartTime.ToFileTimeUtc() -ne $started -or $player.Path -ine $exe) { throw 'Player process changed' }
    $player.WaitForExit()
}

if ($Library) { return }
$work = ''
try {
    if ($Version -notmatch '^\d+\.\d+\.\d+$' -or (Split-Path -Leaf $Executable) -ine 'MPC-REDUX.exe' -or !(Test-Path -LiteralPath $Executable -PathType Leaf)) { throw 'Invalid update request' }
    Wait-Player $PlayerId $Started $Executable
    $userRoot = if ($env:SCOOP) { $env:SCOOP } else { Join-Path $env:USERPROFILE 'scoop' }
    $globalRoot = if ($env:SCOOP_GLOBAL) { $env:SCOOP_GLOBAL } else { Join-Path $env:ProgramData 'scoop' }
    $scoop = Find-Scoop $Executable $userRoot $globalRoot
    if ($scoop) {
        $command = Join-Path $userRoot 'apps/scoop/current/bin/scoop.ps1'
        if (!(Test-Path -LiteralPath $command -PathType Leaf)) { throw 'Scoop command not found' }
        Invoke-ScoopUpdate $command $scoop.Global
    } else {
        $target = Split-Path -Parent $Executable
        $work = Join-Path $target ('.mpc-update-' + [Guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Path $work | Out-Null
        $success = $false
        try {
            $name = "MPC-REDUX-$Version-portable.zip"
            $base = "https://github.com/rainxh11/mpc-redux/releases/download/v$Version/$name"
            $zip = Join-Path $work 'payload.zip'; $sum = Join-Path $work 'sha256.txt'
            Get-ReleaseFile "$base.sha256" $sum 16384
            $content = [IO.File]::ReadAllText($sum).Trim()
            if ($content -cnotmatch ('^([0-9a-fA-F]{64})  ' + [regex]::Escape($name) + '$')) { throw 'Invalid checksum file' }
            $hash = $Matches[1]
            Get-ReleaseFile $base $zip 250MB
            Install-Portable $zip $hash $target $work
            $success = $true
        } finally {
            # Keep the backup for recovery if an update or rollback fails.
            if ($success) { Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue }
        }
    }
} catch {
    $log = Join-Path $env:TEMP 'MPC-REDUX-update-error.log'
    [IO.File]::WriteAllText($log, ("Update failed: " + $_.Exception.Message + "`r`nRecovery files: " + $work))
} finally {
    Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue
}
