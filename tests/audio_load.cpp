// scripts/check-audio-load.ps1 supplies the production loader, ABI and wrapper.
#define NOMINMAX
#include <Windows.h>
#include <atlbase.h>
#include <atlstr.h>
#include <dshow.h>
#include <shlwapi.h>
#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <functional>
#include <limits>
#include <source_location>
#include <vector>
#include "../native/audio_origin.h"
#include "audio_types.inc"

#define CHECK(test) do { if (!(test)) { \
    std::fprintf(stderr, "Audio load check failed at line %d: %s\n", __LINE__, #test); \
    std::exit(1); \
} } while (false)

constexpr auto video = L"C:\\Movie.mkv", dub = L"D:\\Dub.wav", commentary = L"E:\\Commentary.mka";
enum { PM_FILE, PM_DVD };
struct CException {
    inline static int deleted = 0;
    void Delete() { ++deleted; delete this; }
};

// Both interfaces are on the same object, as a stand-in for a graph with a
// discoverable switcher. The fixture owns the initial reference for each graph.
struct Graph : IGraphBuilderAudio, ICanopyAudioTracks, IBaseFilter {
    ULONG refs = 1;
    bool hasSources = true, hasSwitcher = true, updateSelection = true;
    HRESULT enableResult = S_OK, countResult = S_OK, readbackResult = S_OK, sourceResult = S_OK;
    DWORD selectedFlag = AMSTREAMSELECTINFO_ENABLED;
    long selected = 0;
    std::vector<CString> origins{video}, rendered;
    std::vector<long> requested;
    std::function<HRESULT(LPCWSTR)> render;
    std::function<void()> switching;
    STDMETHODIMP QueryInterface(REFIID id, void** out) override {
        *out = nullptr;
        if (id == __uuidof(IUnknown) || id == __uuidof(IGraphBuilderAudio)) {
            *out = static_cast<IGraphBuilderAudio*>(this);
        } else if (id == __uuidof(IBaseFilter)) {
            *out = static_cast<IBaseFilter*>(this);
        } else if (hasSwitcher && (id == __uuidof(IAMStreamSelect) ||
                   (hasSources && id == __uuidof(ICanopyAudioTracks)))) {
            *out = static_cast<ICanopyAudioTracks*>(this);
        } else return E_NOINTERFACE;
        AddRef();
        return S_OK;
    }
    STDMETHODIMP_(ULONG) AddRef() override { return ++refs; }
    STDMETHODIMP_(ULONG) Release() override { return --refs; }
    STDMETHODIMP RenderAudioFile(LPCWSTR path) override {
        rendered.emplace_back(path);
        if (render) return render(path);
        origins.emplace_back(path);
        return S_OK;
    }
    STDMETHODIMP Count(DWORD* count) override {
        *count = static_cast<DWORD>(origins.size());
        return countResult;
    }
    STDMETHODIMP Info(long i, AM_MEDIA_TYPE**, DWORD* flags, LCID*, DWORD*, WCHAR**, IUnknown**, IUnknown**) override {
        CHECK(i >= 0 && size_t(i) < origins.size());
        if (flags) *flags = selected == i ? selectedFlag : 0;
        return readbackResult;
    }
    STDMETHODIMP InfoWithSource(long i, AM_MEDIA_TYPE**, DWORD* flags, LCID*, DWORD*, WCHAR**, IUnknown**,
                                IUnknown**, WCHAR** origin) override {
        CHECK(hasSources && origin && i >= 0 && size_t(i) < origins.size());
        if (FAILED(sourceResult)) return sourceResult;
        if (flags && FAILED(Info(i, nullptr, flags, nullptr, nullptr, nullptr, nullptr, nullptr))) return readbackResult;
        return SHStrDupW(origins[i], origin);
    }
    STDMETHODIMP Enable(long i, DWORD flags) override {
        CHECK(i >= 0 && size_t(i) < origins.size() && flags == AMSTREAMSELECTENABLE_ENABLE);
        requested.push_back(i);
        if (switching) switching();
        if (SUCCEEDED(enableResult) && updateSelection) selected = i;
        return enableResult;
    }
    STDMETHODIMP GetClassID(CLSID*) override { return E_NOTIMPL; }
    STDMETHODIMP Stop() override { return E_NOTIMPL; }
    STDMETHODIMP Pause() override { return E_NOTIMPL; }
    STDMETHODIMP Run(REFERENCE_TIME) override { return E_NOTIMPL; }
    STDMETHODIMP GetState(DWORD, FILTER_STATE*) override { return E_NOTIMPL; }
    STDMETHODIMP SetSyncSource(IReferenceClock*) override { return E_NOTIMPL; }
    STDMETHODIMP GetSyncSource(IReferenceClock**) override { return E_NOTIMPL; }
    STDMETHODIMP EnumPins(IEnumPins**) override { return E_NOTIMPL; }
    STDMETHODIMP FindPin(LPCWSTR, IPin**) override { return E_NOTIMPL; }
    STDMETHODIMP QueryFilterInfo(FILTER_INFO*) override { return E_NOTIMPL; }
    STDMETHODIMP JoinFilterGraph(IFilterGraph*, LPCWSTR) override { return E_NOTIMPL; }
    STDMETHODIMP QueryVendorInfo(LPWSTR*) override { return E_NOTIMPL; }
};

struct File { bool valid = true; bool Valid() const { return valid; } };
struct Item {
    uint32_t m_id = 7;
    File m_fi;
    std::vector<CString> audio;
};
struct Playlist {
    Item* current = nullptr;
    Item* GetCur() { return current; }
    bool CheckAudioInCurrent(const CString& path) {
        return std::any_of(current->audio.begin(), current->audio.end(),
            [&](const CString& attached) { return !path.CompareNoCase(attached); });
    }
    void AddAudioToCurrent(const CString& path) { current->audio.push_back(path); }
};
struct CMainFrame {
    Playlist m_wndPlaylistBar;
    CComPtr<IUnknown> m_pGB;
    CComQIPtr<IBaseFilter> m_pSwitcherFilter;
    bool ready = true, m_bAudioOnly = false;
    int mode = PM_FILE, refreshes = 0;
    std::vector<CString> addons;
    int GetPlaybackMode() const { return mode; }
    IBaseFilter* FindSwitcherFilter() {
        auto graph = static_cast<Graph*>(static_cast<IGraphBuilderAudio*>(m_pGB.p));
        return graph && graph->hasSwitcher ? graph : nullptr;
    }
    void AddAudioPathsAddons(LPCWSTR path) { addons.emplace_back(path); }
    void SetToolBarAudioButton() { ++refreshes; }
};
struct CanopyBridge {
    inline static CMainFrame* player;
    static CMainFrame* frame() { return player; }
    static bool loaded(CMainFrame* f) { return f && f->ready; }
#include "audio_load.inc"
};
extern "C" {
#include "audio_wrapper.inc"
}

struct Fixture {
    Graph graph, replacement;
    Item item, next{8};
    CMainFrame frame;
    Fixture() {
        frame.m_pGB = static_cast<IGraphBuilderAudio*>(&graph);
        frame.m_wndPlaylistBar.current = &item;
        CanopyBridge::player = &frame;
    }
    void expect(std::initializer_list<LPCWSTR> paths, std::initializer_list<uint8_t> expected,
                std::source_location where = std::source_location::current()) {
        CHECK(paths.size() == expected.size());
        std::vector<uint8_t> results(paths.size(), 0xff);
        mpc_load_audio(item.m_id, paths.begin(), results.size(), results.data());
        for (size_t i = 0; i < results.size(); ++i) {
            if (results[i] != expected.begin()[i]) {
                std::fprintf(stderr, "Batch at line %u, file %zu returned %d, expected %d\n",
                    where.line(), i, results[i], expected.begin()[i]);
                std::exit(1);
            }
        }
    }
};

static void testBatch() {
    Fixture f;
    f.graph.render = [&](LPCWSTR path) {
        if (!wcscmp(path, L"bad.wav")) return E_FAIL;
        f.graph.origins.emplace_back(path);
        return S_OK;
    };
    f.expect({nullptr, L"", dub, L"bad.wav", L"d:\\DUB.wav", commentary},
             {MPC_AUDIO_FAILED, MPC_AUDIO_FAILED, MPC_AUDIO_SELECTED, MPC_AUDIO_FAILED,
              MPC_AUDIO_ALREADY_ATTACHED, MPC_AUDIO_SELECTED});
    CHECK((f.graph.rendered == std::vector<CString>{dub, L"bad.wav", commentary}));
    CHECK((f.item.audio == std::vector<CString>{dub, commentary}) && f.frame.addons == f.item.audio);
    CHECK((f.graph.requested == std::vector<long>{1, 2}) && f.frame.refreshes == 1);
    f.expect({dub}, {MPC_AUDIO_ALREADY_ATTACHED});
    CHECK(f.graph.rendered.size() == 3 && f.graph.requested.size() == 2 && f.graph.selected == 2);
}

static void testSelection() {
    Fixture multi;
    multi.graph.selectedFlag = AMSTREAMSELECTINFO_EXCLUSIVE;
    multi.graph.render = [&](LPCWSTR path) {
        multi.graph.origins.insert(multi.graph.origins.end(), {path, L"e:\\COMMENTARY.mka", video});
        return S_OK;
    };
    multi.expect({commentary}, {MPC_AUDIO_SELECTED});
    CHECK(multi.graph.selected == 2);

    auto notSelected = [](auto configure, bool attempted) {
        Fixture f;
        configure(f.graph);
        f.expect({dub}, {MPC_AUDIO_NOT_SELECTED});
        CHECK(f.item.audio == std::vector<CString>{dub} && f.frame.addons == f.item.audio);
        CHECK(f.graph.requested.size() == size_t(attempted));
    };
    notSelected([](Graph& g) { g.enableResult = E_ACCESSDENIED; }, true);
    notSelected([](Graph& g) { g.updateSelection = false; }, true);
    notSelected([](Graph& g) {
        g.switching = [&g] { g.origins.back() = L"replaced.wav"; };
    }, true);
    notSelected([](Graph& g) { g.readbackResult = E_FAIL; }, true);
    notSelected([](Graph& g) { g.sourceResult = E_FAIL; }, false);
    notSelected([](Graph& g) { g.countResult = E_FAIL; }, false);
    notSelected([](Graph& g) { g.hasSwitcher = false; }, false);

    Fixture unrelated;
    unrelated.graph.render = [&](LPCWSTR) { unrelated.graph.origins.emplace_back(video); return S_OK; };
    unrelated.expect({dub}, {MPC_AUDIO_NOT_SELECTED});
    CHECK(unrelated.graph.requested.empty());
    Fixture legacy;
    legacy.graph.hasSources = false;
    legacy.expect({dub}, {MPC_AUDIO_SELECTED});
    legacy.graph.render = [](LPCWSTR) { return S_OK; }; // No new row appeared.
    legacy.expect({commentary}, {MPC_AUDIO_NOT_SELECTED});
    CHECK(legacy.graph.requested == std::vector<long>{1});

    // Without a source path or a reliable old count, the last stream could
    // belong to the video even if a subsequent Count succeeds.
    Fixture unknown;
    unknown.graph.hasSources = false;
    unknown.graph.countResult = E_FAIL;
    unknown.graph.render = [&](LPCWSTR path) {
        unknown.graph.countResult = S_OK;
        unknown.graph.origins.emplace_back(path);
        return S_OK;
    };
    unknown.expect({dub}, {MPC_AUDIO_NOT_SELECTED});
    CHECK(unknown.graph.requested.empty());
}

static void testReentrancy() {
    Fixture render;
    render.graph.render = [&](LPCWSTR) {
        render.frame.m_wndPlaylistBar.current = &render.next;
        return S_OK;
    };
    render.expect({dub, commentary}, {MPC_AUDIO_STALE, MPC_AUDIO_STALE});
    CHECK(render.graph.rendered.size() == 1 && render.graph.requested.empty());
    CHECK(render.item.audio.empty() && render.next.audio.empty() && render.frame.addons.empty());
    CHECK(!render.frame.refreshes);

    Fixture enable;
    enable.graph.switching = [&] {
        enable.frame.m_pGB = static_cast<IGraphBuilderAudio*>(&enable.replacement);
        enable.frame.m_pSwitcherFilter = static_cast<IBaseFilter*>(&enable.replacement);
    };
    enable.expect({dub, commentary}, {MPC_AUDIO_STALE, MPC_AUDIO_STALE});
    CHECK(enable.graph.rendered.size() == 1 && enable.item.audio == std::vector<CString>{dub});
    CHECK(enable.replacement.rendered.empty() && enable.replacement.requested.empty());
    CHECK(enable.frame.m_pSwitcherFilter.p == static_cast<IBaseFilter*>(&enable.replacement));
    CHECK(!enable.frame.refreshes);

    Fixture later;
    later.graph.render = [&](LPCWSTR path) {
        if (later.graph.rendered.size() == 2) later.frame.m_wndPlaylistBar.current = &later.next;
        later.graph.origins.emplace_back(path);
        return S_OK;
    };
    later.expect({dub, commentary, L"third.wav"}, {MPC_AUDIO_STALE, MPC_AUDIO_STALE, MPC_AUDIO_STALE});
    CHECK(later.graph.rendered.size() == 2 && later.graph.requested == std::vector<long>{1});
    CHECK(later.item.audio == std::vector<CString>{dub} && later.next.audio.empty());
}

static void testWrapper() {
    Fixture f;
    const LPCWSTR files[] = {dub};
    uint8_t status = 0xff;
    mpc_load_audio(f.item.m_id, nullptr, 1, &status);
    CHECK(status == MPC_AUDIO_FAILED);
    mpc_load_audio(f.item.m_id, files, 1, nullptr);
    mpc_load_audio(f.next.m_id, files, 1, &status);
    CHECK(status == MPC_AUDIO_STALE && f.graph.rendered.empty());
    f.frame.m_bAudioOnly = true;
    f.expect({dub}, {MPC_AUDIO_FAILED});
    f.frame.m_bAudioOnly = false;
    f.frame.mode = PM_DVD;
    f.expect({dub}, {MPC_AUDIO_FAILED});
    f.frame.mode = PM_FILE;
    CHECK(f.graph.rendered.empty());
    f.graph.render = [](LPCWSTR) -> HRESULT { throw new CException; };
    f.expect({dub, commentary}, {MPC_AUDIO_FAILED, MPC_AUDIO_FAILED});
    CHECK(CException::deleted == 1);
    f.graph.render = [](LPCWSTR) -> HRESULT { throw std::bad_alloc(); };
    f.expect({dub}, {MPC_AUDIO_FAILED});
}

int main() {
    testBatch();
    testSelection();
    testReentrancy();
    testWrapper();
    std::puts("Audio load batches, source selection, selector failures and playback replacement passed.");
}
