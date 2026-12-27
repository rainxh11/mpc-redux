#include "stdafx.h"
#include "MainFrm.h"
#include "GraphThread.h"
#include "TunerScanDlg.h" // TunerScanData is the graph thread's request type.
#include <algorithm>
#include <mutex>
#include <vector>

struct TunerOptions {
    int first, last, bandwidth, offset, useOffset, ignoreEncrypted;
};

struct TunerStatus {
    int ready, state, frequency, progress, strength, quality, count;
};

namespace {
enum ScanState { Idle, Scanning, Stopping, Stopped, Complete, Failed };

// MPC owns a single playback graph. The UI never waits for the tuner or
// hands the graph thread an HWND belonging to a transient scan window.
std::mutex guard;
struct Scan {
    TunerStatus status{};
    bool ignoreEncrypted = false;
    bool discarded = false;
    IGraphBuilder2* graph = nullptr; // Identity only, compared on the GUI thread.
    CComPtr<IBDATuner> queued;
    TunerScanData* request = nullptr;
    std::vector<CDVBChannel> channels;

    bool busy() const {
        return status.state == Scanning || status.state == Stopping;
    }
} scan;

bool cancelled() {
    std::lock_guard lock(guard);
    return scan.status.state != Scanning;
}

bool valid(const TunerOptions& options) {
    const auto delta = options.useOffset ? std::abs(static_cast<long long>(options.offset)) : 0;
    return options.first > delta && options.first <= options.last
        && options.last <= INT_MAX - delta
        && options.bandwidth >= 1000 && options.bandwidth % 1000 == 0;
}
}

struct CanopyTuner {
    static CMainFrame* frame() {
        auto* f = DYNAMIC_DOWNCAST(CMainFrame, AfxGetMainWnd());
        return f && IsWindow(f->GetSafeHwnd()) ? f : nullptr;
    }

    static IGraphBuilder2* graph(CMainFrame* f) {
        return f && f->m_eMediaLoadState == MLS_LOADED && f->GetPlaybackMode() == PM_CAPTURE
            && AfxGetAppSettings().iDefaultCaptureDevice == 1 && f->m_pGraphThread
            ? f->m_pGB.p : nullptr;
    }

    static int availability(CMainFrame* f) {
        if (!f || f->m_eMediaLoadState == MLS_LOADING || f->m_eMediaLoadState == MLS_CLOSING) return 3;
        if (AfxGetAppSettings().iDefaultCaptureDevice != 1) return 2;
        CComQIPtr<IBDATuner> tuner = graph(f);
        return tuner ? 1 : 0;
    }

    static bool begin(const TunerOptions& options) {
        auto* f = frame();
        auto* source = graph(f);
        if (!source || !valid(options)) return false;
        CComQIPtr<IBDATuner> tuner = source;
        if (!tuner) return false;
        auto request = std::make_unique<TunerScanData>();
        request->FrequencyStart = options.first;
        request->FrequencyStop = options.last;
        request->Bandwidth = options.bandwidth;
        request->Offset = options.useOffset ? options.offset : 0;
        request->Hwnd = nullptr;
        {
            std::lock_guard lock(guard);
            if (scan.busy()) return false;
            // Do not fall back to a blocking scan on the GPUI thread. Transfer
            // ownership only after MPC's graph queue accepts the request.
            if (!f->m_pGraphThread->PostThreadMessage(CGraphThread::TM_TUNER_SCAN, 0,
                                                      reinterpret_cast<LPARAM>(request.get()))) {
                return false;
            }
            scan.request = request.release();
            scan.graph = source;
            scan.queued.Attach(tuner.Detach());
            scan.channels.clear();
            scan.ignoreEncrypted = options.ignoreEncrypted != 0;
            scan.discarded = false;
            scan.status = {1, Scanning, options.first, 0, 0, 0, 0};

            // CFGManagerBDA reads iBDABandwidth (MHz) when setting each
            // frequency. The scan step itself is expressed in kHz.
            auto& settings = AfxGetAppSettings();
            settings.iBDAScanFreqStart = options.first;
            settings.iBDAScanFreqEnd = options.last;
            settings.iBDABandwidth = options.bandwidth / 1000;
            settings.iBDAOffset = options.offset;
            settings.fBDAUseOffset = options.useOffset != 0;
            settings.fBDAIgnoreEncryptedChannels = scan.ignoreEncrypted;
        }
        f->PostMessageW(WM_SAVESETTINGS);
        return true;
    }

    static bool save() {
        auto* f = frame();
        if (!f) return false;
        std::list<CDVBChannel> channels;
        {
            std::lock_guard lock(guard);
            if (scan.busy() || scan.channels.empty() || scan.discarded) return false;
            for (const auto& channel : scan.channels) {
                channels.push_back(channel);
                channels.back().SetPrefNumber(static_cast<int>(channels.size() - 1));
                // The legacy profile separates fields with an unescaped pipe.
                CStringW name(channel.GetName());
                if (name.Replace(L'|', L'\u2502')) channels.back().SetName(name.GetString());
            }
        }
        auto& settings = AfxGetAppSettings();
        settings.m_DVBChannels.swap(channels);
        if (!settings.FindChannelByPref(settings.nDVBLastChannel)) settings.nDVBLastChannel = 0;
        // The profile reader consumes consecutive numbered entries. A shorter
        // scan must not resurrect stale channels on the next launch.
        for (size_t i = settings.m_DVBChannels.size(); i < channels.size(); ++i) {
            CStringW key;
            key.Format(L"%zu", i);
            AfxGetProfile().DeleteValue(IDS_R_DVB, key);
        }
        auto& nav = f->m_wndNavigationBar.m_navdlg;
        if (IsWindow(nav.GetSafeHwnd())) nav.UpdateElementList();
        f->PostMessageW(WM_SAVESETTINGS);
        return true;
    }
};

// Synchronous on MPC's graph thread. Copy the parsed channel directly, so
// stream metadata and titles containing '|' survive the handoff to the list.
void canopy_tuner_channel(CDVBChannel& channel) {
    std::lock_guard lock(guard);
    if (scan.status.state != Scanning || (scan.ignoreEncrypted && channel.IsEncrypted())) return;
    const int number = channel.GetOriginNumber();
    auto pos = scan.channels.end();
    if (number) {
        pos = std::find_if(scan.channels.begin(), pos, [number](const CDVBChannel& other) {
            return other.GetOriginNumber() > number;
        });
    }
    scan.channels.insert(pos, channel);
    scan.status.count = static_cast<int>(scan.channels.size());
}

void canopy_scan(TunerScanData* request) {
    CComPtr<IBDATuner> tuner;
    {
        std::lock_guard lock(guard);
        if (!request || request != scan.request) return;
        scan.request = nullptr;
        tuner.Attach(scan.queued.Detach());
    }
    const LONG offsets[] = {0, request->Offset, -request->Offset};
    const auto steps = (request->FrequencyStop - request->FrequencyStart) / request->Bandwidth + 1;
    bool readStats = false;
    for (ULONG step = 0; step < steps && !cancelled(); ++step) {
        const auto base = request->FrequencyStart + step * request->Bandwidth;
        for (int i = 0; i < (request->Offset ? 3 : 1) && !cancelled(); ++i) {
            const auto frequency = static_cast<LONG>(base) + offsets[i];
            {
                std::lock_guard lock(guard);
                scan.status.frequency = frequency;
            }
            if (FAILED(tuner->SetFrequency(frequency))) continue;
            Sleep(200); // Allow the BDA device to settle, as in MPC-BE.
            if (cancelled()) break;
            BOOLEAN present = FALSE, locked = FALSE;
            LONG strength = 0, quality = 0;
            const auto result = tuner->GetStats(present, locked, strength, quality);
            {
                std::lock_guard lock(guard);
                scan.status.strength = std::clamp<LONG>(strength, 0, 100);
                scan.status.quality = std::clamp<LONG>(quality, 0, 100);
            }
            if (FAILED(result)) continue;
            readStats = true;
            if (present && !cancelled() && SUCCEEDED(tuner->Scan(frequency, nullptr))) break;
        }
        std::lock_guard lock(guard);
        if (scan.status.state == Scanning) {
            scan.status.progress = static_cast<int>((step + 1) * 100ULL / steps);
        }
    }
    tuner.Release();
    std::lock_guard lock(guard);
    scan.graph = nullptr;
    if (scan.discarded) {
        scan.status = {};
    } else {
        scan.status.state = scan.status.state == Stopping ? Stopped : readStats ? Complete : Failed;
    }
}

extern "C" void mpc_tuner_options(TunerOptions* out) {
    const auto& s = AfxGetAppSettings();
    const int bandwidth = s.iBDABandwidth > 0 && s.iBDABandwidth <= INT_MAX / 1000
        ? s.iBDABandwidth * 1000 : 8000;
    *out = {s.iBDAScanFreqStart, s.iBDAScanFreqEnd, bandwidth, s.iBDAOffset,
            s.fBDAUseOffset, s.fBDAIgnoreEncryptedChannels};
}

extern "C" void mpc_tuner_status(TunerStatus* out) {
    auto* f = CanopyTuner::frame();
    const auto ready = CanopyTuner::availability(f);
    std::lock_guard lock(guard);
    if (scan.status.state == Scanning && (ready != 1 || scan.graph != CanopyTuner::graph(f))) {
        scan.status.state = Stopping;
    }
    *out = scan.status;
    out->ready = ready;
}

extern "C" int mpc_tuner_start(const TunerOptions* options) {
    return CanopyTuner::begin(*options);
}

extern "C" void mpc_tuner_stop(int discard) {
    std::lock_guard lock(guard);
    if (scan.busy()) scan.status.state = Stopping;
    if (discard) {
        scan.discarded = true;
        scan.channels.clear();
        scan.status.count = 0;
        if (!scan.busy()) scan.status = {};
    }
}

extern "C" int mpc_tuner_save() {
    return CanopyTuner::save();
}

extern "C" void mpc_tuner_channels(void* context,
    void (*visit)(void*, int, LPCWSTR, size_t, ULONG, int)) {
    std::lock_guard lock(guard);
    for (auto& channel : scan.channels) {
        const auto name = channel.GetName();
        visit(context, channel.GetOriginNumber(), name, wcslen(name),
              channel.GetFrequency(), channel.IsEncrypted());
    }
}
