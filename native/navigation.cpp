#include "stdafx.h"
#include "MainFrm.h"
#include <algorithm>

// Same snapshot as tuner.cpp. A scan takes exclusive control of the graph,
// including while the graph thread is acknowledging a cancellation.
struct TunerStatus {
    int ready, state, frequency, progress, strength, quality, count;
};
extern "C" void mpc_tuner_status(TunerStatus* out);

namespace {
struct ChannelKey {
    int pref;
    ULONG frequency, service, transport, network;
};

struct Reception {
    int ready, scanning, progress, current, signal, strength, quality;
};

struct Audio {
    LPCWSTR language;
    ULONG pid;
    int codec;
};

struct Station {
    ChannelKey key;
    LPCWSTR name;
    int number, radio, encrypted, guide, selected, count;
    const Audio* tracks;
};

using VisitStation = void (*)(void*, const Station*);
using VisitGuide = void (*)(void*, LPCWSTR, LPCWSTR, LPCWSTR, LPCWSTR, LPCWSTR);

ChannelKey keyOf(const CDVBChannel& c) {
    return {c.GetPrefNumber(), c.GetFrequency(), c.GetSID(), c.GetTSID(), c.GetONID()};
}

// A newly saved scan can reuse a preference number for a different service.
CDVBChannel* lookup(const ChannelKey& key) {
    auto* c = AfxGetAppSettings().FindChannelByPref(key.pref);
    return c && c->GetFrequency() == key.frequency && c->GetSID() == key.service
        && c->GetTSID() == key.transport && c->GetONID() == key.network ? c : nullptr;
}

bool busy(const TunerStatus& status) {
    return status.state == 1 || status.state == 2;
}
}

struct CanopyNavigation {
    static CMainFrame* active(const TunerStatus& status) {
        return status.ready == 1 && !busy(status) ? DYNAMIC_DOWNCAST(CMainFrame, AfxGetMainWnd()) : nullptr;
    }

    static void read(Reception& out, void* context, VisitStation visit) {
        TunerStatus status{};
        mpc_tuner_status(&status);
        auto& s = AfxGetAppSettings();
        out = {status.ready, busy(status), status.progress, s.nDVBLastChannel, -1, 0, 0};
        if (auto* f = active(status)) {
            CComQIPtr<IBDATuner> tuner = f->m_pGB.p;
            BOOLEAN present = FALSE, locked = FALSE;
            LONG strength = 0, quality = 0;
            if (tuner && SUCCEEDED(tuner->GetStats(present, locked, strength, quality))) {
                out.signal = locked ? 2 : present ? 1 : 0;
                out.strength = strength;
                out.quality = quality;
            }
        }
        for (auto& c : s.m_DVBChannels) {
            if (!c.GetVideoPID() && c.GetAudioCount() <= 0) continue;
            Audio tracks[DVB_MAX_AUDIO]{};
            const int count = c.GetPrefNumber() == out.current
                ? std::clamp(c.GetAudioCount(), 0, DVB_MAX_AUDIO) : 0;
            for (int i = 0; i < count; ++i) {
                const auto* a = c.GetAudio(i);
                tracks[i] = {a->Language.GetString(), a->PID, a->Type};
            }
            const Station row{keyOf(c), c.GetName(), c.GetOriginNumber(), !c.GetVideoPID(),
                c.IsEncrypted(), c.GetNowNextFlag(), c.GetDefaultAudio(), count, tracks};
            visit(context, &row);
        }
    }

    // Resolve the current graph and channel at each action. No COM interface
    // or pointer into the saved list survives the synchronous GPUI call.
    static bool change(const ChannelKey& key, int index, ULONG pid, void* context, VisitGuide guide) {
        TunerStatus status{};
        mpc_tuner_status(&status);
        auto* f = active(status);
        auto* channel = lookup(key);
        if (!f || !channel) return false;
        CComQIPtr<IBDATuner> tuner = f->m_pGB.p;
        if (!tuner) return false;

        if (index < 0 && !guide) {
            if (FAILED(tuner->SetChannel(key.pref))) return false;
            f->DisplayCurrentChannelOSD();
            return true;
        }
        if (AfxGetAppSettings().nDVBLastChannel != key.pref) return false;
        if (guide) {
            if (!channel->GetNowNextFlag()) return false;
            PresentFollowing info;
            if (FAILED(tuner->UpdatePSI(info)) ||
                (info.cPresent.IsEmpty() && info.cFollowing.IsEmpty() && info.SummaryDesc.IsEmpty())) return false;
            CString osd = info.cPresent + L". " + info.StartTime + L" - " + info.Duration + L". " + info.SummaryDesc + L" ";
            const int line = osd.Find(L'\n');
            if (line > 0) osd.Truncate(line);
            f->m_OSD.DisplayMessage(OSD_TOPLEFT, osd, 8000, false, 12);
            guide(context, info.cPresent, info.StartTime, info.Duration, info.SummaryDesc, info.cFollowing);
            return true;
        }
        // IAMStreamSelect on CFGManagerBDA maps the selected audio PID and
        // switches decoder type. The audio switcher's pin order can differ.
        if (index < 0 || index >= channel->GetAudioCount() || index >= DVB_MAX_AUDIO || channel->GetAudio(index)->PID != pid)
            return false;
        CComQIPtr<IAMStreamSelect> streams = f->m_pGB.p;
        if (!streams || FAILED(streams->Enable(index, AMSTREAMSELECTENABLE_ENABLE))) return false;
        channel = lookup(key);
        if (!channel || AfxGetAppSettings().nDVBLastChannel != key.pref) return false;
        channel->SetDefaultAudio(index);
        f->PostMessageW(WM_SAVESETTINGS);
        return true;
    }
};

extern "C" void mpc_navigation_read(Reception* out, void* context, VisitStation visit) {
    CanopyNavigation::read(*out, context, visit);
}

extern "C" int mpc_navigation_tune(const ChannelKey* key) {
    return CanopyNavigation::change(*key, -1, 0, nullptr, nullptr);
}

extern "C" int mpc_navigation_audio(const ChannelKey* key, int index, ULONG pid) {
    return index >= 0 && CanopyNavigation::change(*key, index, pid, nullptr, nullptr);
}

extern "C" int mpc_navigation_guide(const ChannelKey* key, void* context, VisitGuide visit) {
    return CanopyNavigation::change(*key, -1, 0, context, visit);
}

extern "C" void mpc_navigation_visible(int visible) {
    if (AfxGetApp()) AfxGetAppSettings().fHideNavigation = !visible;
}

// The player drains commands later. A close, another source, or a manual
// hide may already have superseded OnFileOpenDevice's show request.
extern "C" int mpc_navigation_auto_show() {
    auto* f = AfxGetMainFrame();
    const auto& s = AfxGetAppSettings();
    return f && f->GetLoadState() == MLS_LOADED && f->GetPlaybackMode() == PM_CAPTURE
        && s.iDefaultCaptureDevice == 1 && !s.fHideNavigation;
}
