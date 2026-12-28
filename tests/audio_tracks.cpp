// scripts/check-audio-tracks.ps1 extracts the production bridge and upstream handler.
#define NOMINMAX
#include <Windows.h>
#include <atlbase.h>
#include <atlstr.h>
#include <dshow.h>
#include <shlwapi.h>
#include <algorithm>
#include <cstdio>
#include <cstdlib>
#include <functional>
#include <limits>
#include <source_location>
#include <vector>
#include "../native/audio_origin.h"
#include "../native/bridge.h"
#include "../MPC-BE-1.9.3/src/apps/mplayerc/resource.h"

#define CHECK(test) do { if (!(test)) { \
    std::fprintf(stderr, "Audio track check failed at line %d: %s\n", __LINE__, #test); \
    std::exit(1); \
} } while (false)

enum { PM_FILE, PM_CAPTURE, PM_DVD, PM_OTHER };
struct Settings { int iDefaultCaptureDevice = 1; };
static Settings& AfxGetAppSettings() { static Settings s; return s; }

struct Selection {
    long stream = -1;
    DWORD flags = 0;
    bool operator==(const Selection&) const = default;
};
struct Switcher final : ICanopyAudioTracks {
    struct Row { LPCWSTR name; DWORD flags; LPCWSTR source = nullptr; };
    std::vector<Row> rows;
    ULONG refs = 1;
    int counts = 0, infos = 0, failInfo = -1;
    bool oversized = false, hasSources = false;
    int sourceInfos = 0;
    HRESULT countResult = S_OK, enableResult = S_OK;
    std::function<void()> firstInfo;
    Selection enabled;
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID id, void** object) override {
        *object = nullptr;
        if (id != __uuidof(IUnknown) && id != __uuidof(IAMStreamSelect) &&
            !(hasSources && id == __uuidof(ICanopyAudioTracks))) return E_NOINTERFACE;
        *object = this;
        AddRef();
        return S_OK;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return ++refs; }
    ULONG STDMETHODCALLTYPE Release() override { return --refs; }
    HRESULT STDMETHODCALLTYPE Count(DWORD* count) override {
        ++counts;
        *count = oversized ? ULONG_MAX : static_cast<DWORD>(rows.size());
        return countResult;
    }
    static void copyString(WCHAR** output, LPCWSTR text) {
        if (!output || !text) return;
        const auto bytes = (wcslen(text) + 1) * sizeof(WCHAR);
        *output = static_cast<WCHAR*>(CoTaskMemAlloc(bytes));
        CHECK(*output);
        memcpy(*output, text, bytes);
    }
    HRESULT STDMETHODCALLTYPE Info(long i, AM_MEDIA_TYPE**, DWORD* flags, LCID*, DWORD*,
                                   WCHAR** name, IUnknown**, IUnknown**) override {
        ++infos;
        CHECK(i >= 0 && size_t(i) < rows.size());
        if (i == failInfo) return E_FAIL;
        if (i == 0 && firstInfo) firstInfo();
        const auto& row = rows[i];
        if (flags) *flags = row.flags;
        copyString(name, row.name);
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE InfoWithSource(long i, AM_MEDIA_TYPE** type, DWORD* flags, LCID* locale,
        DWORD* group, WCHAR** name, IUnknown** object, IUnknown** unknown, WCHAR** source) override {
        CHECK(hasSources && source);
        ++sourceInfos;
        HRESULT hr = Info(i, type, flags, locale, group, name, object, unknown);
        if (SUCCEEDED(hr)) copyString(source, rows[i].source);
        return hr;
    }
    HRESULT STDMETHODCALLTYPE Enable(long i, DWORD flags) override {
        enabled = {i, flags};
        return enableResult;
    }
};

struct Navigator {
    Selection enabled;
    HRESULT infoResult = S_OK, selectResult = S_OK;
    ULONG total = 2;
    int counts = 0;
    HRESULT GetCurrentAudio(ULONG* count, ULONG* current) {
        ++counts;
        *count = total;
        *current = 1;
        return infoResult;
    }
    HRESULT SelectAudioStream(ULONG i, DWORD flags, IDvdCmd** cmd) {
        CHECK(!cmd);
        enabled = {static_cast<long>(i), flags};
        return selectResult;
    }
    HRESULT GetAudioLanguage(ULONG, LCID*) { return E_FAIL; }
    HRESULT GetAudioAttributes(ULONG, DVD_AudioAttributes*) { return E_FAIL; }
    HRESULT GetCurrentSubpicture(ULONG*, ULONG*, BOOL*) { CHECK(false); return E_FAIL; }
    HRESULT GetSubpictureLanguage(ULONG, LCID*) { CHECK(false); return E_FAIL; }
    HRESULT GetSubpictureAttributes(ULONG, DVD_SubpictureAttributes*) { CHECK(false); return E_FAIL; }
};

struct File {
    CString path;
    const CString& GetPath() const { return path; }
};
struct CPlaylistItem {
    File m_fi;
    std::vector<File> m_auds;
};
struct Playlist {
    CPlaylistItem* item = nullptr;
    CPlaylistItem* GetCur() { return item; }
};
struct CMainFrame {
    CComPtr<IUnknown> m_pSwitcherFilter;
    Navigator *m_pDVDI = nullptr, *m_pDVDC = nullptr;
    Playlist m_wndPlaylistBar;
    bool ready = true;
    int mode = PM_FILE;
    int GetPlaybackMode() const { return mode; }
    LPCWSTR GetDVDAudioFormatName(DVD_AudioAttributes&) const { return L""; }
    void OnNavigateAudio(UINT);
};
#include "upstream.inc"

struct CanopyBridge {
    inline static CMainFrame* player;
    static CMainFrame* frame() { return player; }
    static bool loaded(CMainFrame* f) { return f && f->ready; }
#include "audio.inc"
};

struct Track { CString name; bool selected, external; CString path; };
using Tracks = std::vector<Track>;
static void visit(void* context, int32_t id, LPCWSTR name, int32_t selected, int32_t external, LPCWSTR path) {
    auto& out = *static_cast<Tracks*>(context);
    CHECK(id == static_cast<int32_t>(out.size()) && name && path);
    out.push_back({name, !!selected, !!external, path});
}
static Tracks collect(bool success = true, std::source_location where = std::source_location::current()) {
    Tracks tracks;
    int status = CanopyBridge::collect_audio(&tracks, visit);
    if (status != int(success) || (!success && !tracks.empty())) {
        std::fprintf(stderr, "Collection at line %u returned %d with %zu tracks, expected status %d\n",
                     where.line(), status, tracks.size(), int(success));
        std::exit(1);
    }
    return tracks;
}

// Compare both possible destinations. A valid ordinal must reach exactly the
// same device, stream and mode as MPC-BE's native menu command.
static void compareSelection(CMainFrame& f, Switcher& ss, Navigator& dvd, int index, bool accepted) {
    ss.enabled = dvd.enabled = {};
    f.OnNavigateAudio(ID_AUDIO_SUBITEM_START + index);
    const auto expectedStream = ss.enabled, expectedDvd = dvd.enabled;
    CHECK((expectedStream.stream >= 0 || expectedDvd.stream >= 0) == accepted);
    ss.enabled = dvd.enabled = {};
    CHECK(CanopyBridge::select_audio(index) == int(accepted));
    CHECK(ss.enabled == expectedStream && dvd.enabled == expectedDvd);
}

static void checkSources(CMainFrame& f, Switcher& ss) {
    constexpr auto video = L"C:\\Film.mkv";
    constexpr auto wav = L"D:\\Dubs\\Voice.wav";
    constexpr auto multi = L"E:\\Dubs\\Commentary.mka";
    CPlaylistItem item{{video}, {{wav}, {multi}}};
    f.m_wndPlaylistBar.item = &item;
    ss.hasSources = true;
    ss.counts = ss.infos = 0;
    ss.rows = {{L"Audio", 0, wav}, {L"", 0, wav}, {wav, 0, wav}, {L"Voice.wav", 0, wav},
               {L"English (AAC)", 0, multi}, {L"Français (AC3)", AMSTREAMSELECTINFO_ENABLED, multi},
               {wav, 0, video}, {wav, 0, nullptr}};
    auto tracks = collect();
    CHECK(ss.counts == 1 && ss.infos == 8 && ss.sourceInfos == 8 && tracks.size() == 8);
    for (int i = 0; i < 4; ++i) {
        CHECK(tracks[i].external && tracks[i].path == wav && tracks[i].name == L"Voice.wav");
    }
    CHECK(tracks[4].external && tracks[4].path == multi && !tracks[4].selected);
    CHECK(tracks[5].external && tracks[5].path == multi && tracks[5].selected);
    CHECK(tracks[4].name == L"Commentary.mka · English (AAC)");
    CHECK(tracks[5].name == L"Commentary.mka · Français (AC3)");
    // A title matching a companion's full path is still embedded if it came from the film.
    CHECK(!tracks[6].external && tracks[6].path.IsEmpty() && tracks[6].name == wav);
    // If this particular pin supplies no source, fall back to a matching path in its name.
    CHECK(tracks[7].external && tracks[7].path == wav && tracks[7].name == L"Voice.wav");
    ss.failInfo = 5;
    collect(false);
    ss.failInfo = -1;
    ss.hasSources = false;
    f.m_wndPlaylistBar.item = nullptr;
}

int main() {
    Switcher ss;
    Navigator dvd;
    CMainFrame f;
    CanopyBridge::player = &f;
    f.m_pSwitcherFilter = &ss;
    f.m_pDVDI = f.m_pDVDC = &dvd;
    CPlaylistItem item{{L"C:\\Film.mkv"}, {{L"D:\\Audio\\French.flac"}, {L"E:\\French.flac"}}};
    f.m_wndPlaylistBar.item = &item;
    ss.rows = {{L"English (AAC)", 0}, {L"d:\\audio\\french.flac", AMSTREAMSELECTINFO_ENABLED},
               {L"E:\\French.flac", 0}, {L"French.flac", 0}, {nullptr, 0}};
    // A provider can pump messages and replace the playlist during Info.
    ss.firstInfo = [&] { item.m_auds.clear(); };
    auto tracks = collect();
    ss.firstInfo = {};
    CHECK(ss.counts == 1 && ss.infos == 5 && !ss.sourceInfos && tracks.size() == 5);
    CHECK(tracks[0].name == L"English (AAC)" && !tracks[0].external && tracks[0].path.IsEmpty());
    CHECK(tracks[1].selected && !tracks[0].selected && !tracks[2].selected);
    CHECK(tracks[1].external && tracks[1].name == L"French.flac" && tracks[1].path == L"D:\\Audio\\French.flac");
    CHECK(tracks[2].external && tracks[2].name == L"French.flac" && tracks[2].path == L"E:\\French.flac");
    CHECK(!tracks[3].external && tracks[3].name == L"French.flac" && tracks[3].path.IsEmpty());
    CHECK(!tracks[4].external && tracks[4].name.IsEmpty());
    compareSelection(f, ss, dvd, 2, true);
    ss.enabled = {};
    CHECK(!CanopyBridge::select_audio(-1) && !CanopyBridge::select_audio(5) && ss.enabled.stream == -1);
    ss.enableResult = E_FAIL;
    CHECK(!CanopyBridge::select_audio(3) && ss.enabled.stream == 3);
    ss.enableResult = S_OK;
    ss.failInfo = 3;
    collect(false);
    ss.failInfo = -1;
    ss.countResult = E_FAIL;
    collect(false);
    compareSelection(f, ss, dvd, 0, false);
    ss.countResult = S_OK;
    ss.oversized = true;
    collect(false);
    ss.oversized = false;

    ss.rows = {{L"C:\\Film.mkv", AMSTREAMSELECTINFO_EXCLUSIVE}};
    tracks = collect();
    CHECK(tracks.size() == 1 && tracks[0].selected && tracks[0].name == L"Film.mkv");
    CHECK(!tracks[0].external && tracks[0].path.IsEmpty());
    checkSources(f, ss);
    f.mode = PM_CAPTURE;
    ss.rows = {{L"English", 0}, {L"Arabic", AMSTREAMSELECTINFO_EXCLUSIVE}};
    ss.counts = ss.infos = 0;
    tracks = collect();
    CHECK(ss.counts == 1 && ss.infos == 2 && tracks.size() == 2);
    CHECK(!tracks[0].selected && tracks[1].selected && tracks[1].name == L"Arabic");
    compareSelection(f, ss, dvd, 1, true);
    AfxGetAppSettings().iDefaultCaptureDevice = 0;
    ss.counts = 0;
    collect(false);
    compareSelection(f, ss, dvd, 0, false);
    f.mode = PM_OTHER;
    collect(false);
    compareSelection(f, ss, dvd, 0, false);
    CHECK(ss.counts == 0);

    f.mode = PM_DVD;
    tracks = collect();
    CHECK(dvd.counts == 1 && tracks.size() == 2 && !tracks[0].selected && tracks[1].selected);
    CHECK(tracks[1].name == L"Track 2" && !tracks[1].external && tracks[1].path.IsEmpty());
    compareSelection(f, ss, dvd, 1, true);
    dvd.enabled = {};
    CHECK(!CanopyBridge::select_audio(-1) && !CanopyBridge::select_audio(2) && dvd.enabled.stream == -1);
    dvd.selectResult = E_FAIL;
    CHECK(!CanopyBridge::select_audio(0) && dvd.enabled.stream == 0);
    dvd.selectResult = S_OK;
    f.m_pDVDC = nullptr;
    CHECK(!CanopyBridge::select_audio(0));
    f.m_pDVDC = &dvd;
    dvd.infoResult = E_FAIL;
    collect(false);
    CHECK(!CanopyBridge::select_audio(0));
    dvd.infoResult = S_OK;
    dvd.total = 0;
    CHECK(collect().empty() && !CanopyBridge::select_audio(0));
    dvd.total = ULONG_MAX;
    collect(false);
    CHECK(!CanopyBridge::select_audio(0));
    f.m_pDVDI = nullptr;
    collect(false);
    CHECK(!CanopyBridge::select_audio(0));
    CHECK(ss.counts == 0);

    f.mode = PM_FILE;
    CHECK(!CanopyBridge::collect_audio(nullptr, nullptr));
    f.ready = false;
    collect(false);
    CHECK(!CanopyBridge::select_audio(0));
    f.ready = true;
    f.m_pSwitcherFilter.Release();
    collect(false);
    CHECK(!CanopyBridge::select_audio(0) && ss.refs == 1);
    std::puts("Audio track collection and selection passed for files, capture and DVD against OnNavigateAudio.");
}
