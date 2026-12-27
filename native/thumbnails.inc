// Included after CMainFrame::CreateSnapShotFileName by overlay-thumbnails.ps1.
// All graph calls run on MPC-BE's STA. A poll advances at most one sample,
// yielding to GPUI and the original EC_STEP_COMPLETE handler between steps.
struct CanopyExportOptions {
    uint64_t epoch;
    int sheet, rows, columns, width, quality, compression, format, subtitles, canDraw;
};

struct CanopyThumbnails {
    /* MPC_PROGRESS */
    inline static uint64_t graphEpoch = 0;
    inline static CanopyThumbnails* active = nullptr;
    static constexpr int infoheight = 70, margin = 10;

    CanopyExportOptions options{};
    CMainFrame* m_pMainFrm = nullptr;
    CStringW path, m_ErrorMsg;
    bool replace = false, paused = false, stepping = false;
    OAFilterState playback = State_Stopped;
    long volume = 0;
    REFERENCE_TIME position = 0, duration = 0, rt = 0;
    ULONGLONG started = 0;
    CSize framesize{0, 0}, dar{0, 0}, thumbsize{0, 0};
    int width = 0, height = 0, cols = 0, rows = 0, dibsize = 0, m_iProgress = 0;
    std::unique_ptr<BYTE[]> dib, thumb;
    SubPicDesc spd{};
    CCritSec csSubLock;
    RECT bbox{};
    CResampleRGB32 Resample;

    static CMainFrame* frame() {
        auto* w = AfxGetMainWnd();
        return w && ::IsWindow(w->GetSafeHwnd()) ? DYNAMIC_DOWNCAST(CMainFrame, w) : nullptr;
    }
    static void copy(const CStringW& text, wchar_t* buffer, size_t cap) {
        if (!buffer || !cap) return;
        const size_t n = (std::min)(size_t(text.GetLength()), cap - 1);
        wmemcpy(buffer, text.GetString(), n);
        buffer[n] = 0;
    }
    static CStringW validate(CMainFrame* f, bool sheet) {
        if (!f || f->m_eMediaLoadState != MLS_LOADED || f->m_bAudioOnly)
            return L"Open a video before saving images.";
        if (!f->IsRendererCompatibleWithSaveImage())
            return ResStr(f->m_bShockwaveGraph ? IDS_SCREENSHOT_ERROR_SHOCKWAVE : IDS_SCREENSHOT_ERROR_MADVR);
        if (sheet) {
            if (f->GetPlaybackMode() != PM_FILE || !f->m_pMS || !f->m_pMC || !f->m_pFS || !f->m_pBA)
                return L"The current source or renderer cannot step through video frames.";
            if (f->GetDur() <= 0) return ResStr(IDS_MAINFRM_54);
            if (f->GetBufferingProgress()) return L"Wait for buffering to finish before creating thumbnails.";
        } else {
            const auto state = f->GetMediaState();
            if (state != State_Paused && state != State_Running) return L"Start or pause playback to save a frame.";
        }
        return CStringW();
    }
    static bool defaults(bool sheet, CanopyExportOptions& opts, wchar_t* output, size_t capacity) {
        auto* f = frame();
        const CStringW error = validate(f, sheet);
        if (!error.IsEmpty()) { copy(error, output, capacity); return false; }
        const auto& s = AfxGetAppSettings();
        opts = {graphEpoch, int(sheet), std::clamp(s.iThumbRows, 1, 20), std::clamp(s.iThumbCols, 1, 10),
            std::clamp(s.iThumbWidth, APP_THUMBWIDTH_MIN, APP_THUMBWIDTH_MAX), std::clamp(s.iThumbQuality, 70, 100),
            std::clamp(s.iThumbLevelPNG, 1, 9), s.strSnapShotExt == L".bmp" ? 0 : s.strSnapShotExt == L".jpg" ? 1 : 2,
            int(s.bSnapShotSubtitles), int(f->m_pCurrentSubStream != nullptr)};
        CStringW suggested = f->CreateSnapShotFileName();
        if (sheet) {
            CStringW prefix = GetFileName(f->GetCurFileName());
            if (f->m_YtDlp.GetFormatsCount()) prefix = f->m_YtDlp.GetFilename();
            FixFilename(prefix);
            prefix += L"_thumbs";
            suggested = GetCombineFilePath(GetFolderPath(suggested), MakeSnapshotFileName(prefix));
        }
        copy(suggested, output, capacity);
        return true;
    }
    bool begin(const CanopyExportOptions& opts, LPCWSTR destination, bool overwrite) {
        m_pMainFrm = frame();
        if (opts.epoch != graphEpoch || active) {
            m_ErrorMsg = L"The video changed or an export is already in progress.";
            return false;
        }
        m_ErrorMsg = validate(m_pMainFrm, opts.sheet != 0);
        if (!m_ErrorMsg.IsEmpty()) return false;
        constexpr LPCWSTR formats[] = {L".bmp", L".jpg", L".png"};
        if (!destination || !*destination || opts.format < 0 || opts.format >= int(std::size(formats))
                || GetFileExt(destination).CompareNoCase(formats[opts.format]) != 0
                || opts.rows < 1 || opts.rows > 20 || opts.columns < 1 || opts.columns > 10
                || opts.width < APP_THUMBWIDTH_MIN || opts.width > APP_THUMBWIDTH_MAX
                || opts.quality < 70 || opts.quality > 100 || opts.compression < 1 || opts.compression > 9) {
            m_ErrorMsg = L"Invalid image path or export settings.";
            return false;
        }
        path = destination;
        options = opts;
        replace = overwrite;
        auto& s = AfxGetAppSettings();
        s.strSnapShotExt = formats[opts.format];
        s.strSnapShotPath = GetFolderPath(path);
        s.iThumbQuality = opts.quality;
        s.iThumbLevelPNG = opts.compression;
        if (opts.canDraw) s.bSnapShotSubtitles = opts.subtitles != 0;
        if (opts.sheet) {
            width = s.iThumbWidth = opts.width;
            rows = s.iThumbRows = opts.rows;
            cols = s.iThumbCols = opts.columns;
        }
        active = this;
        return true;
    }

    void prepare() {
        /* MPC_PREPARE */
        m_iProgress = 1;
    }
    void sample(int i) {
        const CStringW strTime = ReftimeToString2(rt);
        HRESULT hr = S_OK;
        /* MPC_FRAME */
        ++m_iProgress;
    }
    void finish() {
        /* MPC_FINISH */
        save(dib.get(), dibsize);
    }
    // A canceled or failed export must leave the chosen destination intact.
    void save(BYTE* bytes, long size) {
        GUID id{};
        wchar_t name[40]{};
        m_iProgress = PROGRESS_E_SAVE;
        if (FAILED(CoCreateGuid(&id)) || !StringFromGUID2(id, name, int(std::size(name)))) return;
        const CStringW temp = GetCombineFilePath(GetFolderPath(path), CStringW(name) + GetFileExt(path));
        if (!m_pMainFrm->SaveDIB(temp, bytes, size)
                || !::MoveFileExW(temp, path, MOVEFILE_WRITE_THROUGH | (replace ? MOVEFILE_REPLACE_EXISTING : 0))) {
            ::DeleteFileW(temp);
            return;
        }
        m_iProgress = PROGRESS_COMPLETED;
        m_pMainFrm->SendStatusCompactPath(path);
        m_pMainFrm->m_OSD.DisplayMessage(OSD_TOPLEFT,
            ResStr(options.sheet ? IDS_OSD_THUMBS_SAVED : IDS_OSD_IMAGE_SAVED), 3000);
    }
    int fail(LPCWSTR message) {
        m_ErrorMsg = message;
        return m_iProgress = PROGRESS_E_FAIL;
    }
    int advance() {
        auto* f = m_pMainFrm;
        if (options.epoch != graphEpoch || active != this || frame() != f || f->m_eMediaLoadState != MLS_LOADED)
            return fail(L"The video changed during export.");
        if (!options.sheet) {
            CSimpleBlock<BYTE> image;
            if (f->GetCurrentFrame(image, m_ErrorMsg) != S_OK || !image.Size()) return PROGRESS_E_FAIL;
            f->RenderCurrentSubtitles(image.Data());
            save(image.Data(), image.Size());
        } else if (!m_iProgress) {
            playback = f->GetMediaState();
            if (playback != State_Paused) {
                f->SendMessageW(WM_COMMAND, ID_PLAY_PAUSE);
                if (f->GetMediaState() != State_Paused) return fail(L"Could not pause playback.");
            }
            paused = true;
            position = f->GetPos();
            volume = f->m_wndToolBar.Volume;
            f->m_pBA->get_Volume(&volume);
            f->m_pBA->put_Volume(-10000);
            f->m_nVolumeBeforeFrameStepping = -10000;
            prepare();
        } else if (m_iProgress > cols * rows) {
            finish();
        } else if (!stepping) {
            // Same evenly spaced timestamps as the worker without overflowing
            // REFERENCE_TIME on a malformed, near-INT64_MAX duration.
            const int divisor = cols * rows + 1;
            rt = duration / divisor * m_iProgress + duration % divisor * m_iProgress / divisor;
            if (!f->ValidateSeek(rt, f->m_wndSeekBar.GetRange()))
                return fail(L"This part of the video has not finished buffering.");
            f->SeekTo(rt, false);
            f->m_bFrameSteppingActive = true;
            started = GetTickCount64();
            stepping = true;
            if (f->m_pFS->Step(2, nullptr) != S_OK) return fail(L"The renderer could not step to the next video frame.");
        } else if (!f->m_bFrameSteppingActive) {
            stepping = false;
            sample(m_iProgress);
        } else if (GetTickCount64() - started > 15000) {
            return fail(L"The renderer did not return a video frame within 15 seconds.");
        }
        return m_iProgress;
    }
    void restore(bool closing = false) {
        if (active != this) return;
        active = nullptr;
        auto* f = m_pMainFrm;
        if (!paused || options.epoch != graphEpoch || frame() != f || f->m_eMediaLoadState != MLS_LOADED) return;
        paused = false;
        if (stepping && f->m_bFrameSteppingActive && f->m_pFS) f->m_pFS->CancelStep();
        f->m_bFrameSteppingActive = false;
        if (f->m_pBA) f->m_pBA->put_Volume(volume);
        f->m_nVolumeBeforeFrameStepping = volume;
        f->SeekTo(position, false);
        if (!closing && playback == State_Running) f->SendMessageW(WM_COMMAND, ID_PLAY_PLAY);
        if (!closing && playback == State_Stopped) f->SendMessageW(WM_COMMAND, ID_PLAY_STOP);
    }
    static void closing(CMainFrame* f) {
        if (active && active->m_pMainFrm == f) active->restore(true);
        ++graphEpoch;
    }
    CStringW error(int code) const {
        if (!m_ErrorMsg.IsEmpty()) return m_ErrorMsg;
        if (code == PROGRESS_E_MEMORY) return ResStr(IDS_MAINFRM_56);
        if (code == PROGRESS_E_VIDSIZE) return ResStr(IDS_MAINFRM_55);
        if (code == PROGRESS_E_SAVE) return ResStr(IDS_MAINFRM_53);
        return L"Could not capture the current video frame.";
    }
};

extern "C" int mpc_export_defaults(int sheet, CanopyExportOptions* opts, wchar_t* text, size_t cap) {
    return CanopyThumbnails::defaults(sheet != 0, *opts, text, cap);
}
extern "C" CanopyThumbnails* mpc_export_begin(const CanopyExportOptions* opts, LPCWSTR path,
        int replace, wchar_t* error, size_t cap) {
    auto job = std::make_unique<CanopyThumbnails>();
    if (!job->begin(*opts, path, replace != 0)) {
        CanopyThumbnails::copy(job->m_ErrorMsg, error, cap);
        return nullptr;
    }
    return job.release();
}
extern "C" int mpc_export_poll(CanopyThumbnails* job, wchar_t* error, size_t cap) {
    int progress;
    try {
        progress = job->advance();
    } catch (CException* e) {
        e->Delete();
        progress = CanopyThumbnails::PROGRESS_E_FAIL;
    } catch (const std::bad_alloc&) {
        progress = CanopyThumbnails::PROGRESS_E_MEMORY;
    }
    if (progress < 0) CanopyThumbnails::copy(job->error(progress), error, cap);
    return progress;
}
extern "C" void mpc_export_close(CanopyThumbnails* job) {
    job->restore();
    delete job;
}
