// Appended to PlayerPlaylistBar.cpp. Capture identities only. The destination
// picker may pump messages while playlists are switched, reordered or closed.
struct CanopySavePlaylist {
    UINT tab = 0;
    std::vector<UINT> items;
    CStringW directory;

    explicit CanopySavePlaylist(CPlayerPlaylistBar& bar)
        : tab(bar.GetCurTab().id), items(ids(bar)), directory(AfxGetAppSettings().strLastSavedPlaylistDir) {}

    static CPlayerPlaylistBar* current() {
        auto* wnd = AfxGetMainWnd();
        auto* frame = wnd && ::IsWindow(wnd->GetSafeHwnd()) ? DYNAMIC_DOWNCAST(CMainFrame, wnd) : nullptr;
        if (!frame) return nullptr;
        auto& bar = frame->m_wndPlaylistBar;
        const size_t i = bar.m_nCurPlayListIndex;
        if (i >= bar.m_pls.size() || i >= bar.m_tabs.size() || !bar.m_pls[i] ||
            bar.GetCurTab().type != CPlayerPlaylistBar::PL_BASIC || !bar.GetCurPlayList().GetCount()) {
            return nullptr;
        }
        return &bar;
    }

    static std::vector<UINT> ids(CPlayerPlaylistBar& bar) {
        auto& list = bar.GetCurPlayList();
        std::vector<UINT> result;
        result.reserve(list.GetCount());
        for (POSITION pos = list.GetHeadPosition(); pos;) {
            result.push_back(list.GetNext(pos).m_id);
        }
        return result;
    }

    static bool write(CPlayerPlaylistBar& bar, const CStringW& path, const CStringW& base,
                      int idx, UINT encoding) {
        POSITION pos;
        /* M_SAVEAS writer */
        return true;
    }

    int save(LPCWSTR filename, int idx, UINT encoding, bool replace) {
        auto* bar = current();
        if (!bar || bar->GetCurTab().id != tab || ids(*bar) != items) return -1;
        if (encoding == CP_ASCII) encoding = CP_ACP;
        if (!filename || !*filename || idx < 1 || idx > 4 ||
            (encoding != CP_UTF8 && encoding != CP_ACP && encoding != CP_UTF16LE && encoding != CP_UTF16BE)) {
            return 0;
        }
        CStringW path(filename);
        const CStringW base = GetFolderPath(path);
        if (base.IsEmpty()) return 0;
        // Keep custom extensions. If a default suffix is added, the system
        // picker has not confirmed an overwrite of that destination.
        const bool append = GetFileExt(path).IsEmpty();
        if (append) {
            static constexpr LPCWSTR suffix[] = {L".mpcpl", L".pls", L".m3u", L".asx"};
            path += suffix[idx - 1];
            if (!replace && ::PathFileExistsW(path)) return 2;
        }

        // Stage beside the destination so a failed writer cannot truncate an
        // existing playlist. The upstream relative-path test uses the final base.
        CStringW temporary;
        temporary.Format(L"%s.redux-playlist-%lu-%llu.tmp", GetAddSlash(base).GetString(),
                         GetCurrentProcessId(), GetTickCount64());
        HANDLE h = CreateFileW(temporary, GENERIC_WRITE, 0, nullptr, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, nullptr);
        if (h == INVALID_HANDLE_VALUE) return 0;
        CloseHandle(h);
        bool saved = false;
        try {
            saved = write(*bar, temporary, base, idx, encoding) &&
                MoveFileExW(temporary, path, MOVEFILE_WRITE_THROUGH | ((!append || replace) ? MOVEFILE_REPLACE_EXISTING : 0));
        } catch (...) {
            DeleteFileW(temporary);
            throw;
        }
        if (!saved) {
            DeleteFileW(temporary);
            return 0;
        }
        AfxGetAppSettings().strLastSavedPlaylistDir = GetAddSlash(base);
        return 1;
    }
};

extern "C" CanopySavePlaylist* mpc_playlist_export_open(size_t* count, LPCWSTR* directory) {
    try {
        auto* bar = CanopySavePlaylist::current();
        if (!bar || !count || !directory) return nullptr;
        auto source = std::make_unique<CanopySavePlaylist>(*bar);
        *directory = source->directory.GetString();
        *count = source->items.size();
        return source.release();
    } catch (CException* error) { error->Delete(); } catch (...) {}
    return nullptr;
}

extern "C" void mpc_playlist_export_close(CanopySavePlaylist* source) {
    delete source;
}

extern "C" int mpc_playlist_export_save(CanopySavePlaylist* source, LPCWSTR filename,
                                        int format, UINT encoding, int replace) {
    try {
        if (source) return source->save(filename, format, encoding, !!replace);
    } catch (CException* error) { error->Delete(); } catch (...) {}
    return 0;
}
