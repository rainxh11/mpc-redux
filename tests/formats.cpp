// Run the handoff code against independent cached and on-disk profiles.
// Windows events stand in for process handles. No elevation or shell writes.
#include <windows.h>
#include <atlbase.h>
#include <atlstr.h>
#include <cassert>
#include <cstdio>
#include <vector>

constexpr auto IDS_RS_ASSOCIATED_WITH_ICON = L"AssociatedWithIcon";
constexpr auto IDS_RS_CONTEXTFILES = L"ShowContextFiles";
constexpr auto IDS_RS_CONTEXTDIR = L"ShowContextDir";
constexpr auto IDS_R_SETTINGS = L"Settings";
constexpr auto IDS_R_FILEFORMATS = L"FileFormats";
enum { SETS_REGISTRY, SETS_PROGRAMDIR };

struct Values {
    bool icons = true, files = false, folders = false;
    CString extensions = L"mkv";
    int unrelated = 1;
};
Values disk;
struct CProfile {
    int location = SETS_PROGRAMDIR;
    Values cache = disk;
    int GetSettingsLocation() const { return location; }
    CString GetIniPath() const { return L"test.ini"; }
    Values& values() { return location == SETS_REGISTRY ? disk : cache; }
    bool& field(LPCWSTR key) {
        if (key == IDS_RS_ASSOCIATED_WITH_ICON) return values().icons;
        if (key == IDS_RS_CONTEXTFILES) return values().files;
        assert(key == IDS_RS_CONTEXTDIR);
        return values().folders;
    }
    void ReadBool(LPCWSTR, LPCWSTR key, bool& b) { b = field(key); }
    bool WriteBool(LPCWSTR, LPCWSTR key, bool b) { field(key) = b; return true; }
    bool ReadString(LPCWSTR, CString key, CString& value) {
        assert(key == L"mkv");
        value = values().extensions;
        return true;
    }
    bool WriteString(LPCWSTR, CString key, CString value) {
        assert(key == L"mkv");
        values().extensions = value;
        return true;
    }
    void Flush(bool) { if (location != SETS_REGISTRY) disk = cache; }
};
struct Category {
    CString exts = L"mkv";
    CString GetExts() const { return exts; }
    CString GetLabel() const { return L"mkv"; }
    void SetExts(CString value) { exts = value; }
};
CProfile profile;
CProfile& AfxGetProfile() { return profile; }
struct CAppSettings {
    bool bAssociatedWithIcons = true, bSetContextFiles = false, bSetContextDir = false;
    std::vector<Category> m_Formats{Category{}};
    int saves = 0;
    void SaveFormats() {
        ++saves;
        profile.cache.icons = bAssociatedWithIcons;
        profile.cache.files = bSetContextFiles;
        profile.cache.folders = bSetContextDir;
        profile.cache.extensions = m_Formats[0].GetExts();
    }
};
CAppSettings parent, editor;
CAppSettings& AfxGetAppSettings() { return parent; }
int result;
int canopy_start_formats(uintptr_t) {
    // Simulate an independent player save during editing.
    disk.unrelated = 19;
    disk.folders = true;
    editor.bAssociatedWithIcons = false;
    editor.bSetContextFiles = true;
    editor.m_Formats.front().SetExts(L"mkv mk3d");
    return result;
}
void canopy_release_catalog() {}
#include "formats.inc"

int main() {
    for (int location : {SETS_REGISTRY, SETS_PROGRAMDIR}) {
        disk = {};
        profile = {};
        profile.location = location;
        parent = {};
        editor = {};
        result = 1;
        assert(canopy_run_formats(editor, nullptr) == 1);
        assert(disk.icons && !disk.files && disk.extensions == L"mkv");
        editor = {};
        result = 0;
        formatsEditor = CreateEventW(nullptr, TRUE, FALSE, nullptr);
        assert(formatsEditor && !canopy_formats_closed());
        assert(canopy_run_formats(editor, nullptr) == 0);
        assert(disk.unrelated == 19 && disk.folders && !disk.icons && disk.files);
        assert(disk.extensions == L"mkv mk3d");
        profile.cache.unrelated = 42;
        assert(!canopy_formats_closed() && parent.bAssociatedWithIcons);
        assert(SetEvent(formatsEditor));
        assert(canopy_formats_closed() && !formatsEditor && !canopy_formats_closed());
        assert(!parent.bAssociatedWithIcons && parent.bSetContextFiles && parent.bSetContextDir);
        assert(parent.m_Formats.front().GetExts() == L"mkv mk3d");
        assert(parent.saves == (location == SETS_PROGRAMDIR ? 1 : 0));
        if (location == SETS_PROGRAMDIR) {
            profile.Flush(false);
            assert(disk.unrelated == 42 && !disk.icons && disk.files && disk.folders);
            assert(disk.extensions == L"mkv mk3d");
        }
    }
    puts("Formats editor cancellation, changed keys, completion and cached INI merge passed");
}
