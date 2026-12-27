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
