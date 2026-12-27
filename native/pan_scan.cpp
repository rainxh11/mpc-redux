#include "stdafx.h"
#include "MainFrm.h"
#include "SettingsDefines.h"

// Synchronous calls on the player thread. Reserve the last command for Edit.
using PresetVisitor = void (*)(void*, LPCWSTR, size_t);
static constexpr size_t maxPresets = ID_PANNSCAN_PRESETS_END - ID_PANNSCAN_PRESETS_START;

struct CanopyPanScan {
    static CMainFrame* frame() {
        auto wnd = AfxGetMainWnd();
        return wnd && IsWindow(wnd->GetSafeHwnd()) ? DYNAMIC_DOWNCAST(CMainFrame, wnd) : nullptr;
    }

    static bool activate(size_t index) {
        auto f = frame();
        if (!f || f->m_eMediaLoadState != MLS_LOADED || f->m_bAudioOnly ||
            index >= maxPresets || index >= size_t(AfxGetAppSettings().m_pnspresets.GetCount())) {
            return false;
        }
        f->OnViewPanNScanPresets(ID_PANNSCAN_PRESETS_START + static_cast<UINT>(index));
        return true;
    }

    // Write only the settings owned by this window. Deleting the old section
    // also removes obsolete trailing entries after a deletion or reorder.
    static bool write(const CStringArray& rows) {
        auto& profile = AfxGetProfile();
        CString previous;
        if (!profile.DeleteSection(IDS_R_PNSPRESETS) &&
            profile.ReadString(IDS_R_PNSPRESETS, L"Preset0", previous)) {
            return false;
        }
        for (int i = 0; i < rows.GetCount(); ++i) {
            CString key;
            key.Format(L"Preset%d", i);
            if (!profile.WriteString(IDS_R_PNSPRESETS, key, rows[i])) return false;
        }
        return true;
    }
};

extern "C" int mpc_pan_scan_list(void* context, PresetVisitor visit) {
    try {
        if (!visit || !CanopyPanScan::frame()) return 0;
        const auto& rows = AfxGetAppSettings().m_pnspresets;
        for (INT_PTR i = 0; i < rows.GetCount(); ++i) {
            const auto& row = rows[i];
            visit(context, row.GetString(), row.GetLength());
        }
        return 1;
    } catch (...) {
        return 0;
    }
}

extern "C" int mpc_pan_scan_save(LPCWSTR const* rows, size_t count) {
    try {
        if (!CanopyPanScan::frame() || count > maxPresets || (count && !rows)) return 0;
        CStringArray draft;
        for (size_t i = 0; i < count; ++i) {
            if (!rows[i] || !*rows[i] || wcspbrk(rows[i], L"\r\n")) return 0;
            draft.Add(rows[i]);
        }
        auto& current = AfxGetAppSettings().m_pnspresets;
        if (!CanopyPanScan::write(draft)) {
            CanopyPanScan::write(current);
            return 0;
        }
        current.Copy(draft);
        return 1;
    } catch (...) {
        return 0;
    }
}

extern "C" int mpc_pan_scan_activate(size_t index) {
    try {
        return CanopyPanScan::activate(index);
    } catch (...) {
        return 0;
    }
}
