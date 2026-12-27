param(
    [Parameter(Mandatory)][string]$Main,
    [Parameter(Mandatory)][string]$Original,
    [Parameter(Mandatory)][string]$App,
    [Parameter(Mandatory)][string]$Root
)
$ErrorActionPreference = 'Stop'

# Keep MPC-BE's actual DIB layout, timestamp artwork, subtitle compositor,
# resampler and metadata. The only wait in the original worker is DirectShow
# stepping. Split there to let GPUI process events and cancellation.
$worker = [IO.File]::ReadAllText((Join-Path $Original 'ThumbsTaskDlg.cpp'))
function Get-ThumbnailFragment([string]$Start, [string]$End) {
    $first = $worker.IndexOf($Start, [StringComparison]::Ordinal)
    if ($first -lt 0) { throw "Missing thumbnail section $Start" }
    $last = $worker.IndexOf($End, $first, [StringComparison]::Ordinal)
    if ($last -lt 0) { throw "Missing thumbnail section end $End" }
    return $worker.Substring($first, $last - $first)
}
$errors = Get-ThumbnailFragment 'enum {' '// CThumbsTaskDlg dialog'
$prepare = Get-ThumbnailFragment '// get frame size and aspect ratio' 'm_iProgress = 1;'
$prepare = $prepare.Replace('CSize framesize, dar, aspectframesize;', 'CSize aspectframesize(0, 0);')
$prepare = $prepare.Replace('REFERENCE_TIME duration = 0;', 'duration = 0;')
$prepare = $prepare -replace '(?s)const CAppSettings& s = AfxGetAppSettings\(\);.*?CSize thumbsize;', ''
$prepare = $prepare.Replace('const int height = infoheight + margin + (thumbsize.cy + margin) * rows;', '
    const __int64 required = infoheight + margin + (__int64(thumbsize.cy) + margin) * rows;
    if (thumbsize.cx <= 0 || thumbsize.cy <= 0 || required > (INT_MAX - __int64(sizeof(BITMAPINFOHEADER))) / (width * 4)) {
        m_iProgress = PROGRESS_E_VIDSIZE;
        return;
    }
    height = int(required);')
$prepare = $prepare.Replace('const int dibsize =', 'dibsize =')
$prepare = $prepare.Replace('std::unique_ptr<BYTE[]> dib(', 'dib.reset(')
$prepare = $prepare.Replace('std::unique_ptr<BYTE[]> thumb(', 'thumb.reset(')
$prepare = $prepare.Replace('SubPicDesc spd;', 'spd = {};')
$frame = Get-ThumbnailFragment 'const int col = (i - 1)' 'm_iProgress++;'
$frame = $frame.Replace('m_iProgress = PROGRESS_E_FAIL;', 'm_ErrorMsg = errmsg; m_iProgress = PROGRESS_E_FAIL;')
$frame = $frame.Replace('GetOriginalFrame(dib_frame, errmsg)) {', 'GetOriginalFrame(dib_frame, errmsg) || dib_frame.Size() < sizeof(BITMAPINFOHEADER)) {')
$frame = $frame.Replace('ASSERT(hr == S_OK);', 'if (hr != S_OK) { m_iProgress = PROGRESS_E_FAIL; return; }')
$tail = Get-ThumbnailFragment 'm_iProgress++;' 'IMPLEMENT_DYNAMIC(CThumbsTaskDlg, CTaskDialog)'
$finish = $tail.Substring($tail.IndexOf('CRenderedTextSubtitle rts(', [StringComparison]::Ordinal))
$finish = $finish.Substring(0, $finish.IndexOf('bool ok = m_pMainFrm->SaveDIB', [StringComparison]::Ordinal)).TrimEnd()
if (!$finish.EndsWith('}')) { throw 'Missing metadata block terminator' }
$finish = $finish.Substring(0, $finish.Length - 1).TrimEnd()
if (!$prepare.Contains('dib.reset(') -or !$prepare.Contains('thumb.reset(') -or
    !$prepare.Contains('height = int(required);') -or $prepare.Contains('s.iThumb') -or
    !$frame.Contains('RenderCurrentSubtitles') -or !$finish.Contains('IDS_MAINFRM_59')) {
    throw 'Unexpected MPC-BE thumbnail generator layout'
}
$adapter = [IO.File]::ReadAllText((Join-Path $Root 'native/thumbnails.inc'))
$adapter = $adapter.Replace('/* MPC_PROGRESS */', $errors).Replace('/* MPC_PREPARE */', $prepare)
$adapter = $adapter.Replace('/* MPC_FRAME */', $frame).Replace('/* MPC_FINISH */', $finish)
$Main = $Main.Replace('#include "ThumbsTaskDlg.h"', '#include "DSUtil/ResampleRGB32.h"')
$Main = $Main.Replace('#include "SaveImageDialog.h"', '')
$Main = $Main -replace '(?s)void CMainFrame::SaveThumbnails\(LPCWSTR fn\).*?\r?\n\}', ''
# Preserve the renderer version checks without a second application-owned
# message box beneath the GPUI window.
$Main = $Main -replace 'AfxMessageBox\(ResStr\((IDS_SCREENSHOT_ERROR_(?:SHOCKWAVE|MADVR))\), MB_ICONEXCLAMATION \| MB_OK\);', 'm_OSD.DisplayMessage(OSD_TOPLEFT, ResStr($1), 3000);'
$signature = 'void CMainFrame::OnFileSaveImage()'
$Main = $Main.Replace($signature, $adapter + [Environment]::NewLine + $signature)
$Main = $Main -replace '(void CMainFrame::CloseMedia\(BOOL bNextIsOpened[^\r\n]*\r?\n\{)', '$1
    CanopyThumbnails::closing(this);'
if ($Main.Contains('CThumbsTaskDlg dlg') -or !$Main.Contains('CanopyThumbnails::closing(this);') -or
    !$Main.Contains('mpc_export_begin(')) { throw 'Unexpected MPC-BE export entry points' }
return $Main
