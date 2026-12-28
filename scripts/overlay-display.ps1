param([string]$Main)
$ErrorActionPreference = 'Stop'
# Only the mode-selection code should see GPUI fullscreen as native fullscreen.
# Setting m_bFullScreen would also re-enable the original window and controls.
function Replace-DisplayAnchor([string]$body, [string]$old, [string]$new) {
    if ([regex]::Matches($body, [regex]::Escape($old)).Count -ne 1) {
        throw "Unexpected fullscreen anchor: $old"
    }
    return $body.Replace($old, $new)
}
$Main = Replace-DisplayAnchor $Main 'IMPLEMENT_DYNAMIC(CMainFrame, CFrameWnd)' ('#include "display_mode.inc"' + [Environment]::NewLine + 'IMPLEMENT_DYNAMIC(CMainFrame, CFrameWnd)')
$Main = Replace-DisplayAnchor $Main '(m_bFullScreen || IsD3DFullScreenMode()) && m_iDVDDomain == DVD_DOMAIN_Title' '(canopyFullscreen.load() || IsD3DFullScreenMode()) && m_iDVDDomain == DVD_DOMAIN_Title'
$Main = Replace-DisplayAnchor $Main '(IsD3DFullScreenMode() || m_bFullScreen || s.fLaunchfullscreen)' '(IsD3DFullScreenMode() || canopyFullscreen.load() || s.fLaunchfullscreen)'
$Main = Replace-DisplayAnchor $Main '(m_bFullScreen && !s.fLaunchfullscreen && !s.ExclusiveFSAllowed() && s.fullScreenModes.bEnabled == 1)' '(canopyFullscreen.load() && !s.fLaunchfullscreen && !s.ExclusiveFSAllowed() && s.fullScreenModes.bEnabled == 1)'
$delay = '(\(m_bFullScreen \|\| IsD3DFullScreenMode\(\)\))(\s*&& s\.iDMChangeDelay > 0)'
if ([regex]::Matches($Main, $delay).Count -ne 1) { throw 'Unexpected display delay guard' }
$Main = $Main -creplace $delay, '(canopyFullscreen.load() || IsD3DFullScreenMode())$2'
# Keep MPC-BE's frame rate detection, interlace handling, first-match rule,
# graph pause/resume timer and Windows mode-setting code.
$start = $Main.IndexOf('void CMainFrame::AutoChangeMonitorMode()')
$first = $Main.IndexOf('CString strFullScreenMonitor = s.strFullScreenMonitor;', $start)
$end = $Main.IndexOf('// Set Display Mode', $first)
if ($start -lt 0 -or $first -le $start -or $end -le $first) { throw 'Missing fullscreen monitor resolution' }
$Main = $Main.Substring(0, $first) + @'
CString strFullScreenMonitor, strFullScreenMonitorID;
    BOOL bMonValid = canopy_display_identity(canopy_fullscreen_monitor(), strFullScreenMonitor, strFullScreenMonitorID);

    // Use the same display as the visible player.
'@ + [Environment]::NewLine + $Main.Substring($end)
$Main = Replace-DisplayAnchor $Main 'ChangeDisplaySettingsExW(ChangeDisplayName, &dmScreenSettings, nullptr, CDS_FULLSCREEN, nullptr);' @'
if (ChangeDisplaySettingsExW(ChangeDisplayName, &dmScreenSettings, nullptr, CDS_FULLSCREEN, nullptr) == DISP_CHANGE_SUCCESSFUL) {
            CanopyDisplay::remember(ChangeDisplayName, currentdm);
        }
'@
$Main = Replace-DisplayAnchor $Main 'SetDispMode(s.dmFSMonOnLaunch, s.strFSMonOnLaunch, TRUE);' 'CanopyDisplay::restore(*this);'
$Main
