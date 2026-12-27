#include <atlbase.h>
#include <atlstr.h>
#include <cassert>
#include <vector>

static CString player = L"C:\\My Players\\MPC-REDUX.exe";
static CString GetProgramPath() { return player; }
static HKEY scratch = nullptr;
static HKEY FileRegistrationRoot() { return scratch; }
enum { IDS_OPEN_WITH_MPC, IDS_ADD_TO_PLAYLIST, IDS_APP_DESCRIPTION };
static CString ResStr(int id) { return id == IDS_OPEN_WITH_MPC ? L"Play" : L"Enqueue"; }
enum filetype_t { TVideo, TAudio, TPlaylist, TScript };
struct CPPageFormats {
    static CString GetOpenCommand();
    static CString GetEnqueueCommand();
    static bool ShellExtExists() { return false; }
    static bool IsRegistered(CString, bool = false);
    static bool RegisterApp();
    static bool RegisterExt(CString, CString, filetype_t, bool, bool);
    static bool UnRegisterExt(CString);
};
#include "formats_fixture.inc"
#include "folder_actions.h"
#define PROGID L"MPC-REDUX"
#include "file_associations.inc"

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

    using Formats = CPPageFormats;
    scratch = classes;
    const CString types = L"Software\\Classes\\";
    const CString candidates = types + L".mkv\\OpenWithProgids";
    const CString mkv = types + L"MPC-REDUX.mkv";
    const CString apps = L"Software\\RegisteredApplications";
    const CString caps = L"Software\\Clients\\Media\\MPC-REDUX\\Capabilities";
    const CString formats = caps + L"\\FileAssociations";
    auto absent = [&](CString path, LPCWSTR name = nullptr) {
        DWORD bytes = 0;
        auto status = RegGetValueW(classes, path, name, RRF_RT_ANY, nullptr, nullptr, &bytes);
        assert(status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND);
    };
    write(types + L".mkv", L"Existing.Default");
    ATL::CRegKey existing;
    assert(existing.Create(classes, candidates) == ERROR_SUCCESS);
    assert(existing.SetStringValue(L"Existing.Default", L"") == ERROR_SUCCESS);
    assert(!Formats::IsRegistered(L".mkv"));
    assert(Formats::RegisterApp());
    assert(read(apps, L"MPC-REDUX") == caps);
    assert(read(caps, L"ApplicationName") == L"MPC-REDUX");
    assert(read(caps, L"ApplicationIcon") == L"\"C:\\My Players\\MPC-REDUX.exe\",0");
    for (auto ext : {L"", L".", L"mkv", L".mkv\\shell", L".mkv .mp4", L".a.b"}) {
        assert(!Formats::RegisterExt(ext, L"Invalid", TVideo, true, true));
        assert(!Formats::UnRegisterExt(ext));
    }
    assert(Formats::RegisterExt(L".mkv", L"Matroska", TVideo, true, true));
    assert(Formats::IsRegistered(L".MKV"));
    assert(read(types + L".mkv") == L"Existing.Default");
    assert(read(candidates, L"Existing.Default").IsEmpty());
    assert(read(candidates, L"MPC-REDUX.mkv").IsEmpty());
    assert(read(formats, L".mkv") == L"MPC-REDUX.mkv");
    assert(read(mkv + L"\\shell\\open\\command") == Formats::GetOpenCommand());
    assert(read(mkv + L"\\shell\\enqueue\\command") == Formats::GetEnqueueCommand());
    assert(read(mkv + L"\\DefaultIcon") == L"\"C:\\My Players\\MPC-REDUX.exe\",-2054");
    assert(Formats::RegisterExt(L".mkv", L"Matroska", TVideo, false, false));
    absent(mkv + L"\\shell\\enqueue\\command");
    absent(mkv + L"\\shell\\open", L"Icon");
    absent(mkv + L"\\DefaultIcon");
    // A different portable copy must not remove this installation's handler.
    const auto original = player;
    player.SetAt(0, L'D');
    assert(!Formats::IsRegistered(L".mkv"));
    assert(Formats::UnRegisterExt(L".mkv"));
    player = original;
    assert(Formats::IsRegistered(L".mkv"));
    assert(Formats::RegisterExt(L".flac", L"FLAC", TAudio, false, true));
    assert(read(types + L"MPC-REDUX.flac\\DefaultIcon") == L"\"C:\\My Players\\MPC-REDUX.exe\",-2032");
    assert(Formats::UnRegisterExt(L".mkv"));
    assert(Formats::UnRegisterExt(L".mkv"));
    absent(candidates, L"MPC-REDUX.mkv");
    absent(mkv + L"\\shell\\open\\command");
    absent(formats, L".mkv");
    assert(read(types + L".mkv") == L"Existing.Default");
    assert(read(candidates, L"Existing.Default").IsEmpty());
    assert(read(apps, L"MPC-REDUX") == caps);
    assert(Formats::UnRegisterExt(L".flac"));
    absent(apps, L"MPC-REDUX");
    absent(caps, L"ApplicationName");
    static constexpr struct { LPCWSTR ext; filetype_t type; } defaults[] = {
#include "default_formats.inc"
        { L".torrent", TPlaylist }, { L".zip", TVideo }, { L".rar", TVideo },
    };
    assert(Formats::RegisterApp());
    for (auto [ext, type] : defaults) {
        assert(!Formats::IsRegistered(ext));
        assert(Formats::RegisterExt(ext, ext, type, false, true));
        assert(Formats::IsRegistered(ext));
        CString icon;
        icon.Format(L"\"C:\\My Players\\MPC-REDUX.exe\",-%d", CanopyIconId(ext, type));
        assert(read(types + L"MPC-REDUX" + ext + L"\\DefaultIcon") == icon);
    }
    for (const auto& item : defaults) {
        assert(Formats::UnRegisterExt(item.ext));
        assert(!Formats::IsRegistered(item.ext));
    }
    absent(apps, L"MPC-REDUX");
    wprintf(L"Checked %zu file extensions.\n", _countof(defaults));
    // No valid registry handle means a failed registration, never success.
    scratch = nullptr;
    assert(!Formats::RegisterApp());
}
