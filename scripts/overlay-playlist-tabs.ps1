param(
    [Parameter(Mandatory)][string]$Playlist,
    [Parameter(Mandatory)][string]$Original,
    [Parameter(Mandatory)][string]$App,
    [Parameter(Mandatory)][string]$Root
)
$ErrorActionPreference = 'Stop'
if ((Resolve-Path $App).Path -eq (Resolve-Path $Original).Path) {
    throw 'Apply the playlist tabs overlay only in the build copy.'
}
# Reuse TOnMenu's allocation, profile names, Explorer initialization, playback
# cleanup and selection changes. The GPUI form supplies the accepted name.
$pattern = '(?s)case ID_PLSMENU_ADD_PLAYLIST:.*?(?=case ID_PLSMENU_POSITION_FLOAT:)'
$matchesFound = [regex]::Matches($Playlist, $pattern)
if ($matchesFound.Count -ne 1) { throw 'Unexpected playlist tab menu' }
$actions = $matchesFound[0].Value
$dialog = '(?s)CPlaylistNameDlg dlg\(strDefName\);.*?if \(strGetName\.IsEmpty\(\)\) \{\s*return;\s*\}'
if ([regex]::Matches($actions, $dialog).Count -ne 3) { throw 'Missing playlist name prompts' }
$actions = $actions -creplace $dialog, 'if (suggestion) { *suggestion = strDefName; return 1; }'
# A hidden backing bar has no visible tab strip. Never scroll it past the end
# of the array when deleting its final tab.
$actions = $actions.Replace('TEnsureVisible(m_nCurPlayListIndex);', 'if (IsWindowVisible()) TEnsureVisible(m_nCurPlayListIndex);')
$actions = $actions.Replace('m_tabs.erase(m_tabs.begin() + m_nCurPlayListIndex);',
    'm_tabs.erase(m_tabs.begin() + m_nCurPlayListIndex); m_cntOffset = std::min(m_cntOffset, m_tabs.size() - 1);')
$Playlist = $Playlist.Replace('#include "PlaylistNameDlg.h"', '')
$Playlist = $Playlist -creplace $pattern, @'
case ID_PLSMENU_ADD_PLAYLIST:
            case ID_PLSMENU_ADD_EXPLORER:
            case ID_PLSMENU_RENAME_PLAYLIST:
            case ID_PLSMENU_DELETE_PLAYLIST: {
                extern BOOL canopy_queue(UINT);
                canopy_queue(0x1000A + nID - ID_PLSMENU_ADD_PLAYLIST);
                return;
            }

'@
$Playlist = $Playlist -creplace '(bool CPlayerPlaylistBar::TNavigate\(\)\s*\{\s*if \(GetCurTab\(\)\.type == PL_EXPLORER\) \{\s*)m_list\.SetFocus\(\);', '$1if (IsWindowVisible()) m_list.SetFocus();'
if ($Playlist.Contains('CPlaylistNameDlg') -or !$actions.Contains('TParseFolder(') -or
    !$actions.Contains('CloseMedia();')) { throw 'Incomplete playlist tab migration' }

# The preceding playlist overlay writes both declarations in a single pass.
$path = Join-Path $App 'PlayerPlaylistBar.h'
$header = [IO.File]::ReadAllText($path)
if (!$header.Contains('friend struct CanopyPlaylistTabs;')) { throw 'Apply playlist export before playlist tabs' }
$adapter = [IO.File]::ReadAllText("$Root/native/playlist_tabs.inc")
return $Playlist + [Environment]::NewLine + $adapter.Replace('/* TOnMenu actions */', $actions)
