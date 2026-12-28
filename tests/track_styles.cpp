#define NOMINMAX
#include <windows.h>
#include <cassert>
#include <cstdint>
#include <iostream>
#include <map>
#include <string>
#include <vector>

struct CString : std::wstring {
    using std::wstring::wstring;
    using std::wstring::operator=;
    const wchar_t* GetString() const { return c_str(); }
};
struct CRect {
    LONG left, top, right, bottom;
    CRect(LONG l = 0, LONG t = 0, LONG r = 0, LONG b = 0) : left(l), top(t), right(r), bottom(b) {}
    bool operator==(const CRect&) const = default;
};
#include "track_styles_model.inc"
using POSITION = size_t;
struct StyleMap {
    std::map<CString, STSStyle*> items;
    POSITION GetStartPosition() const { return items.empty() ? 0 : 1; }
    size_t GetCount() const { return items.size(); }
    void GetNextAssoc(POSITION& pos, CString& name, STSStyle*& style) const {
        auto it = items.begin();
        std::advance(it, pos - 1);
        name = it->first;
        style = it->second;
        pos = pos == items.size() ? 0 : pos + 1;
    }
    bool Lookup(const CString& name, STSStyle*& value) const {
        auto it = items.find(name);
        if (it == items.end())
            return false;
        value = it->second;
        return true;
    }
};
struct ISubStream {
    virtual ~ISubStream() = default;
};
struct CRenderedTextSubtitle : ISubStream {
    StyleMap m_styles;
};
template <class T> struct CComPtr {
    T* p = nullptr;
    CComPtr& operator=(const CComPtr&) = default;
};
struct CPlayerSubresyncBar {
    CComPtr<ISubStream> m_pSubStream;
    struct {
        StyleMap m_styles;
    } m_sts;
    uint64_t canopyFontRevision = 1;
};
struct CWnd {
    virtual ~CWnd() = default;
    HWND GetSafeHwnd() { return reinterpret_cast<HWND>(1); }
};
struct FakeCAP {
    int paints = 0;
    void Paint(bool) { ++paints; }
};
constexpr int MLS_LOADED = 1, State_Running = 1;
struct CMainFrame : CWnd {
    int m_csSubLock = 0, m_eMediaLoadState = MLS_LOADED, m_iSubtitleSel = 0;
    CComPtr<ISubStream> m_pCurrentSubStream;
    FakeCAP* m_pCAP = nullptr;
    CPlayerSubresyncBar m_wndSubresyncBar;
    int updates = 0, applies = 0, invalidations = 0;
    void UpdateSubDefaultStyle() { ++updates; }
    void UpdateSubtitle(bool, bool) { ++applies; }
    void InvalidateSubtitle() { ++invalidations; }
    int GetMediaState() { return 0; }
};
static CMainFrame* mainFrame = nullptr;
static CWnd* AfxGetMainWnd() {
    return mainFrame;
}
#define IsWindow fake_IsWindow
static BOOL fake_IsWindow(HWND) {
    return TRUE;
}
#define DYNAMIC_DOWNCAST(type, p) dynamic_cast<type*>(p)
struct CAutoLock {
    explicit CAutoLock(int*) {}
};
struct AppSettings {
    bool fUseDefaultSubtitlesStyle = false;
};
static AppSettings settings;
static AppSettings& AfxGetAppSettings() {
    return settings;
}
#include "track_styles_bridge.inc"

static STSStyle authored() {
    STSStyle s;
    s.fontName = L"Custom";
    s.fontSize = 29;
    s.fontAngleZ = 721.75;
    s.fontAngleX = 13;
    s.fontAngleY = 19;
    s.fontShiftX = 7;
    s.fontShiftY = 9;
    s.fontScaleX = 125.5;
    s.fontScaleY = 97.25;
    s.outlineWidthX = 2;
    s.outlineWidthY = 6;
    s.shadowDepthX = 3;
    s.shadowDepthY = 8;
    s.fBlur = 2;
    s.fGaussianBlur = 1.25;
    return s;
}
static size_t indexOf(CanopyTrackStyles* session, const wchar_t* wanted) {
    for (size_t i = 0; i < session->rows.size(); ++i) {
        const wchar_t *name, *face;
        TrackStyleValues v;
        assert(mpc_track_style_get(session, i, &name, &face, &v));
        if (std::wstring(name) == wanted)
            return i;
    }
    assert(false);
    return 0;
}
int main() {
    CMainFrame frame;
    mainFrame = &frame;
    FakeCAP cap;
    frame.m_pCAP = &cap;
    CRenderedTextSubtitle stream;
    frame.m_pCurrentSubStream.p = &stream;
    frame.m_wndSubresyncBar.m_pSubStream.p = &stream;
    STSStyle a = authored(), b = authored(), mirrorA = a, mirrorB = b;
    b.fontSize = 42;
    mirrorB = b;
    stream.m_styles.items[L"B"] = &b;
    stream.m_styles.items[L"C"] = &a;
    frame.m_wndSubresyncBar.m_sts.m_styles.items[L"B"] = &mirrorB;
    frame.m_wndSubresyncBar.m_sts.m_styles.items[L"C"] = &mirrorA;
    const STSStyle original = a;
    size_t count = 0;
    auto* session = mpc_track_styles_begin(&count);
    assert(session && count == 2 && mpc_track_styles_status(session));
    settings.fUseDefaultSubtitlesStyle = true;
    assert(mpc_track_styles_refresh(session, &count) == 2 && count == 2);
    settings.fUseDefaultSubtitlesStyle = false;
    assert(mpc_track_styles_refresh(session, &count) == 1 && count == 2);
    const size_t ai = indexOf(session, L"C"), bi = indexOf(session, L"B");
    const wchar_t *name, *face;
    TrackStyleValues v;
    assert(mpc_track_style_get(session, ai, &name, &face, &v));
    v.colors[0] = 0x123456;
    const auto initialRevision = frame.m_wndSubresyncBar.canopyFontRevision;
    assert(mpc_track_style_preview(session, ai, &v, face));
    assert(frame.m_wndSubresyncBar.canopyFontRevision == initialRevision);
    STSStyle expected = original;
    expected.colors[0] = RGB(0x12, 0x34, 0x56);
    assert(a == expected && mirrorA == expected);
    mpc_track_styles_close(session);
    assert(a == original && mirrorA == original);

    session = mpc_track_styles_begin(&count);
    assert(mpc_track_style_get(session, ai, &name, &face, &v));
    v.colors[1] = 0x654321;
    assert(mpc_track_style_preview(session, ai, &v, face));
    expected = original;
    expected.colors[1] = RGB(0x65, 0x43, 0x21);
    assert(mpc_track_styles_apply(session));
    assert(a == expected && mirrorA == expected);
    // Cancel should revert a later encoding change, keeping the applied color.
    assert(mpc_track_style_get(session, ai, &name, &face, &v));
    v.charset = 178;
    assert(mpc_track_style_preview(session, ai, &v, face));
    assert(a.charSet == 178 && mirrorA.charSet == 178);
    assert(frame.m_wndSubresyncBar.canopyFontRevision == initialRevision + 1);
    mpc_track_styles_close(session);
    assert(a == expected && mirrorA == expected);
    assert(frame.m_wndSubresyncBar.canopyFontRevision == initialRevision + 2);

    session = mpc_track_styles_begin(&count);
    const auto beforeReset = frame.m_wndSubresyncBar.canopyFontRevision;
    assert(mpc_track_style_reset(session, ai));
    STSStyle defaultStyle;
    defaultStyle.SetDefault();
    assert(a == defaultStyle && mirrorA == defaultStyle && b.fontSize == 42);
    assert(frame.m_wndSubresyncBar.canopyFontRevision == beforeReset + 1);
    assert(!mpc_track_style_reset(session, count));
    mpc_track_styles_close(session);
    assert(a == expected && mirrorA == expected);
    assert(frame.m_wndSubresyncBar.canopyFontRevision == beforeReset + 2);

    session = mpc_track_styles_begin(&count);
    assert(mpc_track_style_reset(session, ai));
    assert(mpc_track_styles_apply(session));
    mpc_track_styles_close(session);
    assert(a == defaultStyle && mirrorA == defaultStyle);

    session = mpc_track_styles_begin(&count);
    assert(mpc_track_style_get(session, ai, &name, &face, &v));
    v.size += 5;
    assert(mpc_track_style_preview(session, ai, &v, face));
    STSStyle extra = authored(), mirrorExtra = extra;
    stream.m_styles.items[L"A"] = &extra;
    frame.m_wndSubresyncBar.m_sts.m_styles.items[L"A"] = &mirrorExtra;
    assert(mpc_track_styles_refresh(session, &count) && count == 3);
    assert(indexOf(session, L"C") == ai && indexOf(session, L"B") == bi);
    assert(indexOf(session, L"A") == 2);
    assert(mpc_track_style_reset(session, 2));
    assert(extra == defaultStyle && mirrorExtra == defaultStyle);
    mpc_track_styles_close(session);
    assert(a == defaultStyle && mirrorA == defaultStyle && extra == authored() && mirrorExtra == authored());

    session = mpc_track_styles_begin(&count);
    assert(mpc_track_style_get(session, indexOf(session, L"C"), &name, &face, &v));
    v.size += 2;
    assert(mpc_track_style_preview(session, indexOf(session, L"C"), &v, face));
    a.fontSize = 333; // External edit must not be rolled back.
    assert(!mpc_track_styles_status(session));
    assert(!mpc_track_styles_refresh(session, &count));
    assert(!mpc_track_style_reset(session, indexOf(session, L"C")));
    mpc_track_styles_close(session);
    assert(a.fontSize == 333);

    session = mpc_track_styles_begin(&count);
    frame.m_iSubtitleSel++;
    assert(!mpc_track_styles_status(session));
    assert(!mpc_track_styles_refresh(session, &count));
    assert(!mpc_track_style_reset(session, indexOf(session, L"C")));
    assert(!mpc_track_styles_apply(session));
    mpc_track_styles_close(session);
    std::cout << "Track styles regression checks passed\n";
}
