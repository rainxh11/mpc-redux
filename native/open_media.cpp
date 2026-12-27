// Group related tracks in one MPC playlist entry. The GPUI player resolves
// downloads, archives and torrents before handing us the actual media URL.
#include "stdafx.h"
#include "MainFrm.h"
#include "mplayerc.h"
#include <list>
#include <vector>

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
    static bool submit(LPCWSTR source, LPCWSTR const* tracks, size_t audio, size_t subtitles, bool append) {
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
        return !!frame->OpenCurPlaylistItem(INVALID_TIME, !localStream);
    }
};

extern "C" int mpc_open_group(LPCWSTR source, LPCWSTR const* tracks, size_t audio, size_t subtitles, int append) {
    return CanopyOpenMedia::submit(source, tracks, audio, subtitles, append != 0);
}
