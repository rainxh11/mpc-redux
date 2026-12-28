// Exercise the overlaid MPC-BE registry serializer using an isolated,
// volatile registry subtree. The override applies only to this test process.
#include <afxwin.h>
#include <atlbase.h>
#include <memory>
#include <vector>
#include <cstdio>
#include "profile_writer.inc"

struct ProfileFixture {
    CString key;
    CRegKey root;
    bool created = false;
    bool redirected = false;

    bool init() {
        GUID id;
        wchar_t name[64];
        if (FAILED(CoCreateGuid(&id)) || !StringFromGUID2(id, name, 64)) return false;
        key.Format(L"Software\\MPC-REDUX-test-%s", name);
        DWORD disposition = 0;
        if (root.Create(HKEY_CURRENT_USER, key, nullptr, REG_OPTION_VOLATILE,
                        KEY_ALL_ACCESS, nullptr, &disposition) != ERROR_SUCCESS ||
            disposition != REG_CREATED_NEW_KEY) return false;
        created = true;
        if (RegOverridePredefKey(HKEY_CURRENT_USER, root) != ERROR_SUCCESS) return false;
        redirected = true;
        return true;
    }
    ~ProfileFixture() {
        if (redirected) RegOverridePredefKey(HKEY_CURRENT_USER, nullptr);
        if (created) {
            root.DeleteSubKey(L"Software\\MPC-BE\\Audio");
            root.DeleteSubKey(L"Software\\MPC-BE");
            root.DeleteSubKey(L"Software");
            root.Close();
            RegDeleteKeyW(HKEY_CURRENT_USER, key);
        }
    }
};

#define CHECK(expr) do { if (!(expr)) { std::fprintf(stderr, "Failed line %d: %s\n", __LINE__, #expr); return 1; } } while (0)
int wmain(int argc, wchar_t** argv) {
    CHECK(argc == 2 && AfxWinInit(GetModuleHandleW(nullptr), nullptr, GetCommandLineW(), 0));
    ProfileFixture fixture;
    CHECK(fixture.init());
    CRegKey software, profile, audio;
    CHECK(software.Create(fixture.root, L"Software", nullptr, REG_OPTION_VOLATILE) == ERROR_SUCCESS);
    CHECK(profile.Create(software, L"MPC-BE", nullptr, REG_OPTION_VOLATILE) == ERROR_SUCCESS);
    CHECK(audio.Create(profile, L"Audio", nullptr, REG_OPTION_VOLATILE) == ERROR_SUCCESS);
    CHECK(profile.SetStringValue(L"Example", L"日本語 \"quoted\" C:\\Folder") == ERROR_SUCCESS);
    CHECK(audio.SetDWORDValue(L"Volume", 38) == ERROR_SUCCESS);
    const BYTE blob[]{2, 23, 254};
    CHECK(audio.SetBinaryValue(L"Binary", blob, sizeof(blob)) == ERROR_SUCCESS);
    CHECK(!write_registry_backup((CString(argv[1]) + L"\\missing\\file.reg").GetString()));
    CHECK(write_registry_backup(argv[1]));
    std::puts("Wrote isolated registry backup and rejected an invalid output path.");
}
