// Uses extracted production Formats handoff and upstream CProfile INI methods.
// Only the profile constructor and application-facing objects are test seams.
#include <afxwin.h>
#include <atlbase.h>
#include <Shlwapi.h>
#include <share.h>
#include <cstdint>
#include <cstdio>
#include <vector>
#include "../MPC-BE-1.9.3/src/DSUtil/Profile.h"
#undef AfxGetProfile

CStringW fixturePath;
CProfile::CProfile() : m_IniPath(fixturePath), m_bIniProgDir(true) {}
SettingsLocation CProfile::GetSettingsLocation() const { return SETS_PROGRAMDIR; }
#include "profile.inc"

constexpr auto IDS_RS_ASSOCIATED_WITH_ICON = L"AssociatedWithIcon";
constexpr auto IDS_RS_CONTEXTFILES = L"ShowContextFiles";
constexpr auto IDS_RS_CONTEXTDIR = L"ShowContextDir";
constexpr auto IDS_R_SETTINGS = L"Settings";
constexpr auto IDS_R_FILEFORMATS = L"FileFormats";
CProfile* active;
CProfile& AfxGetProfile() { return *active; }
struct Category {
    CString exts = L"mkv";
    CString GetExts() const { return exts; }
    CString GetLabel() const { return L"mkv"; }
    void SetExts(CString value) { exts = value; }
};
struct CAppSettings {
    bool bAssociatedWithIcons = true, bSetContextFiles = false, bSetContextDir = false;
    std::vector<Category> m_Formats{Category{}};
    void SaveFormats() {
        active->WriteBool(IDS_R_SETTINGS, IDS_RS_ASSOCIATED_WITH_ICON, bAssociatedWithIcons);
        active->WriteBool(IDS_R_SETTINGS, IDS_RS_CONTEXTFILES, bSetContextFiles);
        active->WriteBool(IDS_R_SETTINGS, IDS_RS_CONTEXTDIR, bSetContextDir);
        active->WriteString(IDS_R_FILEFORMATS, L"mkv", m_Formats[0].GetExts());
    }
};
CAppSettings parent, editor;
CAppSettings& AfxGetAppSettings() { return parent; }
int canopy_start_formats(uintptr_t) {
    editor.bAssociatedWithIcons = false;
    editor.bSetContextFiles = true;
    editor.m_Formats[0].SetExts(L"mkv mk3d");
    return 0;
}
void canopy_release_catalog() {}
#include "formats.inc"
#define CHECK(x) do { if (!(x)) { std::fprintf(stderr, "Failure at line %d: %s\n", __LINE__, #x); return 1; } } while (0)

int wmain(int argc, wchar_t** argv) {
    CHECK(argc == 2 && AfxWinInit(GetModuleHandleW(nullptr), nullptr, GetCommandLineW(), 0));
    fixturePath = argv[1];
    FILE* initial = nullptr;
    CHECK(_wfopen_s(&initial, fixturePath, L"w, ccs=UTF-8") == 0 && initial);
    CHECK(fwprintf(initial, L"[Settings]\nAssociatedWithIcon=1\nShowContextFiles=0\nShowContextDir=0\nUnrelated=1\n[FileFormats]\nmkv=mkv\n") > 0);
    CHECK(fclose(initial) == 0);
    CProfile parentProfile;
    active = &parentProfile;
    bool flag = false;
    CHECK(active->ReadBool(IDS_R_SETTINGS, IDS_RS_ASSOCIATED_WITH_ICON, flag) && flag);
    CHECK(active->WriteInt(IDS_R_SETTINGS, L"Unrelated", 42)); // dirty cached player state
    CHECK(canopy_run_formats(editor, nullptr) == 0);
    CProfile diskAfterEditor;
    CStringW text;
    int number = 0;
    CHECK(diskAfterEditor.ReadInt(IDS_R_SETTINGS, L"Unrelated", number) && number == 1);
    CHECK(diskAfterEditor.ReadString(IDS_R_FILEFORMATS, L"mkv", text) && text == L"mkv mk3d");
    formatsEditor = CreateEventW(nullptr, TRUE, TRUE, nullptr);
    CHECK(formatsEditor && canopy_formats_closed());
    CHECK(!parent.bAssociatedWithIcons && parent.bSetContextFiles && parent.m_Formats[0].exts == L"mkv mk3d");
    active->Flush(false);
    CProfile reopened;
    CHECK(reopened.ReadInt(IDS_R_SETTINGS, L"Unrelated", number) && number == 42);
    CHECK(reopened.ReadBool(IDS_R_SETTINGS, IDS_RS_ASSOCIATED_WITH_ICON, flag) && !flag);
    CHECK(reopened.ReadBool(IDS_R_SETTINGS, IDS_RS_CONTEXTFILES, flag) && flag);
    CHECK(reopened.ReadString(IDS_R_FILEFORMATS, L"mkv", text) && text == L"mkv mk3d");
    puts("Production Formats handoff preserved dirty INI cache and merged editor changes after reopen.");
}
