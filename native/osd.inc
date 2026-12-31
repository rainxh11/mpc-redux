// MPC-REDUX adapter for crates/osd. Included in the MPC-BE OSD translation
// unit alongside its original mouse handling, MFC message map and timers.
struct OsdStyle {
    int dpi, size, transparency, shadow, aa, consolas;
    COLORREF foreground, start, end;
};
struct OsdControls {
    RECT bar, track, close, exit;
    int64_t position, duration;
    const int64_t* chapters;
    size_t count;
    int seek, fly, overClose, overExit;
};
struct OsdLayout { RECT bar, track, fly, close, exit; };
static_assert(sizeof(OsdStyle) == 36 && sizeof(OsdControls) == 112);
extern "C" {
    ReduxOsd* redux_osd_new();
    void redux_osd_free(ReduxOsd*);
    void redux_osd_listen(HWND, UINT);
    int64_t redux_osd_seek(const RECT*, int dpi, int x, int64_t duration);
    OsdLayout redux_osd_layout(int width, int height, int dpi, int toolbar);
    void redux_osd_clear(ReduxOsd*, int reset);
    int redux_osd_show(ReduxOsd*, int position, LPCWSTR, size_t, int size, int periodic, int timed);
    int redux_osd_measure(const ReduxOsd*, HDC, const OsdStyle*, int, int, RECT*);
    void redux_osd_paint(const ReduxOsd*, HDC, const OsdStyle*, int, int, const OsdControls*, RECT*);
}

static OsdStyle StyleForDpi(int dpi)
{
    const auto& s = AfxGetAppSettings();
    return {dpi, s.nOSDSize, s.nOSDTransparent, s.bOSDFontShadow,
        s.bOSDFontAA, s.strOSDFont.CompareNoCase(L"Consolas") == 0,
        s.clrFontABGR, s.clrGrad1ABGR, s.clrGrad2ABGR};
}

COSD::COSD(CMainFrame* frame)
    : m_pMainFrame(frame), m_osd(redux_osd_new())
{
}

COSD::~COSD()
{
    EndTimer();
    redux_osd_listen(nullptr, 0);
    redux_osd_free(m_osd);
}

HRESULT COSD::Create(CWnd* parent)
{
    if (!CreateEx(WS_EX_TRANSPARENT | WS_EX_LAYERED, AfxRegisterWndClass(0), nullptr,
                  WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS, RECT{}, parent, 0, nullptr)) {
        return E_FAIL;
    }
    redux_osd_listen(m_hWnd, WM_OSD_DRAW);
    if (AfxGetAppSettings().ShowOSD.Enable) Start(parent);
    return S_OK;
}

void COSD::Start(CWnd* parent, IMFVideoMixerBitmap* mixer)
{
    CAutoLock lock(&m_Lock);
    Start(parent);
    if (!parent || !mixer) return;
    m_pMFVMB = mixer;
    m_OSDType = OSD_TYPE_BITMAP;
    UpdateBitmap();
}

void COSD::Start(CWnd* parent, IMadVRTextOsd* madvr)
{
    CAutoLock lock(&m_Lock);
    Start(parent);
    if (!parent || !madvr) return;
    m_pMVTO = madvr;
    m_OSDType = OSD_TYPE_MADVR;
}

void COSD::Start(CWnd* parent)
{
    CAutoLock lock(&m_Lock);
    Stop();
    if (!parent) return;
    m_pWnd = parent;
    m_OSDType = OSD_TYPE_GDI;
    m_bShowMessage = true;
    UseCurentMonitorDPI(parent->GetSafeHwnd());
    parent->GetWindowRect(&m_MainWndRect);
}

void COSD::Stop()
{
    CAutoLock lock(&m_Lock);
    EndTimer();
    m_bCursorMoving = m_bSeekBarVisible = m_bFlyBarVisible = false;
    m_bMouseOverExitButton = m_bMouseOverCloseButton = false;
    if (m_pMFVMB) m_pMFVMB->ClearAlphaBitmap();
    if (m_pMVTO) m_pMVTO->OsdClearMessage();
    if (::IsWindow(m_hWnd) && IsWindowVisible()) ::ShowWindowAsync(m_hWnd, SW_HIDE);
    m_pMFVMB.Release();
    m_pMVTO.Release();
    m_pWnd = nullptr;
    m_OSDType = OSD_TYPE_NONE;
    m_hidden = false;
    redux_osd_clear(m_osd, true);
    if (m_MemDC) m_MemDC.DeleteDC();
    m_bitmap.DeleteObject();
}

void COSD::OnSize(UINT, int, int)
{
    if (m_pMFVMB) {
        m_bCursorMoving = m_bSeekBarVisible = m_bFlyBarVisible = false;
        UpdateBitmap();
    }
    OnDrawWnd();
}

void COSD::UpdateBitmap()
{
    CAutoLock lock(&m_Lock);
    if (m_MemDC) m_MemDC.DeleteDC();
    m_bitmap.DeleteObject();
    m_pWnd->GetClientRect(&m_rectWnd);
    UpdateButtonImages();
    m_rectCursor.SetRectEmpty();
    if (m_rectWnd.IsRectEmpty()) return;
    CClientDC dc(m_pWnd);
    if (!m_MemDC.CreateCompatibleDC(&dc)) return;
    BITMAPINFO info = {};
    info.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    info.bmiHeader.biWidth = m_rectWnd.Width();
    info.bmiHeader.biHeight = -m_rectWnd.Height();
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    if (!m_bitmap.Attach(CreateDIBSection(dc, &info, DIB_RGB_COLORS, &m_pixels, nullptr, 0))) {
        m_MemDC.DeleteDC();
        return;
    }
    m_MemDC.SelectObject(m_bitmap);
}

bool COSD::UpdateButtonImages()
{
    if (!m_pMFVMB) return false;
    const auto layout = redux_osd_layout(m_rectWnd.Width(), m_rectWnd.Height(), GetDPIY(), AfxGetAppSettings().iToolbarSize);
    m_rectSeekBar = layout.bar;
    m_rectSlider = layout.track;
    m_rectFlyBar = layout.fly;
    m_rectCloseButton = layout.close;
    m_rectExitButton = layout.exit;
    return true;
}

void COSD::UpdateSeekBarPos(CPoint point)
{
    if (!m_pWnd || m_llSeekStop <= 0) return;
    auto time = redux_osd_seek(&m_rectSlider, GetDPIY(), point.x, m_llSeekStop);
    if (time == m_llSeekPos) return;
    if (AfxGetAppSettings().fFastSeek ^ (GetKeyState(VK_SHIFT) < 0)) {
        m_pMainFrame->GetClosestKeyFrame(time);
    }
    m_pMainFrame->SeekTo(time);
}

void COSD::OverrideDPI(int x, int y)
{
    CDPI::OverrideDPI(x, y);
    if (m_pMFVMB) UpdateBitmap();
    OnDrawWnd();
}

void COSD::InvalidateBitmapOSD()
{
    CAutoLock lock(&m_Lock);
    if (!m_pMFVMB || !m_MemDC || m_hidden) return;
    std::vector<int64_t> chapters;
    if (m_bSeekBarVisible && AfxGetAppSettings().fChapterMarker) {
        CAutoLock chapterLock(&m_CBLock);
        const DWORD count = m_pChapterBag ? m_pChapterBag->ChapGetCount() : 0;
        if (count > 1) {
            for (DWORD i = 0; i < count; ++i) {
                REFERENCE_TIME time;
                if (SUCCEEDED(m_pChapterBag->ChapGet(i, &time, nullptr))) chapters.push_back(time);
            }
        }
    }
    const OsdControls controls = {m_rectSeekBar, m_rectSlider, m_rectCloseButton, m_rectExitButton,
        m_llSeekPos, m_llSeekStop, chapters.data(), chapters.size(), m_bSeekBarVisible,
        m_bFlyBarVisible, m_bMouseOverCloseButton, m_bMouseOverExitButton};
    const auto style = StyleForDpi(GetDPIY());
    // EVR and Sync copy the DIB directly and use inverted alpha.
    fill_u32(m_pixels, 0xff000000, m_rectWnd.Width() * m_rectWnd.Height());
    redux_osd_paint(m_osd, m_MemDC, &style, m_rectWnd.Width(), m_rectWnd.Height(), &controls, &m_rectCursor);
    GdiFlush();

    MFVideoAlphaBitmap bitmap = {};
    bitmap.GetBitmapFromDC = TRUE;
    bitmap.bitmap.hdc = m_MemDC;
    bitmap.params.dwFlags = MFVideoAlphaBitmap_SrcColorKey;
    bitmap.params.clrSrcKey = RGB(0, 0, 0);
    bitmap.params.rcSrc = m_rectWnd;
    bitmap.params.nrcDest = {0, 0, 1, 1};
    bitmap.params.fAlpha = 1.0f;
    m_pMFVMB->SetAlphaBitmap(&bitmap);
    m_pMainFrame->RepaintVideo(m_llSeekPos == m_llSeekStop);
}

void COSD::DisplayMessage(OSD_MESSAGEPOS pos, LPCWSTR text, int duration, bool periodic, int size, LPCWSTR)
{
    CAutoLock lock(&m_Lock);
    if (!m_bShowMessage || !m_pWnd || !text) return;
    if (m_pMVTO) {
        m_pMVTO->OsdDisplayMessage(text, duration);
        return;
    }
    if (pos == OSD_DEBUG && !m_pMFVMB) return;
    if (!redux_osd_show(m_osd, pos, text, wcslen(text), size, periodic, m_bTimerStarted.load())) return;
    m_hidden = false;
    EndTimer();
    if (pos != OSD_DEBUG && duration >= 0) StartTimer(duration);
    OnDrawWnd();
}

void COSD::ClearMessage(bool hide)
{
    CAutoLock lock(&m_Lock);
    if (m_bSeekBarVisible || m_bFlyBarVisible) return;
    m_hidden = hide;
    if (!hide) redux_osd_clear(m_osd, false);
    if (m_pMFVMB) {
        m_pMFVMB->ClearAlphaBitmap();
        m_pMainFrame->RepaintVideo();
    } else if (m_pMVTO) {
        m_pMVTO->OsdClearMessage();
    } else if (::IsWindow(m_hWnd)) {
        ::ShowWindowAsync(m_hWnd, SW_HIDE);
    }
}

void COSD::HideMessage(bool hide)
{
    if (hide) ClearMessage(true);
    else {
        m_hidden = false;
        OnDrawWnd();
    }
}

void COSD::OnDrawWnd()
{
    if (m_pMFVMB) InvalidateBitmapOSD();
    else DrawWnd();
}

void COSD::DrawWnd()
{
    CAutoLock lock(&m_Lock);
    if (m_OSDType != OSD_TYPE_GDI || m_hidden || !::IsWindow(m_hWnd)) return;
    // Graph workers must never synchronously reposition the window while
    // the UI thread is waiting for the graph to finish opening.
    if (::GetWindowThreadProcessId(m_hWnd, nullptr) != GetCurrentThreadId()) {
        PostMessageW(WM_OSD_DRAW);
        return;
    }
    CClientDC dc(this);
    const auto style = StyleForDpi(GetDPIY());
    CRect r;
    const int alpha = redux_osd_measure(m_osd, dc, &style, m_MainWndRect.Width(), m_MainWndRect.Height(), &r);
    if (alpha < 0) {
        if (IsWindowVisible()) ShowWindow(SW_HIDE);
        return;
    }
    CDC buffer;
    CBitmap image;
    if (!buffer.CreateCompatibleDC(&dc) || !image.CreateCompatibleBitmap(&dc, r.Width(), r.Height())) return;
    auto old = buffer.SelectObject(&image);
    redux_osd_paint(m_osd, buffer, &style, r.Width(), r.Height(), nullptr, nullptr);
    SetLayeredWindowAttributes(RGB(255, 0, 255), static_cast<BYTE>(alpha), LWA_ALPHA | LWA_COLORKEY);
    SetWindowPos(&wndTop, r.left, r.top, r.Width(), r.Height(), SWP_NOACTIVATE | SWP_NOREDRAW | SWP_SHOWWINDOW);
    dc.BitBlt(0, 0, r.Width(), r.Height(), &buffer, 0, 0, SRCCOPY);
    buffer.SelectObject(old);
}
