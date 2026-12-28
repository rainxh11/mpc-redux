#include "stdafx.h"
#include "MainFrm.h"
#include "Subtitles/RTS.h"
#include <algorithm>
#include <cmath>
#include <memory>
#include <set>
#include <vector>

// Mirrors Values in track_styles.rs. Keep all other ASS fields (including
// asymmetric outlines and shadows) in the original STSStyle until edited.
struct TrackStyleValues {
    double size, spacing, angle, scaleX, scaleY, outline, shadow;
    int weight, charset, italic, underline, strikeout, border, alignment, relative;
    int margins[4], colors[4], opacity[4];
};

struct CanopyTrackStyles {
    struct Row {
        CString name;
        STSStyle saved, preview;
    };
    CComPtr<ISubStream> stream;
    int selection = -1;
    std::vector<Row> rows;

    static CMainFrame* frame() {
        auto* window = AfxGetMainWnd();
        return window && ::IsWindow(window->GetSafeHwnd()) ? DYNAMIC_DOWNCAST(CMainFrame, window) : nullptr;
    }
    static TrackStyleValues values(const STSStyle& s) {
        TrackStyleValues v{};
        v.size = s.fontSize;
        v.spacing = s.fontSpacing;
        v.angle = int(std::fmod(std::fmod(s.fontAngleZ, 360.) + 360., 360.));
        v.scaleX = int(s.fontScaleX);
        v.scaleY = int(s.fontScaleY);
        v.outline = (std::min)(s.outlineWidthX, s.outlineWidthY);
        v.shadow = (std::min)(s.shadowDepthX, s.shadowDepthY);
        v.weight = s.fontWeight;
        v.charset = s.charSet;
        v.italic = !!s.fItalic;
        v.underline = !!s.fUnderline;
        v.strikeout = !!s.fStrikeOut;
        v.border = s.borderStyle;
        v.alignment = s.scrAlignment;
        v.relative = s.relativeTo;
        v.margins[0] = s.marginRect.left;
        v.margins[1] = s.marginRect.right;
        v.margins[2] = s.marginRect.top;
        v.margins[3] = s.marginRect.bottom;
        for (int i = 0; i < 4; ++i) {
            const auto c = s.colors[i];
            v.colors[i] = (GetRValue(c) << 16) | (GetGValue(c) << 8) | GetBValue(c);
            v.opacity[i] = 255 - s.alpha[i];
        }
        return v;
    }

    static bool merge(STSStyle& s, const TrackStyleValues& v, const wchar_t* face) {
        const auto old = values(s);
        // Existing ASS values can exceed the dialog's limits. Validate edits
        // only, so editing the color never normalizes an authored transform.
        const auto valid = [](double n, double before, double low, double high) {
            return n == before || (std::isfinite(n) && n >= low && n <= high);
        };
        if (!valid(v.size, old.size, 0.01, 10000) || !valid(v.spacing, old.spacing, -100, 100)
                || !valid(v.angle, old.angle, 0, 359) || !valid(v.scaleX, old.scaleX, -10000, 10000)
                || !valid(v.scaleY, old.scaleY, -10000, 10000) || !valid(v.outline, old.outline, 0, 100)
                || !valid(v.shadow, old.shadow, 0, 100) || !valid(v.weight, old.weight, 0, 1000)
                || !valid(v.charset, old.charset, 0, 255) || !valid(v.border, old.border, 0, 1)
                || !valid(v.alignment, old.alignment, 1, 9) || !valid(v.relative, old.relative, 0, 2)
                || !face || (s.fontName != face && (!*face || wcslen(face) >= LF_FACESIZE))) return false;
        for (int i = 0; i < 4; ++i) {
            if (!valid(v.margins[i], old.margins[i], -10000, 10000)
                    || v.opacity[i] < 0 || v.opacity[i] > 255 || v.colors[i] < 0 || v.colors[i] > 0xffffff) return false;
        }

        s.fontName = face;
        s.fontSize = v.size;
        s.fontWeight = v.weight;
        s.charSet = v.charset;
        if (v.italic != old.italic) s.fItalic = !!v.italic;
        if (v.underline != old.underline) s.fUnderline = !!v.underline;
        if (v.strikeout != old.strikeout) s.fStrikeOut = !!v.strikeout;
        s.fontSpacing = v.spacing;
        if (v.angle != old.angle) s.fontAngleZ = v.angle;
        if (v.scaleX != old.scaleX) s.fontScaleX = v.scaleX;
        if (v.scaleY != old.scaleY) s.fontScaleY = v.scaleY;
        s.borderStyle = v.border;
        if (v.outline != old.outline) s.outlineWidthX = s.outlineWidthY = v.outline;
        if (v.shadow != old.shadow) s.shadowDepthX = s.shadowDepthY = v.shadow;
        s.scrAlignment = v.alignment;
        s.relativeTo = static_cast<STSStyle::RelativeTo>(v.relative);
        s.marginRect = CRect(v.margins[0], v.margins[2], v.margins[1], v.margins[3]);
        for (int i = 0; i < 4; ++i) {
            const int c = v.colors[i];
            if (c != old.colors[i]) s.colors[i] = RGB(c >> 16, c >> 8, c);
            s.alpha[i] = BYTE(255 - v.opacity[i]);
        }
        return true;
    }

    bool begin() {
        auto* f = frame();
        if (!f) return false;
        CAutoLock lock(&f->m_csSubLock);
        auto* rts = dynamic_cast<CRenderedTextSubtitle*>(f->m_pCurrentSubStream.p);
        if (!rts || !f->m_pCAP || f->m_eMediaLoadState != MLS_LOADED || f->m_iSubtitleSel < 0) return false;
        stream = f->m_pCurrentSubStream;
        selection = f->m_iSubtitleSel;
        append_styles(rts);
        return !rows.empty();
    }

    // Resync can add a style while this modeless editor holds unsaved drafts.
    // The dialog sorts its own sidebar. Native indices must remain stable.
    void append_styles(CRenderedTextSubtitle* rts) {
        if (rows.size() == rts->m_styles.GetCount()) return;
        std::set<CString> known;
        for (const auto& row : rows) known.insert(row.name);
        POSITION pos = rts->m_styles.GetStartPosition();
        while (pos) {
            CString name;
            STSStyle* style = nullptr;
            rts->m_styles.GetNextAssoc(pos, name, style);
            if (style && !known.count(name)) rows.push_back({name, *style, *style});
        }
    }
    bool refresh() {
        auto* f = frame();
        if (!f) return false;
        CAutoLock lock(&f->m_csSubLock);
        if (!valid(f)) return false;
        auto* rts = dynamic_cast<CRenderedTextSubtitle*>(stream.p);
        if (!rts) return false;
        append_styles(rts);
        return true;
    }

    bool active(CMainFrame* f) const {
        return f->m_eMediaLoadState == MLS_LOADED && f->m_pCAP && f->m_iSubtitleSel == selection
            && stream.p == f->m_pCurrentSubStream.p;
    }
    STSStyle* lookup(const Row& row) const {
        auto* rts = dynamic_cast<CRenderedTextSubtitle*>(stream.p);
        STSStyle* value = nullptr;
        return rts && rts->m_styles.Lookup(row.name, value) ? value : nullptr;
    }
    // Resync saves by copying its entire subtitle back to the renderer. Mirror
    // each edit without resetting its cue anchors, sorting or interpolated times.
    void write(CMainFrame* f, Row& row, STSStyle& current, const STSStyle& style) {
        auto& bar = f->m_wndSubresyncBar;
        STSStyle* copy = nullptr;
        if (bar.m_pSubStream.p == stream.p && bar.m_sts.m_styles.Lookup(row.name, copy) && copy) {
            if (copy->fontName != style.fontName || copy->charSet != style.charSet) ++bar.canopyFontRevision;
            *copy = style;
        }
        current = row.preview = style;
    }

    bool valid(CMainFrame* f) const {
        if (!active(f)) return false;
        for (const auto& r : rows) {
            auto* current = lookup(r);
            if (!current || *current != r.preview) return false;
        }
        return true;
    }
    int status() const {
        auto* f = frame();
        if (!f) return 0;
        CAutoLock lock(&f->m_csSubLock);
        if (!valid(f)) return 0;
        return AfxGetAppSettings().fUseDefaultSubtitlesStyle ? 2 : 1;
    }

    bool preview(size_t index, const TrackStyleValues* values, const wchar_t* face) {
        auto* f = frame();
        if (!f || index >= rows.size()) return false;
        {
            CAutoLock lock(&f->m_csSubLock);
            if (!active(f)) return false;
            auto& row = rows[index];
            auto* current = lookup(row);
            if (!current || *current != row.preview) return false;
            STSStyle draft = *current;
            if (values) {
                if (!merge(draft, *values, face)) return false;
            } else {
                // Match CPPageSubStyle::OnBnClickedButton2, including ASS
                // transforms and blur that have no dedicated editor control.
                draft.SetDefault();
            }
            if (draft == *current) return true;
            write(f, row, *current, draft);
        }
        // Same invalidation path as PPageSubStyle::OnApply, including a paint
        // when paused. Never edit AfxGetAppSettings().subdefstyle here.
        f->UpdateSubDefaultStyle();
        return true;
    }

    bool apply() {
        auto* f = frame();
        if (!f || !status()) return false;
        f->UpdateSubtitle(false, false);
        {
            CAutoLock lock(&f->m_csSubLock);
            if (!active(f)) return false;
            for (auto& row : rows) {
                auto* current = lookup(row);
                if (!current) return false;
                // SetSubtitle can resolve Auto on the Default style.
                const STSStyle accepted = *current;
                write(f, row, *current, accepted);
                row.saved = accepted;
            }
        }
        f->InvalidateSubtitle();
        if (f->m_pCAP && f->GetMediaState() != State_Running) f->m_pCAP->Paint(false);
        return true;
    }

    void cancel() {
        auto* f = frame();
        if (!f) return;
        bool refresh = false;
        {
            CAutoLock lock(&f->m_csSubLock);
            // Never undo a later file reload or edits made by another tool.
            for (auto& row : rows) {
                if (row.preview == row.saved) continue;
                auto* current = lookup(row);
                if (!current || *current != row.preview) continue;
                write(f, row, *current, row.saved);
                refresh = active(f);
            }
        }
        if (refresh) f->UpdateSubDefaultStyle();
    }
};

extern "C" CanopyTrackStyles* mpc_track_styles_begin(size_t* count) {
    auto session = std::make_unique<CanopyTrackStyles>();
    if (!session->begin()) return nullptr;
    *count = session->rows.size();
    return session.release();
}
extern "C" int mpc_track_styles_status(const CanopyTrackStyles* session) { return session->status(); }
extern "C" int mpc_track_styles_refresh(CanopyTrackStyles* session, size_t* count) {
    if (!session || !count || !session->refresh()) return 0;
    *count = session->rows.size();
    return AfxGetAppSettings().fUseDefaultSubtitlesStyle ? 2 : 1;
}
extern "C" int mpc_track_style_reset(CanopyTrackStyles* session, size_t index) {
    return session && session->preview(index, nullptr, nullptr);
}
extern "C" int mpc_track_style_get(const CanopyTrackStyles* session, size_t index,
        const wchar_t** name, const wchar_t** face, TrackStyleValues* values) {
    if (index >= session->rows.size()) return 0;
    const auto& row = session->rows[index];
    *name = row.name.GetString();
    *face = row.preview.fontName.GetString();
    *values = CanopyTrackStyles::values(row.preview);
    return 1;
}
extern "C" int mpc_track_style_preview(CanopyTrackStyles* session, size_t index,
        const TrackStyleValues* values, const wchar_t* face) {
    return session && values && session->preview(index, values, face);
}
extern "C" int mpc_track_styles_apply(CanopyTrackStyles* session) { return session->apply(); }
extern "C" void mpc_track_styles_close(CanopyTrackStyles* session) {
    session->cancel();
    delete session;
}
