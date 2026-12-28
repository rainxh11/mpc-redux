#include <algorithm>
#include <cstdlib>
#include <cstdint>
#include <cwchar>
#include <functional>
#include <iostream>
#include <map>
#include <string>
#include <stdexcept>
#include <vector>

using DWORD = unsigned long;
using UINT = unsigned int;
using WCHAR = wchar_t;
using CString = std::wstring;
using CLSID = int;
constexpr int PM_FILE = 1, PM_CAPTURE = 2, PM_OTHER = 3, PM_DVD = 4;
constexpr DWORD SUBTITLE_GROUP = 2, AMSTREAMSELECTINFO_ENABLED = 1, AMSTREAMSELECTINFO_EXCLUSIVE = 2;
constexpr DWORD AMSTREAMSELECTENABLE_ENABLE = 1, DVD_CMD_FLAG_Block = 1;
constexpr int TRUE = 1, FALSE = 0;
constexpr CLSID CLSID_HaaliSplitter = 10, CLSID_HaaliSplitterAR = 11;
constexpr int S_OK = 0, S_FALSE = 1;
#define FAILED(hr) ((hr) < 0)
#define SUCCEEDED(hr) ((hr) >= 0)
#define DWORD_MAX 0xffffffffUL

static void CoTaskMemFree(void* p) { std::free(p); }
static WCHAR* namecopy(const std::wstring& name) {
    auto* p = static_cast<WCHAR*>(std::malloc((name.size() + 1) * sizeof(WCHAR)));
    if (!p) std::abort();
    std::wcscpy(p, name.c_str());
    return p;
}
struct Settings {
    bool fDisableInternalSubtitles = false, fEnableSubtitles = true;
    int iDefaultCaptureDevice = 1;
    struct { struct { struct { int x = 0, y = 0; } ShiftPos; int iPosRelative = 0; } SubpicSets; } m_VRSettings;
} settings;
static Settings& AfxGetAppSettings() { return settings; }
static int deletedExceptions = 0;
struct CException { void Delete() { ++deletedExceptions; delete this; } };
struct Row { DWORD group, flags; std::wstring name; };
struct IAMStreamSelect {
    std::vector<Row> rows;
    int infoCalls = 0, countCalls = 0;
    bool failCount = false;
    int failInfo = -1;
    int failEnable = -1, lastEnabled = -1;
    bool refuseEnable = false;
    int enableResult = S_OK;
    std::function<void(DWORD)> onEnable;
    int Count(DWORD* n) {
        ++countCalls;
        if (failCount) return -1;
        *n = static_cast<DWORD>(rows.size());
        return 0;
    }
    int Info(DWORD i, void*, DWORD* flags, void*, DWORD* group, WCHAR** name, void*, void*) {
        ++infoCalls;
        if (i >= rows.size() || static_cast<int>(i) == failInfo) return -1;
        if (flags) *flags = rows[i].flags;
        if (group) *group = rows[i].group;
        if (name) *name = namecopy(rows[i].name);
        return 0;
    }
    int Enable(DWORD i, DWORD) {
        if (static_cast<int>(i) == failEnable) return -1;
        lastEnabled = static_cast<int>(i);
        if (!refuseEnable) {
            if (i < rows.size()) {
                const DWORD group = rows[i].group;
                for (auto& row : rows) if (row.group == group) row.flags &= ~(AMSTREAMSELECTINFO_ENABLED | AMSTREAMSELECTINFO_EXCLUSIVE);
                rows[i].flags |= AMSTREAMSELECTINFO_ENABLED;
            }
            if (onEnable) onEnable(i);
        }
        return enableResult;
    }
};
template<class T> struct CComQIPtr {
    T* p;
    CComQIPtr(T* v) : p(v) {}
    template<class U> CComQIPtr(U* v) : p(v ? v->selector() : nullptr) {}
    operator bool() const { return p != nullptr; }
    T* operator->() const { return p; }
};
struct Source { IAMStreamSelect* p = nullptr; CLSID clsid = 0; };
static CLSID GetCLSID(const Source& source) { return source.clsid; }
struct ISubStream {
    std::vector<std::wstring> names;
    int current = 0;
    bool refuse = false, throwRead = false;
    int GetStreamCount() { return static_cast<int>(names.size()); }
    int GetStreamInfo(int i, WCHAR** name, void*) { *name = namecopy(names.at(i)); return 0; }
    int GetStream() {
        if (throwRead) throw std::runtime_error("provider readback");
        return current;
    }
};
struct IFileSourceFilter {
    std::wstring path;
    int result = 0;
    int GetCurFile(WCHAR** file, void*) {
        *file = namecopy(path);
        return result;
    }
};
struct DVS {
    std::vector<std::wstring> names;
    int current = 0;
    bool hidden = false;
    bool failLoad = false;
    bool failSelect = false, failShow = false, failHide = false;
    bool refuseHide = false;
    bool throwCount = false, throwHide = false;
    IAMStreamSelect* selectInterface = nullptr;
    int get_LanguageCount(int* n) { if (throwCount) throw std::runtime_error("count"); *n = static_cast<int>(names.size()); return 0; }
    int get_SelectedLanguage(int* n) { *n = current; return 0; }
    int get_HideSubtitles(bool* n) { *n = hidden; return 0; }
    int get_LanguageName(int i, WCHAR** name) { *name = namecopy(names.at(i)); return 0; }
    int put_FileName(wchar_t*) { return failLoad ? -1 : 0; }
    int put_SelectedLanguage(int n) { if (failSelect) return -1; current = n; return 0; }
    int put_HideSubtitles(bool value) { if (throwHide) throw new CException; if (value ? failHide : failShow) return -1; if (!(value && refuseHide)) hidden = value; return 0; }
    IAMStreamSelect* selector() { return selectInterface; }
};
struct DvsPtr {
    DVS* p = nullptr;
    DvsPtr& operator=(DVS* value) { p = value; return *this; }
    operator bool() const { return p != nullptr; }
    DVS* operator->() const { return p; }
};
struct DVDControl {
    int selected = -1; bool hidden = false, failSelect = false, failShow = false, failHide = false;
    int SelectSubpictureStream(int index, DWORD, void*) { if (failSelect) return -1; selected = index; return 0; }
    int SetSubpictureState(int visible, DWORD, void*) { if (visible ? failShow : failHide) return -1; hidden = !visible; return 0; }
};
struct CMainFrame {
    Source m_pMainSourceFilter;
    std::vector<ISubStream*> m_pSubStreams;
    std::map<ISubStream*, std::wstring> canopySubtitlePaths;
    std::wstring canopyDvsSubtitlePath;
    DvsPtr m_pDVS;
    DVDControl* m_pDVDC = nullptr;
    void* m_pCAP = reinterpret_cast<void*>(1);
    ISubStream* m_pCurrentSubStream = nullptr;
    int m_iSubtitleSel = 0, m_nSelSub2 = 0, mode = PM_FILE, selected = -1, updates = 0;
    bool ready = true;
    std::function<void()> onUpdate;
    int GetPlaybackMode() { return mode; }
    int GetStreamCount(DWORD group) { return m_pMainSourceFilter.p ? static_cast<int>(std::count_if(m_pMainSourceFilter.p->rows.begin(), m_pMainSourceFilter.p->rows.end(), [=](const Row& row) { return row.group == group; })) : 0; }
    void SetSubtitleTrackIdx(int i) { selected = i; }
    void UpdateSubtitle() {
        ++updates;
        settings.m_VRSettings.SubpicSets.ShiftPos = {0, 0};
        settings.m_VRSettings.SubpicSets.iPosRelative = 0;
        int ordinal = m_iSubtitleSel;
        m_pCurrentSubStream = nullptr;
        for (auto* stream : m_pSubStreams) {
            if (ordinal < 0) break;
            if (ordinal < stream->GetStreamCount()) { if (!stream->refuse) stream->current = ordinal; m_pCurrentSubStream = stream; break; }
            ordinal -= stream->GetStreamCount();
        }
        if (onUpdate) onUpdate();
    }
    void ToggleSubtitleOnOff(bool) { settings.fEnableSubtitles = !settings.fEnableSubtitles; }
    int nativeCycle(UINT nID) {
        using BOOL = int;
#include "subtitle_cycle_native_fixture.inc"
            return nNewStream2;
        }
        return -1;
    }
    int nativeDvsCycle(UINT nID) {
        int nLangs = 0;
        m_pDVS->get_LanguageCount(&nLangs);
#include "subtitle_dvs_cycle_native_fixture.inc"
            return iSelected;
        }
        return -1;
    }
    int GetSubtitleTrackIdx();
    void nativeSelectDvs(UINT id);
};
#include "subtitle_getter_fixture.inc"
void CMainFrame::nativeSelectDvs(UINT id) {
    const int i = static_cast<int>(id);
#include "subtitle_dvs_native_fixture.inc"
}
static CMainFrame* currentFrame = nullptr;
struct CanopyBridge {
#include "subtitle_track_fixture.inc"
    static bool loaded(CMainFrame* f) { return f && f->ready; }
    static CMainFrame* frame() { return currentFrame; }
    static int dvd_count(CMainFrame*, bool) { return 2; }
#include "subtitle_collector_fixture.inc"
#include "subtitle_selector_fixture.inc"
    static int load_sub(uint32_t, const wchar_t*, const wchar_t*, const wchar_t*);
};
static int loadMode = 0;
int CanopyBridge::load_sub(uint32_t, const wchar_t*, const wchar_t*, const wchar_t*) {
    if (loadMode == 1) throw std::runtime_error("filesystem error");
    if (loadMode == 2) throw new CException;
    return 7;
}
#include "subtitle_load_wrapper_fixture.inc"
#include "subtitle_selection_wrappers_fixture.inc"
static void require(bool ok, const char* msg) { if (!ok) { std::cerr << "FAIL: " << msg << '\n'; std::exit(1); } }
static void selectedMatchesGetter(CMainFrame& f, const std::vector<CanopyBridge::Track>& tracks) {
    const int expected = settings.fEnableSubtitles ? f.GetSubtitleTrackIdx() : -1;
    for (size_t i = 0; i < tracks.size(); ++i) require(tracks[i].selected == (static_cast<int>(i) == expected), "selection differs from native getter");
}
static void testMatroskaOrigins() {
    ISubStream embedded, first, second, unrelated, unavailable;
    IFileSourceFilter video{L"movie.mkv"}, a{L"caption.mks"}, b{L"second.MKS"}, failed{L"unknown.mks", -1};
    std::map<ISubStream*, std::wstring> canopySubtitlePaths;
    std::vector<CComQIPtr<ISubStream>> m_pSubStreams;
    auto insert = [&](IFileSourceFilter* pBF, ISubStream* stream) {
        m_pSubStreams.emplace_back(stream);
#include "subtitle_mks_fixture.inc"
    };
    insert(&video, &embedded);
    insert(&a, &first);
    insert(nullptr, &unrelated);
    insert(&b, &second);
    insert(&failed, &unavailable);
    require(canopySubtitlePaths.size() == 2 && canopySubtitlePaths.at(&first) == a.path &&
            canopySubtitlePaths.at(&second) == b.path, "MKS origins follow connected source only");
}
static void testSelection() {
    IAMStreamSelect source{{{0, 0, L"video"}, {2, 1, L"one"}, {1, 0, L"audio"}, {2, 0, L"two"}}};
    IAMStreamSelect dvsSelector;
    DVS dvs{{L"External", L"Splitter"}, 0, true};
    dvs.selectInterface = &dvsSelector;
    dvsSelector.onEnable = [&](DWORD ordinal) { dvs.current = static_cast<int>(ordinal) - 1; };
    CMainFrame f;
    f.m_pMainSourceFilter.p = &source;
    f.m_pDVS = &dvs;
    currentFrame = &f;
    for (int failure : {0, 1, 2, 3}) {
        f.canopyDvsSubtitlePath = L"previous.srt";
        dvs.failLoad = failure == 0;
        dvs.failSelect = failure == 1;
        dvs.failHide = failure == 2;
        dvs.failShow = failure == 3;
        require(!CanopyBridge::load_dvs_subtitle(&f, L"new.srt") && f.canopyDvsSubtitlePath.empty(),
                "failed DVS load step is reported without assigning an origin");
    }
    dvs.failLoad = dvs.failSelect = dvs.failHide = dvs.failShow = false;
    for (int mode : {PM_CAPTURE, PM_FILE}) {
        f.mode = mode;
        dvs.hidden = true;
        dvs.current = 0;
        source.lastEnabled = -1;
        source.failEnable = 3;
        require(CanopyBridge::select_sub(2) == 0, "failed splitter selection reported");
        require(dvs.hidden && dvs.current == 0, "failed splitter selection stays hidden and restores DVS language");
        source.failEnable = -1;
        require(CanopyBridge::select_sub(2) == 1, "second embedded subtitle selected");
        require(source.lastEnabled == 3 && dvs.current == 1 && !dvs.hidden,
                "embedded selection skips non-subtitle groups and selects splitter language");
        if (mode == PM_FILE) {
            const int actualSource = source.lastEnabled, actualLanguage = dvs.current;
            source.lastEnabled = -1; dvs.current = 0;
            f.nativeSelectDvs(2);
            require(source.lastEnabled == actualSource && dvs.current == actualLanguage,
                    "file-mode embedded mapping matches upstream selector");
        }
        dvs.hidden = true;
        dvsSelector.lastEnabled = -1;
        require(CanopyBridge::select_sub(0) == 1 && dvsSelector.lastEnabled == 1 && !dvs.hidden,
                "external DVS ordinal uses selector offset");
        if (mode == PM_FILE) {
            const int actual = dvsSelector.lastEnabled;
            dvsSelector.lastEnabled = -1;
            f.nativeSelectDvs(0);
            require(dvsSelector.lastEnabled == actual, "file-mode external mapping matches upstream selector");
        }
        dvs.hidden = true;
        dvsSelector.failEnable = 1;
        require(CanopyBridge::select_sub(0) == 0 && dvs.hidden, "failed DVS external selection stays hidden");
        dvsSelector.failEnable = -1;
        dvs.failSelect = true;
        require(CanopyBridge::select_sub(1) == 0 && dvs.hidden, "failed DVS splitter language stays hidden");
        dvs.failSelect = false;
        dvs.failShow = true;
        require(CanopyBridge::select_sub(0) == 0 && dvs.hidden, "failed DVS show is reported");
        dvs.failShow = false;
        dvs.failHide = true;
        require(CanopyBridge::sub_off() == 0, "failed DVS hide is reported");
        dvs.failHide = false;
        require(CanopyBridge::sub_off() == 1 && dvs.hidden, "DVS off hides subtitles");
    }
    IAMStreamSelect noSplitter;
    f.m_pMainSourceFilter.p = &noSplitter;
    f.mode = PM_FILE;
    dvs.names = {L"English", L"French"};
    dvs.hidden = true;
    dvsSelector.lastEnabled = -1;
    require(CanopyBridge::select_sub(1) == 1 && dvsSelector.lastEnabled == 2 && dvs.current == 1 && !dvs.hidden,
            "second external language without splitter uses its own ordinal");
    dvs.names = {L"External", L"Splitter"};
    f.m_pMainSourceFilter.p = &source;
    // A filter can return success without actually changing its language.
    dvsSelector.onEnable = nullptr;
    dvs.hidden = true;
    dvs.current = 1;
    require(CanopyBridge::select_sub(0) == 0 && dvs.hidden && dvs.current == 1,
            "an unchanged DVS language cannot be reported as selected");
    dvs.selectInterface = nullptr;
    f.mode = PM_FILE;
    dvs.hidden = true;
    require(CanopyBridge::select_sub(0) == 1 && dvs.current == 0 && !dvs.hidden,
            "DVS without stream selector uses language setter");
    dvs.failSelect = true;
    dvs.hidden = true;
    require(CanopyBridge::select_sub(0) == 0 && dvs.hidden, "failed language setter stays hidden");
    dvs.failSelect = false;
    dvs.throwCount = true;
    require(mpc_select_subtitle_track(0) == 0, "selection FFI catches standard exception");
    dvs.throwCount = false;
    dvs.throwHide = true;
    const int beforeException = deletedExceptions;
    require(mpc_subtitle_off() == 0 && deletedExceptions == beforeException + 1,
            "off FFI deletes MFC exception");
    dvs.throwHide = false;
    f.m_pDVS = nullptr;
    settings.fDisableInternalSubtitles = true;
    settings.fEnableSubtitles = false;
    ISubStream external{{L"one", L"two"}};
    f.m_pSubStreams = {&external};
    require(CanopyBridge::select_sub(1) == 1 && f.m_iSubtitleSel == 1 && f.m_nSelSub2 == 1 && settings.fEnableSubtitles,
            "disabled-internal external ordinal");
    require(CanopyBridge::sub_off() == 1 && !settings.fEnableSubtitles, "internal renderer off");
    external.current = 0;
    external.refuse = true;
    f.m_iSubtitleSel = -1;
    f.m_nSelSub2 = 0;
    const int beforeUpdates = f.updates;
    require(CanopyBridge::select_sub(1) == 0, "provider rejects unavailable local language");
    require(!settings.fEnableSubtitles && f.m_iSubtitleSel == -1 && f.m_nSelSub2 == 0 &&
            f.updates == beforeUpdates + 2 && !f.m_pCurrentSubStream && external.current == 0,
            "provider rejection restores prior disabled state and selection");
    external.refuse = false;
    external.throwRead = true;
    require(mpc_select_subtitle_track(1) == 0 && !settings.fEnableSubtitles &&
            f.m_iSubtitleSel == -1 && f.m_nSelSub2 == 0,
            "throwing provider restores previous settings before returning through FFI");
    external.throwRead = false;
    settings.fDisableInternalSubtitles = false;
    settings.fEnableSubtitles = true;
    ISubStream embedded{{L"embedded"}};
    f.m_pSubStreams = {&embedded, &external};
    f.m_iSubtitleSel = f.m_nSelSub2 = 1;
    f.UpdateSubtitle();
    source.failEnable = 3;
    const int beforeSplitter = f.updates;
    require(CanopyBridge::select_sub(1) == 0 && f.m_iSubtitleSel == 1 && f.m_nSelSub2 == 1 &&
            f.m_pCurrentSubStream == &external && f.updates == beforeSplitter,
            "splitter rejection preserves external provider");
    source.failEnable = -1;
    source.lastEnabled = -1;
    require(CanopyBridge::select_sub(1) == 1 && source.lastEnabled == 3 &&
            f.m_iSubtitleSel == 0 && f.m_pCurrentSubStream == &embedded,
            "mixed splitter selection uses native provider and actual splitter index");
    source.onEnable = [&](DWORD) { f.m_pSubStreams.clear(); };
    require(CanopyBridge::select_sub(0) == 0 && f.m_pCurrentSubStream == &embedded,
            "a removed provider must not match the last active provider by language alone");
    source.onEnable = nullptr;
    DVDControl dvd;
    f.m_pDVDC = &dvd;
    f.mode = PM_DVD;
    require(CanopyBridge::select_sub(1) == 1 && dvd.selected == 1 && !dvd.hidden, "DVD selection");
    dvd.hidden = true; dvd.failSelect = true;
    require(CanopyBridge::select_sub(1) == 0 && dvd.hidden, "failed DVD selection stays hidden");
    dvd.failSelect = false; dvd.failShow = true;
    require(CanopyBridge::select_sub(1) == 0 && dvd.hidden, "failed DVD show is reported");
    dvd.failShow = false; dvd.failHide = true;
    require(CanopyBridge::sub_off() == 0, "failed DVD hide is reported");
    dvd.failHide = false;
    require(CanopyBridge::sub_off() == 1 && dvd.hidden, "DVD off hides subtitles");
    f.ready = false;
    require(CanopyBridge::select_sub(0) == 0 && CanopyBridge::sub_off() == 0, "unloaded graph rejects selection");
    currentFrame = nullptr;
}
static void testSplitterRollback() {
    IAMStreamSelect source{{{2, AMSTREAMSELECTINFO_EXCLUSIVE, L"first"}, {1, 0, L"audio"}, {2, 0, L"second"}}};
    ISubStream embedded{{L"embedded"}};
    CMainFrame f;
    f.m_pMainSourceFilter.p = &source;
    f.m_pSubStreams = {&embedded};
    f.m_pCurrentSubStream = &embedded;
    currentFrame = &f;
    settings.fEnableSubtitles = true;
    settings.fDisableInternalSubtitles = false;
    const auto restored = [&] {
        return (source.rows[0].flags & (AMSTREAMSELECTINFO_ENABLED | AMSTREAMSELECTINFO_EXCLUSIVE)) &&
            !source.rows[2].flags && f.m_iSubtitleSel == 0 && f.m_nSelSub2 == 0;
    };
    // RenameOutputPin can change the mapping before reporting reconnect failure.
    source.onEnable = [&](DWORD i) { source.enableResult = i == 2 ? -1 : S_OK; };
    require(!CanopyBridge::select_sub(1) && restored(), "failed reconnect rolls back the remapped splitter");
    source.onEnable = [&](DWORD i) {
        if (i == 2) f.m_pSubStreams.clear();
        else f.m_pSubStreams = {&embedded};
    };
    require(!CanopyBridge::select_sub(1) && restored() && f.m_pSubStreams.size() == 1,
            "renderer input missing after switch restores splitter and provider");
    source.onEnable = [&](DWORD i) { source.failInfo = i == 2 ? 2 : -1; };
    require(!CanopyBridge::select_sub(1) && restored(), "unreadable splitter result rolls back switch");
    source.onEnable = nullptr;
    DVS dvs{{L"External", L"Splitter"}, 1, true};
    f.m_pDVS = &dvs;
    dvs.failShow = true;
    require(!CanopyBridge::select_sub(2) && restored() && dvs.hidden && dvs.current == 1,
            "DVS visibility failure rolls back the embedded language even when previously hidden");
    currentFrame = nullptr;
}
static void testSilentRefusals() {
    bool ok = true;
    auto check = [&](bool condition, const char* message) {
        if (!condition) { std::cerr << "FAIL: " << message << '\n'; ok = false; }
    };
    for (int result : {S_OK, S_FALSE}) {
        IAMStreamSelect source{{{2, AMSTREAMSELECTINFO_ENABLED, L"first"}, {2, 0, L"second"}}};
        source.refuseEnable = true;
        source.enableResult = result;
        DVS dvs{{L"External", L"Splitter"}, 0, false};
        CMainFrame f;
        f.m_pMainSourceFilter.p = &source;
        f.m_pDVS = &dvs;
        currentFrame = &f;
        settings.fDisableInternalSubtitles = false;
        settings.fEnableSubtitles = true;
        check(CanopyBridge::select_sub(2) == 0,
              result == S_OK ? "DVS rejects S_OK unchanged splitter" : "DVS rejects S_FALSE unchanged splitter");
        check(dvs.current == 0 && !dvs.hidden && (source.rows[0].flags & AMSTREAMSELECTINFO_ENABLED),
              "DVS refusal preserves prior language, visibility and splitter selection");

        ISubStream embedded{{L"embedded"}};
        f.m_pDVS = nullptr;
        f.m_pSubStreams = {&embedded};
        f.m_iSubtitleSel = f.m_nSelSub2 = 0;
        f.m_pCurrentSubStream = &embedded;
        check(CanopyBridge::select_sub(1) == 0,
              result == S_OK ? "built-in rejects S_OK unchanged splitter" : "built-in rejects S_FALSE unchanged splitter");
        check(settings.fEnableSubtitles && f.m_iSubtitleSel == 0 && f.m_nSelSub2 == 0 &&
              f.m_pCurrentSubStream == &embedded && (source.rows[0].flags & AMSTREAMSELECTINFO_ENABLED),
              "built-in refusal preserves prior renderer and splitter selection");
    }
    DVS dvs{{L"External", L"Splitter"}, 1, false};
    dvs.refuseHide = true;
    CMainFrame f;
    f.m_pDVS = &dvs;
    currentFrame = &f;
    check(CanopyBridge::sub_off() == 0 && !dvs.hidden && dvs.current == 1,
          "off rejects silent DVS hide refusal and preserves state");
    check(!CanopyBridge::load_dvs_subtitle(&f, L"new.srt") && f.canopyDvsSubtitlePath.empty(),
          "explicit DVS load rejects silent hide refusal and does not assign origin");
    check(dvs.current == 1 && !dvs.hidden,
          "failed explicit DVS load restores prior selection and visibility when available");
    currentFrame = nullptr;
    require(ok, "silent-refusal regressions");
}
static void testSubtitleCycling() {
    settings.fDisableInternalSubtitles = false;
    settings.fEnableSubtitles = true;
    IAMStreamSelect source{{{0, 0, L"video"}, {2, AMSTREAMSELECTINFO_ENABLED, L"Embedded A"},
                            {1, 0, L"audio"}, {2, 0, L"Embedded B"}}};
    DVS dvs{{L"External DVS", L"Splitter"}, 0, false};
    CMainFrame f;
    f.m_pMainSourceFilter.p = &source;
    f.m_pDVS = &dvs;
    currentFrame = &f;
    CString name;
    auto cycle = [&](bool forward, int result, const wchar_t* expected, const char* message) {
        name = L"untouched";
        const int actual = CanopyBridge::cycle_subtitle(&f, forward, name);
        require(actual == result && name == (result == 1 ? expected : L"untouched"), message);
    };
    dvs.hidden = true;
    cycle(true, 0, L"", "hidden DVS does not cycle");
    require(dvs.hidden && dvs.current == 0 && source.lastEnabled == -1,
            "hidden DVS keeps language and splitter selection");
    dvs.hidden = false;
    source.refuseEnable = true;
    source.rows[1].flags = 0;
    source.rows[3].flags = AMSTREAMSELECTINFO_ENABLED;
    cycle(true, -1, L"", "DVS refuses a splitter change without announcing the requested track");
    require(dvs.current == 0 && !dvs.hidden, "DVS failure restores the external language");
    source.refuseEnable = false;
    cycle(true, 1, L"Embedded A", "DVS external to first splitter");
    cycle(true, 1, L"Embedded B", "DVS first to second splitter");
    cycle(true, 1, L"External DVS", "DVS forward wraps to external");
    cycle(false, 1, L"Embedded B", "DVS backward wraps to last splitter");
    cycle(false, 1, L"Embedded A", "DVS backward follows splitter order");
    cycle(false, 1, L"External DVS", "DVS backward returns to external");
    const std::vector<CString> dvsLabels{L"External DVS", L"Embedded A", L"Embedded B"};
    for (bool forward : {true, false}) {
        dvs.current = 1;
        source.rows[1].flags = source.rows[3].flags = 0;
        const int native = f.nativeDvsCycle(forward ? 0 : 1);
        require(native >= 0 && native < static_cast<int>(dvsLabels.size()), "native DVS absent-pin ordinal");
        cycle(forward, 1, dvsLabels[native].c_str(), "DVS absent-pin cycle matches MPC-BE");
    }
    dvs.current = 0;
    dvs.names = {L"External DVS"};
    source.rows.clear();
    cycle(true, 1, L"External DVS", "single DVS language remains selectable");
    source.rows = {{0, 0, L"video"}, {2, AMSTREAMSELECTINFO_ENABLED, L"Embedded A"},
                   {1, 0, L"audio"}, {2, 0, L"Embedded B"}};
    dvs.names = {L"External DVS", L"Splitter"};
    dvs.current = 0;
    source.onEnable = [&](DWORD i) { if (i == 1) throw std::runtime_error("reconnect"); };
    try { CanopyBridge::cycle_subtitle(&f, true, name); require(false, "DVS exception propagates"); }
    catch (const std::runtime_error&) {}
    require(dvs.current == 0 && !dvs.hidden && (source.rows[1].flags & AMSTREAMSELECTINFO_ENABLED),
            "DVS exception restores language and splitter");
    source.onEnable = nullptr;
    f.mode = PM_CAPTURE;
    cycle(true, 0, L"", "capture does not use file subtitle cycling");
    f.mode = PM_FILE;

    f.m_pDVS = nullptr;
    ISubStream embedded{{L"splitter provider"}}, external{{L"Local A", L"Local B"}};
    f.m_pSubStreams = {&embedded, &external};
    f.m_iSubtitleSel = f.m_nSelSub2 = 0;
    f.m_pCurrentSubStream = &embedded;
    source.rows[1].flags = AMSTREAMSELECTINFO_ENABLED;
    source.rows[3].flags = 0;
    const std::vector<CString> labels{L"Embedded A", L"Embedded B", L"Local A", L"Local B"};
    for (bool forward : {true, false}) {
        for (size_t i = 0; i < labels.size(); ++i) {
            int native = f.nativeCycle(forward ? 0 : 1);
            require(native >= 0 && native < static_cast<int>(labels.size()), "native mixed ordinal");
            cycle(forward, 1, labels[native].c_str(), "shortcut matches MPC-BE mixed stream order");
            require(f.GetSubtitleTrackIdx() == native, "native shortcut and actual selected index agree");
        }
    }
    f.updates = 0;
    source.rows[3].flags = 0;
    cycle(true, 1, L"Embedded B", "built-in splitter advances by displayed ordinal");
    require(f.updates == 0, "changing pins on the same provider preserves manual placement");
    cycle(true, 1, L"Local A", "built-in splitter advances to local provider");
    cycle(true, 1, L"Local B", "built-in local advances within provider");
    source.refuseEnable = true;
    cycle(true, -1, L"", "silent splitter refusal while leaving a sidecar");
    require(f.m_iSubtitleSel == 2 && f.m_nSelSub2 == 2 &&
            f.m_pCurrentSubStream == &external && external.current == 1,
            "failed sidecar to splitter cycle restores the original local language");
    source.refuseEnable = false;
    ISubStream replacement{{L"new input"}};
    bool attachedBeforeEnable = false;
    source.onEnable = [&](DWORD) {
        attachedBeforeEnable = f.m_pCurrentSubStream == &embedded;
        f.m_pSubStreams.front() = &replacement;
    };
    cycle(true, 1, L"Embedded A", "built-in forward wraps from local to splitter");
    require(attachedBeforeEnable && f.m_pCurrentSubStream == &replacement,
            "the embedded input is connected before Enable and replaced after reconnect");
    source.onEnable = nullptr;
    f.m_pSubStreams.front() = &embedded;
    f.m_pCurrentSubStream = &embedded;
    settings.m_VRSettings.SubpicSets.ShiftPos = {12, -8};
    settings.m_VRSettings.SubpicSets.iPosRelative = 2;
    source.onEnable = [&](DWORD) { f.m_pSubStreams.front() = &replacement; };
    cycle(true, 1, L"Embedded B", "embedded reconnect replaces the input");
    require(settings.m_VRSettings.SubpicSets.ShiftPos.x == 12 && settings.m_VRSettings.SubpicSets.ShiftPos.y == -8 &&
            settings.m_VRSettings.SubpicSets.iPosRelative == 2,
            "embedded reconnect retains manual placement");
    source.onEnable = nullptr;
    f.m_pSubStreams.front() = &embedded;
    f.m_pCurrentSubStream = &embedded;
    source.rows[1].flags = AMSTREAMSELECTINFO_ENABLED;
    source.rows[3].flags = 0;
    cycle(false, 1, L"Local B", "built-in backward wraps to local provider");
    cycle(false, 1, L"Local A", "built-in backward follows local order");
    cycle(false, 1, L"Embedded B", "built-in local returns to splitter");
    cycle(true, 1, L"Local A", "move to sidecar before removed input test");
    source.rows[1].flags = AMSTREAMSELECTINFO_ENABLED;
    source.rows[3].flags = 0;
    source.onEnable = [&](DWORD i) {
        if (i == 3) f.m_pSubStreams = {&external};
        else f.m_pSubStreams = {&embedded, &external};
    };
    cycle(false, -1, L"", "removed embedded input is not mistaken for sidecar");
    require(f.m_iSubtitleSel == 1 && f.m_nSelSub2 == 1 && f.m_pCurrentSubStream == &external &&
            (source.rows[1].flags & AMSTREAMSELECTINFO_ENABLED),
            "removed input restores the sidecar and previous splitter");
    source.onEnable = nullptr;
    cycle(false, 1, L"Embedded B", "return to splitter after removal");
    bool throwUpdate = true;
    f.onUpdate = [&] { if (throwUpdate) { throwUpdate = false; throw std::runtime_error("renderer update"); } };
    try { CanopyBridge::cycle_subtitle(&f, true, name); require(false, "renderer exception propagates"); }
    catch (const std::runtime_error&) {}
    require(f.m_iSubtitleSel == 0 && f.m_nSelSub2 == 0 && f.m_pCurrentSubStream == &embedded,
            "renderer exception restores prior provider and selection");
    f.onUpdate = nullptr;
    for (bool forward : {true, false}) {
        source.rows[1].flags = source.rows[3].flags = 0;
        f.m_iSubtitleSel = f.m_nSelSub2 = 0;
        f.m_pCurrentSubStream = &embedded;
        const int native = f.nativeCycle(forward ? 0 : 1);
        require(native >= 0 && native < static_cast<int>(labels.size()), "native absent-pin ordinal");
        cycle(forward, 1, labels[native].c_str(), "built-in absent-pin cycle matches MPC-BE");
    }
    cycle(false, 1, L"Embedded B", "return to splitter after absent pin test");
    external.refuse = true;
    external.current = 1;
    cycle(true, -1, L"", "renderer refusal is reported");
    require(f.m_iSubtitleSel == 0 && f.m_nSelSub2 == 0 && f.m_pCurrentSubStream == &embedded &&
            settings.fEnableSubtitles && (source.rows[3].flags & AMSTREAMSELECTINFO_ENABLED),
            "renderer refusal preserves previous selection");
    external.refuse = false;
    settings.fEnableSubtitles = false;
    cycle(true, 0, L"", "disabled internal subtitles do not cycle");
    require(!settings.fEnableSubtitles && f.m_iSubtitleSel == 0,
            "disabled internal subtitles stay off");
    settings.fEnableSubtitles = true;
    f.m_pSubStreams.clear();
    source.rows[1].flags = AMSTREAMSELECTINFO_ENABLED;
    source.rows[3].flags = 0;
    f.m_pCurrentSubStream = nullptr;
    cycle(true, -1, L"", "missing splitter provider is reported");
    require(source.rows[1].flags & AMSTREAMSELECTINFO_ENABLED,
            "missing provider keeps the prior splitter selection");
    f.m_pCAP = nullptr;
    cycle(true, 1, L"Embedded B", "splitter can still cycle without an internal presenter");
    f.m_pCAP = reinterpret_cast<void*>(1);
    source.rows.erase(source.rows.begin() + 3);
    f.m_pSubStreams = {&embedded};
    cycle(true, 0, L"", "single subtitle does not cycle");
    currentFrame = nullptr;
}
int main() {
    testMatroskaOrigins();
    IAMStreamSelect source{{{0, 0, L"video"}, {2, 0, L"English"}, {2, 1, L"French"}, {2, 0, L"Arabic"}}};
    ISubStream embedded{{L"embedded provider"}}, external{{L"External English", L"External French"}};
    CMainFrame f;
    f.m_pMainSourceFilter.p = &source;
    f.m_pSubStreams = {&embedded, &external};
    currentFrame = &f;
    f.canopySubtitlePaths[&external] = L"external.srt";
    for (int current : {0, 1, 2}) {
        f.m_iSubtitleSel = current;
        source.infoCalls = 0;
        std::vector<CanopyBridge::Track> tracks;
        require(CanopyBridge::subtitles(&f, tracks), "file collection");
        require(source.infoCalls == 4, "one Info call per source row");
        require(tracks.size() == 5 && tracks[0].name == L"English" && tracks[1].name == L"French" &&
                tracks[2].name == L"Arabic" && tracks[3].name == L"External English" &&
                tracks[4].name == L"External French", "track order and names");
        require(!tracks[0].external && tracks[0].path.empty() && tracks[3].external && tracks[4].external,
                "external classification");
        require(tracks[3].path == L"external.srt" && tracks[4].path == L"external.srt",
                "multi-stream provider retains a path for each track");
        selectedMatchesGetter(f, tracks);
    }
    ISubStream otherFile{{L"External English", L"Other language"}};
    f.m_pSubStreams.push_back(&otherFile);
    f.canopySubtitlePaths[&otherFile] = L"different.mks";
    std::vector<CanopyBridge::Track> origins;
    require(CanopyBridge::subtitles(&f, origins) && origins.size() == 7, "provenance snapshot");
    require(origins[3].name == origins[5].name && origins[3].path == L"external.srt" &&
            origins[5].path == L"different.mks" && origins[6].path == L"different.mks",
            "identically named tracks retain distinct file paths");
    selectedMatchesGetter(f, origins);
    f.m_pSubStreams.pop_back();
    source.rows.push_back({2, 0, L"Haali sentinel"});
    f.m_pMainSourceFilter.clsid = CLSID_HaaliSplitter;
    f.m_iSubtitleSel = 0;
    source.infoCalls = 0;
    std::vector<CanopyBridge::Track> haali;
    require(CanopyBridge::subtitles(&f, haali) && haali.size() == 5 && source.infoCalls == 4,
            "Haali last source row excluded");
    selectedMatchesGetter(f, haali);
    f.m_pMainSourceFilter.clsid = 0;
    source.rows.pop_back();
    IAMStreamSelect many;
    for (int i = 0; i < 4000; ++i) many.rows.push_back({2, i == 2345 ? 1UL : 0UL, L"embedded"});
    f.m_pMainSourceFilter.p = &many;
    std::vector<CanopyBridge::Track> large;
    require(CanopyBridge::subtitles(&f, large) && large.size() == 4002 &&
            large[2345].selected && many.infoCalls == 4000, "large list uses one source scan");
    selectedMatchesGetter(f, large);
    f.m_pMainSourceFilter.p = &source;
    f.mode = PM_CAPTURE;
    f.m_iSubtitleSel = 0;
    std::vector<CanopyBridge::Track> captureEmbedded;
    require(CanopyBridge::subtitles(&f, captureEmbedded) && captureEmbedded[1].selected,
            "capture embedded selection follows source flags");
    f.m_iSubtitleSel = 2;
    std::vector<CanopyBridge::Track> captureExternal;
    require(CanopyBridge::subtitles(&f, captureExternal) && captureExternal[4].selected,
            "capture external selection follows provider ordinal");
    f.mode = PM_FILE;
    settings.fEnableSubtitles = false;
    std::vector<CanopyBridge::Track> off;
    require(CanopyBridge::subtitles(&f, off), "off collection");
    selectedMatchesGetter(f, off);
    settings.fEnableSubtitles = true;
    f.m_iSubtitleSel = -1;
    std::vector<CanopyBridge::Track> negative;
    require(CanopyBridge::subtitles(&f, negative), "disabled selection collection");
    selectedMatchesGetter(f, negative);
    settings.fDisableInternalSubtitles = true;
    f.m_pSubStreams = {&external};
    f.m_iSubtitleSel = 1;
    source.infoCalls = 0;
    std::vector<CanopyBridge::Track> disabled;
    require(CanopyBridge::subtitles(&f, disabled) && disabled.size() == 2, "disabled internal tracks");
    require(source.infoCalls == 0 && disabled[1].selected, "disabled selection and no splitter scan");
    selectedMatchesGetter(f, disabled);
    f.mode = PM_CAPTURE;
    std::vector<CanopyBridge::Track> capture;
    require(CanopyBridge::subtitles(&f, capture) && capture[1].selected, "capture selection");
    settings.iDefaultCaptureDevice = 0;
    std::vector<CanopyBridge::Track> unsupported;
    require(!CanopyBridge::subtitles(&f, unsupported), "unsupported capture");
    settings.iDefaultCaptureDevice = 1;
    settings.fDisableInternalSubtitles = false;
    f.mode = PM_FILE;
    DVS dvs{{L"External DVS", L"Splitter"}, 1, false};
    f.m_pDVS = &dvs;
    source.infoCalls = 0;
    std::vector<CanopyBridge::Track> dvsTracks;
    require(CanopyBridge::subtitles(&f, dvsTracks) && dvsTracks.size() == 4, "DVS collection");
    require(source.infoCalls == 4 && dvsTracks[0].external && dvsTracks[0].name == L"External DVS" &&
            dvsTracks[0].path.empty() && dvsTracks[2].selected && !dvsTracks[0].selected,
            "DVS embedded selection, unknown origin and bounded scan");
    require(CanopyBridge::load_dvs_subtitle(&f, L"explicit.srt"), "DVS explicit load succeeds");
    std::vector<CanopyBridge::Track> knownOrigin;
    require(CanopyBridge::subtitles(&f, knownOrigin) && knownOrigin[0].path == L"explicit.srt" &&
            knownOrigin[0].selected && knownOrigin[1].path.empty(), "single external DVS origin");
    dvs.failLoad = true;
    require(!CanopyBridge::load_dvs_subtitle(&f, L"missing.srt") && f.canopyDvsSubtitlePath.empty(),
            "failed DVS load clears previous origin");
    dvs.failLoad = false;
    require(CanopyBridge::load_dvs_subtitle(&f, L"explicit.srt"), "DVS replacement succeeds");
    dvs.names.insert(dvs.names.begin() + 1, L"Another external");
    std::vector<CanopyBridge::Track> ambiguous;
    require(CanopyBridge::subtitles(&f, ambiguous) && ambiguous[0].path.empty() && ambiguous[1].path.empty(),
            "multiple DVS languages have no inferred origin");
    require(f.canopyDvsSubtitlePath.empty(), "ambiguous DVS state clears stored origin");
    dvs.names.erase(dvs.names.begin() + 1);
    require(CanopyBridge::load_dvs_subtitle(&f, L"explicit.srt"), "DVS origin set before graph teardown");
    f.canopyDvsSubtitlePath.clear(); // graph teardown clears the tracked origin
    std::vector<CanopyBridge::Track> nextGraph;
    require(CanopyBridge::subtitles(&f, nextGraph) && nextGraph[0].path.empty(), "new graph has no previous origin");
    IAMStreamSelect empty;
    f.m_pMainSourceFilter.p = &empty;
    dvs.current = 1;
    std::vector<CanopyBridge::Track> dvsOnly;
    require(CanopyBridge::subtitles(&f, dvsOnly) && dvsOnly.size() == 2 &&
            dvsOnly[1].selected && dvsOnly[1].external, "DVS without embedded splitter");
    f.m_pMainSourceFilter.p = &source;
    dvs.current = 1;
    dvs.hidden = true;
    std::vector<CanopyBridge::Track> dvsOff;
    require(CanopyBridge::subtitles(&f, dvsOff), "DVS hidden collection");
    for (const auto& track : dvsOff) require(!track.selected, "DVS hidden selection");
    dvs.hidden = false;
    dvs.current = 0;
    f.mode = PM_CAPTURE;
    std::vector<CanopyBridge::Track> dvsCapture;
    require(CanopyBridge::subtitles(&f, dvsCapture) && dvsCapture[0].selected, "DVS capture selection");
    // Present splitters that cannot report their state must fail collection;
    // callers discard the partial vector instead of publishing mismatched IDs.
    f.mode = PM_FILE;
    f.m_iSubtitleSel = 0;
    f.m_pDVS = nullptr;
    f.m_pSubStreams = {&embedded, &external};
    source.failInfo = 1; // before the selected French row
    require(f.GetSubtitleTrackIdx() == -1, "native getter fails before selected row");
    std::vector<CanopyBridge::Track> isrInfoError;
    require(!CanopyBridge::subtitles(&f, isrInfoError), "ISR splitter Info failure");
    source.failInfo = -1;
    source.failCount = true;
    std::vector<CanopyBridge::Track> isrCountError;
    require(!CanopyBridge::subtitles(&f, isrCountError), "ISR splitter Count failure");
    settings.fDisableInternalSubtitles = true;
    f.m_pSubStreams = {&external};
    std::vector<CanopyBridge::Track> disabledFailure;
    require(CanopyBridge::subtitles(&f, disabledFailure) && disabledFailure.size() == 2,
            "disabled internal does not consult failed splitter");
    settings.fDisableInternalSubtitles = false;
    f.m_pDVS = &dvs;
    std::vector<CanopyBridge::Track> dvsCountError;
    require(!CanopyBridge::subtitles(&f, dvsCountError), "DVS splitter Count failure");
    source.failCount = false;
    source.failInfo = 1;
    std::vector<CanopyBridge::Track> dvsInfoError;
    require(!CanopyBridge::subtitles(&f, dvsInfoError), "DVS splitter Info failure");
    source.failInfo = -1;
    f.mode = PM_OTHER;
    std::vector<CanopyBridge::Track> other;
    require(!CanopyBridge::subtitles(&f, other), "unsupported mode");
    require(mpc_load_subtitle(13, L"file.srt", nullptr, nullptr) == 7, "load wrapper returns success");
    loadMode = 1;
    require(mpc_load_subtitle(13, L"file.srt", nullptr, nullptr) == 0, "load wrapper catches standard exception");
    loadMode = 2;
    require(mpc_load_subtitle(13, L"file.srt", nullptr, nullptr) == 0 && deletedExceptions == 1,
            "load wrapper deletes MFC exception");
    testSelection();
    testSplitterRollback();
    testSilentRefusals();
    testSubtitleCycling();
    std::cout << "Verified file and capture subtitle mappings, DVS and DVD selection, error handling and retries.\n";
}
