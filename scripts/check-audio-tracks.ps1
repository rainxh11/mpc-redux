# Compare the bridge with MPC-BE's audio command using a fake graph and no player.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dev = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat'
$atl = Join-Path $root '.cache/native/vctools/atlmfc'
if (!(Test-Path -LiteralPath "$atl/include/atlstr.h")) {
    throw 'Missing ATL headers. Prepare the native dependencies with scripts/native-build.ps1 -PrepareOnly.'
}

function Get-FixtureBlock([string]$source, [string]$first, [string]$after) {
    $start = $source.IndexOf($first)
    if ($start -lt 0) { throw "Missing fixture anchor $first" }
    $end = $source.IndexOf($after, $start)
    if ($end -le $start) { throw "Missing fixture anchor $after" }
    return $source.Substring($start, $end - $start)
}
$bridge = [IO.File]::ReadAllText("$root/native/bridge.cpp")
$native = [IO.File]::ReadAllText("$root/MPC-BE-1.9.3/src/apps/mplayerc/MainFrm.cpp")
$files = [IO.File]::ReadAllText("$root/MPC-BE-1.9.3/src/DSUtil/FileHandle.cpp")
$track = Get-FixtureBlock $bridge '    struct Track {' '    static CMainFrame* frame('
$dvd = Get-FixtureBlock $bridge '    static int dvd_count(' '    static bool audio_switcher_mode('
$audio = Get-FixtureBlock $bridge '    static bool audio_switcher_mode(' '    static int collect_subtitles('
$navigate = Get-FixtureBlock $native 'void CMainFrame::OnNavigateAudio(' 'void CMainFrame::OnNavigateSubpic('
$filename = Get-FixtureBlock $files 'CStringW GetFileName(' 'void RemoveFileSpec('

$out = Join-Path $root ('.cache/audio-tracks-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $out | Out-Null
Push-Location $root
try {
    [IO.File]::WriteAllText("$out/audio.inc", $track + $dvd + $audio)
    [IO.File]::WriteAllText("$out/upstream.inc", $navigate + $filename)
    $compile = 'cl.exe /nologo /std:c++20 /utf-8 /EHsc /MT /DUNICODE /D_UNICODE /I"{0}" /I"{1}\include" tests\audio_tracks.cpp shlwapi.lib ole32.lib /Fo"{0}\audio_tracks.obj" /Fe"{0}\audio_tracks.exe" /link /LIBPATH:"{1}\lib\x64"' -f $out,$atl
    & cmd.exe /d /c ('call "{0}" -arch=amd64 -host_arch=amd64 >nul && {1}' -f $dev,$compile)
    if ($LASTEXITCODE) { throw 'Audio track fixture failed to compile' }
    & "$out/audio_tracks.exe"
    if ($LASTEXITCODE) { throw 'Audio track regression' }
} finally {
    Pop-Location
    foreach ($file in 'audio.inc','upstream.inc','audio_tracks.obj','audio_tracks.exe') {
        $path = Join-Path $out $file
        if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path }
    }
    [IO.Directory]::Delete($out)
}
