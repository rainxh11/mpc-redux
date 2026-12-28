#include "stdafx.h"
#include "MainFrm.h"
#include "bridge.h"
#include <cerrno>
#include <climits>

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
            b.canopyStream == b.m_pSubStream->GetStream() &&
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
            const auto* style = b.m_mode == Bar::TEXTSUB ? b.m_sts.GetStyle(i) : nullptr;
            mpc_cue cue{t.newstart,t.newend,entry.start,entry.end,uint32_t(b.m_list.GetItemData(i)),
                entry.layer,b.m_mode == Bar::VOBSUB,style ? style->charSet : -1,
                text,entry.style,entry.actor,entry.effect,style ? style->fontName.GetString() : L""};
            visit(ctx, &cue);
        }
        return b.canopyRevision;
    }
    static uint64_t styles(uint64_t revision, uint64_t since, void* ctx, mpc_cue_style_visitor visit) {
        auto f = frame();
        if (!f || !visit) return 0;
        CAutoLock lock(&f->m_csSubLock);
        auto& b = f->m_wndSubresyncBar;
        if (!ready(f, b) || b.canopyRevision != revision || b.m_mode != Bar::TEXTSUB) return 0;
        if (since != b.canopyFontRevision) {
            // Include styles defined in the ASS header that no cue uses yet.
            POSITION pos = b.m_sts.m_styles.GetStartPosition();
            while (pos) {
                CString name;
                STSStyle* style = nullptr;
                b.m_sts.m_styles.GetNextAssoc(pos, name, style);
                if (style) visit(ctx, name.GetString(), style->fontName.GetString(), style->charSet);
            }
        }
        return b.canopyFontRevision;
    }
    static bool number(const wchar_t* input, int& out) {
        wchar_t* end = nullptr;
        errno = 0;
        long value = wcstol(input, &end, 10);
        if (errno || end == input || *end) return false;
        out = int(value);
        return true;
    }
    // Values cross the ABI as src/resync.rs Action. F1 through F6 are 1..6.
    enum Action {
        ResetStart = 1, ResetEnd, AnchorStart, AnchorEnd, StartNow, EndNow,
        Separate, Start, End, Text, Style, Layer, Actor, Effect, ResetAll,
        Duplicate, DeleteCue, LowerLayer, RaiseLayer
    };
    static bool edit(uint64_t revision, const size_t* indices, size_t count, int action, const wchar_t* value) {
        auto f = frame();
        if (!f || !value || !indices || !count || action < ResetStart || action > RaiseLayer) return false;
        if (count != 1 && ((action >= Start && action <= Text) || action == ResetAll)) return false;
        int n = 0;
        if (action == Start || action == End || action == Layer) {
            if (!number(value, n) || (action != Layer && (n < -359999999 || n > 359999999))) return false;
        }
        CString style(value);
        if (action == Style) {
            style.Trim();
            if (style.IsEmpty()) return false;
        }
        auto& b = f->m_wndSubresyncBar;
        // Sample the graph outside the subtitle lock, once for the entire selection.
        const auto now = (action == StartNow || action == EndNow) ? f->GetPos() / 10000 : 0;
        {
            CAutoLock lock(&f->m_csSubLock);
            if (!ready(f, b) || b.canopyRevision != revision || count > b.m_subtimes.size() ||
                size_t(b.m_list.GetItemCount()) != b.m_subtimes.size()) return false;
            if (b.m_mode == Bar::VOBSUB && ((action >= End && action <= Effect) ||
                action == Duplicate || action == LowerLayer || action == RaiseLayer)) return false;
            if (action == Duplicate && count > size_t(INT_MAX) - b.m_subtimes.size()) return false;

            // Fail before touching the first row if any later row is stale or invalid.
            for (size_t k = 0; k < count; ++k) {
                const size_t i = indices[k];
                if (i >= b.m_subtimes.size() || (k && indices[k - 1] >= i)) return false;
                if ((action == LowerLayer && b.m_sts[i].layer == INT_MIN) ||
                    (action == RaiseLayer && b.m_sts[i].layer == INT_MAX)) return false;
            }
            if (action == Style && !b.m_sts.m_styles.Lookup(style)) {
                b.m_sts.AddStyle(style, DNew STSStyle());
            }
            // MPC-BE visits structural edits in reverse so pending indices stay valid.
            const bool structural = action == Duplicate || action == DeleteCue;
            for (size_t k = 0; k < count; ++k) {
                const int i = int(indices[structural ? count - 1 - k : k]);
                const auto t = b.m_subtimes[i];
                auto& e = b.m_sts[i];
                switch (action) {
                    case ResetStart: case AnchorStart: b.ModStart(i, t.orgstart, action == ResetStart); break;
                    case ResetEnd: case AnchorEnd: b.ModEnd(i, t.orgend, action == ResetEnd); break;
                    case StartNow: b.ModStart(i, int(now)); break;
                    case EndNow: b.ModEnd(i, int(now)); break;
                    case Separate: b.m_list.SetItemData(i, b.m_list.GetItemData(i) ^ Bar::TSEP); break;
                    case Start: b.ModStart(i, n); break;
                    case End: b.ModEnd(i, n); break;
                    case Text: b.m_sts.SetStr(i, CStringW(value)); break;
                    case Style: e.style = style; break;
                    case Layer: e.layer = n; break;
                    case Actor: e.actor = value; break;
                    case Effect: e.effect = value; break;
                    case ResetAll: b.ResetSubtitle(); break;
                    case Duplicate: {
                        STSEntry copy = e;
                        b.m_sts.InsertAt(i + 1, copy);
                        b.m_subtimes.insert(b.m_subtimes.begin() + i + 1, t);
                        b.m_list.InsertItem(i + 1, b.m_list.GetItemText(i, 0));
                        b.m_list.SetItemText(i + 1, Bar::COL_END, b.m_list.GetItemText(i, Bar::COL_END));
                        b.m_list.SetItemData(i + 1, b.m_list.GetItemData(i));
                        break;
                    }
                    case DeleteCue:
                        b.m_sts.RemoveAt(i);
                        b.m_subtimes.erase(b.m_subtimes.begin() + i);
                        b.m_list.DeleteItem(i);
                        break;
                    case LowerLayer: --e.layer; break;
                    case RaiseLayer: ++e.layer; break;
                }
            }
            if (action >= Text && action != ResetAll) b.UpdateStrings();
            if (structural) f->m_nCurSubtitle = -1;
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
extern "C" uint64_t mpc_cue_styles(uint64_t revision, uint64_t since, void* context, mpc_cue_style_visitor visitor) {
    return CanopyCues::styles(revision, since, context, visitor);
}
extern "C" int32_t mpc_cue_edit(uint64_t revision, const size_t* indices, size_t count, int32_t action, const wchar_t* value) {
    return CanopyCues::edit(revision, indices, count, action, value);
}
