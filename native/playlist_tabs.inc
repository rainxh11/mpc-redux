// Appended to PlayerPlaylistBar.cpp. GPUI only keeps tab IDs across events,
// never a pointer or index into either of the player's two parallel vectors.
using TabVisitor = void (*)(void*, UINT, UINT, size_t, LPCWSTR);

int CPlayerPlaylistBar::CanopyChangeTab(UINT action, UINT id, const CString& strGetName,
                                      CString* suggestion)
{
    if (action == 0x10009) {
        const auto it = std::find_if(m_tabs.begin(), m_tabs.end(),
            [id](const tab_t& tab) { return tab.id == id; });
        if (it == m_tabs.end()) return -1;
        if (GetCurTab().id == id) return 1;
        SavePlaylist();
        curPlayList.m_nFocused_idx = TGetFocusedElement();
        m_nCurPlayListIndex = static_cast<size_t>(it - m_tabs.begin());
        if (IsWindowVisible()) TEnsureVisible(static_cast<int>(m_nCurPlayListIndex));
        TSelectTab();
        return 1;
    }
    if (id != GetCurTab().id) return -1;
    if (action >= 0x1000C && m_nCurPlayListIndex == 0) return 0;
    if (action == 0x1000E || action == 0x1000F) {
        // Index zero is the permanent main playlist. Playback follows the tab
        // ID and the original CPlaylist object, even if its position changes.
        const size_t i = m_nCurPlayListIndex;
        const size_t next = action == 0x1000E ? i - 1 : i + 1;
        if (!next || next >= m_tabs.size()) return 0;
        std::swap(m_tabs[i], m_tabs[next]);
        std::swap(m_pls[i], m_pls[next]);
        m_nCurPlayListIndex = next;
        TSelectTab();
        return 1;
    }
    if (action < 0x1000A || action > 0x1000D) return 0;
    if (action == 0x1000D) {
        // Only delete a playlist file under the native profile. Imported tab
        // settings must never turn Delete into removal of an arbitrary path.
        const CString& file = GetCurTab().mpcpl_fn;
        if (suggestion || file.IsEmpty() || file.FindOneOf(L"/\\:") >= 0 ||
            GetFileExt(file).CompareNoCase(L".mpcpl") ||
            std::count_if(m_tabs.begin(), m_tabs.end(), [&file](const tab_t& tab) {
                return !tab.mpcpl_fn.CompareNoCase(file);
            }) != 1) return 0;
    } else if (!suggestion && (strGetName.IsEmpty() || strGetName.FindOneOf(L";|\r\n") >= 0)) {
        return 0;
    }

    CString strDefName;
    bool bNewExplorer = false;
    switch (ID_PLSMENU_ADD_PLAYLIST + action - 0x1000A) {
        /* TOnMenu actions */
        default: return 0;
    }
    Refresh();
    TCalcLayout();
    TDrawBar();
    EnsureVisible(FindPos(bNewExplorer ? 0 : curPlayList.m_nFocused_idx));
    return 1;
}

struct CanopyPlaylistTabs {
    static CPlayerPlaylistBar* current() {
        auto* wnd = AfxGetMainWnd();
        auto* frame = wnd && ::IsWindow(wnd->GetSafeHwnd()) ? DYNAMIC_DOWNCAST(CMainFrame, wnd) : nullptr;
        if (!frame) return nullptr;
        auto& bar = frame->m_wndPlaylistBar;
        if (bar.m_tabs.size() != bar.m_pls.size() || bar.m_nCurPlayListIndex >= bar.m_tabs.size()) return nullptr;
        return &bar;
    }

    static int list(void* context, TabVisitor visit) {
        auto* bar = current();
        if (!bar || !visit) return 0;
        for (size_t i = 0; i < bar->m_tabs.size(); ++i) {
            const auto& tab = bar->m_tabs[i];
            const UINT flags = (i == bar->m_nCurPlayListIndex ? 1 : 0) |
                (tab.type == CPlayerPlaylistBar::PL_EXPLORER ? 2 : 0);
            visit(context, tab.id, flags, bar->m_pls[i]->GetCount(), tab.name.GetString());
        }
        // Ask the original allocation loops for the first available names.
        for (UINT action = 0x1000A; action <= 0x1000B; ++action) {
            CString suggested;
            if (bar->CanopyChangeTab(action, bar->GetCurTab().id, L"", &suggested) != 1) return 0;
            visit(context, 0, action, 0, suggested.GetString());
        }
        return 1;
    }

    static int change(UINT action, UINT id, LPCWSTR name) {
        auto* bar = current();
        if (!bar || !name) return 0;
        return bar->CanopyChangeTab(action, id, name);
    }

    static int options(UINT* tab_id, UINT* flags, UINT* sort) {
        auto* bar = current();
        if (!bar || !tab_id || !flags || !sort) return 0;
        const auto& tab = bar->GetCurTab();
        const auto& s = AfxGetAppSettings();
        const bool explorer = tab.type == CPlayerPlaylistBar::PL_EXPLORER;
        *tab_id = tab.id;
        *flags = (explorer ? 1u : 0u) | (s.bShufflePlaylistItems ? 2u : 0u) |
            (explorer && (tab.sort >> 8) ? 4u : 0u) |
            (s.bPlaylistNextOnError ? 8u : 0u) | (s.bPlaylistSkipInvalid ? 16u : 0u) |
            (s.bPlaylistDetermineDuration ? 32u : 0u) | (s.bHidePlaylistFullScreen ? 64u : 0u) |
            (s.bShowPlaylistSearchBar ? 128u : 0u) | (s.bShowPlaylistTooltip ? 256u : 0u);
        *sort = 0;
        if (explorer) {
            switch (tab.sort & 0xF) {
                case CPlayerPlaylistBar::NAME: *sort = 1; break;
                case CPlayerPlaylistBar::DATE: *sort = 2; break;
                case CPlayerPlaylistBar::DATE_CREATED: *sort = 3; break;
                case CPlayerPlaylistBar::SIZE: *sort = 4; break;
            }
        }
        return 1;
    }

    static int edit(UINT tab_id, UINT action, UINT item_id) {
        auto* bar = current();
        if (!bar) return 0;
        if (bar->GetCurTab().id != tab_id) return -1;
        auto& tab = bar->GetCurTab();
        auto& list = bar->GetCurPlayList();
        auto& s = AfxGetAppSettings();
        const bool explorer = tab.type == CPlayerPlaylistBar::PL_EXPLORER;
        const bool basic = tab.type == CPlayerPlaylistBar::PL_BASIC;
        if (!explorer && !basic) return 0;
        POSITION item = nullptr;
        if (action == 13 || action == 20 || action == 21) {
            for (POSITION pos = list.GetHeadPosition(); pos;) {
                const POSITION candidate = pos;
                if (list.GetNext(pos).m_id == item_id) { item = candidate; break; }
            }
            if (!item) return -1;
        }
        // SavePlaylist writes (and may delete) this profile file. Reject imported
        // paths and shared names before invoking any operation that saves it.
        if (basic && (action == 1 || action == 5 || action == 6 || action == 7 ||
                      action == 8 || action == 11 || action == 12 || action == 13 ||
                      action == 20 || action == 21)) {
            const CString& file = tab.mpcpl_fn;
            if (file.IsEmpty() || file.FindOneOf(L"/\\:") >= 0 ||
                GetFileExt(file).CompareNoCase(L".mpcpl") ||
                std::count_if(bar->m_tabs.begin(), bar->m_tabs.end(), [&file](const CPlayerPlaylistBar::tab_t& t) {
                    return !t.mpcpl_fn.CompareNoCase(file);
                }) != 1) return 0;
        }
        if (action >= 1 && action <= 4 && explorer) {
            if (list.IsEmpty()) return 0;
            const CPlayerPlaylistBar::SORT sorts[] = { CPlayerPlaylistBar::NAME,
                CPlayerPlaylistBar::DATE, CPlayerPlaylistBar::DATE_CREATED, CPlayerPlaylistBar::SIZE };
            const auto sort = sorts[action - 1];
            if ((tab.sort & 0xF) != sort) {
                tab.sort = ((tab.sort >> 8) << 8) | sort;
                bar->TSaveSettings();
                bar->TFillPlaylist();
            }
            return 1;
        }
        if (action == 6 && explorer) {
            if (list.IsEmpty()) return 0;
            tab.sort = (!(tab.sort >> 8) << 8) | (tab.sort & 0xF);
            bar->TSaveSettings();
            bar->TFillPlaylist();
            return 1;
        }
        if (basic && (action == 1 || action == 5 || action == 6 || action == 8)) {
            if (action == 1) list.SortByName();
            else if (action == 5) list.SortByPath();
            else if (action == 6) list.ReverseSort();
            else list.SortById();
            bar->SetupList();
            bar->SavePlaylist();
            bar->EnsureVisible(list.GetPos(), true);
            return 1;
        }
        if (basic && action == 7) { bar->Randomize(); return 1; }
        if (action == 9) { s.bShufflePlaylistItems = !s.bShufflePlaylistItems; return 1; }
        if (explorer && action == 10) {
            if (list.IsEmpty()) return 0;
            CString selected_path;
            POSITION focused = list.FindIndex(bar->TGetFocusedElement());
            if (focused) selected_path = list.GetAt(focused).m_fi.GetPath();
            auto path = list.GetHead().m_fi.GetPath();
            if (!path.IsEmpty() && LastChar(path) == L'<') {
                path.TrimRight(L'<');
                list.RemoveAll();
                bar->TParseFolder(::PathFileExistsW(path) ? path : CString(L".\\"));
            } else {
                list.RemoveAll();
                bar->TParseFolder(L".\\");
            }
            bar->Refresh();
            if (!bar->SelectFileInPlaylist(selected_path)) bar->EnsureVisible(list.GetHeadPosition());
            return 1;
        }
        if (basic && action == 11) { bar->RemoveMissingFiles(); return 1; }
        if (basic && action == 12) {
            const bool closes = list.GetPos() && bar->m_nCurPlaybackListId == tab.id &&
                bar->m_pMainFrame->GetLoadState() == MLS_LOADED;
            if (bar->Empty()) bar->CloseMedia();
            return closes ? 2 : 1;
        }
        if (basic && action == 13) {
            const int index = bar->FindItem(item);
            if (index < 0) return 0;
            const bool closes = list.GetPos() == item && bar->m_nCurPlaybackListId == tab.id &&
                bar->m_pMainFrame->GetLoadState() == MLS_LOADED;
            const bool wasPlaying = list.RemoveAt(item);
            bar->m_list.DeleteItem(index);
            bar->m_list.SetItemState(-1, 0, LVIS_SELECTED);
            bar->m_list.SetItemState(std::max(std::min(index, bar->m_list.GetItemCount() - 1), 0), LVIS_SELECTED, LVIS_SELECTED);
            bar->ResizeListColumn();
            bar->SavePlaylist();
            bar->UpdateList();
            if (wasPlaying) bar->CloseMedia();
            return closes ? 2 : 1;
        }
        if (action == 14) s.bPlaylistNextOnError = !s.bPlaylistNextOnError;
        else if (action == 15) s.bPlaylistSkipInvalid = !s.bPlaylistSkipInvalid;
        else if (action == 16 && basic) s.bPlaylistDetermineDuration = !s.bPlaylistDetermineDuration;
        else if (action == 17) s.bHidePlaylistFullScreen = !s.bHidePlaylistFullScreen;
        else if (action == 18) {
            s.bShowPlaylistSearchBar = !s.bShowPlaylistSearchBar;
            bar->ResizeListColumn();
            bar->TCalcLayout();
            bar->TCalcREdit();
            bar->TDrawBar();
            bar->TDrawSearchBar();
        } else if (action == 19) s.bShowPlaylistTooltip = !s.bShowPlaylistTooltip;
        else if (basic && (action == 20 || action == 21)) {
            POSITION adjacent = item;
            if (action == 20) list.GetPrev(adjacent); else list.GetNext(adjacent);
            if (!adjacent) return 0;
            const POSITION playing = list.GetPos();
            CPlaylistItem tmp = list.GetAt(item);
            list.GetAt(item) = list.GetAt(adjacent);
            list.GetAt(adjacent) = tmp;
            if (playing == item) list.SetPos(adjacent);
            else if (playing == adjacent) list.SetPos(item);
            bar->SetupList();
            bar->SavePlaylist();
            bar->EnsureVisible(adjacent, true);
            return 1;
        } else return 0;
        return 1;
    }

    static bool navigate(UINT id) {
        auto* bar = current();
        if (!bar || bar->GetCurTab().type != CPlayerPlaylistBar::PL_EXPLORER) return false;
        auto& list = bar->GetCurPlayList();
        for (POSITION pos = list.GetHeadPosition(); pos;) {
            const POSITION item = pos;
            const auto& entry = list.GetNext(pos);
            if (entry.m_id != id) continue;
            if (!entry.m_bDirectory) return false;
            bar->EnsureVisible(item);
            return bar->TNavigate();
        }
        return false;
    }
};

extern "C" int mpc_playlist_tabs(void* context, TabVisitor visit) {
    try { return CanopyPlaylistTabs::list(context, visit); }
    catch (CException* error) { error->Delete(); } catch (...) {}
    return 0;
}

extern "C" int mpc_playlist_tab_change(UINT action, UINT id, LPCWSTR name) {
    try { return CanopyPlaylistTabs::change(action, id, name); }
    catch (CException* error) { error->Delete(); } catch (...) {}
    return 0;
}

extern "C" int mpc_playlist_navigate(UINT id) {
    try { return CanopyPlaylistTabs::navigate(id); }
    catch (CException* error) { error->Delete(); } catch (...) {}
    return 0;
}

extern "C" int mpc_playlist_options(UINT* tab_id, UINT* flags, UINT* sort) {
    try { return CanopyPlaylistTabs::options(tab_id, flags, sort); }
    catch (CException* error) { error->Delete(); } catch (...) {}
    return 0;
}

extern "C" int mpc_playlist_edit(UINT tab_id, UINT action, UINT item_id) {
    try { return CanopyPlaylistTabs::edit(tab_id, action, item_id); }
    catch (CException* error) { error->Delete(); } catch (...) {}
    return 0;
}
