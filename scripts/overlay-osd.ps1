# Retain the public COSD API and the MPC-BE window/input plumbing. The Rust
# crate replaces both drawing implementations and the old GDI resource cache.
param([string]$Original, [string]$Root)
function Get-OsdSection([string]$text, [string]$start, [string]$end) {
    $first = $text.IndexOf($start, [StringComparison]::Ordinal)
    $last = if ($end) { $text.IndexOf($end, $first, [StringComparison]::Ordinal) } else { $text.Length }
    if ($first -lt 0 -or $last -le $first) { throw "Missing MPC-BE OSD section $start .. $end" }
    return $text.Substring($first, $last - $first)
}

$h = [IO.File]::ReadAllText("$Original/OSD.h")
$header = (Get-OsdSection $h '/*' 'class CMainFrame;') + @'
struct ReduxOsd;
class CMainFrame;
class COSD : public CWnd, public CDPI {
    CMainFrame* m_pMainFrame;
    ReduxOsd* m_osd;
    CWnd* m_pWnd = nullptr;
    CCritSec m_Lock, m_CBLock;
    CComPtr<IMFVideoMixerBitmap> m_pMFVMB;
    CComPtr<IMadVRTextOsd> m_pMVTO;
    CComPtr<IDSMChapterBag> m_pChapterBag;
    OSD_TYPE m_OSDType = OSD_TYPE_NONE;
    CBitmap m_bitmap;
    CDC m_MemDC;
    void* m_pixels = nullptr;
    CRect m_MainWndRect{}, m_rectWnd{}, m_rectFlyBar{}, m_rectCloseButton{}, m_rectExitButton{};
    CRect m_rectSeekBar{}, m_rectSlider{}, m_rectCursor{};
    __int64 m_llSeekStop = 0, m_llSeekPos = 0;
    bool m_bCursorMoving = false, m_bSeekBarVisible = false, m_bFlyBarVisible = false;
    bool m_bMouseOverCloseButton = false, m_bMouseOverExitButton = false;
    bool m_bShowMessage = true, m_hidden = false;
    void UpdateBitmap();
    void UpdateSeekBarPos(CPoint point);
    void InvalidateBitmapOSD();
    void DrawWnd();

'@
$header += Get-OsdSection $h 'public:' 'private:'
$header += "private:" + [Environment]::NewLine + (Get-OsdSection $h 'std::atomic_bool m_bTimerStarted' '')
Write-OverlayFile 'OSD.h' $header

$source = [IO.File]::ReadAllText("$Original/OSD.cpp")
$body = Get-OsdSection $source '/*' '#define SEEKBAR_HEIGHT'
$body += [IO.File]::ReadAllText("$Root/native/osd.inc") + [Environment]::NewLine
$body += Get-OsdSection $source 'IMPLEMENT_DYNAMIC(COSD' 'void COSD::OnDrawWnd'
$body += Get-OsdSection $source 'bool COSD::OnMouseMove' 'void COSD::ClearMessage'
$body += Get-OsdSection $source 'void COSD::DebugMessage' 'void COSD::HideMessage'
$body += Get-OsdSection $source 'BOOL COSD::PreTranslateMessage' 'void COSD::DrawWnd'
$body += Get-OsdSection $source 'void COSD::SetChapterBag' 'void COSD::OverrideDPI'
$body += Get-OsdSection $source 'void COSD::StartTimer' ''
Write-OverlayFile 'OSD.cpp' $body
