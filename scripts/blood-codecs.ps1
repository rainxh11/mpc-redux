param([switch]$FunctionsOnly, [string]$CacheRoot, [string]$ArchivePath)
$ErrorActionPreference = 'Stop'

# Read the final component without following reparse points. The pinned SDK can
# contain Windows sparse metadata files with this one specific non-link tag.
if (-not ('BloodRuntimeFile' -as [type])) {
    Add-Type -TypeDefinition @"
using System;
using System.IO;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
public static class BloodRuntimeFile {
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern SafeFileHandle CreateFile(string p, uint a, uint s, IntPtr sa, uint d, uint f, IntPtr t);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool GetFileInformationByHandleEx(SafeFileHandle h, int c, out TagInfo i, int n);
    [StructLayout(LayoutKind.Sequential)] struct TagInfo { public uint Attributes; public uint Tag; }
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool GetFileInformationByHandle(SafeFileHandle h, out FileInfo i);
    [StructLayout(LayoutKind.Sequential)] struct FileInfo {
        public uint Attributes; public System.Runtime.InteropServices.ComTypes.FILETIME Creation, Access, Write;
        public uint Volume, SizeHigh, SizeLow, Links, IndexHigh, IndexLow;
    }
    public static FileStream Open(string path, bool allowSparse) {
        // Hold the metadata handle while opening the logical content. Sharing only
        // reads prevents a leaf rename/replacement between the two opens.
        using (var metadata = CreateFile(path, 0x80, 1, IntPtr.Zero, 3, 0x00200000, IntPtr.Zero)) {
            if (metadata.IsInvalid) throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error(), path);
            TagInfo tag;
            if (!GetFileInformationByHandleEx(metadata, 9, out tag, 8)) throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error(), path);
            if ((tag.Attributes & 0x10) != 0 || ((tag.Attributes & 0x400) != 0 && (!allowSparse || tag.Tag != 0x00005a44)))
                throw new IOException("Refusing directory or unsupported reparse point: " + path);
            var content = CreateFile(path, 0x80000000, 1, IntPtr.Zero, 3, 0, IntPtr.Zero);
            if (content.IsInvalid) { int e = Marshal.GetLastWin32Error(); content.Dispose(); throw new System.ComponentModel.Win32Exception(e, path); }
            FileInfo a, b;
            if (!GetFileInformationByHandle(metadata, out a) || !GetFileInformationByHandle(content, out b)) {
                int e = Marshal.GetLastWin32Error(); content.Dispose(); throw new System.ComponentModel.Win32Exception(e, path);
            }
            if (a.Volume != b.Volume || a.IndexHigh != b.IndexHigh || a.IndexLow != b.IndexLow) {
                content.Dispose(); throw new IOException("Refusing redirected content: " + path);
            }
            return new FileStream(content, FileAccess.Read);
        }
    }
}
"@
}
function Assert-BloodPlainAncestors([string]$Path) {
    $current = [IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($Path))
    while ($current) {
        $attrs = [IO.File]::GetAttributes($current)
        if (($attrs -band [IO.FileAttributes]::ReparsePoint) -ne 0) { throw "Reparse directory refused: $current" }
        $parent = [IO.Path]::GetDirectoryName($current)
        if ($parent -eq $current) { break }
        $current = $parent
    }
}
function Copy-BloodRuntimeFile([string]$Source, [string]$Destination, [string]$ExpectedHash = '', [switch]$AllowSparse, [switch]$ReplaceVerified, [switch]$NotContentIndexed) {
    $Source = [IO.Path]::GetFullPath($Source)
    $Destination = [IO.Path]::GetFullPath($Destination)
    if ($Source -eq $Destination) { throw 'Source and destination must differ' }
    Assert-BloodPlainAncestors $Source
    Assert-BloodPlainAncestors $Destination
    $temporary = Join-Path ([IO.Path]::GetDirectoryName($Destination)) ('.blood-copy-' + [Guid]::NewGuid().ToString('N') + '.tmp')
    $inputStream = $null; $outputStream = $null
    try {
        $inputStream = [BloodRuntimeFile]::Open($Source, [bool]$AllowSparse)
        $outputStream = [IO.File]::Open($temporary, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
        $inputStream.CopyTo($outputStream)
        $outputStream.Flush($true)
        $outputStream.Dispose(); $outputStream = $null
        $inputStream.Dispose(); $inputStream = $null
        if ($NotContentIndexed) { [IO.File]::SetAttributes($temporary, ([IO.File]::GetAttributes($temporary) -bor [IO.FileAttributes]::NotContentIndexed)) }
        $actual = (Get-FileHash -LiteralPath $temporary -Algorithm SHA256).Hash
        if ($ExpectedHash -and $actual -ne $ExpectedHash) { throw "SHA-256 mismatch: $Source" }
        if (Test-Path -LiteralPath $Destination) {
            $existing = [BloodRuntimeFile]::Open($Destination, [bool]$ReplaceVerified)
            try { $sha = [Security.Cryptography.SHA256]::Create(); try { $old = ([BitConverter]::ToString($sha.ComputeHash($existing))).Replace('-', '') } finally { $sha.Dispose() } } finally { $existing.Dispose() }
            if ($old -ne $actual) { throw "Refusing to replace unrelated file: $Destination" }
            if ($ReplaceVerified) {
                $backup = $temporary + '.backup'
                [IO.File]::Move($Destination, $backup)
                try { [IO.File]::Move($temporary, $Destination) }
                catch {
                    try { [IO.File]::Move($backup, $Destination) }
                    catch { throw "Replacement failed and original remains at $backup : $_" }
                    throw
                }
                [IO.File]::Delete($backup)
            } else { Remove-Item -LiteralPath $temporary }
        } else { [IO.File]::Move($temporary, $Destination) }
    } finally {
        if ($outputStream) { $outputStream.Dispose() }
        if ($inputStream) { $inputStream.Dispose() }
        if ([IO.File]::Exists($temporary)) { [IO.File]::Delete($temporary) }
    }
}
function Get-BloodVerifiedHash([string]$Path, [switch]$AllowSparse) {
    Assert-BloodPlainAncestors $Path
    $stream = [BloodRuntimeFile]::Open($Path, [bool]$AllowSparse)
    try {
        $sha = [Security.Cryptography.SHA256]::Create()
        try { return ([BitConverter]::ToString($sha.ComputeHash($stream))).Replace('-', '') }
        finally { $sha.Dispose() }
    } finally { $stream.Dispose() }
}
if ($FunctionsOnly) { return }
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$scratch = if ($CacheRoot) { [IO.Path]::GetFullPath($CacheRoot) } else { Join-Path $root '.cache/blood-decode' }
$archive = if ($ArchivePath) { [IO.Path]::GetFullPath($ArchivePath) } else { Join-Path $scratch 'ffmpeg-8.1.2-full_build-shared.7z' }
$destination = Join-Path $scratch 'ffmpeg'
$url = 'https://github.com/GyanD/codexffmpeg/releases/download/8.1.2/ffmpeg-8.1.2-full_build-shared.7z'
$sha256 = 'CBA748035C21CE1431D0823C7A3A711F38616F89F87A265DCEDDF9B7F6749D2D'
$cache = Join-Path $root '.cache'
Assert-BloodPlainAncestors $cache
New-Item -ItemType Directory -Force -Path $cache | Out-Null
Assert-BloodPlainAncestors $scratch
New-Item -ItemType Directory -Force -Path $scratch | Out-Null
Assert-BloodPlainAncestors $archive
if (-not (Test-Path -LiteralPath $archive)) {
    & curl.exe --fail --location --silent --show-error --output $archive $url
    if ($LASTEXITCODE -ne 0) { throw "FFmpeg download failed ($LASTEXITCODE)" }
}
if ((Get-BloodVerifiedHash $archive) -ne $sha256) { throw 'FFmpeg archive SHA-256 mismatch' }
$dev = Join-Path $destination 'ffmpeg-8.1.2-full_build-shared'
$marker = Join-Path $dev '.verified-files.json'
$required = @('include/libavformat/avformat.h', 'include/libavcodec/avcodec.h', 'include/libavutil/avutil.h', 'include/libswscale/swscale.h', 'include/libswresample/swresample.h', 'lib/avformat.lib', 'lib/avcodec.lib', 'lib/avutil.lib', 'lib/swscale.lib', 'lib/swresample.lib', 'bin/avdevice-62.dll', 'bin/avfilter-11.dll', 'lib/avdevice.lib', 'lib/avfilter.lib', 'bin/avformat-62.dll', 'bin/avcodec-62.dll', 'bin/avutil-60.dll', 'bin/swscale-9.dll', 'bin/swresample-6.dll')
function Assert-BloodSdkReady([string]$Candidate) {
    $candidateMarker = Join-Path $Candidate '.verified-files.json'
    Assert-BloodPlainAncestors $candidateMarker
    $markerStream = [BloodRuntimeFile]::Open($candidateMarker, $false)
    try { $reader = [IO.StreamReader]::new($markerStream); try { $manifest = $reader.ReadToEnd() | ConvertFrom-Json } finally { $reader.Dispose() } } finally { $markerStream.Dispose() }
    if ($manifest.archive -ne $sha256 -or $manifest.files.Count -eq 0) { throw 'Invalid verified FFmpeg manifest' }
    $seen = @{}
    foreach ($item in $manifest.files) {
        $relative = [string]$item.path
        if ([IO.Path]::IsPathRooted($relative) -or ($relative -split '[\\/]' | Where-Object { $_ -eq '..' -or $_ -eq '.' -or $_ -eq '' -or $_ -match ':' }).Count -or $seen.ContainsKey($relative)) { throw "Unsafe FFmpeg manifest path: $relative" }
        $seen[$relative] = $true
        $file = Join-Path $Candidate $relative
        # A readable reparse stream is not necessarily loadable by Windows.
        # Headers and libraries also need ordinary paths for the compiler/linker.
        if ($relative -match '^(bin|lib|include)[\\/]' -and (([IO.File]::GetAttributes($file) -band [IO.FileAttributes]::ReparsePoint) -ne 0)) { throw "FFmpeg build/runtime file is a reparse point: $relative" }
        if ((Get-BloodVerifiedHash $file -AllowSparse) -ne $item.sha256) { throw "FFmpeg verified file hash mismatch: $relative" }
    }
    foreach ($item in $required + @('bin/ffmpeg.exe','bin/ffprobe.exe')) {
        $key = $item.Replace('/', [IO.Path]::DirectorySeparatorChar)
        if (-not $seen.ContainsKey($key)) { throw "FFmpeg manifest missing required file: $item" }
    }
    foreach ($name in 'ffmpeg.exe','ffprobe.exe') {
        $psi = [Diagnostics.ProcessStartInfo]::new()
        $psi.FileName = Join-Path $Candidate "bin/$name"
        $psi.Arguments = '-version'
        $psi.UseShellExecute = $false; $psi.CreateNoWindow = $true
        $psi.RedirectStandardOutput = $true; $psi.RedirectStandardError = $true
        $process = [Diagnostics.Process]::new(); $process.StartInfo = $psi
        try {
            if (-not $process.Start()) { throw "Could not start $name" }
            if (-not $process.WaitForExit(15000)) { $process.Kill(); $process.WaitForExit(); throw "$name readiness check timed out" }
            if ($process.ExitCode -ne 0) { throw "$name readiness check failed: $($process.ExitCode)" }
        } finally { $process.Dispose() }
    }
}
$ready = $false
$candidates = @($destination) + @(Get-ChildItem -LiteralPath $scratch -Directory -Filter 'ffmpeg-recovered-*' -ErrorAction Stop | Sort-Object Name | ForEach-Object { $_.FullName })
foreach ($candidate in $candidates) {
    $candidateDev = Join-Path $candidate 'ffmpeg-8.1.2-full_build-shared'
    if (-not (Test-Path -LiteralPath (Join-Path $candidateDev '.verified-files.json'))) { continue }
    try {
        Assert-BloodSdkReady $candidateDev
        $dev = $candidateDev; $ready = $true; break
    } catch { Write-Warning "SDK candidate is not ready; preserving it: $candidateDev : $_" }
}
if (-not $ready) {
    # Never extract over a previous tree, including incomplete and foreign trees.
    if (Test-Path -LiteralPath $destination) {
        $destination = Join-Path $scratch ('ffmpeg-recovered-' + [Guid]::NewGuid().ToString('N'))
    }
    Assert-BloodPlainAncestors $destination
    New-Item -ItemType Directory -Path $destination -ErrorAction Stop | Out-Null
    & (Join-Path $env:SystemRoot 'System32/tar.exe') -xf $archive -C $destination
    if ($LASTEXITCODE -ne 0) { throw "FFmpeg extraction failed ($LASTEXITCODE); retained $destination" }
    $dev = Join-Path $destination 'ffmpeg-8.1.2-full_build-shared'
    $marker = Join-Path $dev '.verified-files.json'
    foreach ($item in $required) { if (-not (Test-Path -LiteralPath (Join-Path $dev $item) -PathType Leaf)) { throw "FFmpeg development file missing: $item" } }
    $files = @(Get-ChildItem -LiteralPath $dev -Recurse -File | ForEach-Object {
        $relative = $_.FullName.Substring($dev.Length + 1)
        if ($relative -match '^(bin|lib|include)[\\/]' -and ($_.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw "Extracted build/runtime file is a reparse point: $relative" }
        [IO.File]::SetAttributes($_.FullName, ($_.Attributes -bor [IO.FileAttributes]::NotContentIndexed))
        [pscustomobject]@{ path = $relative; sha256 = (Get-BloodVerifiedHash $_.FullName -AllowSparse) }
    })
    @{ archive = $sha256; files = $files } | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $marker -Encoding utf8
    Assert-BloodSdkReady $dev
}
Write-Output $dev
