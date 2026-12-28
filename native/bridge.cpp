#include "stdafx.h"
#include "MainFrm.h"
#include "bridge.h"
#include "WicUtils.h"
#include "filters/switcher/AudioSwitcher/IAudioSwitcherFilter.h"
#include "filters/transform/MpaDecFilter/MpaDecFilter.h"
#include "audio_processing.h"
#include "filters/switcher/AudioSwitcher/audio_origin.h"
#include "Subtitles/RTS.h"
#include "Subtitles/SubtitleHelpers.h"
#include "SubPic/MemSubPic.h"
#include "DSUtil/DSUtil.h"
#include "DSUtil/FileHandle.h"
#include "DSUtil/DXVAState.h"
#include <moreuuids.h>
#include <clsids.h>
#include <algorithm>
#include <limits>
#include <vector>
#include "interface_style.inc"

extern "C" int canopy_submit_thumbnail(HWND, int, UINT, UINT, const BYTE*, int, int, size_t);

// CMainFrame grants this adapter friendship in the build overlay.
struct CanopyBridge {
    struct Track {
        CString name;
        bool external;
        bool selected;
        CString path;
        // Subtitle rows have three different numbering schemes. Preserve
        // them when enumerating instead of recounting the splitter on click.
        int splitter = -1;  // IAMStreamSelect index, including non-subtitle pins
        int provider = -1;  // MPC-BE's flattened m_pSubStreams ordinal
        int language = -1;  // local provider stream or DirectVobSub language
    };
    static CMainFrame* frame() {
        CWnd* wnd = AfxGetMainWnd();
        return wnd && ::IsWindow(wnd->GetSafeHwnd()) ? DYNAMIC_DOWNCAST(CMainFrame, wnd) : nullptr;
    }
    static void restore_on_top() {
        if (auto f = frame()) f->SetAlwaysOnTop(AfxGetAppSettings().iOnTop);
    }
    static bool has_tv_tuner() {
        auto f = frame();
        return f && f->m_pAMTuner;
    }
    static CSize movie_size() {
        auto f = frame();
        return loaded(f) && !f->m_bAudioOnly ? f->GetVideoSize() : CSize(0,0);
    }
    static int information(bool stats, int i, wchar_t* out, size_t cap) {
        static const UINT fields[] = {IDS_INFOBAR_TITLE, IDS_INFOBAR_AUTHOR, IDS_INFOBAR_COPYRIGHT,
            IDS_INFOBAR_RATING, IDS_INFOBAR_DESCRIPTION, IDS_INFOBAR_LOCATION, IDS_INFOBAR_VIDEO,
            IDS_INFOBAR_AUDIO, IDS_INFOBAR_SUBTITLES, IDS_INFOBAR_DOMAIN};
        static const UINT metrics[] = {IDS_AG_FRAMERATE, IDS_STATSBAR_SYNC_OFFSET, IDS_AG_FRAMES,
            IDS_STATSBAR_JITTER, IDS_AG_BUFFERS, IDS_STATSBAR_BITRATE};
        auto f = frame();
        if (!loaded(f) || i<0 || size_t(i)>=(stats ? std::size(metrics) : std::size(fields))) return 0;
        CString label = ResStr(stats ? metrics[i] : fields[i]);
        CString value;
        (stats ? f->m_wndStatsBar : f->m_wndInfoBar).GetLine(label, value);
        if (value.IsEmpty()) return 1;
        value.Replace(L'\n', L' ');
        value.Remove(L'\r');
        label.TrimRight(L": ");
        copy(label + L"\t" + value, out, cap);
        return 1;
    }
    static int bar(int style, wchar_t* out, size_t cap) {
        auto f=frame();
        return loaded(f) && copy(f->GetTextForBar(style),out,cap);
    }
    static int hold(bool start, int flags) {
        auto f = frame();
        if (!f) return 0;
        if (!start) return f->CancelLeftLongPressSpeed(true);
        f->BeginLeftLongPressSpeed(flags, CPoint(0,0));
        return 0;
    }
    static void apply(CString id) {
        auto f = frame();
        if (!f) return;
        auto& s = AfxGetAppSettings();
        if (id == L"bClosedCaptions") f->SetClosedCaptions(s.bClosedCaptions);
        if (id == L"nVolumeStep") f->m_wndToolBar.m_volctrl.SetPageSize(s.nVolumeStep);
        if (id == L"ShowOSD.Enable") {
            if (s.ShowOSD.Enable) {
                f->m_OSD.Start(f->m_pOSDWnd);
                f->OSDBarSetPos();
                f->m_OSD.ClearMessage(false);
            } else f->m_OSD.Stop();
        }
        if (id == L"bKeepHistory" && !s.bKeepHistory) {
            CComPtr<IApplicationDestinations> dest;
            if (SUCCEEDED(dest.CoCreateInstance(CLSID_ApplicationDestinations, nullptr, CLSCTX_INPROC_SERVER)))
                dest->RemoveAllDestinations();
        }
    }
    static bool loaded(CMainFrame* f) { return f && f->m_eMediaLoadState == MLS_LOADED; }
    static bool thumbnail(HWND hwnd, bool live, UINT width, UINT height) {
        auto f = frame();
        if (!loaded(f) || !width || !height) return false;
        if (f->m_bAudioOnly) {
            CComPtr<IWICBitmap> cover = live ? f->m_pMainBitmap : f->m_pMainBitmapSmall;
            UINT w = 0, h = 0;
            if (!cover || FAILED(cover->GetSize(&w, &h)) || !w || !h || w > 4096 || h > 4096) return false;
            std::vector<BYTE> pixels(w * h * 4);
            if (FAILED(cover->CopyPixels(nullptr, w * 4, UINT(pixels.size()), pixels.data()))) return false;
            return canopy_submit_thumbnail(hwnd, live, width, height, pixels.data(), w, -int(h), pixels.size()) != 0;
        }
        // GetCurrentFrame can pause the graph. Only borrow the displayed image,
        // including any subtitles already composed by the active presenter.
        CSimpleBlock<BYTE> dib;
        CString error;
        if (f->GetDisplayedImage(dib, error) != S_OK || dib.Size() < sizeof(BITMAPINFOHEADER)) return false;
        const auto* info = reinterpret_cast<const BITMAPINFOHEADER*>(dib.Data());
        if (info->biSize != sizeof(*info) || info->biBitCount != 32 || info->biCompression != BI_RGB) return false;
        return canopy_submit_thumbnail(hwnd, live, width, height, dib.Data() + sizeof(*info),
            info->biWidth, info->biHeight, dib.Size() - sizeof(*info)) != 0;
    }
    static uint32_t dvd_commands() {
        auto f = frame();
        ULONG blocked = 0;
        if (!loaded(f) || f->GetPlaybackMode() != PM_DVD || !f->m_pDVDI ||
            FAILED(f->m_pDVDI->GetCurrentUOPS(&blocked))) return 0;
        uint32_t allowed = 0;
        auto include = [&](UINT id) { allowed |= 1u << (id - ID_NAVIGATE_TITLEMENU); };
        for (UINT id = ID_NAVIGATE_TITLEMENU; id <= ID_NAVIGATE_CHAPTERMENU; ++id) {
            if (!(blocked & (UOP_FLAG_ShowMenu_Title << (id - ID_NAVIGATE_TITLEMENU)))) include(id);
        }
        ULONG buttons = 0, current = 0;
        if (!(blocked & UOP_FLAG_Select_Or_Activate_Button)
            && SUCCEEDED(f->m_pDVDI->GetCurrentButton(&buttons, &current)) && buttons) {
            for (UINT id = ID_NAVIGATE_MENU_LEFT; id <= ID_NAVIGATE_MENU_ACTIVATE; ++id) include(id);
        }
        if (f->m_iDVDDomain == DVD_DOMAIN_VideoManagerMenu || f->m_iDVDDomain == DVD_DOMAIN_VideoTitleSetMenu) {
            if (!(blocked & UOP_FLAG_ReturnFromSubMenu)) include(ID_NAVIGATE_MENU_BACK);
            if (!(blocked & UOP_FLAG_Resume)) include(ID_NAVIGATE_MENU_LEAVE);
        }
        return allowed;
    }
    static bool dvd_pointer(HWND ui, CPoint point, bool activate) {
        auto f = frame();
        if (!loaded(f) || f->GetPlaybackMode() != PM_DVD || !f->m_pDVDI || !f->m_pDVDC) return false;
        // Match CMainFrame::OnMouseMove and OnLButtonDown. The DVD navigator
        // handles the aspect ratio, zoom and pan within the renderer's viewport.
        const CRect video = f->m_wndView.GetVideoRect();
        ::MapWindowPoints(ui, f->m_wndView.GetSafeHwnd(), &point, 1);
        if (!video.PtInRect(point)) return false;
        point -= video.TopLeft();
        if (activate) return SUCCEEDED(f->m_pDVDC->ActivateAtPosition(point));
        ULONG button = 0;
        return SUCCEEDED(f->m_pDVDI->GetButtonAtPosition(point, &button)) && button
            && SUCCEEDED(f->m_pDVDC->SelectButton(button));
    }
    static int copy(const CString& s, wchar_t* out, size_t cap) {
        if (!out || !cap) return 0;
        size_t n = (std::min)(static_cast<size_t>(s.GetLength()), cap - 1);
        wmemcpy(out, s.GetString(), n); out[n] = 0;
        return n == static_cast<size_t>(s.GetLength());
    }
    static int external_languages(int count, int embedded) {
        // With embedded tracks, the last DVS slot selects the source filter.
        return embedded > 0 && count > 0 ? count - 1 : count;
    }
    template<class Filter>
    static bool dvs_visibility(Filter* dvs, bool hide) {
        bool actual = !hide;
        return SUCCEEDED(dvs->put_HideSubtitles(hide)) &&
            SUCCEEDED(dvs->get_HideSubtitles(&actual)) && actual == hide;
    }
    static bool load_dvs_subtitle(CMainFrame* f, const wchar_t* path) {
        int previous = -1, actual = -1;
        bool hidden = false;
        const auto filter = f->m_pDVS;
        auto* dvs = filter.p;
        const bool haveLanguage = SUCCEEDED(dvs->get_SelectedLanguage(&previous));
        const bool haveVisibility = SUCCEEDED(dvs->get_HideSubtitles(&hidden));
        // A failed replacement may still have changed the filter. Do not
        // attribute a new provider to the previously loaded path.
        f->canopyDvsSubtitlePath = CString();
        if (SUCCEEDED(dvs->put_FileName(const_cast<wchar_t*>(path))) &&
            SUCCEEDED(dvs->put_SelectedLanguage(0)) &&
            SUCCEEDED(dvs->get_SelectedLanguage(&actual)) && actual == 0 &&
            dvs_visibility(dvs, true) && dvs_visibility(dvs, false)) {
            if (frame() != f || f->m_pDVS.p != dvs) return false;
            f->canopyDvsSubtitlePath = path;
            return true;
        }
        int count = 0;
        if (haveLanguage && previous >= 0 && SUCCEEDED(dvs->get_LanguageCount(&count)) && previous < count)
            dvs->put_SelectedLanguage(previous);
        if (haveVisibility) dvs->put_HideSubtitles(hidden);
        return false;
    }
    static bool subtitles(CMainFrame* f, std::vector<Track>& tracks, int* activeSplitter = nullptr) {
        if (!loaded(f)) return false;
        const bool capture = f->GetPlaybackMode() == PM_CAPTURE && AfxGetAppSettings().iDefaultCaptureDevice == 1;
        if (f->GetPlaybackMode() != PM_FILE && !capture) return false;
        if (f->m_pDVS) {
            int count = 0, selected = 0;
            bool hidden = false;
            if (FAILED(f->m_pDVS->get_LanguageCount(&count)) || count < 0 ||
                FAILED(f->m_pDVS->get_SelectedLanguage(&selected)) ||
                FAILED(f->m_pDVS->get_HideSubtitles(&hidden))) return false;
            // Collect splitter rows once. Whether there are any determines
            // whether the last DVS slot is a language or the splitter itself.
            std::vector<Track> embedded;
            CComQIPtr<IAMStreamSelect> ss = f->m_pMainSourceFilter.p;
            DWORD n = 0;
            if (ss) {
                if (FAILED(ss->Count(&n)) || n > INT32_MAX) return false;
                for (DWORD i = 0; i < n; ++i) {
                    DWORD group = 0, flags = 0;
                    WCHAR* name = nullptr;
                    if (FAILED(ss->Info(i, nullptr, &flags, nullptr, &group, &name, nullptr, nullptr))) {
                        CoTaskMemFree(name);
                        return false;
                    }
                    if (group == SUBTITLE_GROUP) {
                        const bool enabled = (flags & (AMSTREAMSELECTINFO_ENABLED | AMSTREAMSELECTINFO_EXCLUSIVE)) != 0;
                        if (enabled && activeSplitter && *activeSplitter < 0) *activeSplitter = static_cast<int>(i);
                        const bool active = !hidden && selected == count - 1 && enabled;
                        embedded.push_back({name ? name : L"", false, active, CString(),
                                            static_cast<int>(i), -1, count - 1});
                    }
                    CoTaskMemFree(name);
                }
            }
            const int external_count = external_languages(count, !embedded.empty());
            if (external_count != 1) f->canopyDvsSubtitlePath = CString();
            for (int i = 0; i < external_count; ++i) {
                WCHAR* name = nullptr;
                f->m_pDVS->get_LanguageName(i, &name);
                // DVS does not expose a reliable per-language origin. Only
                // attach a path when this graph has one external language.
                tracks.push_back({name ? name : L"", true, !hidden && selected == i,
                                  external_count == 1 ? f->canopyDvsSubtitlePath : CString(), -1, -1, i});
                CoTaskMemFree(name);
            }
            tracks.insert(tracks.end(), embedded.begin(), embedded.end());
            return true;
        }
        int internal = 0, selected_internal = -1;
        if (!AfxGetAppSettings().fDisableInternalSubtitles) {
            CComQIPtr<IAMStreamSelect> ss = f->m_pMainSourceFilter.p;
            DWORD count = 0;
            if (ss) {
                if (FAILED(ss->Count(&count)) || count > INT32_MAX) return false;
                CLSID clsid = GetCLSID(f->m_pMainSourceFilter);
                if (count && (clsid == CLSID_HaaliSplitter || clsid == CLSID_HaaliSplitterAR)) --count;
                for (DWORD i = 0; i < count; ++i) {
                    DWORD group = 0, flags = 0; WCHAR* name = nullptr;
                    // Skipping a failed row could shift every later ordinal.
                    if (FAILED(ss->Info(i, nullptr, &flags, nullptr, &group, &name, nullptr, nullptr))) {
                        CoTaskMemFree(name);
                        return false;
                    }
                    if (group == SUBTITLE_GROUP) {
                        if (selected_internal < 0 && (flags & (AMSTREAMSELECTINFO_ENABLED | AMSTREAMSELECTINFO_EXCLUSIVE))) {
                            selected_internal = internal;
                            if (activeSplitter) *activeSplitter = static_cast<int>(i);
                        }
                        tracks.push_back({name ? name : L"", false, false, CString(), static_cast<int>(i), 0, 0});
                        ++internal;
                    }
                    CoTaskMemFree(name);
                }
            }
        }
        auto it = f->m_pSubStreams.cbegin();
        if (internal && it != f->m_pSubStreams.cend()) ++it;
        int provider = internal ? 1 : 0;
        for (; it != f->m_pSubStreams.cend(); ++it) {
            ISubStream* stream = *it;
            if (!stream) continue;
            // The overlay registers auto-loaded and manually loaded files,
            // including each provider created when loading an MKS file.
            const auto origin = f->canopySubtitlePaths.find(stream);
            const bool external = origin != f->canopySubtitlePaths.end();
            const CString path = external ? origin->second : CString();
            const int count = stream->GetStreamCount();
            if (count < 0 || count > INT32_MAX - provider) return false;
            for (int i = 0; i < count; ++i) {
                WCHAR* name = nullptr;
                stream->GetStreamInfo(i, &name, nullptr);
                tracks.push_back({name ? name : L"", external, false, path, -1, provider++, i});
                CoTaskMemFree(name);
            }
        }
        int selected = -1;
        if (AfxGetAppSettings().fEnableSubtitles && f->m_iSubtitleSel >= 0) {
            // GetSubtitleTrackIdx's mapping, using the flags from the same
            // snapshot as the names. The first provider represents the splitter.
            selected = !f->m_iSubtitleSel && selected_internal >= 0
                ? selected_internal : f->m_iSubtitleSel + (internal ? internal - 1 : 0);
        }
        if (selected >= 0 && static_cast<size_t>(selected) < tracks.size()) tracks[selected].selected = true;
        return true;
    }
    static int open(const wchar_t* path) {
        auto f = frame(); if (!f || !path || !*path || f->m_eMediaLoadState == MLS_LOADING || f->m_eMediaLoadState == MLS_CLOSING) return 0;
        f->m_wndPlaylistBar.Open(CString(path));
        return !!f->OpenCurPlaylistItem(INVALID_TIME, wcsncmp(path, L"http://127.0.0.1:", 17) != 0);
    }
    static int files(const wchar_t* const* paths, size_t count, bool append, int64_t start) {
        auto f = frame();
        if (!f || !paths || !count || f->m_eMediaLoadState == MLS_LOADING || f->m_eMediaLoadState == MLS_CLOSING) return 0;
        std::list<CString> names;
        for (size_t i = 0; i < count; ++i) {
            if (!paths[i] || !*paths[i]) return 0;
            names.emplace_back(paths[i]);
        }
        auto& bar = f->m_wndPlaylistBar;
        if (append) {
            int before = bar.GetCount();
            bar.Append(names, true);
            return bar.GetCount() > before;
        }
        bar.Open(names, true);
        return !!f->OpenCurPlaylistItem(start < 0 ? INVALID_TIME : start);
    }
    static void playlist(void* context, mpc_playlist_visitor visitor) {
        auto f = frame();
        if (!f || !visitor || f->m_wndPlaylistBar.m_pls.empty()) return;
        auto& list = f->m_wndPlaylistBar.GetCurPlayList();
        for (POSITION pos = list.GetHeadPosition(); pos;) {
            auto& item = list.GetNext(pos);
            CStringW label = item.GetLabel();
            if (item.m_bDirectory) {
                const CStringW path = item.m_fi.GetPath();
                if (path.Right(1) == L"<") label = L"Parent folder";
                else if (path.Right(1) == L":") label = path;
                else label.TrimRight(L'>');
            }
            visitor(context, item.m_id, label, item.GetLabel(1), item.m_bDirectory, item.m_fi.GetPath());
        }
    }
    static int item_path(uint32_t id, wchar_t* path, size_t count) {
        auto f = frame();
        if (!f || f->m_wndPlaylistBar.m_pls.empty()) return 0;
        auto& list = f->m_wndPlaylistBar.GetCurPlayList();
        for (POSITION pos = list.GetHeadPosition(); pos;) {
            auto& item = list.GetNext(pos);
            if (item.m_id == id) return copy(item.m_fi.GetPath(), path, count);
        }
        return 0;
    }
    static int play_item(uint32_t id) {
        auto f = frame();
        if (!f || f->m_eMediaLoadState == MLS_LOADING || f->m_eMediaLoadState == MLS_CLOSING) return 0;
        auto& bar = f->m_wndPlaylistBar;
        if (bar.m_pls.empty()) return 0;
        auto& list = bar.GetCurPlayList();
        int index = 0;
        for (POSITION pos = list.GetHeadPosition(); pos; ++index) {
            if (list.GetNext(pos).m_id == id) {
                bar.SetSelIdx(index, true);
                return !!f->OpenCurPlaylistItem();
            }
        }
        return 0;
    }
    static int toggle_playback() {
        auto f = frame();
        if (!f) return -1;
        if (!loaded(f)) {
            f->OnPlayPlayPause(); // Preserve the native open/replay action.
            return -1;
        }
        // Same decision as OnPlayPlayPause. Return the graph state from this
        // press so a drag or double-click can undo it without a second query.
        const auto before = f->GetMediaState();
        if (before == State_Running) f->OnPlayPause();
        else f->OnPlayPlay();
        return before;
    }
    static int transport(int op) {
        auto f = frame(); if (!loaded(f)) return 0;
        if (op == 0) f->OnPlayPlay(); else if (op == 1) f->OnPlayPause(); else f->OnPlayStop();
        return 1;
    }
    static int seek(int64_t ms) {
        auto f = frame(); if (!loaded(f) || !f->m_pMS || ms < 0 || ms > (std::numeric_limits<int64_t>::max)() / 10000) return 0;
        f->SeekTo(ms * 10000, false); return 1;
    }
    static int go_to(int64_t ticks, bool byFrame) {
        auto f = frame();
        if (!loaded(f) || !f->m_pMS || ticks < 0 || ticks > f->m_wndSeekBar.GetRange() ||
            f->GetPlaybackMode() == PM_CAPTURE ||
            (f->GetPlaybackMode() == PM_DVD && f->m_iDVDDomain != DVD_DOMAIN_Title)) return 0;
        AfxGetProfile().WriteInt(IDS_R_DLG_GOTO, IDS_RS_DLG_GOTO_LASTTIMEFMT, int(byFrame));
        f->SeekTo(ticks);
        return 1;
    }
    static int volume(int v) {
        auto f = frame(); if (!f || v < 0 || v > 100) return 0;
        f->m_wndToolBar.SetVolume(v);
        AfxGetAppSettings().nVolume = v;
        if (loaded(f) && f->m_pBA) f->m_pBA->put_Volume(f->m_wndToolBar.GetVolume());
        return 1;
    }
    static int mute(int v) {
        auto f = frame(); if (!f) return 0;
        if (AfxGetAppSettings().fMute != (v != 0)) f->SendMessageW(WM_COMMAND, ID_VOLUME_MUTE, 0);
        if (loaded(f) && f->m_pBA) f->m_pBA->put_Volume(f->m_wndToolBar.GetVolume());
        return 1;
    }
    static int command(uint32_t id) {
        auto f = frame(); if (!f || id > 0xffff) return 0;
        if (id == ID_PLAY_GOTO) {
            Probe probe;
            f->OnUpdateGoto(&probe);
            if (!probe.enabled) return 0;
        }
        // The original command map reserves three more IDs than its s_ar table.
        if (id > ID_ASPECTRATIO_185_100 && id <= ID_ASPECTRATIO_END) return 0;
        f->SendMessageW(WM_COMMAND, MAKEWPARAM(id, 0), 0); return 1;
    }
    // Ask the command handlers which operations are available. SetCheck also
    // reads the active DVD or DirectVobSub state where it overrides the profile.
    struct Probe final : CCmdUI {
        bool enabled = false, checked = false;
        void Enable(BOOL value) override { enabled = !!value; }
        void SetCheck(int value) override { checked = !!value; }
    };
    static int renderer_controls(mpc_renderer_controls* out) {
        static_assert(sizeof(mpc_renderer_controls) == 64);
        auto f = frame();
        if (!out || !loaded(f) || f->m_bAudioOnly) return 0;
        *out = {};
        // Query the graph, including MPC Video Renderer's own statsEnable flag.
        Probe stats, tearing, exclusive, correction;
        f->OnUpdateViewDisplayStats(&stats);
        f->OnUpdateViewTearingTest(&tearing);
        f->OnUpdateViewD3DFullscreen(&exclusive);
        f->OnUpdateViewEnableFrameTimeCorrection(&correction);
        const auto& settings = AfxGetAppSettings();
        const auto& extra = settings.m_VRSettings.ExtraSets;
        out->can_evr = f->m_clsidCAP == CLSID_EVRAllocatorPresenter;
        out->can_sync = f->m_clsidCAP == CLSID_SyncAllocatorPresenter;
        out->can_stats = stats.enabled;
        // The base presenter implements ResetStats as a no-op. Only the
        // DX9 EVR and Sync presenters override it.
        out->can_reset_stats = !!f->m_pCAP && (out->can_evr || out->can_sync);
        out->stats_enabled = stats.checked;
        out->stats = (out->can_evr || out->can_sync) ? int(extra.iDisplayStats) : -1;
        out->tearing = tearing.checked;
        out->exclusive = exclusive.checked;
        out->correction = correction.checked;
        out->vsync = extra.bVSync;
        out->internal = extra.bVSyncInternal;
        out->offset_ms = extra.dTargetSyncOffset;
        out->stereo = ID_STEREO3D_AUTO + settings.iStereo3DMode;
        out->swapped = settings.bStereo3DSwapLR;
        return 1;
    }
    static int track_controls(mpc_track_controls* out) {
        auto f = frame();
        if (!out || !loaded(f)) return 0;
        *out = {};
        const auto& settings = AfxGetAppSettings();
        Probe load, style, reload, enabled, useDefault, forced;
        f->OnUpdateFileLoadAudio(&load);
        f->OnUpdateSubtitlesStyle(&style);
        f->OnUpdateSubtitlesReload(&reload);
        f->OnUpdateSubtitlesEnable(&enabled);
        f->OnUpdateSubtitlesDefStyle(&useDefault);
        f->OnUpdateSubtitlesForcedOnly(&forced);
        out->can_load_audio = load.enabled;
        Probe subtitle;
        f->OnUpdateFileLoadSubtitle(&subtitle);
        out->can_load_subtitle = subtitle.enabled;
        out->direct_vobsub = !!f->m_pDVS;
        out->can_style = style.enabled;
        out->can_reload = reload.enabled;
        out->enabled = enabled.checked;
        out->default_style = useDefault.checked;
        out->forced_only = forced.checked;
        out->subtitle_step = settings.nSubDelayInterval;
        out->can_position = !!f->m_pCAP;
        out->can_resize = f->m_pCAP && style.enabled;
        switch (settings.m_VRSettings.Stereo3DSets.iMode) {
            case SUBPIC_STEREO_NONE: out->stereo = ID_SUBTITLES_STEREO_DONTUSE; break;
            case SUBPIC_STEREO_SIDEBYSIDE: out->stereo = ID_SUBTITLES_STEREO_SIDEBYSIDE; break;
            case SUBPIC_STEREO_TOPANDBOTTOM: out->stereo = ID_SUBTITLES_STEREO_TOPBOTTOM; break;
        }
        if (f->m_pDVS) {
            int delay = 0, mul = 0, div = 0;
            out->can_delay = SUCCEEDED(f->m_pDVS->get_SubtitleTiming(&delay, &mul, &div));
            out->subtitle_delay = delay;
        } else if (f->m_pCAP && !f->m_pSubStreams.empty()) {
            out->can_delay = 1;
            out->subtitle_delay = f->m_pCAP->GetSubtitleDelay();
        }
        if (CComQIPtr<IAudioSwitcherFilter> audio = f->m_pSwitcherFilter.p) {
            out->can_audio = 1;
            out->audio_delay = static_cast<int32_t>(audio->GetAudioTimeShift() / 10000);
            out->audio_shift = settings.bAudioTimeShift;
            out->auto_volume = settings.bAudioAutoVolumeControl;
            out->gain = settings.dAudioGain_dB;
            out->center = settings.dAudioCenter_dB;
        }
        return 1;
    }
    static bool activate_audio(IAMStreamSelect* streams, LPCWSTR path, DWORD before) {
        DWORD count = 0;
        if (!streams || FAILED(streams->Count(&count)) || !count || count > INT32_MAX) return false;
        // The switcher can reuse a disconnected pin. The last track of the
        // new file is not necessarily the last track of the whole graph.
        long target = -1;
        bool unnamedTail = true;
        CComQIPtr<ICanopyAudioTracks> origins = streams;
        if (origins) {
            for (long i = static_cast<long>(count) - 1; i >= 0; --i) {
                CComHeapPtr<WCHAR> origin;
                if (FAILED(origins->InfoWithSource(i, nullptr, nullptr, nullptr, nullptr,
                                                   nullptr, nullptr, nullptr, &origin))) return false;
                if (!origin || !*origin) continue;
                if (i == static_cast<long>(count) - 1) unnamedTail = false;
                if (CompareStringOrdinal(origin, -1, path, -1, TRUE) == CSTR_EQUAL) {
                    target = i;
                    break;
                }
            }
        }
        const bool matchedSource = target >= 0;
        if (!matchedSource) {
            // Older switchers have no per-pin source. Use MPC-BE's append
            // convention only if the switcher actually gained a stream.
            if (!unnamedTail || count <= before) return false;
            target = static_cast<long>(count) - 1;
        }
        if (FAILED(streams->Enable(target, AMSTREAMSELECTENABLE_ENABLE))) return false;
        // A reconnect can reuse the ordinal during Enable. Read identity and
        // selection together, using the same switcher lock as enumeration.
        DWORD flags = 0;
        if (origins) {
            CComHeapPtr<WCHAR> actual;
            if (FAILED(origins->InfoWithSource(target, nullptr, &flags, nullptr, nullptr,
                                              nullptr, nullptr, nullptr, &actual))) return false;
            if (actual && *actual) {
                if (CompareStringOrdinal(actual, -1, path, -1, TRUE) != CSTR_EQUAL) return false;
            } else if (matchedSource) return false;
        } else if (FAILED(streams->Info(target, nullptr, &flags, nullptr, nullptr, nullptr, nullptr, nullptr))) {
            return false;
        }
        return (flags & (AMSTREAMSELECTINFO_ENABLED | AMSTREAMSELECTINFO_EXCLUSIVE)) != 0;
    }
    static void load_audio(uint32_t playlistId, LPCWSTR const* paths, size_t count, uint8_t* results) {
        auto f = frame();
        if (!loaded(f) || f->m_bAudioOnly || f->GetPlaybackMode() != PM_FILE || !paths || !count) return;
        const auto owner = f->m_pGB;
        // Graph operations can pump messages. Check both identities after
        // returning, before touching a playlist entry or the replacement graph.
        const auto current = [&] {
            if (frame() != f || !loaded(f) || f->m_pGB.p != owner.p) return false;
            const auto item = f->m_wndPlaylistBar.GetCur();
            return item && item->m_id == playlistId && item->m_fi.Valid();
        };
        const auto stale = [&] { std::fill_n(results, count, MPC_AUDIO_STALE); };
        if (!current()) return stale();
        CComQIPtr<IGraphBuilderAudio> graph = owner.p;
        if (!graph) return;
        auto& playlist = f->m_wndPlaylistBar;
        for (size_t i = 0; i < count; ++i) {
            if (!current()) return stale();
            const auto path = paths[i];
            if (!path || !*path) continue;
            if (playlist.CheckAudioInCurrent(path)) {
                results[i] = MPC_AUDIO_ALREADY_ATTACHED;
                continue;
            }
            DWORD before = 0;
            if (CComQIPtr<IAMStreamSelect> previous = f->FindSwitcherFilter()) {
                if (FAILED(previous->Count(&before))) before = UINT32_MAX;
            }
            if (!current()) return stale();
            const auto rendered = graph->RenderAudioFile(path);
            if (!current()) return stale();
            if (FAILED(rendered)) continue;
            playlist.AddAudioToCurrent(path);
            results[i] = MPC_AUDIO_NOT_SELECTED;
            f->AddAudioPathsAddons(path);
            CComPtr<IBaseFilter> filter = f->FindSwitcherFilter();
            if (!current()) return stale();
            f->m_pSwitcherFilter = filter;
            CComQIPtr<IAMStreamSelect> streams = filter.p;
            if (activate_audio(streams, path, before)) results[i] = MPC_AUDIO_SELECTED;
            if (!current()) return stale();
        }
        f->SetToolBarAudioButton();
    }
    static int video_framing(mpc_video_framing* out) {
        auto f = frame();
        if (!out || !loaded(f) || f->m_bAudioOnly) return 0;
        *out = {};
        const auto& settings = AfxGetAppSettings();
        if (f->m_iVideoSize >= 0 && f->m_iVideoSize <= ID_VIEW_VF_ZOOM2 - ID_VIEW_VF_HALF) {
            out->size = ID_VIEW_VF_HALF + f->m_iVideoSize;
        }
        // OnUpdateViewAspectRatio requires an actual MFC menu. Match its exact
        // SIZE comparison, including the two unnormalised cinema presets.
        static constexpr SIZE ratios[] = {{0,0}, {4,3}, {5,4}, {16,9}, {235,100}, {185,100}};
        static_assert(std::size(ratios) == ID_ASPECTRATIO_185_100 - ID_ASPECTRATIO_SOURCE + 1);
        for (UINT i = 0; i < std::size(ratios); ++i) {
            if (settings.sizeAspectRatio == ratios[i]) {
                out->aspect = ID_ASPECTRATIO_SOURCE + i;
                break;
            }
        }
        out->keep_aspect = settings.fKeepAspectRatio;
        out->compensate = settings.fCompMonDeskARDiff;
        // DXR inherits the no-op transforms. madVR supports rotation only.
        if (f->m_pCAP && f->m_clsidCAP != CLSID_DXRAllocatorPresenter) {
            out->can_transform = 1;
            out->rotation = f->m_pCAP->GetRotation();
            out->can_flip = f->m_clsidCAP != CLSID_madVRAllocatorPresenter;
            out->flipped = out->can_flip && f->m_pCAP->GetFlip();
        }
        return 1;
    }
    // Match OnPlayChangeRate without changing the configured hotkey step
    // or resuming a paused graph as SetPlayingRate would.
    static bool set_playback_rate(int ticks) {
        auto f = frame();
        if (!loaded(f) || f->m_bIsLiveOnline || ticks < 3 || ticks > 80) return false;
        const double rate = ticks / 20.0;
        HRESULT result = E_FAIL;
        if (f->GetPlaybackMode() == PM_FILE && f->m_pMS) {
            result = f->m_pMS->SetRate(rate);
        } else if (f->GetPlaybackMode() == PM_DVD && f->m_pDVDC && f->m_iDVDDomain == DVD_DOMAIN_Title) {
            result = f->m_pDVDC->PlayForwards(rate, DVD_CMD_FLAG_Block, nullptr);
        }
        if (FAILED(result)) return false;
        f->m_PlaybackRate = rate;
        return true;
    }
    static double playback_menu(void* ctx, mpc_playback_visitor visit) {
        auto f = frame();
        if (!loaded(f) || !visit) return 1.0;
        const auto mode = f->GetPlaybackMode();
        // Query the original update handlers without creating or displaying
        // an MFC menu. Frame stepping depends on the active DirectShow graph.
        auto available = [&](UINT id, auto handler) {
            Probe probe;
            probe.m_nID = id;
            (f->*handler)(&probe);
            if (probe.enabled) visit(ctx, id, nullptr, 0);
        };
        available(ID_PLAY_PLAY, &CMainFrame::OnUpdatePlayPauseStop);
        available(ID_PLAY_PAUSE, &CMainFrame::OnUpdatePlayPauseStop);
        available(ID_PLAY_PLAYPAUSE, &CMainFrame::OnUpdatePlayPauseStop);
        available(ID_PLAY_STOP, &CMainFrame::OnUpdatePlayPauseStop);
        if (f->m_pMS) {
            available(ID_PLAY_FRAMESTEP, &CMainFrame::OnUpdatePlayFrameStep);
            available(ID_PLAY_FRAMESTEP_BACK, &CMainFrame::OnUpdatePlayFrameStep);
        }
        if (mode == PM_FILE || mode == PM_DVD) {
            available(ID_PLAY_DECRATE, &CMainFrame::OnUpdatePlayChangeRate);
            available(ID_PLAY_INCRATE, &CMainFrame::OnUpdatePlayChangeRate);
            available(ID_PLAY_RESETRATE, &CMainFrame::OnUpdatePlayResetRate);
        }
        visit(ctx, ID_REPEAT_FOREVER, nullptr, AfxGetAppSettings().fLoopForever);

        // OnNavigateAngle uses one-based DVD angles and zero-based group 0
        // ordinals for files. Count unnamed streams too, just as SelectAMStream does.
        UINT id = ID_VIDEO_STREAMS_SUBITEM_START;
        if (mode == PM_DVD && f->m_pDVDI && f->m_pDVDC) {
            ULONG count = 0, current = 0;
            if (SUCCEEDED(f->m_pDVDI->GetCurrentAngle(&count, &current)) && count > 1) {
                for (ULONG angle = 1; angle <= count && id <= ID_VIDEO_STREAMS_SUBITEM_END; ++angle) {
                    CString name;
                    name.Format(ResStr(IDS_AG_ANGLE), angle);
                    visit(ctx, id++, name, angle == current);
                }
            }
        } else if (mode == PM_FILE) {
            CComQIPtr<IAMStreamSelect> streams = f->m_pMainSourceFilter.p;
            if (!streams) streams = f->m_pGB;
            DWORD count = 0;
            if (streams && SUCCEEDED(streams->Count(&count))) {
                for (DWORD i = 0; i < count && id <= ID_VIDEO_STREAMS_SUBITEM_END; ++i) {
                    DWORD flags = 0, group = DWORD_MAX;
                    CComHeapPtr<WCHAR> name;
                    if (FAILED(streams->Info(i, nullptr, &flags, nullptr, &group, &name, nullptr, nullptr))
                        || group != 0) continue;
                    visit(ctx, id++, name ? name.m_pData : L"", flags != 0);
                }
            }
        }
        return f->m_PlaybackRate;
    }
    static int logo(const wchar_t* path, uint8_t* bgra, size_t capacity, uint32_t* width, uint32_t* height) {
        if (!bgra || !width || !height) return 0;
        CComPtr<IWICBitmap> bitmap;
        if (path) {
            if (!*path || FAILED(WicLoadImage(&bitmap, true, path))) return 0;
        } else {
            auto f = frame();
            if (!f) return 0;
            auto& view = f->m_wndView;
            CAutoLock lock(&view.m_csLogo);
            if (view.canopyBlankLogo) return 0;
            bitmap = view.m_pBitmap;
        }
        UINT w = 0, h = 0;
        if (!bitmap || FAILED(bitmap->GetSize(&w, &h)) || !w || !h) return 0;
        // Bound the GPUI texture while preserving the original aspect ratio.
        constexpr UINT edge = 512;
        const auto longest = (std::max)(w, h);
        if (longest > edge) {
            w = (std::max)(1u, UINT((uint64_t(w) * edge + longest / 2) / longest));
            h = (std::max)(1u, UINT((uint64_t(h) * edge + longest / 2) / longest));
            CComPtr<IWICBitmap> scaled;
            if (FAILED(WicCreateBitmapScaled(&scaled, w, h, bitmap))) return 0;
            bitmap = scaled;
        }
        const UINT bytes = w * h * 4;
        if (capacity < bytes || FAILED(bitmap->CopyPixels(nullptr, w * 4, bytes, bgra))) return 0;
        *width = w;
        *height = h;
        return 1;
    }
    static int snapshot(mpc_snapshot* s) {
        auto f = frame(); if (!f || !s) return 0;
        *s = {}; s->load_state = f->m_eMediaLoadState; s->play_state = -1;
        const auto& settings = AfxGetAppSettings();
        if (!f->m_wndPlaylistBar.m_pls.empty()) {
            if (auto item = f->m_wndPlaylistBar.GetCur()) s->playlist_id = item->m_id;
        }
        s->control_bars = settings.nCS;
        s->playlist_font_percent = settings.iPlsFontPercent;
        s->toolbar_size = settings.iToolbarSize;
        s->logo_revision = f->m_wndView.canopyLogoRevision;
        s->flybar_enabled = settings.fFlybar && !f->m_bIsMadVRExclusiveMode && !f->m_bIsMPCVRExclusiveMode;
        s->flybar_pinned = settings.fFlybarOnTop;
        s->caption_mode = settings.iCaptionMenuMode;
        s->zero_hours = settings.bShowZeroHours;
        s->remaining_time = settings.bRemainingTime;
        s->show_milliseconds = settings.bShowMilliSecs;
        s->resync_open = f->m_wndSubresyncBar.canopyEditors != 0;
        s->timeout = settings.nShowBarsWhenFullScreenTimeOut;
        s->title_style = settings.iTitleBarTextStyle;
        s->seek_style = settings.iSeekBarTextStyle;
        s->tooltip = settings.fUseTimeTooltip;
        s->tooltip_position = settings.nTimeTooltipPosition;
        s->preview_size = settings.iSmartSeekSize;
        s->online_preview = settings.bSmartSeekOnline;
        s->can_preview = loaded(f) && f->CanPreviewUse();
        s->hide_cursor = settings.bHideWindowedMousePointer;
        s->volume_step = settings.nVolumeStep;
        s->launch_fullscreen = settings.fLaunchfullscreen && !f->m_bAudioOnly;
        s->exit_focus = settings.fExitFullScreenAtFocusLost;
        s->on_top = settings.iOnTop;
        s->audio_only = f->m_bAudioOnly;
        s->dvd = loaded(f) && f->GetPlaybackMode() == PM_DVD;
        s->can_repeat = loaded(f) && (s->dvd || f->GetPlaybackMode() == PM_FILE);
        s->repeat_a_ms = s->repeat_b_ms = -1;
        // Read the same endpoints as the native seekbar. The graph owns
        // endpoint validation, looping, and clearing marks on a seek or close.
        if (s->can_repeat) {
            REFERENCE_TIME a = 0, b = 0;
            bool hasA = false, hasB = false;
            if (f->CheckABRepeat(a, b, hasA, hasB)) {
                if (hasA) s->repeat_a_ms = a / 10000;
                if (hasB) s->repeat_b_ms = b / 10000;
            }
        }
        s->taskbar_enabled = settings.fUseWin7TaskBar;
        // Paste and Go to position also need these flags with taskbar buttons off.
        const int count = f->m_wndPlaylistBar.m_pls.empty() ? 0 : f->m_wndPlaylistBar.GetCount();
        s->has_playlist = count > 0;
        s->dvd_menu = s->dvd && f->m_iDVDDomain != DVD_DOMAIN_Title;
        if (s->taskbar_enabled) {
            s->can_skip = loaded(f) && (!settings.fDontUseSearchInFolder || count > 1 ||
                                       !f->m_pCB || f->m_pCB->ChapGetCount() > 1);
        }
        s->exit_end = settings.fExitFullScreenAtTheEnd;
        s->show_bars = settings.fShowBarsWhenFullScreen;
        s->volume = f->GetVolume(); s->muted = AfxGetAppSettings().fMute;
        if (loaded(f)) {
            auto state = f->GetMediaState();
            s->ended = f->m_bEndOfStream;
            // Use the same runtime signal as MPC-BE's GPU indicator. Selecting
            // a hardware backend does not mean it accepted this video.
            s->gpu_decoding = state != -1 && !f->m_bAudioOnly && DXVAState::GetState();
            s->play_state = state == State_Running ? 2 : state == State_Paused ? 1 : 0;
            s->position_ms = f->GetPos() / 10000; s->duration_ms = f->GetDur() / 10000;
            if (f->m_pCAP) s->subtitle_delay_ms = f->m_pCAP->GetSubtitleDelay();
            else if (f->m_pDVS) { int delay = 0, mul = 0, div = 0; if (SUCCEEDED(f->m_pDVS->get_SubtitleTiming(&delay, &mul, &div))) s->subtitle_delay_ms = delay; }
        }
        return 1;
    }
    static int title(wchar_t* out, size_t cap) { auto f = frame(); if (!f) return 0; CString s; f->GetWindowTextW(s); return copy(s, out, cap); }
    static int path(wchar_t* out, size_t cap) { auto f = frame(); if (!f) return 0; return copy(f->m_wndPlaylistBar.GetCurFileName(), out, cap); }
    static int error(wchar_t* out, size_t cap) { auto f = frame(); if (!f) return 0; return copy(f->m_eMediaLoadState == MLS_CLOSED ? f->m_closingmsg : CString(), out, cap); }
#include "jump_targets.inc"
    static int chapters() { auto f = frame(); return loaded(f) && f->m_pCB ? static_cast<int>(f->m_pCB->ChapGetCount()) : 0; }
    static int chapter(int index, int64_t* ms, wchar_t* name, size_t cap) {
        auto f = frame(); if (!loaded(f) || !f->m_pCB || index < 0 || static_cast<ULONG>(index) >= f->m_pCB->ChapGetCount() || !ms) return 0;
        REFERENCE_TIME rt = 0; CComBSTR n; if (FAILED(f->m_pCB->ChapGet(index, &rt, &n))) return 0;
        *ms = rt / 10000; return copy(CString(n), name, cap);
    }
    // A DVD title exposes its own stream numbers. The audio switcher and the
    // file subtitle provider do not enumerate the navigator's streams.
    static int dvd_count(CMainFrame* f, bool audio, int* selected = nullptr) {
        ULONG count = 0, current = 0;
        BOOL disabled = FALSE;
        if (!f->m_pDVDI) return -1;
        const HRESULT hr = audio ? f->m_pDVDI->GetCurrentAudio(&count, &current)
                                 : f->m_pDVDI->GetCurrentSubpicture(&count, &current, &disabled);
        if (FAILED(hr) || count > INT32_MAX) return -1;
        if (selected) *selected = !disabled && current < count ? static_cast<int>(current) : -1;
        return static_cast<int>(count);
    }
    static CString dvd_track_label(CMainFrame* f, bool audio, int i) {
        LCID language = 0;
        const HRESULT hr = audio ? f->m_pDVDI->GetAudioLanguage(i, &language)
                                 : f->m_pDVDI->GetSubpictureLanguage(i, &language);
        // Keep unnamed streams in the list so indices stay aligned.
        wchar_t english[256] = {};
        CString label;
        if (SUCCEEDED(hr) && language && GetLocaleInfoW(language, LOCALE_SENGLANGUAGE, english, 256)) {
            label = english;
        } else {
            label.Format(L"Track %d", i + 1);
        }
        DVD_AudioAttributes a = {};
        DVD_SubpictureAttributes sub = {};
        if (audio && SUCCEEDED(f->m_pDVDI->GetAudioAttributes(i, &a))) {
            switch (a.LanguageExtension) {
                case DVD_AUD_EXT_Captions: label += L" (Captions)"; break;
                case DVD_AUD_EXT_VisuallyImpaired: label += L" (Visually impaired)"; break;
                case DVD_AUD_EXT_DirectorComments1: label += L" (Director comments 1)"; break;
                case DVD_AUD_EXT_DirectorComments2: label += L" (Director comments 2)"; break;
            }
            label.AppendFormat(L" · %s · %lu Hz · %u ch", f->GetDVDAudioFormatName(a),
                               a.dwFrequency, static_cast<unsigned>(a.bNumberOfChannels));
        } else if (!audio && SUCCEEDED(f->m_pDVDI->GetSubpictureAttributes(i, &sub))) {
            switch (sub.LanguageExtension) {
                case DVD_SP_EXT_Caption_Big: label += L" (Large)"; break;
                case DVD_SP_EXT_Caption_Children: label += L" (Children)"; break;
                case DVD_SP_EXT_CC_Normal: label += L" (CC)"; break;
                case DVD_SP_EXT_CC_Big: label += L" (CC, large)"; break;
                case DVD_SP_EXT_CC_Children: label += L" (CC, children)"; break;
                case DVD_SP_EXT_Forced: label += L" (Forced)"; break;
                case DVD_SP_EXT_DirectorComments_Normal: label += L" (Director comments)"; break;
                case DVD_SP_EXT_DirectorComments_Big: label += L" (Director comments, large)"; break;
                case DVD_SP_EXT_DirectorComments_Children: label += L" (Director comments, children)"; break;
            }
        }
        return label;
    }
    static bool audio_switcher_mode(CMainFrame* f) {
        return f->GetPlaybackMode() == PM_FILE ||
            (f->GetPlaybackMode() == PM_CAPTURE && AfxGetAppSettings().iDefaultCaptureDevice == 1);
    }
    static int collect_audio(void* context, mpc_track_visitor visit) {
        auto f = frame();
        if (!loaded(f) || !visit) return 0;
        std::vector<Track> tracks;
        if (f->GetPlaybackMode() == PM_DVD) {
            int current = -1;
            const int count = dvd_count(f, true, &current);
            if (count < 0) return 0;
            for (int i = 0; i < count; ++i) {
                tracks.push_back({dvd_track_label(f, true, i), false, i == current});
            }
        } else {
            if (!audio_switcher_mode(f)) return 0;
            CComQIPtr<IAMStreamSelect> ss = f->m_pSwitcherFilter.p;
            DWORD count = 0;
            if (!ss || FAILED(ss->Count(&count)) || count > INT32_MAX) return 0;
            // Copy the playlist identities before querying the provider. A
            // refresh must never leave us dereferencing a retired playlist item.
            CString primary;
            std::vector<CString> companions;
            if (auto item = f->m_wndPlaylistBar.GetCur()) {
                primary = item->m_fi.GetPath();
                for (const auto& file : item->m_auds) {
                    if (!file.GetPath().IsEmpty()) companions.push_back(file.GetPath());
                }
            }
            CComQIPtr<ICanopyAudioTracks> origins = ss.p;
            for (DWORD i = 0; i < count; ++i) {
                DWORD flags = 0;
                CComHeapPtr<WCHAR> raw, origin;
                const HRESULT hr = origins
                    ? origins->InfoWithSource(i, nullptr, &flags, nullptr, nullptr, &raw, nullptr, nullptr, &origin)
                    : ss->Info(i, nullptr, &flags, nullptr, nullptr, &raw, nullptr, nullptr);
                if (FAILED(hr)) return 0;
                CString name(raw ? raw.m_pData : L"");
                CString path;
                const auto source = origin && *origin ? origin.m_pData : name.GetString();
                for (const auto& file : companions) {
                    if (!file.CompareNoCase(source) && !PathIsURLW(file)) {
                        path = file;
                        CString leaf = GetFileName(file);
                        if (!name.IsEmpty() && name.CompareNoCase(file) && name.CompareNoCase(leaf)
                            && name.CompareNoCase(L"Audio")) {
                            leaf += L" · " + name;
                        }
                        name = leaf;
                        break;
                    }
                }
                if (companions.empty() && !primary.IsEmpty() && !name.CompareNoCase(primary)) {
                    name = GetFileName(primary);
                }
                tracks.push_back({name, !path.IsEmpty(), flags != 0, path});
            }
        }
        // Never publish partial rows or shift selector ordinals after an Info error.
        for (size_t i = 0; i < tracks.size(); ++i) {
            const auto& track = tracks[i];
            visit(context, static_cast<int32_t>(i), track.name.GetString(), track.selected, track.external,
                  track.path.GetString());
        }
        return 1;
    }
    static int select_audio(int i) {
        auto f = frame();
        if (!loaded(f) || i < 0) return 0;
        if (f->GetPlaybackMode() == PM_DVD) {
            return i < dvd_count(f, true) && f->m_pDVDC &&
                SUCCEEDED(f->m_pDVDC->SelectAudioStream(i, DVD_CMD_FLAG_Block, nullptr));
        }
        // OnNavigateAudio also handles digital capture. SetAudioTrackIdx is
        // file-only and discards the HRESULT from the switcher.
        if (!audio_switcher_mode(f)) return 0;
        CComQIPtr<IAMStreamSelect> ss = f->m_pSwitcherFilter.p;
        DWORD count = 0;
        return ss && SUCCEEDED(ss->Count(&count)) && static_cast<DWORD>(i) < count &&
            SUCCEEDED(ss->Enable(i, AMSTREAMSELECTENABLE_ENABLE));
    }
    static int collect_subtitles(void* context, mpc_track_visitor visit) {
        auto f = frame();
        if (!loaded(f) || !visit) return 0;
        std::vector<Track> tracks;
        if (f->GetPlaybackMode() == PM_DVD) {
            if (!f->m_pDVDI) return 0;
            ULONG count = 0, current = 0;
            BOOL disabled = FALSE;
            if (FAILED(f->m_pDVDI->GetCurrentSubpicture(&count, &current, &disabled)) ||
                count > static_cast<ULONG>((std::numeric_limits<int32_t>::max)())) return 0;
            tracks.reserve(count);
            for (ULONG i = 0; i < count; ++i) {
                tracks.push_back({dvd_track_label(f, false, static_cast<int>(i)), false,
                                  !disabled && i == current});
            }
        } else if (!subtitles(f, tracks)) return 0;
        if (tracks.size() > static_cast<size_t>((std::numeric_limits<int32_t>::max)())) return 0;
        for (size_t i = 0; i < tracks.size(); ++i) {
            const auto& track = tracks[i];
            visit(context, static_cast<int32_t>(i), track.name.GetString(), track.selected, track.external,
                  track.path.GetString());
        }
        return 1;
    }
    // Embedded languages share a renderer input. Reading the provider's
    // language alone cannot distinguish two tracks on the splitter.
    static bool switch_splitter(CMainFrame* f, int index) {
        CComQIPtr<IAMStreamSelect> source = f->m_pMainSourceFilter.p;
        if (!source || FAILED(source->Enable(index, AMSTREAMSELECTENABLE_ENABLE))) return false;
        DWORD group = 0, flags = 0;
        return source->Info(index, nullptr, &flags, nullptr, &group, nullptr, nullptr, nullptr) == S_OK &&
            group == SUBTITLE_GROUP && (flags & (AMSTREAMSELECTINFO_ENABLED | AMSTREAMSELECTINFO_EXCLUSIVE));
    }
    static void restore_splitter(CMainFrame* f, int index) {
        // The MPEG splitter can remap the pin even if reconnect failed.
        // Never enable a different group if the source changed its table.
        if (index < 0) return;
        CComQIPtr<IAMStreamSelect> source = f->m_pMainSourceFilter.p;
        DWORD group = 0, flags = 0;
        if (source && source->Info(index, nullptr, &flags, nullptr, &group, nullptr, nullptr, nullptr) == S_OK &&
            group == SUBTITLE_GROUP && !(flags & (AMSTREAMSELECTINFO_ENABLED | AMSTREAMSELECTINFO_EXCLUSIVE)))
            source->Enable(index, AMSTREAMSELECTENABLE_ENABLE);
    }
    static bool select_dvs(CMainFrame* f, const Track& track, int activeSplitter) {
        int previous = 0;
        bool hidden = false;
        if (track.language < 0 || FAILED(f->m_pDVS->get_SelectedLanguage(&previous)) ||
            FAILED(f->m_pDVS->get_HideSubtitles(&hidden))) return false;
        // The final DVS language routes embedded captions through the source
        // splitter. Its own IAMStreamSelect interface reserves slot zero.
        const auto original = f->m_pDVS;
        const auto rollback = [&] {
            if (track.splitter >= 0) restore_splitter(f, activeSplitter);
            original->put_SelectedLanguage(previous);
            original->put_HideSubtitles(hidden);
        };
        try {
            bool switched = false;
            if (track.splitter >= 0) {
                switched = SUCCEEDED(original->put_SelectedLanguage(track.language)) &&
                    switch_splitter(f, track.splitter);
            } else if (CComQIPtr<IAMStreamSelect> dvs = original.p) {
                switched = SUCCEEDED(dvs->Enable(track.language + 1, AMSTREAMSELECTENABLE_ENABLE));
            } else {
                switched = SUCCEEDED(original->put_SelectedLanguage(track.language));
            }
            int actual = -1;
            if (switched && f->m_pDVS.p == original.p &&
                SUCCEEDED(original->get_SelectedLanguage(&actual)) && actual == track.language &&
                dvs_visibility(original.p, false)) return true;
        } catch (...) {
            try { rollback(); } catch (CException* e) { e->Delete(); } catch (...) {}
            throw;
        }
        rollback();
        return false;
    }
    static int select_sub(int i) {
        auto f = frame();
        if (!loaded(f) || i < 0) return 0;
        if (f->GetPlaybackMode() == PM_DVD) {
            if (i >= dvd_count(f, false)) return 0;
            return f->m_pDVDC && SUCCEEDED(f->m_pDVDC->SelectSubpictureStream(i, DVD_CMD_FLAG_Block, nullptr))
                && SUCCEEDED(f->m_pDVDC->SetSubpictureState(TRUE, DVD_CMD_FLAG_Block, nullptr));
        }
        std::vector<Track> tracks;
        int activeSplitter = -1;
        if (!subtitles(f, tracks, &activeSplitter) || static_cast<size_t>(i) >= tracks.size()) return 0;
        return select_file_sub(f, tracks[i], activeSplitter);
    }
    static int select_file_sub(CMainFrame* f, const Track& track, int activeSplitter) {
        if (f->m_pDVS) return select_dvs(f, track, activeSplitter);
        if (!f->m_pCAP || track.provider < 0) return 0;
        if (track.splitter >= 0 && !switch_splitter(f, track.splitter)) {
            restore_splitter(f, activeSplitter);
            return 0;
        }
        const auto rollback = [&] {
            if (track.splitter >= 0) restore_splitter(f, activeSplitter);
            return 0;
        };
        // A splitter can replace its renderer input during Enable. Resolve
        // the provider afterwards. UpdateSubtitle leaves the old stream
        // pointer in place if the requested ordinal has disappeared.
        ISubStream* expected = nullptr;
        int ordinal = track.provider;
        for (const auto& stream : f->m_pSubStreams) {
            if (!stream) return rollback();
            const int count = stream->GetStreamCount();
            if (count < 0) return rollback();
            if (ordinal < count) {
                if (ordinal != track.language) return rollback();
                expected = stream;
                break;
            }
            ordinal -= count;
        }
        if (!expected) return rollback();
        // Use the original renderer update path, but publish the selection
        // only if the provider accepted its local language (e.g. VobSub).
        auto& settings = AfxGetAppSettings();
        const bool enabled = settings.fEnableSubtitles;
        const int current = f->m_iSubtitleSel, saved = f->m_nSelSub2;
        settings.fEnableSubtitles = true;
        f->m_iSubtitleSel = f->m_nSelSub2 = track.provider;
        const auto restore = [&] {
            settings.fEnableSubtitles = enabled;
            f->m_iSubtitleSel = current;
            f->m_nSelSub2 = saved;
            rollback();
        };
        try {
            f->UpdateSubtitle();
            if (f->m_pCurrentSubStream == expected && expected->GetStream() == track.language) return 1;
        } catch (...) {
            try { restore(); } catch (CException* e) { e->Delete(); } catch (...) {}
            try { f->UpdateSubtitle(); } catch (CException* e) { e->Delete(); } catch (...) {}
            throw;
        }
        restore();
        f->UpdateSubtitle();
        return 0;
    }
    // S and Shift+S traverse the same rows as the picker, but neither
    // shortcut may turn hidden subtitles back on.
    static int cycle_subtitle(CMainFrame* f, bool forward, CString& name, bool* splitter = nullptr) {
        if (!loaded(f) || f->GetPlaybackMode() != PM_FILE) return 0;
        if (f->m_pDVS) {
            bool hidden = false;
            int languages = 0;
            if (FAILED(f->m_pDVS->get_HideSubtitles(&hidden))) return -1;
            if (hidden) return 0;
            if (FAILED(f->m_pDVS->get_LanguageCount(&languages))) return -1;
            if (languages <= 0) return 0;
        } else if (!AfxGetAppSettings().fEnableSubtitles) return 0;

        std::vector<Track> tracks;
        int activeSplitter = -1;
        if (!subtitles(f, tracks, &activeSplitter)) return -1;
        const size_t count = tracks.size();
        if (!count || (count == 1 && !f->m_pDVS)) return 0;
        size_t current = 0;
        while (current < count && !tracks[current].selected) ++current;
        if (activeSplitter < 0) {
            if (f->m_pDVS) {
                int selected = -1, languages = 0;
                if (FAILED(f->m_pDVS->get_SelectedLanguage(&selected)) ||
                    FAILED(f->m_pDVS->get_LanguageCount(&languages))) return -1;
                // MPC-BE starts at the first embedded ordinal when DVS is
                // routed to the splitter but no source pin reports enabled.
                if (languages > 0 && selected == languages - 1) {
                    for (size_t i = 0; i < count; ++i) {
                        if (tracks[i].splitter >= 0) { current = i; break; }
                    }
                }
            } else if (current < count && tracks[current].splitter >= 0) {
                // Native MixSS leaves iSel at -1 in this case. Its forward
                // choice is row zero and its reverse choice is count - 2.
                current = count;
            }
        }
        const size_t next = forward ? (current == count ? 0 : (current + 1) % count)
                                    : (current == count ? (count > 1 ? count - 2 : 0) : (current ? current - 1 : count - 1));
        const Track& track = tracks[next];
        if (!f->m_pDVS && track.splitter >= 0) {
            // Preserve manual placement when moving between pins on the
            // same provider. As in MPC-BE, reconnect it before Enable when
            // entering from a sidecar.
            const int saved = f->m_iSubtitleSel;
            if (f->m_pCAP && f->m_pSubStreams.empty()) return -1;
            auto& placement = AfxGetAppSettings().m_VRSettings.SubpicSets;
            const auto savedShift = placement.ShiftPos;
            const auto savedRelative = placement.iPosRelative;
            auto update = [&] {
                try { f->UpdateSubtitle(); }
                catch (...) {
                    if (saved == 0) { placement.ShiftPos = savedShift; placement.iPosRelative = savedRelative; }
                    throw;
                }
                if (saved == 0) { placement.ShiftPos = savedShift; placement.iPosRelative = savedRelative; }
            };
            // A reconnect may remove the embedded input without replacing it.
            // Existing sidecars must never be mistaken for the new input.
            std::vector<ISubStream*> sidecars;
            if (f->m_pCAP) {
                auto it = f->m_pSubStreams.cbegin();
                if (it != f->m_pSubStreams.cend()) ++it;
                for (; it != f->m_pSubStreams.cend(); ++it) sidecars.push_back(*it);
            }
            auto attached = [&] {
                return !f->m_pSubStreams.empty() && f->m_pSubStreams.front() &&
                    std::find(sidecars.begin(), sidecars.end(), f->m_pSubStreams.front()) == sidecars.end() &&
                    f->m_pCurrentSubStream == f->m_pSubStreams.front();
            };
            auto rollback = [&] {
                restore_splitter(f, activeSplitter);
                const bool embeddedPresent = !f->m_pSubStreams.empty() && f->m_pSubStreams.front() &&
                    std::find(sidecars.begin(), sidecars.end(), f->m_pSubStreams.front()) == sidecars.end();
                if (f->m_pCAP && (saved != 0 || (embeddedPresent && !attached()))) {
                    f->m_iSubtitleSel = saved;
                    update();
                }
            };
            bool switched = false;
            try {
                if (saved != 0 && f->m_pCAP) {
                    f->m_iSubtitleSel = 0;
                    update();
                }
                switched = switch_splitter(f, track.splitter);
                if (switched && f->m_pCAP) {
                    // Enable can replace the renderer input during reconnect.
                    if (!f->m_pSubStreams.empty() &&
                        std::find(sidecars.begin(), sidecars.end(), f->m_pSubStreams.front()) == sidecars.end() &&
                        !attached()) update();
                    switched = attached() && f->m_pCurrentSubStream->GetStream() == track.language;
                }
            } catch (...) {
                try { rollback(); } catch (CException* e) { e->Delete(); } catch (...) {}
                throw;
            }
            if (!switched) {
                rollback();
                return -1;
            }
            f->m_nSelSub2 = 0;
        } else if (!select_file_sub(f, track, activeSplitter)) return -1;
        name = track.name;
        if (splitter) *splitter = track.splitter >= 0;
        return 1;
    }
    static int sub_off() {
        auto f = frame(); if (!loaded(f)) return 0;
        if (f->GetPlaybackMode() == PM_DVD) {
            return f->m_pDVDC && SUCCEEDED(f->m_pDVDC->SetSubpictureState(FALSE, DVD_CMD_FLAG_Block, nullptr));
        }
        if (f->m_pDVS) return dvs_visibility(f->m_pDVS.p, true);
        if (AfxGetAppSettings().fEnableSubtitles) f->ToggleSubtitleOnOff(false);
        return 1;
    }
    static int load_sub(uint32_t playlistId, const wchar_t* path, const wchar_t* original, const wchar_t* video) {
        auto f = frame();
        if (!loaded(f)) return -1;
        if (!path || !*path) return 0;
        const auto owner = f->m_pGB;
        const auto current = [&] {
            if (frame() != f || !loaded(f) || f->m_pGB.p != owner.p) return false;
            const auto item = f->m_wndPlaylistBar.m_pls.empty() ? nullptr : f->m_wndPlaylistBar.GetCur();
            return (item ? item->m_id : 0) == playlistId;
        };
        if (!current()) return -1;
        if (f->m_pDVS) {
            const bool loaded = load_dvs_subtitle(f, path);
            if (!current()) return -1;
            if (!loaded) return 0;
        }
        else {
            // A sibling may already have been auto-loaded by MPC-BE while opening the graph.
            // Reuse its track, including any edits made in the subtitle resync window.
            ISubStream* stream = nullptr;
            // LoadSubtitle selects the last stream added for an MKS file.
            for (auto it = f->m_pSubStreams.rbegin(); it != f->m_pSubStreams.rend(); ++it) {
                auto found = f->canopySubtitlePaths.find(it->p);
                if (found != f->canopySubtitlePaths.end() && !found->second.CompareNoCase(path)) {
                    stream = it->p;
                    AfxGetAppSettings().fEnableSubtitles = true;
                    break;
                }
            }
            if (!stream) {
                // Torrent filenames are display metadata only. Use the same
                // language and hearing-impaired suffixes as a local sidecar.
                CString title;
                if (original && *original) {
                    CString name(original);
                    name.Replace(L'/', L'\\');
                    title = Subtitle::GuessSubtitleName(name, video);
                    const int slash = name.ReverseFind(L'\\');
                    if (slash > 0) title += L"  ·  " + name.Left(slash);
                }
                // Defer the playlist write. Rendering an MKS file can pump
                // messages and advance the playlist while the call is active.
                const bool attached = f->LoadSubtitle(CExtraFileItem(path, title.GetString()), &stream, true);
                if (!current()) return -1;
                if (!attached || !stream) return 0;
            }
            f->SetSubtitle(stream);
            if (!current()) return -1;
            f->m_wndPlaylistBar.AddSubtitleToCurrent(path);
            f->AddSubtitlePathsAddons(path);
        }
        f->SetToolBarSubtitleButton();
        return current() ? 1 : -1;
    }
    static int delay(int ms) {
        auto f = frame(); if (!loaded(f) || (!f->m_pCAP && !f->m_pDVS)) return 0;
        if (f->m_pDVS) { int old = 0, mul = 0, div = 0; if (FAILED(f->m_pDVS->get_SubtitleTiming(&old, &mul, &div)) || FAILED(f->m_pDVS->put_SubtitleTiming(ms, mul, div))) return 0; }
        f->SetSubtitleDelay(ms); return 1;
    }
    static void watch_subtitles(bool enabled) {
        auto f = frame();
        if (!f || enabled == f->subChangeNotifyThread.joinable()) return;
        if (enabled) {
            f->m_EventSubChangeStopNotify.Reset();
            f->subChangeNotifyThreadStart();
        } else {
            f->m_EventSubChangeRefreshNotify.Reset();
            f->m_EventSubChangeStopNotify.Set();
            f->subChangeNotifyThread.join();
        }
    }
    static int subtitle_sample(uint8_t* pixels, size_t size) {
        constexpr int width = 800, height = 450;
        constexpr size_t bytes = width * height * 4;
        auto f = frame();
        if (!f || !pixels || size != bytes) return 0;

        // Use an independent cue with the player's actual STS style. The playback
        // stream, renderer clock, selected track and delay are never changed.
        CAutoLock lock(&f->m_csSubLock);
        const auto& settings = AfxGetAppSettings();
        CRenderedTextSubtitle cue(&f->m_csSubLock);
        cue.m_dstScreenSize = DEFSCREENSIZE;
        STSStyle style = settings.subdefstyle;
        cue.SetDefaultStyle(style);
        cue.SetAlignment(settings.fOverridePlacement, settings.nHorPos, settings.nVerPos);
        cue.Add(L"Can you see the stars?", 0, 5000);

        // Match CMainFrame::RenderCurrentSubtitles. CMemSubPic takes ownership
        // of the source buffer. Only the opaque target belongs to GPUI.
        SubPicDesc src = {};
        src.w = width;
        src.h = height;
        src.bpp = 32;
        src.pitch = width * 4;
        src.vidrect = {0, 0, width, height};
        src.bits = new BYTE[bytes];
        CMemSubPic image(src);
        image.ClearDirtyRect();
        RECT bounds = {};
        const auto rendered = cue.Render(src, 10000000, 24., bounds);
        if (FAILED(rendered)) return 0;
        for (int y = 0; y < height; ++y) {
            int shade = 8 + (height-y) * 32 / height;
            for (int x = 0; x < width; ++x) {
                auto p = pixels + (y * width + x) * 4;
                p[0] = shade + 8;
                p[1] = shade + 11;
                p[2] = shade;
                p[3] = 255;
            }
        }
        auto target = src;
        target.bits = pixels;
        if (rendered == S_OK && FAILED(image.AlphaBlt(&src.vidrect, &target.vidrect, &target))) return 0;
        for (size_t i = 3; i < bytes; i += 4) pixels[i] = 255;
        return 1;
    }
    // Only the DVD preview graph runs while seeking. Stop it after copying
    // the thumbnail or cancelling the request, leaving playback untouched.
    static void end_preview() {
        auto f = frame();
        if (loaded(f) && f->GetPlaybackMode() == PM_DVD && f->m_pMC_preview)
            f->m_pMC_preview->Pause();
    }
    static int request_preview(int64_t ms) {
        auto f = frame();
        if (!loaded(f) || !f->CanPreviewUse() || !f->m_pMC_preview ||
            ms < 0 || ms > f->GetDur() / 10000) return 0;
        if (f->GetPlaybackMode() == PM_DVD) {
            if (!f->m_pDVDI || !f->m_pDVDI_preview || !f->m_pDVDC_preview) return 0;
        } else if (f->GetPlaybackMode() != PM_FILE || !f->m_pMS_preview) return 0;
        // The overlay removes the popup from the original seeking routine.
        return SUCCEEDED(f->PreviewWindowShow(ms * 10000));
    }
    static int preview_frame(uint8_t* dst, size_t capacity) {
        auto f = frame();
        if (!loaded(f) || !f->CanPreviewUse() || !f->m_pMC_preview || !dst ||
            capacity < 320 * 180 * 4) return 0;
        OAFilterState state;
        if (f->m_pMC_preview->GetState(0, &state) != S_OK ||
            (state != State_Paused && !(state == State_Running && f->GetPlaybackMode() == PM_DVD))) return 0;
        BITMAPINFOHEADER info = {sizeof(info)};
        BYTE* pixels = nullptr;
        DWORD bytes = 0;
        REFERENCE_TIME time = 0;
        std::vector<BYTE> dib;
        CComHeapPtr<BYTE> owned;
        if (f->m_pCAP_preview) {
            auto& cap = f->m_pCAP_preview;
            if (cap->GetDIB(nullptr, &bytes) != S_OK || bytes <= sizeof(info) || bytes > 128 * 1024 * 1024) return 0;
            dib.resize(bytes);
            if (cap->GetDIB(dib.data(), &bytes) != S_OK || bytes > dib.size() || bytes <= sizeof(info)) return 0;
            memcpy(&info, dib.data(), sizeof(info));
            pixels = dib.data() + sizeof(info);
            bytes -= sizeof(info);
        } else if (f->m_pMFVDC_preview) {
            if (f->m_pMFVDC_preview->GetCurrentImage(&info, &pixels, &bytes, &time) != S_OK) return 0;
            owned.Attach(pixels);
        }
        if (!pixels || info.biBitCount != 32 || info.biWidth <= 0 || !info.biHeight ||
            info.biHeight == LONG_MIN || info.biSize != sizeof(info)) return 0;
        const long width = info.biWidth, height = abs(info.biHeight);
        if (int64_t(width) * height > bytes / 4) return 0;
        const double scale = (std::min)(320.0 / width, 180.0 / height);
        const int w = (std::max)(1, int(width * scale)), h = (std::max)(1, int(height * scale));
        for (int y = 0; y < h; ++y) {
            const int row = y * int64_t(height) / h;
            const auto src = pixels + (info.biHeight > 0 ? height - 1 - row : row) * width * 4;
            auto out = dst + (((180 - h) / 2 + y) * 320 + (320 - w) / 2) * 4;
            for (int x = 0; x < w; ++x) {
                memcpy(out, src + (x * int64_t(width) / w) * 4, 3);
                out[3] = 255;
                out += 4;
            }
        }
        return 1;
    }
    static void apply_audio() {
        auto frame = CanopyBridge::frame();
        if (!loaded(frame)) return;
        const auto& settings = AfxGetAppSettings();
        if (IFilterGraph* graph = frame->m_pGB) {
            BeginEnumFilters(graph, enumerator, filter) {
                CLSID id;
                if (SUCCEEDED(filter->GetClassID(&id)) && id == __uuidof(CMpaDecFilter)) {
                    CComQIPtr<IExFilterConfig> decoder = filter.p;
                    audio_processing::apply_decoder(settings, decoder.p);
                }
            }
            EndEnumFilters
        }
        CComQIPtr<IAudioSwitcherFilter> audio = frame->m_pSwitcherFilter.p;
        audio_processing::apply_switcher(settings, audio.p);
    }
    static void* video() { auto f = frame(); return f ? f->m_wndView.GetSafeHwnd() : nullptr; }
};
int canopy_cycle_subtitle(CMainFrame* f, bool forward, CString& name, bool& splitter) {
    try { return CanopyBridge::cycle_subtitle(f, forward, name, &splitter); }
    catch (CException* e) { e->Delete(); }
    catch (...) {}
    return -1;
}
bool canopy_taskbar_image(HWND hwnd, bool live, UINT width, UINT height) {
    try { return CanopyBridge::thumbnail(hwnd, live, width, height); }
    catch (CException* e) { e->Delete(); }
    catch (...) {}
    return false;
}
extern "C" bool mpc_has_tv_tuner() { return CanopyBridge::has_tv_tuner(); }
extern "C" void mpc_movie_size(int* x, int* y) {
    auto size=CanopyBridge::movie_size();
    *x=size.cx; *y=size.cy;
}
extern "C" int mpc_information(int stats, int i, wchar_t* out, size_t cap) {
    return CanopyBridge::information(stats!=0,i,out,cap);
}
extern "C" int mpc_bar(int style, wchar_t* out, size_t cap) {return CanopyBridge::bar(style,out,cap);}
extern "C" int mpc_subtitle_sample(uint8_t* out, size_t size) {
    try { return CanopyBridge::subtitle_sample(out,size); }
    catch (CException* e) { e->Delete(); }
    catch (...) {}
    return 0;
}
extern "C" int mpc_hold(int start, int flags) { return CanopyBridge::hold(start != 0, flags); }
uint32_t mpc_dvd_commands(void) { return CanopyBridge::dvd_commands(); }
int32_t mpc_dvd_pointer(void* ui, int32_t x, int32_t y, int32_t activate) {
    return CanopyBridge::dvd_pointer(static_cast<HWND>(ui), CPoint(x, y), activate != 0);
}
void canopy_apply_option(const wchar_t* id) { CanopyBridge::apply(id); }
void canopy_watch_subtitles(bool enabled) { CanopyBridge::watch_subtitles(enabled); }
void canopy_apply_audio() { CanopyBridge::apply_audio(); }
extern "C" {
int32_t mpc_logo(const wchar_t* path, uint8_t* bgra, size_t capacity, uint32_t* width, uint32_t* height) {
    try { return CanopyBridge::logo(path, bgra, capacity, width, height); }
    catch (CException* e) { e->Delete(); }
    catch (...) {}
    return 0;
}
void mpc_toggle_flybar_pin() {
    auto& settings = AfxGetAppSettings();
    settings.fFlybarOnTop = !settings.fFlybarOnTop;
}
int32_t mpc_toggle_clock(int32_t milliseconds) {
    auto& settings = AfxGetAppSettings();
    // Ctrl+I changes the OSD timer, which has a separate profile setting.
    auto& flag = milliseconds ? settings.bShowMilliSecs : settings.bRemainingTime;
    flag = !flag;
    return flag;
}
void mpc_seek_defaults(int* previews, int* markers) {
    auto& profile = AfxGetProfile();
    bool value = false;
    if (profile.ReadBool(IDS_R_SETTINGS, IDS_RS_SMARTSEEK, value)) *previews = value;
    if (profile.ReadBool(IDS_R_SETTINGS, IDS_RS_CHAPTER_MARKER, value)) *markers = value;
}
void mpc_seek_options(int previews, int markers) {
    auto& settings = AfxGetAppSettings();
    settings.fSmartSeek = previews != 0;
    settings.fChapterMarker = markers != 0;
}
int mpc_toggle_preview() {
    auto f = CanopyBridge::frame();
    return CanopyBridge::loaded(f) && f->TogglePreview();
}
void mpc_end_preview() { CanopyBridge::end_preview(); }
int mpc_preview_seek(int64_t ms) { return CanopyBridge::request_preview(ms); }
int mpc_preview_frame(uint8_t* out, size_t size) { return CanopyBridge::preview_frame(out, size); }
int32_t mpc_open(const wchar_t* p) { return CanopyBridge::open(p); }
int32_t mpc_files(const wchar_t* const* paths, size_t count, int32_t append, int64_t start) { return CanopyBridge::files(paths, count, append != 0, start); }
void mpc_playlist(void* context, mpc_playlist_visitor visitor) { CanopyBridge::playlist(context, visitor); }
int32_t mpc_play_item(uint32_t id) { return CanopyBridge::play_item(id); }
int32_t mpc_toggle_playback(void) { return CanopyBridge::toggle_playback(); }
int32_t mpc_play(void) { return CanopyBridge::transport(0); }
int32_t mpc_pause(void) { return CanopyBridge::transport(1); }
int32_t mpc_stop(void) { return CanopyBridge::transport(2); }
int32_t mpc_seek(int64_t p) { return CanopyBridge::seek(p); }
int32_t mpc_set_volume(int32_t v) { return CanopyBridge::volume(v); }
int32_t mpc_set_mute(int32_t v) { return CanopyBridge::mute(v); }
int32_t mpc_command(uint32_t id) { return CanopyBridge::command(id); }
int32_t mpc_get_video_framing(mpc_video_framing* out) { return CanopyBridge::video_framing(out); }
int32_t mpc_get_renderer_controls(mpc_renderer_controls* out) { return CanopyBridge::renderer_controls(out); }
int32_t mpc_get_track_controls(mpc_track_controls* out) { return CanopyBridge::track_controls(out); }
void mpc_load_audio(uint32_t id, LPCWSTR const* paths, size_t count, uint8_t* results) {
    if (!results) return;
    std::fill_n(results, count, MPC_AUDIO_FAILED);
    try { CanopyBridge::load_audio(id, paths, count, results); }
    catch (CException* e) { e->Delete(); }
    catch (...) {}
}
double mpc_playback_menu(void* ctx, mpc_playback_visitor visit) {
    try { return CanopyBridge::playback_menu(ctx, visit); }
    catch (CException* e) { e->Delete(); }
    catch (...) {}
    return 1.0;
}
int32_t mpc_set_playback_rate(int32_t ticks) {
    try { return CanopyBridge::set_playback_rate(ticks); }
    catch (CException* e) { e->Delete(); }
    catch (...) {}
    return 0;
}
int32_t mpc_get_snapshot(mpc_snapshot* s) { return CanopyBridge::snapshot(s); }
int32_t mpc_get_title(wchar_t* b, size_t n) { return CanopyBridge::title(b,n); }
int32_t mpc_item_path(uint32_t id, wchar_t* b, size_t n) { return CanopyBridge::item_path(id,b,n); }
int32_t mpc_get_path(wchar_t* b, size_t n) { return CanopyBridge::path(b,n); }
int32_t mpc_get_error(wchar_t* b, size_t n) { return CanopyBridge::error(b,n); }
int32_t mpc_chapter_count(void) { return CanopyBridge::chapters(); }
int32_t mpc_jump_targets(void* context, mpc_jump_visitor visit) {
    try { return CanopyBridge::jump_targets(context, visit); }
    catch (CException* error) { error->Delete(); } catch (...) {}
    return 0;
}
int32_t mpc_jump_chapter(void) {
    try { return CanopyBridge::jump_chapter(); }
    catch (CException* error) { error->Delete(); } catch (...) {}
    return -1;
}
int32_t mpc_jump_select(int32_t kind, uint32_t id) {
    try { return CanopyBridge::jump_select(kind, id); }
    catch (CException* error) { error->Delete(); } catch (...) {}
    return 0;
}
int32_t mpc_chapter(int32_t i, int64_t* p, wchar_t* b, size_t n) { return CanopyBridge::chapter(i,p,b,n); }
int32_t mpc_audio_tracks(void* context, mpc_track_visitor visit) {
    try { return CanopyBridge::collect_audio(context, visit); }
    catch (CException* error) { error->Delete(); } catch (...) {}
    return 0;
}
int32_t mpc_select_audio_track(int32_t i) {
    try { return CanopyBridge::select_audio(i); }
    catch (CException* error) { error->Delete(); } catch (...) {}
    return 0;
}
int32_t mpc_subtitle_tracks(void* context, mpc_track_visitor visit) {
    try { return CanopyBridge::collect_subtitles(context, visit); }
    catch (CException* error) { error->Delete(); } catch (...) {}
    return 0;
}
int32_t mpc_select_subtitle_track(int32_t i) {
    try { return CanopyBridge::select_sub(i); }
    catch (CException* error) { error->Delete(); } catch (...) {}
    return 0;
}
int32_t mpc_subtitle_off(void) {
    try { return CanopyBridge::sub_off(); }
    catch (CException* error) { error->Delete(); } catch (...) {}
    return 0;
}
int32_t mpc_load_subtitle(uint32_t id, const wchar_t* p, const wchar_t* original, const wchar_t* video) {
    try { return CanopyBridge::load_sub(id, p, original, video); }
    catch (CException* error) { error->Delete(); } catch (...) {}
    return 0;
}
int32_t mpc_set_subtitle_delay(int32_t d) { return CanopyBridge::delay(d); }
void* mpc_frame_hwnd(void) { auto f = CanopyBridge::frame(); return f ? f->GetSafeHwnd() : nullptr; }
void mpc_restore_on_top(void) { CanopyBridge::restore_on_top(); }
void* mpc_video_hwnd(void) { return CanopyBridge::video(); }
}


// OnPlayGoto computes timing on the owning UI thread. GPUI consumes it
// on the next command drain, retaining DirectShow's 100 ns precision.
static int64_t gotoPosition = 0, gotoDuration = 0;
static double gotoRate = 0;
void canopy_goto(REFERENCE_TIME position, REFERENCE_TIME duration, double fps) {
    if (duration < 0) return;
    gotoPosition = position;
    gotoDuration = duration;
    if (!(fps > 0)) {
        CString value;
        AfxGetProfile().ReadString(IDS_R_DLG_GOTO, IDS_RS_DLG_GOTO_FPS, value);
        fps = _wtof(value);
    }
    gotoRate = fps > 0 ? fps : 0;
    extern BOOL canopy_queue(UINT);
    canopy_queue(0x10001);
}
extern "C" int mpc_goto_info(int64_t* position, int64_t* duration, double* fps) {
    *position = gotoPosition;
    *duration = gotoDuration;
    *fps = gotoRate;
    int mode = 0;
    AfxGetProfile().ReadInt(IDS_R_DLG_GOTO, IDS_RS_DLG_GOTO_LASTTIMEFMT, mode);
    return mode == 1;
}
extern "C" int mpc_goto_seek(int64_t ticks, int byFrame) {
    return CanopyBridge::go_to(ticks, byFrame != 0);
}
