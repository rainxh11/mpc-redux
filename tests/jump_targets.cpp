#include <algorithm>
#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <iostream>
#include <string>
#include <vector>
using DWORD = unsigned long; using ULONG = unsigned long; using UINT = unsigned int;
using LPCWSTR = const wchar_t*; using REFERENCE_TIME = long long;
constexpr int PM_FILE = 1, PM_DVD = 2, PM_CAPTURE = 3;
constexpr int ID_NAVIGATE_CHAP_SUBITEM_START = 4400, ID_NAVIGATE_CHAP_SUBITEM_END = 4699;
constexpr int IDS_AG_TITLE = 1, IDS_AG_CHAPTER = 2;
constexpr int UOP_FLAG_Play_Title = 1, UOP_FLAG_Play_Chapter = 2;
#define FAILED(x) ((x) < 0)
struct CString : std::wstring {
    using std::wstring::wstring;
    CString() = default;
    CString(const std::wstring& s) : std::wstring(s) {}
    const wchar_t* GetString() const { return c_str(); }
    bool IsEmpty() const { return empty(); }
    void Replace(wchar_t a, wchar_t b) { std::replace(begin(), end(), a, b); }
    void Format(const wchar_t* format, ...) {
        wchar_t buffer[256]; va_list args; va_start(args, format);
        vswprintf(buffer, 256, format, args); va_end(args); assign(buffer);
    }
};
CString operator+(const wchar_t* a, const CString& b) { return CString(std::wstring(a) + b); }
CString operator+(const CString& a, const wchar_t* b) { return CString(static_cast<const std::wstring&>(a) + b); }
struct CComBSTR { CString value; operator CString() const { return value; } };
const wchar_t* ResStr(int id) { return id == IDS_AG_TITLE ? L"Title %u" : L"Chapter %u"; }
CString ReftimeToString2(REFERENCE_TIME t) { return CString(std::to_wstring(t / 10000)); }
CString GetFileName(const CString& s) { return s; }
template<class T> struct Ptr { T* p = nullptr; operator bool() const { return p != nullptr; } T* operator->() const { return p; } };
struct IBDATuner {};
struct Graph { IBDATuner* tuner = nullptr; };
template<class T> struct CComQIPtr { T* p; CComQIPtr(Graph* graph) : p(graph ? graph->tuner : nullptr) {} operator bool() const { return p != nullptr; } };
struct DVD_PLAYBACK_LOCATION2 { ULONG TitleNum = 0, ChapterNum = 0; };
using DVD_DISC_SIDE = int;
struct DVDInfo {
    ULONG titles = 2, title = 1, chapter = 1, chapters = 3, uops = 0;
    int GetDVDVolumeInfo(ULONG*, ULONG*, DVD_DISC_SIDE*, ULONG* t) { *t = titles; return 0; }
    int GetCurrentLocation(DVD_PLAYBACK_LOCATION2* p) { p->TitleNum = title; p->ChapterNum = chapter; return 0; }
    int GetNumberOfChapters(ULONG, ULONG* n) { *n = chapters; return 0; }
    int GetCurrentUOPS(ULONG* n) { *n = uops; return 0; }
};
struct Bag {
    std::vector<std::pair<REFERENCE_TIME, CString>> items;
    DWORD current = 0;
    int reads = 0;
    ULONG ChapGetCount() { return static_cast<ULONG>(items.size()); }
    DWORD ChapLookup(REFERENCE_TIME*, void*) { return current; }
    int ChapGet(ULONG i, REFERENCE_TIME* time, CComBSTR* name) { ++reads; *time = items[i].first; name->value = items[i].second; return 0; }
};
struct PlaylistItem { CString m_strFileName; REFERENCE_TIME Duration() const { return 120000; } };
struct Ytdlp {
    std::vector<std::pair<CString, CString>> formats;
    size_t GetFormatsCount() { return formats.size(); }
    LPCWSTR GetFormatDesc(UINT i, UINT&) { return i < formats.size() ? formats[i].first.c_str() : nullptr; }
    LPCWSTR GetMainStreamUrl(UINT i) { return i < formats.size() ? formats[i].second.c_str() : nullptr; }
};
struct Channel { int pref; CString name; int GetPrefNumber() const { return pref; } CString GetName() const { return name; } };
struct Settings { int iDefaultCaptureDevice = 1, nDVBLastChannel = 0; std::vector<Channel> m_DVBChannels; } settings;
Settings& AfxGetAppSettings() { return settings; }
struct CMainFrame {
    int mode = PM_FILE, lastCommand = -1;
    struct { CString RenderedPath; } m_PlaybackInfo;
    Ptr<Graph> m_pGB; Ptr<int> m_pMainSourceFilter; Ptr<Bag> m_pCB; Ptr<DVDInfo> m_pDVDI; Ptr<int> m_pDVDC, m_pMS;
    std::vector<PlaylistItem> m_BDPlaylists; Ytdlp m_YtDlp;
    int GetPlaybackMode() { return mode; }
    REFERENCE_TIME GetPos() { return 0; }
    void OnNavigateChapters(UINT command) { lastCommand = command; }
};
CMainFrame* active = nullptr;
struct CanopyBridge {
    static CMainFrame* frame() { return active; }
    static bool loaded(CMainFrame* f) { return f != nullptr; }
#include "native/jump_targets.inc"
};
using Target = CanopyBridge::JumpTarget;
void visit(void* context, int32_t kind, uint32_t id, const wchar_t* name, int64_t ms, int32_t selected, int32_t enabled) {
    static_cast<std::vector<Target>*>(context)->push_back({kind, id, name, ms, !!selected, !!enabled});
}
void require(bool condition, const char* text) { if (!condition) { std::cerr << "FAIL " << text << '\n'; std::exit(1); } }
int main() {
    int source = 0, seeking = 0, dvdControl = 0;
    Graph graph; Bag bag{{{0, L"Start"}, {20000, L"End"}}};
    CMainFrame f; active = &f; f.m_pGB.p = &graph; f.m_pMainSourceFilter.p = &source; f.m_pMS.p = &seeking; f.m_pCB.p = &bag;
    f.m_PlaybackInfo.RenderedPath = L"bd-one";
    f.m_BDPlaylists = {{L"bd-one"}, {L"bd-two"}};
    f.m_YtDlp.formats = {{L"low", L"low-url"}, {L"high", L"high-url"}};
    std::vector<Target> rows;
    require(CanopyBridge::jump_targets(&rows, visit), "file snapshot");
    require(rows.size() == 4 && rows[0].kind == 1 && rows[0].name == L"bd-one" && rows[0].ms == 12 &&
            rows[2].kind == 3 && rows[2].id == 4, "BD names, durations and handler offsets");
    require(CanopyBridge::jump_chapter() == 4, "first chapter after both prefixes");
    bag.current = 1;
    require(CanopyBridge::jump_chapter() == 5 && bag.reads == 2, "live chapter moves without re-reading names");
    bag.current = static_cast<DWORD>(-1);
    require(CanopyBridge::jump_chapter() == -1, "no current chapter");
    bag.current = 0;
    require(CanopyBridge::jump_select(1, 0) && f.lastCommand == -1, "selected BD cannot fall through");
    require(CanopyBridge::jump_select(3, 4) && f.lastCommand == 4404, "chapter command");
    f.m_PlaybackInfo.RenderedPath = L"changed";
    require(!CanopyBridge::jump_select(3, 4), "changed source rejected");
    f.m_BDPlaylists.clear(); f.m_PlaybackInfo.RenderedPath = L"low-url"; rows.clear();
    require(CanopyBridge::jump_targets(&rows, visit) && rows[0].kind == 2, "online snapshot");
    f.lastCommand = -1;
    require(CanopyBridge::jump_select(2, 0) && f.lastCommand == -1, "selected online cannot fall through");
    require(CanopyBridge::jump_select(2, 1) && f.lastCommand == 4401, "online command");
    f.m_YtDlp.formats[1].second = L"different-url";
    require(!CanopyBridge::jump_select(2, 1), "changed online URL rejected despite same label");
    f.m_YtDlp.formats[1].second = L"high-url";
    rows.clear();
    require(CanopyBridge::jump_targets(&rows, visit), "refreshed file snapshot");
    bag.items[1].first += 1;
    require(!CanopyBridge::jump_select(3, 3), "sub-millisecond chapter change rejected");
    DVDInfo dvd; f.mode = PM_DVD; f.m_pDVDI.p = &dvd; f.m_pDVDC.p = &dvdControl; rows.clear();
    require(CanopyBridge::jump_targets(&rows, visit) && rows.size() == 5 && rows[2].kind == 5 && rows[2].id == 2, "DVD offsets");
    dvd.title = 2;
    require(!CanopyBridge::jump_select(5, 2), "stale DVD title rejected");
    rows.clear(); dvd.uops = UOP_FLAG_Play_Chapter;
    require(CanopyBridge::jump_targets(&rows, visit) && !rows[2].enabled && !CanopyBridge::jump_select(5, 2), "DVD UOP rejected");
    IBDATuner tuner; graph.tuner = &tuner; f.mode = PM_CAPTURE; settings.m_DVBChannels = {{7, L"News"}, {11, L"Sports"}}; rows.clear();
    require(CanopyBridge::jump_targets(&rows, visit) && rows.size() == 2 && rows[1].id == 11, "DVB offsets");
    require(CanopyBridge::jump_select(6, 11) && f.lastCommand == 4411, "DVB command");
    settings.m_DVBChannels[1].name = L"Replaced";
    require(!CanopyBridge::jump_select(6, 11), "changed DVB target rejected");
    settings.m_DVBChannels.push_back({301, L"Beyond MFC command range"});
    rows.clear();
    require(CanopyBridge::jump_targets(&rows, visit) && rows.back().id == 301 &&
            CanopyBridge::jump_select(6, 301) && f.lastCommand == 4701, "direct dispatch beyond MFC command range");
    f.mode = PM_FILE; f.m_BDPlaylists.clear(); f.m_YtDlp.formats.clear();
    bag.items[0].second.clear(); rows.clear();
    require(CanopyBridge::jump_targets(&rows, visit) && rows[0].name.empty(), "empty chapter name preserved");
    CanopyBridge::jump_targets(nullptr, nullptr);
    require(CanopyBridge::jump_chapter() == -1 && !CanopyBridge::jump_select(3, 0), "closed menu drops its destinations");
    std::cout << "Jump target offsets, stale checks, UOPs and fallthrough guards passed.\n";
}
