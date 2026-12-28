// Exercise the production explicit-load routine with graph changes during
// RenderSubFile or SetSubtitle. No filter registration or desktop is needed.
#include <windows.h>
#include <atlbase.h>
#include <atlstr.h>
#include <cassert>
#include <cstdint>
#include <cstdio>
#include <functional>
#include <map>
#include <vector>

struct Settings { bool fEnableSubtitles = false; } settings;
Settings& AfxGetAppSettings() { return settings; }
struct CExtraFileItem {
    CString path, title;
    CExtraFileItem(LPCWSTR path, LPCWSTR title) : path(path), title(title) {}
};
namespace Subtitle {
CString GuessSubtitleName(CString name, LPCWSTR) {
    return name.Mid(name.ReverseFind(L'\\') + 1);
}
}
struct ISubStream {};
struct Stream { ISubStream* p; };
struct Playlist {
    struct Item { uint32_t m_id = 1; } item;
    std::vector<int> m_pls{1};
    std::vector<CString> captions;
    Item* GetCur() { return &item; }
    void AddSubtitleToCurrent(LPCWSTR s) { captions.emplace_back(s); }
};
struct Frame {
    struct Graph { int p = 3; } m_pGB;
    Playlist m_wndPlaylistBar;
    std::vector<Stream> m_pSubStreams;
    std::map<ISubStream*, CString> canopySubtitlePaths;
    bool m_pDVS = false, ready = true;
    ISubStream stream, *selected = nullptr;
    CString name;
    bool fail = false;
    int loads = 0, folders = 0, refreshes = 0;
    std::function<void()> onRender, onSelect;
    bool LoadSubtitle(const CExtraFileItem& file, ISubStream** result, bool deferPlaylist) {
        ++loads;
        assert(deferPlaylist && file.path == L"new.mks");
        name = file.title;
        if (onRender) onRender();
        if (fail) return false;
        *result = &stream;
        return true;
    }
    void SetSubtitle(ISubStream* s) {
        selected = s;
        if (onSelect) onSelect();
    }
    void AddSubtitlePathsAddons(LPCWSTR) { ++folders; }
    void SetToolBarSubtitleButton() { ++refreshes; }
};
static Frame* active;
struct CanopyBridge {
    static bool loaded(Frame* f) { return f && f->ready; }
    static Frame* frame() { return active; }
    static bool load_dvs_subtitle(Frame* f, LPCWSTR) {
        if (f->onRender) f->onRender();
        return !f->fail;
    }
#include "subtitle_attachment_fixture.inc"
};

int main() {
    auto attach = [] { return CanopyBridge::load_sub(1, L"new.mks", L"Subs/Arabic.mks", L"Movie.mkv"); };
    Frame f;
    active = &f;
    f.m_wndPlaylistBar.item.m_id = 2;
    assert(attach() == -1 && f.loads == 0);
    for (int change = 0; change < 5; ++change) {
        f = {};
        f.onRender = [&] {
            if (change == 0) ++f.m_wndPlaylistBar.item.m_id;
            if (change == 1) ++f.m_pGB.p;
            if (change == 2) f.ready = false;
            if (change == 3) f.m_wndPlaylistBar.m_pls.clear();
            if (change == 4) active = nullptr;
        };
        assert(attach() == -1 && !f.selected && !f.folders && !f.refreshes);
        assert(f.m_wndPlaylistBar.captions.empty());
        active = &f;
    }
    f = {};
    f.onSelect = [&] { ++f.m_wndPlaylistBar.item.m_id; };
    assert(attach() == -1 && f.m_wndPlaylistBar.captions.empty() && !f.folders);
    f = {};
    f.m_pDVS = true;
    f.onRender = [&] { ++f.m_pGB.p; };
    assert(attach() == -1 && !f.refreshes);
    f = {};
    f.fail = true;
    assert(attach() == 0 && !f.selected && f.m_wndPlaylistBar.captions.empty());
    f = {};
    assert(attach() == 1 && f.selected == &f.stream && f.refreshes == 1 && f.folders == 1);
    assert(f.name == L"Arabic.mks  ·  Subs" && f.m_wndPlaylistBar.captions.size() == 1);
    f = {};
    f.m_pSubStreams.push_back({&f.stream});
    f.canopySubtitlePaths[&f.stream] = L"NEW.MKS";
    assert(attach() == 1 && !f.loads && f.selected == &f.stream && settings.fEnableSubtitles);
    assert(f.m_wndPlaylistBar.captions.size() == 1);
    puts("Verified subtitle attachment target changes, provider reuse and torrent display names.");
}
