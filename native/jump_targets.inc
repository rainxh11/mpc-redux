// Included inside CanopyBridge. All methods run on the player GUI thread.
struct JumpTarget {
    int32_t kind;
    uint32_t id;
    CString name;
    int64_t ms;
    bool selected;
    bool enabled;
    CString identity;
    int64_t exactTime = 0;
};
struct JumpSnapshot {
    CMainFrame* frame = nullptr;
    int mode = 0;
    CString path;
    const void* graph = nullptr;
    const void* source = nullptr;
    const void* chapters = nullptr;
    const void* dvd = nullptr;
    ULONG dvdTitle = 0;
    uint32_t chapterBase = 0;
    std::vector<JumpTarget> targets;
};
static JumpSnapshot& jump_snapshot() {
    static JumpSnapshot snapshot;
    return snapshot;
}
static bool jump_collect(JumpSnapshot& snapshot) {
    auto* f = frame();
    if (!loaded(f)) return false;
    snapshot.frame = f;
    snapshot.mode = f->GetPlaybackMode();
    snapshot.path = f->m_PlaybackInfo.RenderedPath;
    snapshot.graph = f->m_pGB.p;
    snapshot.source = f->m_pMainSourceFilter.p;
    snapshot.chapters = f->m_pCB.p;
    snapshot.dvd = f->m_pDVDI.p;
    // OnNavigateChapters is called directly, outside the MFC command range.
    // Bound malformed metadata while keeping large valid menus usable.
    constexpr uint64_t maxId = 1000000;
    auto add = [&](int32_t kind, uint64_t id, const CString& name, int64_t ms, bool selected, bool enabled,
                   const CString& identity = CString(), int64_t exactTime = 0) {
        if (id <= maxId) snapshot.targets.push_back({kind, static_cast<uint32_t>(id), name, ms, selected, enabled,
                                                      identity, exactTime});
    };
    if (snapshot.mode == PM_FILE) {
        uint64_t bdCount = f->m_BDPlaylists.size();
        uint64_t formatCount = f->m_YtDlp.GetFormatsCount() > 1 ? f->m_YtDlp.GetFormatsCount() : 0;
        if (bdCount) {
            uint64_t i = 0;
            for (const auto& item : f->m_BDPlaylists) {
                if (i > maxId) break;
                add(1, i++, GetFileName(item.m_strFileName), item.Duration() / 10000,
                    item.m_strFileName == snapshot.path, true, item.m_strFileName, item.Duration());
            }
        } else if (formatCount) {
            for (uint64_t i = 0; i < formatCount && i <= maxId; ++i) {
                UINT flags = 0;
                const LPCWSTR desc = f->m_YtDlp.GetFormatDesc(static_cast<UINT>(i), flags);
                const LPCWSTR url = f->m_YtDlp.GetMainStreamUrl(static_cast<UINT>(i));
                if (!desc || !url) continue;
                add(2, i, CString(desc), -1, snapshot.path == url, !!f->m_pMS, CString(url));
            }
        }
        if (f->m_pCB) {
            const ULONG count = f->m_pCB->ChapGetCount();
            if (count > 1) {
                REFERENCE_TIME now = f->GetPos();
                const DWORD selected = f->m_pCB->ChapLookup(&now, nullptr);
                // The handler consumes both prefixes even when the menu shows
                // only BD entries; use its offset so this cannot select a format.
                const uint64_t base = bdCount + formatCount;
                if (base > maxId) return true;
                snapshot.chapterBase = static_cast<uint32_t>(base);
                for (ULONG i = 0; i < count && base + i <= maxId; ++i) {
                    REFERENCE_TIME time = 0;
                    CComBSTR text;
                    if (FAILED(f->m_pCB->ChapGet(i, &time, &text))) continue;
                    CString name(text);
                    name.Replace(L'\t', L' ');
                    add(3, base + i, name, time / 10000, i == selected, !!f->m_pMS, CString(), time);
                }
            }
        }
        return true;
    }
    if (snapshot.mode == PM_DVD) {
        if (!f->m_pDVDI || !f->m_pDVDC) return false;
        ULONG volumes = 0, volume = 0, titles = 0, count = 0, uops = 0;
        DVD_DISC_SIDE side;
        DVD_PLAYBACK_LOCATION2 location = {};
        if (FAILED(f->m_pDVDI->GetDVDVolumeInfo(&volumes, &volume, &side, &titles)) ||
            FAILED(f->m_pDVDI->GetCurrentLocation(&location)) || !location.TitleNum ||
            FAILED(f->m_pDVDI->GetNumberOfChapters(location.TitleNum, &count)) ||
            FAILED(f->m_pDVDI->GetCurrentUOPS(&uops))) return false;
        snapshot.dvdTitle = location.TitleNum;
        for (uint64_t i = 1; i <= titles && i - 1 <= maxId; ++i) {
            CString name;
            name.Format(ResStr(IDS_AG_TITLE), static_cast<UINT>(i));
            add(4, i - 1, name, -1, i == location.TitleNum, !(uops & UOP_FLAG_Play_Title));
        }
        for (uint64_t i = 1; i <= count && static_cast<uint64_t>(titles) + i - 1 <= maxId; ++i) {
            CString chapter, name;
            chapter.Format(ResStr(IDS_AG_CHAPTER), static_cast<UINT>(i));
            // Include the title in the public identity: the same ordinal in a
            // newly selected title is a different destination.
            name.Format(L"%u: %s", location.TitleNum, chapter.GetString());
            add(5, static_cast<uint64_t>(titles) + i - 1, name, -1,
                i == location.ChapterNum, !(uops & UOP_FLAG_Play_Chapter));
        }
        return true;
    }
    if (snapshot.mode == PM_CAPTURE && AfxGetAppSettings().iDefaultCaptureDevice == 1) {
        CComQIPtr<IBDATuner> tuner = f->m_pGB.p;
        const auto& s = AfxGetAppSettings();
        for (const auto& channel : s.m_DVBChannels) {
            const int pref = channel.GetPrefNumber();
            if (pref >= 0) add(6, static_cast<uint32_t>(pref), channel.GetName(), -1,
                               pref == s.nDVBLastChannel, !!tuner);
        }
        return true;
    }
    return false;
}
static int jump_targets(void* context,
                        void (*visit)(void*, int32_t, uint32_t, const wchar_t*, int64_t, int32_t, int32_t)) {
    jump_snapshot() = {};
    if (!visit) return 0;
    JumpSnapshot snapshot;
    if (!jump_collect(snapshot)) return 0;
    jump_snapshot() = snapshot;
    // Visit an independent copy so a reentrant snapshot does not invalidate names.
    for (const auto& target : snapshot.targets) {
        visit(context, target.kind, target.id, target.name.GetString(), target.ms,
              target.selected, target.enabled);
    }
    return 1;
}
static int jump_chapter() {
    const auto& snapshot = jump_snapshot();
    auto* f = frame();
    if (!loaded(f) || f != snapshot.frame || f->GetPlaybackMode() != PM_FILE ||
        !f->m_pCB || snapshot.chapters != f->m_pCB.p || snapshot.graph != f->m_pGB.p) return -1;
    REFERENCE_TIME now = f->GetPos();
    const DWORD index = f->m_pCB->ChapLookup(&now, nullptr);
    if (index >= f->m_pCB->ChapGetCount() || index > 1000000) return -1;
    return static_cast<int>(snapshot.chapterBase + index);
}
static int jump_select(int32_t kind, uint32_t id) {
    const JumpSnapshot previous = jump_snapshot();
    if (!previous.frame) return 0;
    JumpSnapshot current;
    if (!jump_collect(current) || previous.frame != current.frame || previous.mode != current.mode ||
        previous.path != current.path || previous.graph != current.graph || previous.source != current.source ||
        previous.chapters != current.chapters || previous.dvd != current.dvd ||
        previous.dvdTitle != current.dvdTitle) return 0;
    const JumpTarget* before = nullptr;
    const JumpTarget* after = nullptr;
    for (const auto& t : previous.targets) if (t.kind == kind && t.id == id) {
        if (before) return 0;
        before = &t;
    }
    for (const auto& t : current.targets) if (t.kind == kind && t.id == id) {
        if (after) return 0;
        after = &t;
    }
    if (!before || !after || before->name != after->name || before->ms != after->ms ||
        before->identity != after->identity || before->exactTime != after->exactTime || !after->enabled) return 0;
    // Native falls through on the current BD/format and can open a playlist row.
    if ((kind == 1 || kind == 2) && after->selected) return 1;
    current.frame->OnNavigateChapters(ID_NAVIGATE_CHAP_SUBITEM_START + id);
    return 1;
}
