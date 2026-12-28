// Included at the end of MainFrm.cpp, on the MFC GUI thread.
#include <algorithm>
#include <vector>
#include <list>

BOOL canopy_queue(UINT command);
extern "C" int canopy_history_allowed(LPCWSTR, size_t);
extern "C" int canopy_managed_path(LPCWSTR, size_t);
void canopy_forward_recent(const SessionInfo&);

struct CanopySessionRow { const wchar_t* title; const wchar_t* path; const wchar_t* position; };
typedef void (*CanopySessionVisitor)(void*, int, const wchar_t*, const wchar_t*, const wchar_t*);

struct CanopyLibrary {
    static CMainFrame* frame() {
        CWnd* w = AfxGetMainWnd();
        return w && ::IsWindow(w->GetSafeHwnd()) ? DYNAMIC_DOWNCAST(CMainFrame, w) : nullptr;
    }
    static bool private_url(const CStringW& path) {
        CStringW s(path); s.MakeLower();
        int start = s.Find(L"://");
        if (start < 0) return false;
        s = s.Mid(start + 3);
        int end = s.FindOneOf(L"/?#");
        if (end >= 0) s = s.Left(end);
        return s == L"127.0.0.1" || s.Find(L"127.0.0.1:") == 0 ||
            s == L"localhost" || s.Find(L"localhost:") == 0 ||
            s == L"[::1]" || s.Find(L"[::1]:") == 0;
    }
    static bool history_allowed(const CStringW& path) {
        return canopy_history_allowed(path, path.GetLength()) != 0;
    }
    // The start screen, quick menu and modeless library can all coexist.
    struct View {
        uint64_t revision = 0;
        std::vector<SessionInfo> tabs[3];
    };
    static View& view(int mode) {
        static View library, quick, start;
        return mode == 3 ? start : mode == 0 ? library : quick;
    }
    static CStringW label(int tab, const SessionInfo& session, bool quick) {
        if (!quick) return session.Title;
        if (tab != 0) {
            CStringW name = session.Title.IsEmpty() ? session.Path : session.Title;
            name.Replace(L"\t", L" ");
            return name;
        }
        auto& s = AfxGetAppSettings();
        auto* owner = frame();
        if (!owner) return session.Path;
        if (!session.Title.IsEmpty() && StartsWithNoCase(session.Path, L"magnet:")) return session.Title;
        /* MPC_RECENT_LABEL */
        return str;
    }
    static bool same_session(const SessionInfo& a, const SessionInfo& b) {
        return a.Path == b.Path && a.Title == b.Title && a.DVDId == b.DVDId &&
            a.DVDTitle == b.DVDTitle && !memcmp(&a.DVDTimecode, &b.DVDTimecode, sizeof(a.DVDTimecode)) &&
            a.DVDState == b.DVDState && a.Position == b.Position && a.AudioNum == b.AudioNum &&
            a.SubtitleNum == b.SubtitleNum && a.AudioPath == b.AudioPath && a.SubtitlePath == b.SubtitlePath;
    }
    static CStringW position(const SessionInfo& s) {
        CStringW out;
        if (s.DVDId && s.DVDTitle) {
            out.Format(L"%02u,%02u:%02u:%02u", (unsigned)s.DVDTitle,
                (unsigned)s.DVDTimecode.bHours, (unsigned)s.DVDTimecode.bMinutes, (unsigned)s.DVDTimecode.bSeconds);
        } else if (!s.DVDId && s.Position > UNITS) {
            auto secs = s.Position / UNITS;
            out.Format(L"%02lld:%02lld:%02lld", secs / 3600, secs / 60 % 60, secs % 60);
        }
        return out;
    }
    static bool supported(CMainFrame* f) {
        return f && (f->GetPlaybackMode() == PM_FILE || f->GetPlaybackMode() == PM_DVD)
            && !f->m_SessionInfo.Path.IsEmpty() && !private_url(f->m_SessionInfo.Path);
    }
    static std::vector<SessionInfo> history(bool limited) {
        std::vector<SessionInfo> all, result;
        if (limited && !AfxGetAppSettings().bKeepHistory) return result;
        AfxGetMyApp()->m_HistoryFile.GetRecentSessions(all, INT_MAX);
        const size_t limit = limited ? AfxGetAppSettings().iRecentFilesNumber : INT_MAX;
        for (auto& s : all) {
            if (result.size() >= limit) break;
            if (history_allowed(s.Path)) result.push_back(std::move(s));
        }
        return result;
    }
    static std::vector<SessionInfo*> visible(std::list<SessionInfo>& items) {
        std::vector<SessionInfo*> result;
        for (auto& s : items) if (!private_url(s.Path)) result.push_back(&s);
        return result;
    }
    static bool matches(const SessionInfo& s, const CanopySessionRow& row, int tab, bool quick) {
        return row.title && row.path && row.position && label(tab, s, quick) == row.title && s.Path == row.path && position(s) == row.position;
    }
    static bool validate(const std::vector<SessionInfo*>& items, const CanopySessionRow* rows, size_t count, int tab, bool quick) {
        if (items.size() != count || (count && !rows)) return false;
        for (size_t i = 0; i < count; ++i) if (!matches(*items[i], rows[i], tab, quick)) return false;
        // Identical displayed rows can carry different hidden resume data. Reject ambiguous actions.
        for (size_t i = 0; i < count; ++i) for (size_t j = i + 1; j < count; ++j)
            if (items[i]->Path == items[j]->Path && items[i]->Title == items[j]->Title && position(*items[i]) == position(*items[j])) return false;
        return true;
    }
    static void jump_remove(const std::list<SessionInfo>& removed) {
        CComPtr<IApplicationDestinations> dest;
        CComPtr<IApplicationDocumentLists> docs;
        CComPtr<IObjectArray> items;
        if (FAILED(dest.CoCreateInstance(CLSID_ApplicationDestinations, nullptr, CLSCTX_INPROC_SERVER)) ||
            FAILED(docs.CoCreateInstance(CLSID_ApplicationDocumentLists, nullptr, CLSCTX_INPROC_SERVER)) ||
            FAILED(docs->GetList(ADLT_RECENT, 0, IID_PPV_ARGS(&items)))) return;
        UINT count = 0; if (FAILED(items->GetCount(&count))) return;
        for (UINT i = 0; i < count; ++i) {
            CComPtr<IShellItem> item; LPWSTR name = nullptr;
            if (SUCCEEDED(items->GetAt(i, IID_PPV_ARGS(&item))) && SUCCEEDED(item->GetDisplayName(SIGDN_FILESYSPATH, &name))) {
                for (const auto& s : removed) if (!s.Path.CompareNoCase(name)) { dest->RemoveDestination(item); break; }
                CoTaskMemFree(name);
            }
        }
    }
    static void notify_history_remove(const std::list<SessionInfo>& removed) {
        canopy_queue(0x1001a);
        jump_remove(removed);
        auto& last = AfxGetAppSettings().strLastOpenFile;
        for (const auto& s : removed) if (!s.Path.CompareNoCase(last)) { last.Empty(); break; }
    }
    static void load(void* context, CanopySessionVisitor visitor, int* remember, int* relative, int* can_relative, uint64_t* rev, int mode) {
        static uint64_t serial = 0;
        auto& snapshot = view(mode);
        *rev = snapshot.revision = ++serial;
        auto& settings = AfxGetAppSettings();
        *remember = settings.bFavRememberPos; *relative = settings.bFavRelativeDrive; *can_relative = 0;
        auto emit = [&](int tab, const SessionInfo& s) {
            CStringW p = position(s), title = label(tab, s, mode == 1 || mode == 2);
            visitor(context, tab, title, s.Path, p);
        };
        for (auto& rows : snapshot.tabs) rows.clear();
        auto f = frame();
        if (mode != 2) {
            if (mode == 1 && (!f || f->m_eMediaLoadState == MLS_LOADING)) return;
            snapshot.tabs[0] = history(mode != 0);
            for (const auto& s : snapshot.tabs[0]) emit(0, s);
            if (mode != 0) return;
        }
        std::list<SessionInfo> files, dvds; AfxGetMyApp()->m_FavoritesFile.GetFavorites(files, dvds);
        for (const auto& s : files) if (!private_url(s.Path)) { snapshot.tabs[1].push_back(s); emit(1, s); }
        for (const auto& s : dvds) if (!private_url(s.Path)) { snapshot.tabs[2].push_back(s); emit(2, s); }
        if (supported(f)) {
            *can_relative = StartsWith(f->m_SessionInfo.Path, L":\\", 1);
            if (!f->m_PlaybackInfo.FileName.IsEmpty()) visitor(context, 3, f->m_PlaybackInfo.FileName, L"", L"");
            if (!f->m_SessionInfo.Title.IsEmpty()) visitor(context, 3, f->m_SessionInfo.Title, L"", L"");
            visitor(context, 3, f->m_SessionInfo.Path, L"", L"");
        }
    }
    static int change(int action, int tab, const CanopySessionRow* rows, size_t count,
        const size_t* indices, size_t n, const wchar_t* name, const wchar_t* path, int flag1, int flag2, uint64_t rev) {
        auto f = frame(); if (!f) return 0;
        const bool quick = rev == view(1).revision;
        const bool start = rev == view(3).revision;
        auto& snapshot = view(start ? 3 : quick ? 1 : 0);
        if (!rev || rev != snapshot.revision) return 0;
        if (start && (action != 0 || tab != 0)) return 0;
        if (quick && action != 0 && action != 2) return 0;
        if (action == 6) {
            if (!supported(f) || !path || f->m_SessionInfo.Path != path || !name || !*name) return 0;
            SessionInfo s = f->m_SessionInfo; s.CleanPosition(); s.Title = name;
            auto& settings = AfxGetAppSettings();
            settings.bFavRememberPos = !!flag1; settings.bFavRelativeDrive = !!flag2;
            if (flag2 && StartsWith(s.Path, L":\\", 1)) s.Path.SetAt(0, '?');
            if (flag1 && f->GetPlaybackMode() == PM_FILE) {
                s.Position = f->GetPos(); s.AudioNum = f->GetAudioTrackIdx(); s.SubtitleNum = f->GetSubtitleTrackIdx();
            } else if (flag1 && f->GetPlaybackMode() == PM_DVD && f->m_iDVDTitleForHistory > 0) {
                CDVDStateStream stream; stream.AddRef(); CComPtr<IDvdState> state; CComQIPtr<IPersistStream> persist;
                if (f->m_pDVDI && SUCCEEDED(f->m_pDVDI->GetState(&state)) && (persist = state) && SUCCEEDED(OleSaveToStream(persist, (IStream*)&stream))) s.DVDState = stream.m_data;
                s.DVDTitle = f->m_iDVDTitleForHistory; s.DVDTimecode = f->m_SessionInfo.DVDTimecode;
            }
            AfxGetMyApp()->m_FavoritesFile.AppendFavorite(s); return 1;
        }
        if (tab < 0 || tab > 2) return 0;
        std::list<SessionInfo> files, dvds;
        std::vector<SessionInfo> h;
        std::vector<SessionInfo*> items;
        if (tab == 0) { h = history(quick || start); for (auto& s : h) items.push_back(&s); }
        else { AfxGetMyApp()->m_FavoritesFile.GetFavorites(files, dvds); items = visible(tab == 1 ? files : dvds); }
        if (quick && items.empty()) return 0;
        if (!validate(items, rows, count, tab, quick)) return 0;
        const auto& baseline = snapshot.tabs[tab];
        if (baseline.size() != items.size()) return 0;
        for (size_t i = 0; i < items.size(); ++i) if (!same_session(*items[i], baseline[i])) return 0;
        for (size_t i = 0; i < n; ++i) if (!indices || indices[i] >= items.size()) return 0;
        if (action == 0 && n == 1) {
            if (f->m_eMediaLoadState == MLS_LOADING || f->m_eMediaLoadState == MLS_CLOSING) return 0;
            SessionInfo s = *items[indices[0]];
            if (tab == 0) {
                if (canopy_managed_path(s.Path, s.Path.GetLength())) {
                    canopy_forward_recent(s);
                    return 1;
                }
                if (!f->m_wndPlaylistBar.SelectFileInPlaylist(s.Path)) f->m_wndPlaylistBar.Open(s.Path);
                if (!f->OpenCurPlaylistItem()) return 0;
            } else if (tab == 1) f->PlayFavoriteFile(s); else f->PlayFavoriteDVD(s);
            canopy_queue(0x10003); return 1;
        }
        if (action == 2 && tab == 0) {
            if (!AfxGetMyApp()->m_HistoryFile.Clear()) return 0;
            canopy_queue(0x1001a);
            CComPtr<IApplicationDestinations> dest;
            if (SUCCEEDED(dest.CoCreateInstance(CLSID_ApplicationDestinations, nullptr, CLSCTX_INPROC_SERVER))) dest->RemoveAllDestinations();
            AfxGetAppSettings().strLastOpenFile.Empty(); return 1;
        }
        if (action == 3 && tab == 0) {
            std::list<SessionInfo> missing;
            for (auto* s : items) {
                if (s->DVDId && s->Path.GetLength() == 24 && StartsWithNoCase(s->Path, L":\\VIDEO_TS\\VIDEO_TS.IFO", 1)) continue;
                if (!StartsWithNoCase(s->Path, L"magnet:") && !::PathIsURLW(s->Path) && !::PathFileExistsW(s->Path)) missing.push_back(*s);
            }
            if (missing.empty()) return 1;
            if (!AfxGetMyApp()->m_HistoryFile.DeleteSessions(missing)) return 0;
            notify_history_remove(missing); return 1;
        }
        if (action == 1 && n) {
            std::list<SessionInfo> removed;
            for (size_t i = 0; i < n; ++i) removed.push_back(*items[indices[i]]);
            if (tab == 0) {
                if (!AfxGetMyApp()->m_HistoryFile.DeleteSessions(removed)) return 0;
                notify_history_remove(removed); return 1;
            }
            auto& list = tab == 1 ? files : dvds;
            for (auto it = list.begin(); it != list.end();) {
                bool remove = false; for (size_t i = 0; i < n; ++i) if (&*it == items[indices[i]]) { remove = true; break; }
                if (remove) it = list.erase(it); else ++it;
            }
        } else if (action == 4 && tab != 0 && n == 1 && name && *name && path && *path && !private_url(path)) {
            items[indices[0]]->Title = name; items[indices[0]]->Path = path;
        } else if (action == 5 && tab != 0 && n) {
            std::vector<bool> selected(items.size(), false);
            for (size_t i = 0; i < n; ++i) selected[indices[i]] = true;
            if (flag1) {
                for (size_t i = items.size(); i-- > 1;) if (selected[i-1] && !selected[i]) { std::swap(*items[i-1], *items[i]); selected[i-1] = false; selected[i] = true; }
            } else {
                for (size_t i = 1; i < items.size(); ++i) if (selected[i] && !selected[i-1]) { std::swap(*items[i], *items[i-1]); selected[i] = false; selected[i-1] = true; }
            }
        } else return 0;
        AfxGetMyApp()->m_FavoritesFile.SaveFavorites(files, dvds); return 1;
    }
};
extern "C" void canopy_remember_stream(LPCWSTR path, LPCWSTR title) {
    if (!AfxGetAppSettings().bKeepHistory) return;
    SessionInfo item;
    item.Path = path;
    item.Title = title;
    AfxGetMyApp()->m_HistoryFile.SaveSessionInfo(item);
}
extern "C" void canopy_library_load(void* c, CanopySessionVisitor v, int* a, int* b, int* d, uint64_t* r, int mode) { CanopyLibrary::load(c, v, a, b, d, r, mode); }
extern "C" int canopy_library_change(int op, int tab, const CanopySessionRow* rows, size_t count, const size_t* indices, size_t n, const wchar_t* name, const wchar_t* path, int a, int b, uint64_t r) { return CanopyLibrary::change(op, tab, rows, count, indices, n, name, path, a, b, r); }
