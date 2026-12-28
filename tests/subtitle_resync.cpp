#include <algorithm>
#include <cassert>
#include <cerrno>
#include <climits>
#include <cstdint>
#include <cstdlib>
#include <cwchar>
#include <cwctype>
#include <iostream>
#include <iterator>
#include <map>
#include <string>
#include <vector>
#include "../native/bridge.h"

using DWORD = unsigned long;
using WCHAR = wchar_t;
#define DNew new
#define ASSERT assert
struct CString : std::wstring {
    using std::wstring::wstring;
    using std::wstring::operator=;
    const wchar_t* GetString() const { return c_str(); }
    operator const wchar_t*() const { return GetString(); }
    void Format(const wchar_t* fmt, const wchar_t* a, const wchar_t* b, const wchar_t* c) {
        wchar_t buf[128];
        swprintf_s(buf, fmt, a, b, c);
        *this = buf;
    }
    void Trim() {
        auto a = find_first_not_of(L" \t\r\n"), b = find_last_not_of(L" \t\r\n");
        *this = a == npos ? L"" : substr(a, b - a + 1).c_str();
    }
    bool IsEmpty() const { return empty(); }
};
using CStringW = CString;
using POSITION = size_t;
struct STSStyle {
    CString fontName = L"Arial";
    int charSet = 1;
};
struct STSEntry {
    int start = 0, end = 0, layer = 0;
    CString text, style, actor, effect;
};
struct Styles {
    std::map<std::wstring, STSStyle*> items;
    bool Lookup(const CString& s) { return items.count(s) != 0; }
    POSITION GetStartPosition() const { return items.empty() ? 0 : 1; }
    void GetNextAssoc(POSITION& pos, CString& key, STSStyle*& value) const {
        auto it = std::next(items.begin(), pos - 1);
        key = it->first;
        value = it->second;
        pos = pos == items.size() ? 0 : pos + 1;
    }
};
struct Entries {
    std::vector<STSEntry> rows;
    Styles m_styles;
    size_t GetCount() const { return rows.size(); }
    STSEntry& operator[](size_t i) { return rows.at(i); }
    CString GetStrW(int i, bool) { return rows.at(i).text; }
    STSStyle* GetStyle(int i) {
        auto it = m_styles.items.find(rows.at(i).style);
        return it == m_styles.items.end() ? nullptr : it->second;
    }
    void SetStr(int i, const CString& s) { rows.at(i).text = s; }
    void AddStyle(const CString& s, STSStyle* p) { m_styles.items[s] = p; }
    void InsertAt(int i, const STSEntry& e) { rows.insert(rows.begin() + i, e); }
    void RemoveAt(int i) { rows.erase(rows.begin() + i); }
    void CreateSegments() {}
};
struct List {
    struct Row {
        DWORD data = 0;
        CString start, end;
    };
    std::vector<Row> rows;
    int GetItemCount() const { return int(rows.size()); }
    DWORD GetItemData(int i) const { return rows.at(i).data; }
    void SetItemData(int i, DWORD d) { rows.at(i).data = d; }
    CString GetItemText(int i, int col) const { return col == 0 ? rows.at(i).start : rows.at(i).end; }
    void SetItemText(int i, int col, const CString& s) { (col == 0 ? rows.at(i).start : rows.at(i).end) = s; }
    void InsertItem(int i, const CString& s) {
        Row r;
        r.start = s;
        rows.insert(rows.begin() + i, r);
    }
    void DeleteItem(int i) { rows.erase(rows.begin() + i); }
};
// Preserve the real mapping between a contiguous stream ordinal and the
// potentially sparse VobSub language table.
#define STDMETHODIMP_(type) type
#define STDMETHODIMP int
constexpr int S_OK = 0, E_FAIL = -1;
struct CVobSubFile {
    struct SubPos {};
    struct Language {
        std::vector<SubPos> subpos;
    } m_langs[4];
    struct Image {
        void Invalidate() {}
    } m_img;
    int m_nLang = 0;
    int GetStream();
    int SetStream(int);
};
#include "subtitle_vobsub_fixture.inc"
using ISubStream = CVobSubFile;
static ISubStream initial;
struct StreamRef {
    ISubStream* p = &initial;
    operator ISubStream*() const { return p; }
    ISubStream* operator->() const { return p; }
    void operator=(ISubStream* stream) { p = stream; }
};
struct CPlayerSubresyncBar {
    enum {
        NONE,
        VOBSUB,
        TEXTSUB,
        COL_START = 0,
        COL_END = 1,
        COL_PREVSTART = 2,
        COL_PREVEND = 3,
        COL_VOBID = 4,
        COL_CELLID = 5,
        COL_FORCED = 6,
        TSMOD = 1,
        TEMOD = 2,
        TSADJ = 4,
        TEADJ = 8,
        TSEP = 0x80000000
    };
    struct SubTime {
        int orgstart, orgend, newstart, newend;
    };
    int m_mode = TEXTSUB, previews = 0, saves = 0, updates = 0, resets = 0;
    uint64_t canopyRevision = 42;
    uint64_t canopyFontRevision = 1;
    StreamRef m_pSubStream;
    int canopyStream = 0;
    unsigned canopyEditors = 1;
    double m_fps = 0;
    void SetSubtitle(ISubStream*, double);
    void ReloadSubtitle() { ++canopyRevision; }
    std::vector<SubTime> m_subtimes;
    Entries m_sts;
    List m_list;
    void GetCheck(int, bool&, bool&, bool&, bool&);
    void SetCheck(int, bool, bool);
    bool ModStart(int, int, bool = false);
    bool ModEnd(int, int, bool = false);
    void FormatTime(int, WCHAR* buf, size_t, int, bool) {
        buf[0] = L'0';
        buf[1] = 0;
    }
    void UpdateStrings() { ++updates; }
    void RealUpdatePreview();
    void SetSTS0(int&, int, int);
    void SetSTS1(int&, int, int, double, int);
    void UpdatePreview() {
        ++previews;
        RealUpdatePreview();
    }
    void SaveSubtitle() { ++saves; }
    bool IsWindowVisible() const { return false; }
    void ResetSubtitle() { ++resets; }
};
#include "subtitle_provider_fixture.inc"
#include "subtitle_timing_fixture.inc"
#include "subtitle_preview_fixture.inc"
struct Player {
    int paints = 0;
    void Paint(bool) { ++paints; }
};
constexpr int State_Running = 1;
constexpr int MLS_LOADED = 2;
struct CMainFrame {
    CPlayerSubresyncBar m_wndSubresyncBar;
    StreamRef m_pCurrentSubStream;
    int m_eMediaLoadState = MLS_LOADED;
    int m_csSubLock = 0, m_nCurSubtitle = 3, posCalls = 0;
    Player player, *m_pCAP = &player;
    long long GetPos() { return (1234LL + posCalls++) * 10000; }
    int GetMediaState() { return 0; }
};
struct CAutoLock {
    explicit CAutoLock(int*) {}
};
static CMainFrame* current;
struct CanopyCues {
    using Bar = CPlayerSubresyncBar;
    static CMainFrame* frame() { return current; }
#include "subtitle_resync_fixture.inc"
};
static void require(bool ok, const char* msg) {
    if (!ok) {
        std::cerr << "FAIL: " << msg << '\n';
        std::exit(1);
    }
}
static CMainFrame fixture() {
    CMainFrame f;
    auto& b = f.m_wndSubresyncBar;
    for (int i = 0; i < 5; ++i) {
        int start = 100 * i;
        b.m_subtimes.push_back({start, start + 50, start, start + 50});
        STSEntry e;
        e.start = start;
        e.end = start + 50;
        e.layer = i;
        e.text = std::to_wstring(i).c_str();
        b.m_sts.rows.push_back(e);
        b.m_list.rows.push_back({});
    }
    return f;
}
static bool edit(CMainFrame& f, std::initializer_list<size_t> indices, int action, const wchar_t* value = L"") {
    current = &f;
    f.m_pCAP = &f.player;
    return CanopyCues::edit(f.m_wndSubresyncBar.canopyRevision, indices.begin(), indices.size(), action, value);
}
static void once(const CMainFrame& f) {
    require(f.m_wndSubresyncBar.previews == 1 && f.m_wndSubresyncBar.saves == 1 && f.player.paints == 1,
            "one preview, save and paint");
}
int main() {
    {
        auto f = fixture();
        current = &f;
        auto& b = f.m_wndSubresyncBar;
        STSStyle aside{L"Tahoma", 178}, unused{L"Yu Gothic", 128};
        b.m_sts.AddStyle(L"Aside", &aside);
        b.m_sts.AddStyle(L"Unused", &unused);
        b.m_sts[0].style = L"Aside";
        int cues = 0;
        const auto revision = CanopyCues::list(&cues, [](void* ctx, const mpc_cue* cue) {
            if ((*static_cast<int*>(ctx))++ == 0) {
                require(std::wstring(cue->font) == L"Tahoma" && cue->charset == 178,
                        "cue resolves its selected style");
            }
        });
        require(cues == 5 && revision == 42, "style read preserves cue revision");
        using Names = std::map<std::wstring, std::pair<std::wstring, int>>;
        Names names;
        auto collect = [](void* ctx, const wchar_t* name, const wchar_t* font, int charset) {
            (*static_cast<Names*>(ctx))[name] = {font, charset};
        };
        auto version = CanopyCues::styles(revision, 0, &names, collect);
        require(version == 1 && names.size() == 2 && names.at(L"Unused").second == 128,
                "include named styles with no assigned cues");
        names.clear();
        require(CanopyCues::styles(revision, version, &names, collect) == version && names.empty(),
                "unchanged font table skips enumeration");
        ++b.canopyFontRevision;
        aside.fontName = L"Arial";
        require(CanopyCues::styles(revision, version, &names, collect) == 2 &&
                    names.at(L"Aside").first == L"Arial", "live style refresh");
        names.clear();
        require(!CanopyCues::styles(revision - 1, 0, &names, collect) && names.empty(), "stale list refused");
        b.m_mode = CPlayerSubresyncBar::VOBSUB;
        require(!CanopyCues::styles(revision, 0, &names, collect) && names.empty(), "no bitmap styles");
    }
    {
        auto f = fixture();
        auto& b = f.m_wndSubresyncBar;
        ISubStream provider;
        provider.m_langs[1].subpos.resize(5);
        provider.m_langs[3].subpos.resize(1);
        require(provider.SetStream(0) == S_OK && provider.m_nLang == 1, "first VobSub language");
        f.m_pCurrentSubStream = &provider;
        b.SetSubtitle(&provider, 24);
        const auto snapshot = b.canopyRevision;
        b.SetSubtitle(&provider, 24);
        require(CanopyCues::ready(&f, b) && b.canopyRevision == snapshot, "same language keeps timing anchors");
        require(provider.SetStream(1) == S_OK && provider.m_nLang == 3, "skip empty VobSub languages");
        require(!CanopyCues::ready(&f, b), "block edits during language switch");
        b.SetSubtitle(&provider, 24);
        require(CanopyCues::ready(&f, b) && b.canopyStream == 1 && b.canopyRevision != snapshot,
                "new language refreshes cues");
        current = &f;
        size_t first = 0;
        require(!CanopyCues::edit(snapshot, &first, 1, 17, L"") && b.m_sts.GetCount() == 5,
                "old language cannot delete new language cues");
        b.SetSubtitle(nullptr, 0);
        require(b.canopyStream == -1, "closing releases selected stream");
    }
    {
        auto f = fixture();
        auto& b = f.m_wndSubresyncBar;
        require(edit(f, {0, 2, 4}, 5), "multi start");
        size_t stale[] = {0, 2, 4};
        require(b.canopyRevision == 43 && !CanopyCues::edit(42, stale, 3, 17, L""),
                "one revision per batch and no stale replay");
        require(f.posCalls == 1, "start position sampled once");
        require(b.m_subtimes[0].newstart == 1234 && b.m_subtimes[2].newstart == 1234 &&
                    b.m_subtimes[4].newstart == 1234 && b.m_subtimes[1].newstart == 100,
                "noncontiguous start selection");
        require(b.m_subtimes[2].newend == 1284, "native start timing preserves duration");
        once(f);
    }
    {
        auto f = fixture();
        auto& b = f.m_wndSubresyncBar;
        require(edit(f, {1, 3}, 6), "multi end");
        require(f.posCalls == 1 && b.m_subtimes[1].newend == 1234 && b.m_subtimes[3].newend == 1234 &&
                    b.m_subtimes[1].newstart == 1184,
                "end sampled once and preserves duration");
        once(f);
    }
    {
        auto f = fixture();
        auto& b = f.m_wndSubresyncBar;
        require(!edit(f, {0, 5}, 13, L"changed") && b.m_sts[0].actor.empty(),
                "invalid later index cannot partially edit");
        require(!edit(f, {2, 2}, 13, L"changed") && !edit(f, {3, 1}, 13, L"changed"),
                "indices must be strictly ascending");
        require(!edit(f, {0}, 8, L"bogus") && !edit(f, {0, 2}, 11, L"  "), "invalid values rejected");
        for (int action : {8, 9, 10, 15})
            require(!edit(f, {0, 1}, action, L"123"), "single-row actions reject batches");
        b.canopyEditors = 0;
        require(!edit(f, {1}, 17), "cannot edit after session closes");
        b.canopyEditors = 1;
        current = &f;
        size_t valid = 0;
        require(!CanopyCues::edit(41, &valid, 1, 10, L"x"), "stale revision rejected");
        require(!CanopyCues::edit(42, &valid, 0, 10, L"x") && !CanopyCues::edit(42, nullptr, 1, 10, L"x"),
                "empty and null selections rejected");
        require(b.previews == 0 && b.saves == 0, "rejected requests produce no effects");
    }
    {
        auto f = fixture();
        auto& b = f.m_wndSubresyncBar;
        require(edit(f, {0, 2, 4}, 13, L"new actor"), "multi actor edit");
        require(b.m_sts[0].actor == L"new actor" && b.m_sts[2].actor == L"new actor" &&
                    b.m_sts[4].actor == L"new actor" && b.m_sts[1].actor.empty(),
                "only selected actors change");
        require(b.updates == 1, "one list string refresh");
        once(f);
    }
    {
        auto f = fixture();
        auto& b = f.m_wndSubresyncBar;
        require(edit(f, {1, 3}, 11, L"  Aside  "), "shared style");
        require(b.m_sts.m_styles.items.size() == 1 && b.m_sts.m_styles.Lookup(L"Aside"),
                "one trimmed style definition");
        require(edit(f, {1, 3}, 12, L"-8") && edit(f, {1, 3}, 14, L"Banner"), "shared layer and effect");
        for (int i : {1, 3}) {
            require(b.m_sts[i].style == L"Aside" && b.m_sts[i].layer == -8 && b.m_sts[i].effect == L"Banner",
                    "metadata applied together");
        }
        require(b.m_sts[2].style.empty() && b.m_sts[2].layer == 2 && b.m_sts[2].effect.empty(),
                "intervening cue untouched");
        delete b.m_sts.m_styles.items.at(L"Aside");
    }
    {
        auto f = fixture();
        auto& b = f.m_wndSubresyncBar;
        require(edit(f, {0, 2}, 3) && edit(f, {0, 2}, 4), "F3 and F4 on multiple cues");
        require(b.m_list.GetItemData(0) == 3 && b.m_list.GetItemData(1) == 0 && b.m_list.GetItemData(2) == 3,
                "original time pins for selected cues");
        require(edit(f, {0, 2}, 1) && edit(f, {0, 2}, 2), "F1 and F2 on multiple cues");
        require(b.m_list.GetItemData(0) == 0 && b.m_list.GetItemData(2) == 0, "start and end pins released");
        require(edit(f, {1, 3}, 7) && edit(f, {2, 3}, 7), "overlapping separator edits");
        require(b.m_list.GetItemData(1) == CPlayerSubresyncBar::TSEP &&
                    b.m_list.GetItemData(2) == CPlayerSubresyncBar::TSEP && !b.m_list.GetItemData(3),
                "separator is toggled independently on each row");
    }
    {
        auto f = fixture();
        auto& b = f.m_wndSubresyncBar;
        require(edit(f, {1, 3}, 16), "multi duplicate");
        require(b.m_sts.GetCount() == 7 && b.m_sts[0].text == L"0" && b.m_sts[1].text == L"1" &&
                    b.m_sts[2].text == L"1" && b.m_sts[3].text == L"2" && b.m_sts[4].text == L"3" &&
                    b.m_sts[5].text == L"3" && b.m_sts[6].text == L"4",
                "duplicate targets original rows");
        require(f.m_nCurSubtitle == -1, "duplicate invalidates current subtitle");
        once(f);
    }
    {
        auto f = fixture();
        auto& b = f.m_wndSubresyncBar;
        require(edit(f, {1, 3}, 17), "multi delete");
        require(b.m_sts.GetCount() == 3 && b.m_sts[0].text == L"0" && b.m_sts[1].text == L"2" &&
                    b.m_sts[2].text == L"4",
                "delete targets original rows");
        require(b.m_subtimes.size() == 3 && b.m_list.GetItemCount() == 3 && f.m_nCurSubtitle == -1,
                "delete keeps structures aligned");
        once(f);
    }
    {
        auto f = fixture();
        auto& b = f.m_wndSubresyncBar;
        b.m_mode = CPlayerSubresyncBar::VOBSUB;
        require(!edit(f, {0, 2}, 16) && b.m_sts.GetCount() == 5 && b.previews == 0, "VobSub duplicate rejected");
        require(!edit(f, {0}, 9, L"100") && !edit(f, {0, 2}, 18), "VobSub end fields and layers are read-only");
        require(edit(f, {0, 2}, 6) && b.m_subtimes[0].newend == 1234 && b.m_subtimes[2].newend == 1234,
                "VobSub end shortcut remains available");
        once(f);
    }
    {
        auto f = fixture();
        auto& b = f.m_wndSubresyncBar;
        require(edit(f, {0, 2}, 18) && b.m_sts[0].layer == -1 && b.m_sts[2].layer == 1 && b.m_sts[1].layer == 1,
                "decrement selected layers");
        once(f);
        auto g = fixture();
        auto& c = g.m_wndSubresyncBar;
        require(edit(g, {0, 2}, 19) && c.m_sts[0].layer == 1 && c.m_sts[2].layer == 3,
                "increment selected layers");
        once(g);
        auto h = fixture();
        h.m_wndSubresyncBar.m_sts[2].layer = INT_MAX;
        require(!edit(h, {0, 2}, 19) && h.m_wndSubresyncBar.m_sts[0].layer == 0 &&
                    h.m_wndSubresyncBar.previews == 0,
                "overflow rejected atomically");
        h.m_wndSubresyncBar.m_sts[2].layer = INT_MIN;
        require(!edit(h, {0, 2}, 18) && h.m_wndSubresyncBar.m_sts[0].layer == 0, "underflow rejected atomically");
    }
    for (int mode : {CPlayerSubresyncBar::TEXTSUB, CPlayerSubresyncBar::VOBSUB}) {
        auto f = fixture();
        auto& b = f.m_wndSubresyncBar;
        b.m_mode = mode;
        require(edit(f, {0}, 8, L"100") && edit(f, {4}, 8, L"900"), "two interpolation anchors");
        require(b.m_sts[2].start == 500 && b.m_sts[2].end == (mode == CPlayerSubresyncBar::VOBSUB ? 550 : 600),
                "interpolation respects subtitle duration mode");
        require(b.previews == 2 && b.saves == 2, "each anchor previews and saves once");
    }
    {
        auto f = fixture();
        auto& b = f.m_wndSubresyncBar;
        require(edit(f, {2}, 7), "create time separator");
        require(edit(f, {0}, 8, L"100") && edit(f, {4}, 8, L"900"), "anchors around separator");
        require(b.m_sts[1].start == 200 && b.m_sts[2].start == 700, "separator isolates interpolation groups");
    }
    {
        auto f = fixture();
        auto& b = f.m_wndSubresyncBar;
        b.m_subtimes[2].orgstart = b.m_subtimes[0].orgstart;
        b.m_subtimes[2].orgend = b.m_subtimes[0].orgend;
        require(edit(f, {0}, 8, L"100") && edit(f, {2}, 8, L"200"), "equal original anchors");
        require(b.m_sts[0].start == 0 && b.m_sts[0].end == 50, "equal anchor originals use native SetSTS0");
    }
    std::cout << "Subtitle resync regression checks passed\n";
}
