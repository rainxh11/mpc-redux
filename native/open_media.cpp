// Group related tracks in one MPC playlist entry. The GPUI player resolves
// downloads, archives and torrents before handing us the actual media URL.
#include "stdafx.h"
#include "MainFrm.h"
#include "Misc.h"
#include "mplayerc.h"
#include "bridge.h"
#include "DSUtil/FileHandle.h"
#include <ShObjIdl.h>
#include <algorithm>
#include <deque>
#include <list>
#include <vector>

// HandleCmdLine reuses the global settings for each forwarded launch. Copy
// the parsed arguments before another message can overwrite them. Producers
// and the GPUI consumer run on the same window thread.
struct Launch {
    std::list<CString> files, audio;
    CString member;
    CSubtitleItemList subtitles;
    UINT64 flags;
    LONGLONG start;
    int volume;

    explicit Launch(const SessionInfo& item)
        : files{item.Path}, member(item.Title), flags(0), start(-1), volume(-1) {}

    explicit Launch(CAppSettings& s)
        : files(s.slFiles), audio(s.slDubs), subtitles(s.slSubs), flags(s.nCLSwitches),
          start((flags & CLSW_STARTVALID) ? s.rtStart : -1),
          volume((flags & CLSW_VOLUME) ? s.nCmdVolume : -1) {
        s.nCLSwitches &= ~(CLSW_VOLUME | CLSW_STARTVALID | CLSW_CLIPBOARD | CLSW_FULLSCREEN);
        s.rtStart = 0;
    }
};

static std::deque<Launch> forwarded;
extern "C" int canopy_managed_path(LPCWSTR path, size_t length);
extern BOOL canopy_queue(UINT);

void canopy_forward_recent(const SessionInfo& item) {
    forwarded.emplace_back(item);
    canopy_queue(0x10014);
}

bool canopy_forward_launch() {
    auto& s = AfxGetAppSettings();
    if (s.nCLSwitches & (CLSW_DVD | CLSW_CD | CLSW_DEVICE | CLSW_ADMINOPTION)) return false;
    if (!(s.nCLSwitches & CLSW_CLIPBOARD) &&
        std::none_of(s.slFiles.begin(), s.slFiles.end(), [](const CString& path) {
            return canopy_managed_path(path, path.GetLength()) != 0;
        })) return false;
    forwarded.emplace_back(s);
    canopy_queue(0x10014);
    return true;
}

extern "C" int mpc_take_launch(int queued, void* context, void (*visit)(void*, int, LPCWSTR, size_t), LONGLONG* start) {
    if (queued && forwarded.empty()) return 0;
    Launch launch = queued ? std::move(forwarded.front()) : Launch(AfxGetAppSettings());
    if (queued) forwarded.pop_front();
    const auto flags = launch.flags;
    if (flags & CLSW_ADMINOPTION) return 0;
    if (launch.volume >= 0) mpc_set_volume(launch.volume);
    *start = launch.start;
    if (!(flags & CLSW_CLIPBOARD)) {
        for (const auto& path : launch.files) visit(context, 0, path, path.GetLength());
    }
    for (const auto& path : launch.audio) visit(context, 1, path, path.GetLength());
    for (const auto& sub : launch.subtitles) visit(context, 2, sub.GetPath(), sub.GetPath().GetLength());
    if (!launch.member.IsEmpty()) visit(context, 3, launch.member, launch.member.GetLength());
    return ((flags & CLSW_CLIPBOARD) ? 1 : 0) | ((flags & CLSW_ADD) ? 2 : 0) |
        ((flags & CLSW_FULLSCREEN) ? 4 : 0);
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
    static CMainFrame* available() {
        auto* frame = DYNAMIC_DOWNCAST(CMainFrame, AfxGetMainWnd());
        if (!frame || !IsWindow(frame->m_wndPlaylistBar.GetSafeHwnd()) ||
            frame->m_eMediaLoadState == MLS_LOADING || frame->m_eMediaLoadState == MLS_CLOSING) {
            return nullptr;
        }
        return frame;
    }

    static LPCWSTR image_types() {
        auto* frame = available();
        return frame && frame->m_DiskImage.DriveAvailable() ? frame->m_DiskImage.GetExts() : nullptr;
    }

    static int disc(LPCWSTR source, bool image, WCHAR drive) {
        auto* frame = available();
        if (!frame) return -1;
        if (drive) {
            if (drive < L'C' || drive > L'Z' || AfxGetAppSettings().bHideCDROMsSubMenu) return -4;
            // Recheck the selected letter, not its ordinal among all drives.
            // Removing a different disc must not change the requested source.
            std::list<CString> files;
            GetCDROMType(drive, files);
            if (files.empty()) return -4;
            frame->SendMessageW(WM_COMMAND, ID_FILE_CLOSEMEDIA);
            frame->m_wndPlaylistBar.Open(files, true);
        } else {
            if (!source || !*source) return -2;
            CString path(source);
            if (image) {
                if (!frame->m_DiskImage.DriveAvailable() || !frame->m_DiskImage.CheckExtension(path)
                    || !PathFileExistsW(path) || PathIsDirectoryW(path)) return -3;
            } else {
                if (!frame->CheckDVD(path) && !frame->CheckBD(path)) return -2;
                AfxGetAppSettings().strDVDPath = GetFolderPath(path);
            }
            frame->m_wndPlaylistBar.Open(path);
        }
        if (!frame->OpenCurPlaylistItem()) return 0;
        canopy_queue(0x10003);
        return 1;
    }

    static int folder(LPCWSTR source, bool recursive) {
        auto* frame = available();
        if (!frame) return -1;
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

using TextVisitor = void (*)(void*, LPCWSTR, size_t);

extern "C" int mpc_disc_options(void* folder, void* masks, TextVisitor visit) {
    const auto& settings = AfxGetAppSettings();
    visit(folder, settings.strDVDPath, settings.strDVDPath.GetLength());
    if (auto types = CanopyOpenMedia::image_types()) visit(masks, types, wcslen(types));
    return !settings.bHideCDROMsSubMenu;
}

// Worker thread. Only Win32 drive metadata and MPC's stateless format checks
// run here. The active graph, settings and playlist stay on the player STA.
extern "C" int mpc_optical_drives(void* context, void (*visit)(void*, WCHAR, LPCWSTR, size_t)) {
    try {
        const DWORD letters = GetLogicalDrives();
        if (!letters) return 0;
        for (WCHAR drive = L'C'; drive <= L'Z'; ++drive) {
            if (!(letters & (1u << (drive - L'A')))) continue;
            std::list<CString> files;
            LPCWSTR type;
            switch (GetCDROMType(drive, files)) {
                case CDROM_Audio: type = L"Audio CD"; break;
                case CDROM_VideoCD: type = L"(S)VCD"; break;
                case CDROM_DVDVideo: type = L"DVD-Video"; break;
                case CDROM_BDVideo: type = L"Blu-ray Disc"; break;
                case CDROM_DVDAudio: type = L"DVD-Audio"; break;
                default: continue;
            }
            CString label = GetDriveLabel(drive);
            if (!label.IsEmpty()) label += L" - ";
            label.AppendFormat(L"%s (%c:)", type, drive);
            visit(context, drive, label, label.GetLength());
        }
        return 1;
    } catch (CException* e) { e->Delete(); }
    catch (...) {}
    return 0;
}

extern "C" int mpc_open_disc(LPCWSTR source, int image, WCHAR drive) {
    try { return CanopyOpenMedia::disc(source, image != 0, drive); }
    catch (CException* e) { e->Delete(); }
    catch (...) {}
    return 0;
}

extern "C" void mpc_last_folder(void* context, TextVisitor visit) {
    const auto& path = AfxGetAppSettings().strLastOpenDir;
    visit(context, path, path.GetLength());
}

// Snapshot the active profile on the player thread. Subtitles and folders
// don't need an MPC format list, but still respect the history preference.
extern "C" int mpc_picker_options(int field, void* context, TextVisitor visit) {
    auto& settings = AfxGetAppSettings();
    CString filter;
    std::vector<CString> masks;
    if (field == 0) settings.m_Formats.GetFilter(filter, masks);
    if (field == 1) settings.m_Formats.GetAudioFilter(filter, masks);
    if (!filter.IsEmpty()) visit(context, filter, filter.GetLength());
    return settings.bKeepHistory;
}

// Run the shell dialog in its own STA with copies of the folder and filters.
// No player or GPUI state is touched from this worker.
extern "C" int mpc_pick_paths(HWND owner, LPCWSTR title, LPCWSTR initial, int history, int multiple,
        const COMDLG_FILTERSPEC* types, UINT count, void* context, TextVisitor visit) {
    if (FAILED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED))) return -1;
    struct Apartment { ~Apartment() { CoUninitialize(); } } apartment;
    CComPtr<IFileOpenDialog> dialog;
    if (!IsWindow(owner) || FAILED(dialog.CoCreateInstance(CLSID_FileOpenDialog))) return -1;
    FILEOPENDIALOGOPTIONS options{};
    if (FAILED(dialog->GetOptions(&options))) return -1;
    options |= FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR;
    if (!history) options |= FOS_DONTADDTORECENT;
    if (count) {
        options |= FOS_FILEMUSTEXIST;
        if (multiple) options |= FOS_ALLOWMULTISELECT;
        if (FAILED(dialog->SetFileTypes(count, types)) || FAILED(dialog->SetFileTypeIndex(1))) return -1;
    } else {
        options |= FOS_PICKFOLDERS;
    }
    if (FAILED(dialog->SetOptions(options))) return -1;
    CComPtr<IShellItem> start;
    if (initial && *initial && SUCCEEDED(SHCreateItemFromParsingName(initial, nullptr, IID_PPV_ARGS(&start)))) {
        dialog->SetFolder(start);
    }
    dialog->SetTitle(title);
    const HRESULT hr = dialog->Show(owner);
    if (hr == HRESULT_FROM_WIN32(ERROR_CANCELLED)) return 0;
    CComPtr<IShellItemArray> items;
    DWORD selected = 0;
    if (FAILED(hr) || FAILED(dialog->GetResults(&items)) ||
        FAILED(items->GetCount(&selected)) || !selected) return -1;
    for (DWORD i = 0; i < selected; ++i) {
        CComPtr<IShellItem> item;
        CComHeapPtr<wchar_t> path;
        if (FAILED(items->GetItemAt(i, &item)) ||
            FAILED(item->GetDisplayName(SIGDN_FILESYSPATH, &path))) return -1;
        visit(context, path, wcslen(path));
    }
    return 1;
}
