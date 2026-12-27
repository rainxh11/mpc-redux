param(
    [Parameter(Mandatory)][string]$Playlist,
    [Parameter(Mandatory)][string]$Original,
    [Parameter(Mandatory)][string]$App,
    [Parameter(Mandatory)][string]$Root
)
$ErrorActionPreference = 'Stop'
if ((Resolve-Path $App).Path -eq (Resolve-Path $Original).Path) {
    throw 'Apply the playlist overlay only in the build copy.'
}
# Retain the upstream relative-path check and the three CTextFile writers.
# The MPCPL format already has its own writer shared with playlist persistence.
$pattern = '(?s)case M_SAVEAS:\s*\{.*?(?<writer>bool fRemovePath = true;.*?f\.WriteString\(L"</ASX>\\n"\);\s*\})\s*\}\s*\}\s*break;\s*(?=case M_SHUFFLE:)'
$blocks = [regex]::Matches($Playlist, $pattern)
if ($blocks.Count -ne 1) { throw 'Missing playlist Save As writer' }
$writer = $blocks[0].Groups['writer'].Value.Replace('curPlayList.', 'bar.GetCurPlayList().')
$writer = $writer -creplace 'SaveMPCPlayList\(path, encoding, fRemovePath\);\s*break;', 'return bar.SaveMPCPlayList(path, encoding, fRemovePath);'
$writer = $writer -creplace 'if \(!f\.Save\(path, encoding\)\) \{\s*break;', 'if (!f.Save(path, encoding)) { return false;'
if (!$writer.Contains('return bar.SaveMPCPlayList(') -or !$writer.Contains('return false;') -or
    !$writer.Contains('L"[playlist]\n"') -or !$writer.Contains('L"#EXTM3U\n"')) {
    throw 'Unexpected playlist export branches'
}
$header = [IO.File]::ReadAllText("$Original/PlayerPlaylistBar.h")
$macro = 'DECLARE_DYNAMIC(CPlayerPlaylistBar)'
if (!$header.Contains($macro)) { throw 'Missing playlist bar declaration' }
# Write both adapters' declarations together. Rewriting this shared header
# twice would make every incremental build recompile the player.
$header = $header.Replace($macro, @'
DECLARE_DYNAMIC(CPlayerPlaylistBar)
    friend struct CanopySavePlaylist;
    friend struct CanopyPlaylistTabs;
    int CanopyChangeTab(UINT action, UINT id, const CString& strGetName, CString* suggestion = nullptr);
'@)
$path = Join-Path $App 'PlayerPlaylistBar.h'
if (!(Test-Path -LiteralPath $path) -or [IO.File]::ReadAllText($path) -cne $header) {
    [IO.File]::WriteAllText($path, $header, [Text.UTF8Encoding]::new($false))
}
$Playlist = $Playlist.Replace('#include "SaveTextFileDialog.h"', '#include "Subtitles/TextFile.h"')
$Playlist = $Playlist -creplace $pattern, 'case M_SAVEAS: { extern BOOL canopy_queue(UINT); canopy_queue(0x10007); } break; '
$adapter = [IO.File]::ReadAllText("$Root/native/save_playlist.inc")
return $Playlist + [Environment]::NewLine + $adapter.Replace('/* M_SAVEAS writer */', $writer)
