#include "stdafx.h"
#include "MainFrm.h"
#include "catalog.h"
#include "filters/transform/MpaDecFilter/MpaDecFilter.h"
#include "filters/transform/DVDVideoDecoder/MpcDvdVideoDecoder.h"

namespace {
template<class Filter, class Interface>
CComQIPtr<Interface> decoder() {
    HRESULT hr = E_FAIL;
    CUnknown* raw = CreateInstance<Filter>(nullptr, &hr);
    if (!raw) return {};
    CComPtr<IUnknown> owner = (IUnknown*)(INonDelegatingUnknown*)raw;
    if (FAILED(hr)) return {};
    return CComQIPtr<Interface>(owner);
}
CString result(HRESULT hr) {
    return SUCCEEDED(hr) ? CString() : CString(L"Could not apply the decoder setting.");
}
}

void catalog_decoders(Catalog& c)
{
    CComQIPtr<IMpaDecFilter> audio; if (c.activeFilter) audio = c.activeFilter; else audio = decoder<CMpaDecFilter, IMpaDecFilter>();
    c.group = L"Internal filters › Audio decoder";
    if (audio) {
        c.toggle(L"decoder.audio.sync", L"Correct audio/video synchronization", audio->GetAVSyncCorrection(), true, [audio](bool v) {
            HRESULT hr = audio->SetAVSyncCorrection(v); if (SUCCEEDED(hr)) hr = audio->SaveSettings(); return result(hr);
        });
        c.toggle(L"decoder.audio.drc", L"Dynamic range control for AC-3 and E-AC-3", audio->GetDynamicRangeControl(), false, [audio](bool v) {
            HRESULT hr = audio->SetDynamicRangeControl(v); if (SUCCEEDED(hr)) hr = audio->SaveSettings(); return result(hr);
        });
        struct Bitstream { const wchar_t* id; const wchar_t* label; IMpaDecFilter::enctype type; };
        const Bitstream entries[] = {
            {L"decoder.audio.ac3", L"AC-3 passthrough", IMpaDecFilter::ac3},
            {L"decoder.audio.eac3", L"E-AC-3 passthrough", IMpaDecFilter::eac3},
            {L"decoder.audio.truehd", L"TrueHD passthrough", IMpaDecFilter::truehd},
            {L"decoder.audio.dts", L"DTS passthrough", IMpaDecFilter::dts},
            {L"decoder.audio.dtshd", L"DTS-HD passthrough", IMpaDecFilter::dtshd},
            {L"decoder.audio.ac3enc", L"AC-3 encoding", IMpaDecFilter::ac3enc},
        };
        for (const auto& entry : entries) {
            auto type = entry.type;
            auto& row = c.toggle(entry.id, entry.label, audio->GetSPDIF(type), false, [audio, type](bool v) {
                HRESULT hr = audio->SetSPDIF(type, v); if (SUCCEEDED(hr)) hr = audio->SaveSettings(); return result(hr);
            });
            if (type == IMpaDecFilter::dtshd && !audio->GetSPDIF(IMpaDecFilter::dts)) row.disabled = L"Enable DTS passthrough first.";
        }
    } else {
        c.action(L"decoder.audio.unavailable", L"Audio decoder unavailable", false, [] { return CString(L"Could not create the internal audio decoder."); }).disabled = L"Could not create the internal audio decoder.";
    }

    CComQIPtr<IMpcDvdVideoDec> video; if (c.activeFilter) video = c.activeFilter; else video = decoder<CMpeg2DecFilter, IMpcDvdVideoDec>();
    c.group = L"Internal filters › MPEG-2 video decoder";
    if (video) {
        c.toggle(L"decoder.video.interlaced", L"Set interlaced output flag", video->IsInterlacedEnabled(), true, [video](bool v) {
            HRESULT hr = video->EnableInterlaced(v); if (SUCCEEDED(hr)) hr = video->Apply(); return result(hr);
        });
        c.toggle(L"decoder.video.forcedsubs", L"Always display forced subtitles", video->IsForcedSubtitlesEnabled(), true, [video](bool v) {
            HRESULT hr = video->EnableForcedSubtitles(v); if (SUCCEEDED(hr)) hr = video->Apply(); return result(hr);
        });
        auto& deint = c.choice(L"decoder.video.deinterlace", L"Deinterlacing", video->GetDeinterlaceMethod(), DIAuto, {L"Auto", L"Weave", L"Blend", L"Bob"}, [video](int v) {
            HRESULT hr = video->SetDeinterlaceMethod(static_cast<ditype>(v)); if (SUCCEEDED(hr)) hr = video->Apply(); return result(hr);
        });
        if (video->IsInterlacedEnabled()) deint.disabled = L"Disable the interlaced output flag first.";
#define VIDEO_NUMBER(id, name, get, set, def, lo, hi) \
        c.number(L"decoder.video." id, L##name, video->get(), def, lo, hi, [video](int v) { HRESULT hr = video->set(v); if (SUCCEEDED(hr)) hr = video->Apply(); return result(hr); })
        VIDEO_NUMBER(L"brightness", "Brightness", GetBrightness, SetBrightness, 0, -128, 128);
        VIDEO_NUMBER(L"contrast", "Contrast (%)", GetContrast, SetContrast, 100, 0, 200);
        VIDEO_NUMBER(L"hue", "Hue", GetHue, SetHue, 0, -180, 180);
        VIDEO_NUMBER(L"saturation", "Saturation (%)", GetSaturation, SetSaturation, 100, 0, 200);
#undef VIDEO_NUMBER
        c.action(L"decoder.video.tvtopc", L"Apply TV to PC levels", false, [video]() {
            HRESULT hr = video->SetBrightness(-16); if (SUCCEEDED(hr)) hr = video->SetContrast(100 * 255 / (235 - 16));
            if (SUCCEEDED(hr)) hr = video->Apply(); return result(hr);
        });
        c.action(L"decoder.video.resetcolor", L"Reset video color controls", false, [video]() {
            HRESULT hr = video->SetBrightness(0); if (SUCCEEDED(hr)) hr = video->SetContrast(100);
            if (SUCCEEDED(hr)) hr = video->SetHue(0); if (SUCCEEDED(hr)) hr = video->SetSaturation(100);
            if (SUCCEEDED(hr)) hr = video->Apply(); return result(hr);
        });
    } else {
        c.action(L"decoder.video.unavailable", L"MPEG-2 decoder unavailable", false, [] { return CString(L"Could not create the internal MPEG-2 decoder."); }).disabled = L"Could not create the internal MPEG-2 decoder.";
    }
}
