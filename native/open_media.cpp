// Group related tracks in one MPC playlist entry. The GPUI player resolves
// downloads, archives and torrents before handing us the actual media URL.
#include "stdafx.h"
#include "MainFrm.h"
#include "mplayerc.h"
#include "bridge.h"
#include "DSUtil/FileHandle.h"
#include <ShObjIdl.h>
#include <list>
#include <vector>

// InitInstance has already parsed the command line. Keep switch operands
// separate from media and let GPUI resolve streams before opening the graph.
extern "C" int mpc_startup(void* context, void (*visit)(void*, int, LPCWSTR, size_t), LONGLONG* start) {
    auto& settings = AfxGetAppSettings();
    const auto flags = settings.nCLSwitches;
    if (flags & CLSW_ADMINOPTION) return 0;
    if (flags & CLSW_VOLUME) {
        mpc_set_volume(settings.nCmdVolume);
    }
    if (flags & CLSW_STARTVALID) *start = settings.rtStart;
    settings.nCLSwitches &= ~(CLSW_VOLUME | CLSW_STARTVALID | CLSW_CLIPBOARD);
    settings.rtStart = 0;
    if (!(flags & CLSW_CLIPBOARD)) {
        for (const auto& path : settings.slFiles) visit(context, 0, path, path.GetLength());
    }
    for (const auto& path : settings.slDubs) visit(context, 1, path, path.GetLength());
    for (const auto& sub : settings.slSubs) visit(context, 2, sub.GetPath(), sub.GetPath().GetLength());
    return (flags & CLSW_CLIPBOARD) != 0;
}

extern "C" int mpc_open_options(void* context, void (*visit)(void*, int, LPCWSTR, size_t)) {
    const auto& settings = AfxGetAppSettings();
    if (settings.bKeepHistory && settings.iRecentFilesNumber > 0) {
        std::vector<SessionInfo> recent;
        AfxGetMyApp()->m_HistoryFile.GetRecentSessions(recent, settings.iRecentFilesNumber);
        for (const auto& item : recent) {
            const auto send = [&](int field, const CStringW& value) {
                if (!value.IsEmpty()) visit(context, field, value, value.GetLength());
            };
            send(0, item.Path);
            send(1, item.AudioPath);
            send(2, item.SubtitlePath);
        }
    }
    return settings.bPasteClipboardURL;
}

extern "C" void mpc_open_clipboard(int enabled) {
    AfxGetAppSettings().bPasteClipboardURL = enabled != 0;
}

extern "C" int mpc_open_supports_tracks(LPCWSTR path) {
    return AfxGetAppSettings().GetFileEngine(path) == DirectShow;
}

struct CanopyOpenMedia {
    static int folder(LPCWSTR source, bool recursive) {
        auto* frame = DYNAMIC_DOWNCAST(CMainFrame, AfxGetMainWnd());
        if (!frame || !IsWindow(frame->m_wndPlaylistBar.GetSafeHwnd()) ||
            frame->m_eMediaLoadState == MLS_LOADING || frame->m_eMediaLoadState == MLS_CLOSING) {
            return -1;
        }
        if (!source || !*source || !::PathIsDirectoryW(source)) return -2;
        const CString path = GetAddSlash(source);
        std::list<CString> folders{path};
        // ParseDirs uses MainFrm's file-local RecurseAddDir, including its
        // DVD and Blu-ray handling. The root is always the first entry.
        if (recursive) frame->ParseDirs(folders);
        AfxGetAppSettings().strLastOpenDir = path;
        frame->m_wndPlaylistBar.Open(folders, true);
        if (!frame->OpenCurPlaylistItem()) return 0;
        extern BOOL canopy_queue(UINT);
        canopy_queue(0x10003);
        return 1;
    }

    static bool submit(LPCWSTR source, LPCWSTR const* tracks, size_t audio, size_t subtitles, bool append, LONGLONG start) {
        auto* frame = DYNAMIC_DOWNCAST(CMainFrame, AfxGetMainWnd());
        if (!frame || !IsWindow(frame->GetSafeHwnd()) || !source || !*source ||
            frame->m_eMediaLoadState == MLS_LOADING || frame->m_eMediaLoadState == MLS_CLOSING) {
            return false;
        }

        // Exclude the player's temporary stream endpoints from resume history.
        const bool localStream = !wcsncmp(source, L"http://127.0.0.1:", 17);
        const bool plain = !audio && !subtitles;
        if (plain && !localStream && frame->OpenYoutubePlaylist(source, append)) return true;

        std::list<CString> files{CString(source)};
        for (size_t i = 0; i < audio; ++i) files.emplace_back(tracks[i]);
        if (audio && ::PathFileExistsW(tracks[0])) frame->AddAudioPathsAddons(tracks[0]);
        CSubtitleItemList subs;
        for (size_t i = 0; i < subtitles; ++i) subs.emplace_back(tracks[audio + i]);
        const bool multiple = plain && !localStream && frame->AddSimilarFiles(files);
        auto& playlist = frame->m_wndPlaylistBar;
        if (append) {
            const auto before = playlist.GetCount();
            playlist.Append(files, multiple, subs.empty() ? nullptr : &subs);
            return playlist.GetCount() > before;
        }
        playlist.Open(files, multiple, subs.empty() ? nullptr : &subs);
        return !!frame->OpenCurPlaylistItem(start < 0 ? INVALID_TIME : start, !localStream);
    }
};

extern "C" int mpc_open_group(LPCWSTR source, LPCWSTR const* tracks, size_t audio, size_t subtitles, int append, LONGLONG start) {
    return CanopyOpenMedia::submit(source, tracks, audio, subtitles, append != 0, start);
}

extern "C" int mpc_open_folder(LPCWSTR source, int recursive) {
    return CanopyOpenMedia::folder(source, recursive != 0);
}

using FolderVisitor = void (*)(void*, LPCWSTR, size_t);

extern "C" void mpc_last_folder(void* context, FolderVisitor visit) {
    const auto& path = AfxGetAppSettings().strLastOpenDir;
    visit(context, path, path.GetLength());
}

// Run the shell dialog in its own STA with a copy of the current folder.
// No player or GPUI state is touched from this worker.
extern "C" int mpc_pick_folder(HWND owner, LPCWSTR initial, void* context, FolderVisitor visit) {
    if (FAILED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED))) return -1;
    struct Apartment { ~Apartment() { CoUninitialize(); } } apartment;
    CComPtr<IFileOpenDialog> dialog;
    if (!IsWindow(owner) || FAILED(dialog.CoCreateInstance(CLSID_FileOpenDialog))) return -1;
    FILEOPENDIALOGOPTIONS options{};
    if (FAILED(dialog->GetOptions(&options)) ||
        FAILED(dialog->SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM |
                                  FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR))) return -1;
    CComPtr<IShellItem> start;
    if (initial && *initial && SUCCEEDED(SHCreateItemFromParsingName(initial, nullptr, IID_PPV_ARGS(&start)))) {
        dialog->SetFolder(start);
    }
    dialog->SetTitle(L"Choose a folder");
    const HRESULT hr = dialog->Show(owner);
    if (hr == HRESULT_FROM_WIN32(ERROR_CANCELLED)) return 0;
    CComPtr<IShellItem> item;
    CComHeapPtr<wchar_t> path;
    if (FAILED(hr) || FAILED(dialog->GetResult(&item)) ||
        FAILED(item->GetDisplayName(SIGDN_FILESYSPATH, &path))) return -1;
    visit(context, path, wcslen(path));
    return 1;
}
