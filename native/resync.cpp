#include "stdafx.h"
#include "MainFrm.h"
#include "bridge.h"
#include <cerrno>

// The native bar is kept hidden. Its CSimpleTextSubtitle, timing anchors and
// interpolation are also used by MPC-BE's previous/next cue commands.
struct CanopyCues {
    using Bar = CPlayerSubresyncBar;
    static CMainFrame* frame() {
        return DYNAMIC_DOWNCAST(CMainFrame, AfxGetMainWnd());
    }
    static void session(bool begin) {
        auto f = frame();
        if (!f || !IsWindow(f->m_wndSubresyncBar.GetSafeHwnd())) return;
        CAutoLock lock(&f->m_csSubLock);
        auto& bar = f->m_wndSubresyncBar;
        if (begin) ++bar.canopyEditors;
        else if (bar.canopyEditors) --bar.canopyEditors;
        if (!bar.canopyEditors && !AfxGetAppSettings().fUseSybresync) {
            bar.SetSubtitle(nullptr, 0);
            f->m_nCurSubtitle = -1;
            f->m_lSubtitleShift = 0;
        } else if (f->m_eMediaLoadState == MLS_LOADED && f->m_pCAP) {
            bar.SetSubtitle(f->m_pCurrentSubStream, f->m_pCAP->GetFPS());
        }
    }
    static bool ready(CMainFrame* f, Bar& b) {
        return f->m_eMediaLoadState == MLS_LOADED && f->m_pCAP && b.canopyEditors &&
            b.m_pSubStream && b.m_pSubStream.p == f->m_pCurrentSubStream.p &&
            b.m_mode != Bar::NONE && b.m_sts.GetCount() == b.m_subtimes.size();
    }
    static uint64_t list(void* ctx, void (*visit)(void*, const mpc_cue*)) {
        auto f = frame();
        if (!f) return 0;
        CAutoLock lock(&f->m_csSubLock);
        auto& b = f->m_wndSubresyncBar;
        if (!ready(f, b)) return 0;
        if (visit) for (int i = 0; i < b.m_list.GetItemCount() && size_t(i) < b.m_subtimes.size(); ++i) {
            const auto& t = b.m_subtimes[i];
            const auto& entry = b.m_sts[i];
            CString text = b.m_sts.GetStrW(i, true);
            if (b.m_mode == Bar::VOBSUB) {
                text.Format(L"VOB %s / Cell %s%s", b.m_list.GetItemText(i, Bar::COL_VOBID).GetString(),
                    b.m_list.GetItemText(i, Bar::COL_CELLID).GetString(),
                    b.m_list.GetItemText(i, Bar::COL_FORCED).IsEmpty() ? L"" : L" / Forced");
            }
            mpc_cue cue{t.newstart,t.newend,entry.start,entry.end,uint32_t(b.m_list.GetItemData(i)),
                entry.layer,b.m_mode == Bar::VOBSUB,text,entry.style,entry.actor,entry.effect};
            visit(ctx, &cue);
        }
        return b.canopyRevision;
    }
    static bool number(const wchar_t* input, int& out) {
        wchar_t* end = nullptr;
        errno = 0;
        long value = wcstol(input, &end, 10);
        if (errno || end == input || *end) return false;
        out = int(value);
        return true;
    }
    static bool edit(uint64_t revision, size_t index, int action, const wchar_t* value) {
        auto f = frame();
        if (!f || !value) return false;
        auto& b = f->m_wndSubresyncBar;
        auto now = (action == 5 || action == 6) ? f->GetPos() / 10000 : 0;
        {
            CAutoLock lock(&f->m_csSubLock);
            if (!ready(f,b) || b.canopyRevision != revision || index >= b.m_subtimes.size()) return false;
            int i = int(index), n = 0;
            const auto t = b.m_subtimes[i];
            auto& e = b.m_sts[i];
            if (b.m_mode == Bar::VOBSUB && action >= 9 && action <= 14) return false;
            switch (action) {
                case 1: case 3: b.ModStart(i, t.orgstart, action == 1); break;
                case 2: case 4: b.ModEnd(i, t.orgend, action == 2); break;
                case 5: b.ModStart(i, int(now)); break;
                case 6: b.ModEnd(i, int(now)); break;
                case 7: b.m_list.SetItemData(i, b.m_list.GetItemData(i) ^ Bar::TSEP); break;
                case 8: case 9:
                    if (!number(value,n) || n < -359999999 || n > 359999999) return false;
                    if (action == 8) b.ModStart(i,n);
                    else b.ModEnd(i,n);
                    break;
                case 10: b.m_sts.SetStr(i, CStringW(value)); break;
                case 11: {
                    CString style(value);
                    style.Trim();
                    if (style.IsEmpty()) return false;
                    if (!b.m_sts.m_styles.Lookup(style)) b.m_sts.AddStyle(style, DNew STSStyle());
                    e.style = style;
                    break;
                }
                case 12:
                    if (!number(value,n)) return false;
                    e.layer = n;
                    break;
                case 13: e.actor = value; break;
                case 14: e.effect = value; break;
                case 15: b.ResetSubtitle(); break;
                case 16: {
                    STSEntry copy = e;
                    b.m_sts.InsertAt(i + 1, copy);
                    b.m_subtimes.insert(b.m_subtimes.begin() + i + 1, t);
                    b.m_list.InsertItem(i + 1, b.m_list.GetItemText(i, 0));
                    b.m_list.SetItemData(i + 1, b.m_list.GetItemData(i));
                    break;
                }
                case 17:
                    b.m_sts.RemoveAt(i);
                    b.m_subtimes.erase(b.m_subtimes.begin() + i);
                    b.m_list.DeleteItem(i);
                    break;
                default: return false;
            }
            if (action >= 10 && action != 15) b.UpdateStrings();
            if (action == 16 || action == 17) f->m_nCurSubtitle = -1;
            b.UpdatePreview();
            if (!b.IsWindowVisible()) b.SaveSubtitle();
        }
        if (f->m_pCAP && f->GetMediaState() != State_Running) f->m_pCAP->Paint(false);
        return true;
    }
};

extern "C" void mpc_cue_session(int32_t begin) { CanopyCues::session(begin != 0); }
extern "C" uint64_t mpc_cues(void* context, void (*visitor)(void*, const mpc_cue*)) {
    return CanopyCues::list(context, visitor);
}
extern "C" int32_t mpc_cue_edit(uint64_t revision, size_t index, int32_t action, const wchar_t* value) {
    return CanopyCues::edit(revision, index, action, value);
}
