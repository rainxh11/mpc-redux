#include <algorithm>
#include <cstdlib>
#include <cstdint>
#include <cwchar>
#include <iostream>
#include <map>
#include <string>
#include <stdexcept>
#include <vector>

using DWORD = unsigned long;
using WCHAR = wchar_t;
using CString = std::wstring;
using CLSID = int;
constexpr int PM_FILE = 1, PM_CAPTURE = 2, PM_OTHER = 3;
constexpr DWORD SUBTITLE_GROUP = 2, AMSTREAMSELECTINFO_ENABLED = 1, AMSTREAMSELECTINFO_EXCLUSIVE = 2;
constexpr CLSID CLSID_HaaliSplitter = 10, CLSID_HaaliSplitterAR = 11;
constexpr int S_OK = 0;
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
struct Settings { bool fDisableInternalSubtitles = false, fEnableSubtitles = true; int iDefaultCaptureDevice = 1; } settings;
static Settings& AfxGetAppSettings() { return settings; }
struct Row { DWORD group, flags; std::wstring name; };
struct IAMStreamSelect {
    std::vector<Row> rows;
    int infoCalls = 0, countCalls = 0;
    bool failCount = false;
    int failInfo = -1;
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
};
template<class T> struct CComQIPtr {
    T* p;
    CComQIPtr(T* v) : p(v) {}
    operator bool() const { return p != nullptr; }
    T* operator->() const { return p; }
};
struct Source { IAMStreamSelect* p = nullptr; CLSID clsid = 0; };
static CLSID GetCLSID(const Source& source) { return source.clsid; }
struct ISubStream {
    std::vector<std::wstring> names;
    int GetStreamCount() { return static_cast<int>(names.size()); }
    int GetStreamInfo(int i, WCHAR** name, void*) { *name = namecopy(names.at(i)); return 0; }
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
    int get_LanguageCount(int* n) { *n = static_cast<int>(names.size()); return 0; }
    int get_SelectedLanguage(int* n) { *n = current; return 0; }
    int get_HideSubtitles(bool* n) { *n = hidden; return 0; }
    int get_LanguageName(int i, WCHAR** name) { *name = namecopy(names.at(i)); return 0; }
    int put_FileName(wchar_t*) { return failLoad ? -1 : 0; }
    int put_SelectedLanguage(int n) { current = n; return 0; }
    int put_HideSubtitles(bool value) { hidden = value; return 0; }
};
struct CMainFrame {
    Source m_pMainSourceFilter;
    std::vector<ISubStream*> m_pSubStreams;
    std::map<ISubStream*, std::wstring> canopySubtitlePaths;
    std::wstring canopyDvsSubtitlePath;
    DVS* m_pDVS = nullptr;
    int m_iSubtitleSel = 0, mode = PM_FILE;
    bool ready = true;
    int GetPlaybackMode() { return mode; }
    int GetSubtitleTrackIdx();
};
#include "subtitle_getter_fixture.inc"
struct CanopyBridge {
    struct Track { CString name; bool external; bool selected; CString path; };
    static bool loaded(CMainFrame* f) { return f && f->ready; }
#include "subtitle_collector_fixture.inc"
    static int load_sub(const wchar_t*, const wchar_t*, const wchar_t*);
};
static int loadMode = 0, deletedExceptions = 0;
struct CException { void Delete() { ++deletedExceptions; delete this; } };
int CanopyBridge::load_sub(const wchar_t*, const wchar_t*, const wchar_t*) {
    if (loadMode == 1) throw std::runtime_error("filesystem error");
    if (loadMode == 2) throw new CException;
    return 7;
}
#include "subtitle_load_wrapper_fixture.inc"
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
int main() {
    testMatroskaOrigins();
    IAMStreamSelect source{{{0, 0, L"video"}, {2, 0, L"English"}, {2, 1, L"French"}, {2, 0, L"Arabic"}}};
    ISubStream embedded{{L"embedded provider"}}, external{{L"External English", L"External French"}};
    CMainFrame f;
    f.m_pMainSourceFilter.p = &source;
    f.m_pSubStreams = {&embedded, &external};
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
    require(mpc_load_subtitle(L"file.srt", nullptr, nullptr) == 7, "load wrapper returns success");
    loadMode = 1;
    require(mpc_load_subtitle(L"file.srt", nullptr, nullptr) == 0, "load wrapper catches standard exception");
    loadMode = 2;
    require(mpc_load_subtitle(L"file.srt", nullptr, nullptr) == 0 && deletedExceptions == 1,
            "load wrapper deletes MFC exception");
    std::cout << "Subtitle collection matches native file getter; file, disabled, capture and DVS cases passed.\n";
}
