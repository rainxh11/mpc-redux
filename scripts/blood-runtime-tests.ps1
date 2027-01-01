$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/blood-codecs.ps1" -FunctionsOnly
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
public static class TestTag {
 [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)] static extern bool CreateSymbolicLink(string link, string target, int flags);
 public static int Link(string link, string target) { return CreateSymbolicLink(link,target,2) ? 0 : Marshal.GetLastWin32Error(); }
 [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)] static extern SafeFileHandle CreateFile(string p, uint a, uint s, IntPtr sa, uint d, uint f, IntPtr t);
 [DllImport("kernel32.dll", SetLastError=true)] static extern bool DeviceIoControl(SafeFileHandle h, uint c, byte[] input, int n, IntPtr o, int on, out int got, IntPtr ov);
 public static int Set(string path) { using (var h=CreateFile(path,0x40000000,0,IntPtr.Zero,3,0x00200000,IntPtr.Zero)) { if(h.IsInvalid)return Marshal.GetLastWin32Error(); byte[] b=new byte[24]; b[0]=0x44; b[1]=0x5a; var g=Guid.NewGuid().ToByteArray(); Array.Copy(g,0,b,8,16); int n; if(!DeviceIoControl(h,0x000900A4,b,b.Length,IntPtr.Zero,0,out n,IntPtr.Zero))return Marshal.GetLastWin32Error(); return 0; } }
}

"@
$base = Join-Path $env:TEMP ('runtime-tests-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $base | Out-Null
function Expect-Failure([scriptblock]$Action, [string]$Label) {
    $failed = $false
    try { & $Action } catch { $failed = $true }
    if (-not $failed) { throw "Expected failure: $Label" }
}
try {
    $sdk = Join-Path $base 'sdk'; $stage = Join-Path $base 'stage'
    New-Item -ItemType Directory -Path $sdk,$stage | Out-Null
    $source = Join-Path $sdk 'avcodec-62.dll'; $dest = Join-Path $stage 'avcodec-62.dll'
    [IO.File]::WriteAllBytes($source, [byte[]](0..255))
    $hash = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash
    Copy-BloodRuntimeFile -Source $source -Destination $dest -ExpectedHash $hash -AllowSparse
    if ((Get-FileHash -LiteralPath $dest -Algorithm SHA256).Hash -ne $hash) { throw 'Cold copy differs' }
    Copy-BloodRuntimeFile -Source $source -Destination $dest -ExpectedHash $hash -AllowSparse
    if ((Get-FileHash -LiteralPath $dest -Algorithm SHA256).Hash -ne $hash) { throw 'Warm copy differs' }
    Expect-Failure { Copy-BloodRuntimeFile -Source $source -Destination (Join-Path $stage 'bad.dll') -ExpectedHash ('0' * 64) -AllowSparse } 'bad source hash'
    if (Test-Path -LiteralPath (Join-Path $stage 'bad.dll')) { throw 'Failed copy left destination' }
    Copy-BloodRuntimeFile -Source $source -Destination $dest -ExpectedHash $hash -ReplaceVerified
    if ((Get-FileHash -LiteralPath $dest -Algorithm SHA256).Hash -ne $hash) { throw 'Verified replacement differs' }
    $held = [IO.File]::Open($dest, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::Read)
    try { Expect-Failure { Copy-BloodRuntimeFile -Source $source -Destination $dest -ExpectedHash $hash -ReplaceVerified } 'locked replacement rollback' }
    finally { $held.Dispose() }
    if ((Get-FileHash -LiteralPath $dest).Hash -ne $hash) { throw 'Locked replacement changed original' }
    [IO.File]::WriteAllText($dest, 'unrelated sentinel')
    Expect-Failure { Copy-BloodRuntimeFile -Source $source -Destination $dest -ExpectedHash $hash -AllowSparse } 'unrelated destination'
    if ([IO.File]::ReadAllText($dest) -ne 'unrelated sentinel') { throw 'Unrelated destination changed' }
    Expect-Failure { Copy-BloodRuntimeFile -Source $source -Destination $dest -ExpectedHash $hash -ReplaceVerified } 'unrelated replacement'
    if ([IO.File]::ReadAllText($dest) -ne 'unrelated sentinel') { throw 'Replacement changed unrelated destination' }
    $tagged = Join-Path $sdk 'tagged.dll'
    [IO.File]::WriteAllBytes($tagged, [byte[]](0..255))
    $tagStatus = [TestTag]::Set($tagged)
    if ($tagStatus -ne 0) { throw "Failed to create synthetic 0x5a44 reparse fixture: $tagStatus" }
    try {
        $staged = Join-Path $stage 'tagged.dll'
        # An unhandled tag may make the logical stream inaccessible. It must
        # never be silently copied from the metadata handle as if it were data.
        try {
            Copy-BloodRuntimeFile -Source $tagged -Destination $staged -ExpectedHash $hash -AllowSparse
            if ((Get-FileHash -LiteralPath $staged).Hash -ne $hash) { throw 'Tagged logical content differs' }
        } catch {
            if (Test-Path -LiteralPath $staged) { throw 'Unreadable tagged file was staged' }
            Write-Host "Tagged logical read refused: $($_.Exception.Message)"
        }
    } finally { [IO.File]::Delete($tagged) }
    $link = Join-Path $base 'link' 
    New-Item -ItemType Junction -Path $link -Target $sdk | Out-Null
    try { Expect-Failure { Copy-BloodRuntimeFile -Source (Join-Path $link 'avcodec-62.dll') -Destination (Join-Path $stage 'link.dll') -AllowSparse } 'junction ancestor' }
    finally { [IO.Directory]::Delete($link) }
    $leaf = Join-Path $base 'leaf.dll'
    $linkStatus = [TestTag]::Link($leaf, $source)
    if ($linkStatus -ne 0) { throw "Failed to create synthetic symbolic link: $linkStatus" }
    try { Expect-Failure { Copy-BloodRuntimeFile -Source $leaf -Destination (Join-Path $stage 'leaf.dll') -AllowSparse } 'symbolic link' }
    finally { [IO.File]::Delete($leaf) }
    if (@(Get-ChildItem -LiteralPath $stage -Force -Filter '.blood-copy-*').Count) { throw 'Temporary copy remains' }
    $archive = Join-Path (Split-Path -Parent $PSScriptRoot) '.cache/blood-decode/ffmpeg-8.1.2-full_build-shared.7z'
    $cache = Join-Path $base 'private-cache'
    $first = & "$PSScriptRoot/blood-codecs.ps1" -CacheRoot $cache -ArchivePath $archive
    $warm = & "$PSScriptRoot/blood-codecs.ps1" -CacheRoot $cache -ArchivePath $archive
    if ($first -ne $warm) { throw 'Verified warm cache was not reused' }
    $victim = Join-Path $first 'include/libavcodec/avcodec.h'
    $tagStatus = [TestTag]::Set($victim)
    if ($tagStatus -ne 0) { throw "Failed to tag real extracted SDK file: $tagStatus" }
    Expect-Failure { Get-BloodVerifiedHash $victim -AllowSparse } 'damaged tagged logical content'
    $taggedExe = Join-Path $first 'bin/ffmpeg.exe'
    $tagStatus = [TestTag]::Set($taggedExe)
    if ($tagStatus -ne 0) { throw "Failed to tag real extracted executable: $tagStatus" }
    $sentinel = Join-Path (Split-Path $first) 'unrelated.txt'
    [IO.File]::WriteAllText($sentinel, 'unrelated sentinel')
    $recovered = & "$PSScriptRoot/blood-codecs.ps1" -CacheRoot $cache -ArchivePath $archive
    if ($recovered -eq $first -or -not ((Get-Item -LiteralPath $victim -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) -or [IO.File]::ReadAllText($sentinel) -ne 'unrelated sentinel') { throw 'Damaged cache or unrelated file was overwritten' }
    $reference = Get-Content (Join-Path $recovered '.verified-files.json') -Raw | ConvertFrom-Json
    $expected = ($reference.files | Where-Object { $_.path -eq 'include\libavcodec\avcodec.h' }).sha256
    if ((Get-BloodVerifiedHash (Join-Path $recovered 'include/libavcodec/avcodec.h')) -ne $expected) { throw 'Recovery retained damaged content' }
    $reused = & "$PSScriptRoot/blood-codecs.ps1" -CacheRoot $cache -ArchivePath $archive
    if ($reused -ne $recovered) { throw 'Verified recovery was not reused' }
    if (-not ((Get-Item -LiteralPath $taggedExe -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Original tagged executable changed' }
    [IO.File]::Delete($victim)
    [IO.File]::Delete($taggedExe)
    # A hash-consistent but non-executable cache must also fail readiness.
    Copy-BloodRuntimeFile -Source (Join-Path $recovered 'include/libavcodec/avcodec.h') -Destination $victim -ExpectedHash $expected
    [IO.File]::WriteAllText($taggedExe, 'invalid executable sentinel')
    $fakeHash = (Get-FileHash -LiteralPath $taggedExe -Algorithm SHA256).Hash
    $fakeMarker = Join-Path $first '.verified-files.json'
    $fakeManifest = Get-Content -LiteralPath $fakeMarker -Raw | ConvertFrom-Json
    ($fakeManifest.files | Where-Object { $_.path -eq 'bin\ffmpeg.exe' }).sha256 = $fakeHash
    $fakeManifest | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $fakeMarker -Encoding utf8
    $fallback = & "$PSScriptRoot/blood-codecs.ps1" -CacheRoot $cache -ArchivePath $archive
    if ($fallback -ne $recovered -or [IO.File]::ReadAllText($taggedExe) -ne 'invalid executable sentinel') { throw 'Unlaunchable hash-consistent candidate was accepted or changed' }
    foreach ($program in 'ffmpeg.exe','ffprobe.exe') {
        for ($attempt = 1; $attempt -le 2; $attempt++) {
            & (Join-Path $recovered "bin/$program") -version *> $null
            if ($LASTEXITCODE -ne 0) { throw "Recovered $program failed to launch: $LASTEXITCODE" }
        }
    }
    $ffmpeg = Join-Path $recovered 'bin/ffmpeg.exe'
    $sample = Join-Path $base 'generated.mkv'
    & $ffmpeg -v error -f lavfi -i 'testsrc=size=32x32:rate=2' -f lavfi -i 'sine=frequency=440:sample_rate=8000' -t 1 -c:v mpeg4 -c:a pcm_s16le $sample
    if ($LASTEXITCODE) { throw 'Generated media encoding failed' }
    & $ffmpeg -v error -i $sample -f null -
    if ($LASTEXITCODE) { throw 'Generated audio/video decoding failed' }
    Write-Host 'PASS cold/warm, hashes, collisions, links, tagged logical reads and private archive recovery' 
} finally {
    if (Test-Path -LiteralPath $base) {
        if (@(Get-ChildItem -LiteralPath $base -Recurse -Force | Where-Object { $_.Attributes -band [IO.FileAttributes]::ReparsePoint }).Count) { throw "Reparse point remains; retained $base" }
        Remove-Item -LiteralPath $base -Recurse -Force
    }
}
