#include <atlbase.h>
#include <atlstr.h>
#include <cassert>
#include <vector>

static CString GetProgramPath() { return L"C:\\My Players\\MPC-REDUX.exe"; }
enum { IDS_OPEN_WITH_MPC, IDS_ADD_TO_PLAYLIST };
static LPCWSTR ResStr(int id) { return id == IDS_OPEN_WITH_MPC ? L"Play" : L"Enqueue"; }
struct CPPageFormats {
    static CString GetOpenCommand();
    static CString GetEnqueueCommand();
};
enum filetype_t { TVideo, TAudio, TPlaylist };
#include "formats_fixture.inc"
#include "folder_actions.h"

int wmain(int argc, wchar_t** argv)
{
    assert(argc == 2 && CString(argv[1]).Find(L"Software\\MPC-REDUX-Test-") == 0);
    ATL::CRegKey classes;
    assert(classes.Open(HKEY_CURRENT_USER, argv[1]) == ERROR_SUCCESS);
    const CString shell = L"Directory\\shell\\";
    const CString previous = shell + L"mpc-be64.play\\command";
    const CString play = shell + L"MPC-REDUX.play";
    const CString enqueue = shell + L"MPC-REDUX.enqueue";
    auto write = [&](CString path, LPCWSTR value) {
        ATL::CRegKey key;
        assert(key.Create(classes, path) == ERROR_SUCCESS);
        assert(key.SetStringValue(nullptr, value) == ERROR_SUCCESS);
    };
    auto read = [&](CString path, LPCWSTR name = nullptr) {
        wchar_t value[512]{};
        DWORD bytes = sizeof(value);
        assert(RegGetValueW(classes, path, name, RRF_RT_REG_SZ, nullptr, value, &bytes) == ERROR_SUCCESS);
        return CString(value);
    };
    write(previous, L"original player");
    assert(SetPlayerFolderActions(classes, true));
    assert(read(play + L"\\command") == L"\"C:\\My Players\\MPC-REDUX.exe\" \"%1\"");
    assert(read(enqueue + L"\\command") == L"\"C:\\My Players\\MPC-REDUX.exe\" /add \"%1\"");
    assert(read(play, L"Icon") == L"\"C:\\My Players\\MPC-REDUX.exe\",0");
    assert(read(previous) == L"original player");
    // The path differs by only the drive letter.
    const CString other = L"\"D:\\My Players\\MPC-REDUX.exe\" /add \"%1\"";
    write(enqueue + L"\\command", other);
    assert(SetPlayerFolderActions(classes, false));
    assert(SetPlayerFolderActions(classes, false));
    ATL::CRegKey missing;
    assert(missing.Open(classes, play, KEY_READ) == ERROR_FILE_NOT_FOUND);
    assert(read(enqueue + L"\\command") == other);
    assert(SetPlayerFolderActions(classes, true));
    assert(SetPlayerFolderActions(classes, false));
    assert(missing.Open(classes, enqueue, KEY_READ) == ERROR_FILE_NOT_FOUND);
    assert(read(previous) == L"original player");
    assert(CanopyIconId(L".MKV", TVideo) == 2054);
    assert(CanopyIconId(L".mk3d", TVideo) == 2054);
    assert(CanopyIconId(L".flac", TAudio) == 2032);
    assert(CanopyIconId(L".custom", TVideo) == 2023);
    assert(CanopyIconId(L".custom", TAudio) == 2022);
    assert(CanopyIconId(L".custom", TPlaylist) == 2077);
}
