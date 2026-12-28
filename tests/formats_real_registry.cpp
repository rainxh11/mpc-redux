// Exercises production Formats handoff and upstream CProfile methods against
// a unique volatile registry key. The constructor is redirected explicitly;
// no predefined key override, real MPC key, association, or elevation is used.
#include <afxwin.h>
#include <atlbase.h>
#include <Shlwapi.h>
#include <share.h>
#include <cstdint>
#include <cstdio>
#include <vector>
#include "../MPC-BE-1.9.3/src/DSUtil/Profile.h"
#undef AfxGetProfile

HKEY fixtureRoot = nullptr;
std::vector<HKEY> profileHandles;
CProfile::CProfile() {
    if (fixtureRoot && RegOpenKeyExW(fixtureRoot, L"", 0, KEY_ALL_ACCESS, &m_hAppRegKey) == ERROR_SUCCESS)
        profileHandles.push_back(m_hAppRegKey);
}
SettingsLocation CProfile::GetSettingsLocation() const { return SETS_REGISTRY; }
#include "profile.inc"

struct RegistryFixture {
    CStringW name;
    HKEY root = nullptr;
    bool created = false;
    bool init() {
        GUID id{}; wchar_t guid[64]{};
        if (FAILED(CoCreateGuid(&id)) || !StringFromGUID2(id, guid, _countof(guid))) return false;
        name.Format(L"Software\\MPC-REDUX-formats-fixture-%s", guid);
        DWORD disposition = 0;
        if (RegCreateKeyExW(HKEY_CURRENT_USER, name, 0, nullptr, REG_OPTION_VOLATILE,
                            KEY_ALL_ACCESS, nullptr, &root, &disposition) != ERROR_SUCCESS) return false;
        if (disposition != REG_CREATED_NEW_KEY) { RegCloseKey(root); root = nullptr; return false; }
        created = true;
        fixtureRoot = root;
        for (auto section : {L"Settings", L"FileFormats"}) {
            HKEY key = nullptr;
            const LONG status = RegCreateKeyExW(root, section, 0, nullptr, REG_OPTION_VOLATILE,
                                                KEY_ALL_ACCESS, nullptr, &key, nullptr);
            if (status != ERROR_SUCCESS) return false;
            RegCloseKey(key);
        }
        return true;
    }
    bool cleanup() {
        bool ok = true;
        fixtureRoot = nullptr;
        for (HKEY handle : profileHandles) ok = RegCloseKey(handle) == ERROR_SUCCESS && ok;
        profileHandles.clear();
        if (root) {
            ok = RegDeleteTreeW(root, L"Settings") == ERROR_SUCCESS && ok;
            ok = RegDeleteTreeW(root, L"FileFormats") == ERROR_SUCCESS && ok;
            ok = RegCloseKey(root) == ERROR_SUCCESS && ok;
            root = nullptr;
        }
        if (created) {
            const LONG deleted = RegDeleteKeyW(HKEY_CURRENT_USER, name);
            ok = deleted == ERROR_SUCCESS && ok;
            HKEY check = nullptr;
            const LONG opened = RegOpenKeyExW(HKEY_CURRENT_USER, name, 0, KEY_READ, &check);
            if (check) RegCloseKey(check);
            ok = opened == ERROR_FILE_NOT_FOUND && ok;
            if (deleted == ERROR_SUCCESS) created = false;
        }
        return ok;
    }
    ~RegistryFixture() { if (root || created) cleanup(); }
};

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
    int saves = 0;
    void SaveFormats() { ++saves; }
};
CAppSettings parent, editor;
CAppSettings& AfxGetAppSettings() { return parent; }
int result = 0;
bool concurrentWrite = false;
int canopy_start_formats(uintptr_t) {
    CRegKey settings;
    concurrentWrite = settings.Open(fixtureRoot, L"Settings", KEY_SET_VALUE) == ERROR_SUCCESS &&
        settings.SetDWORDValue(L"Unrelated", 42) == ERROR_SUCCESS &&
        settings.SetDWORDValue(IDS_RS_CONTEXTDIR, 1) == ERROR_SUCCESS;
    editor.bAssociatedWithIcons = false;
    editor.bSetContextFiles = true;
    editor.m_Formats[0].SetExts(L"mkv mk3d");
    return result;
}
void canopy_release_catalog() {}
#include "formats.inc"
#define CHECK(x) do { if (!(x)) { std::fprintf(stderr, "Failure at line %d: %s\n", __LINE__, #x); return 1; } } while (0)

int wmain() {
    CHECK(AfxWinInit(GetModuleHandleW(nullptr), nullptr, GetCommandLineW(), 0));
    RegistryFixture fixture;
    CHECK(fixture.init());
    CProfile initial;
    CHECK(profileHandles.size() == 1);
    active = &initial;
    CHECK(initial.WriteBool(IDS_R_SETTINGS, IDS_RS_ASSOCIATED_WITH_ICON, true));
    CHECK(initial.WriteBool(IDS_R_SETTINGS, IDS_RS_CONTEXTFILES, false));
    CHECK(initial.WriteBool(IDS_R_SETTINGS, IDS_RS_CONTEXTDIR, false));
    CHECK(initial.WriteInt(IDS_R_SETTINGS, L"Unrelated", 1));
    CHECK(initial.WriteString(IDS_R_FILEFORMATS, L"mkv", L"mkv"));
    DWORD direct = 0, bytes = sizeof(direct);
    CHECK(RegGetValueW(fixture.root, L"Settings", L"Unrelated", RRF_RT_REG_DWORD, nullptr, &direct, &bytes) == ERROR_SUCCESS && direct == 1);
    result = 1;
    CHECK(canopy_run_formats(editor, nullptr) == 1 && concurrentWrite);
    CProfile cancelled;
    CHECK(profileHandles.size() == 2);
    CStringW text; bool flag = false; int number = 0;
    CHECK(cancelled.ReadBool(IDS_R_SETTINGS, IDS_RS_ASSOCIATED_WITH_ICON, flag) && flag);
    CHECK(cancelled.ReadString(IDS_R_FILEFORMATS, L"mkv", text) && text == L"mkv");
    CHECK(cancelled.ReadInt(IDS_R_SETTINGS, L"Unrelated", number) && number == 42);
    editor = {};
    result = 0;
    CHECK(canopy_run_formats(editor, nullptr) == 0 && concurrentWrite);
    formatsEditor = CreateEventW(nullptr, TRUE, TRUE, nullptr);
    CHECK(formatsEditor && canopy_formats_closed());
    CHECK(!parent.bAssociatedWithIcons && parent.bSetContextFiles && parent.bSetContextDir);
    CHECK(parent.m_Formats[0].exts == L"mkv mk3d" && parent.saves == 0);
    active->Flush(false);
    CProfile reopened;
    CHECK(profileHandles.size() == 3);
    CHECK(reopened.ReadInt(IDS_R_SETTINGS, L"Unrelated", number) && number == 42);
    CHECK(reopened.ReadBool(IDS_R_SETTINGS, IDS_RS_ASSOCIATED_WITH_ICON, flag) && !flag);
    CHECK(reopened.ReadBool(IDS_R_SETTINGS, IDS_RS_CONTEXTFILES, flag) && flag);
    CHECK(reopened.ReadBool(IDS_R_SETTINGS, IDS_RS_CONTEXTDIR, flag) && flag);
    CHECK(reopened.ReadString(IDS_R_FILEFORMATS, L"mkv", text) && text == L"mkv mk3d");
    direct = 99; bytes = sizeof(direct);
    CHECK(RegGetValueW(fixture.root, L"Settings", IDS_RS_ASSOCIATED_WITH_ICON, RRF_RT_REG_DWORD, nullptr, &direct, &bytes) == ERROR_SUCCESS && direct == 0);
    CHECK(fixture.cleanup());
    std::puts("Real volatile registry: cancellation, changed-key merge, independent writes, flush and reopen passed.");
}
