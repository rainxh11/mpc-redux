#pragma once

// Apply to an already connected graph in the same order as
// CPPageSoundProcessing::OnApply. Graphs without a decoder or switcher still
// retain the profile values for their next open.
namespace audio_processing {
template<class Settings, class Decoder>
void apply_decoder(const Settings& s, Decoder* decoder) {
    if (decoder) {
        decoder->Flt_SetBool("stereodownmix",
            s.bAudioMixer && s.nAudioMixerLayout == SPK_STEREO && s.bAudioStereoFromDecoder);
    }
}

template<class Settings, class Switcher>
void apply_switcher(const Settings& s, Switcher* audio) {
    if (!audio) return;
    audio->SetChannelMixer(s.bAudioMixer, s.nAudioMixerLayout);
    audio->SetBassRedirect(s.bAudioBassRedirect);
    audio->SetLevels(s.dAudioCenter_dB, s.dAudioSurround_dB);
    audio->SetAudioGain(s.dAudioGain_dB);
    audio->SetAutoVolumeControl(s.bAudioAutoVolumeControl, s.bAudioNormBoost,
        s.iAudioNormLevel, s.iAudioNormRealeaseTime);
    audio->SetOutputFormats(s.iAudioSampleFormats);
    audio->SetAudioTimeShift(s.bAudioTimeShift ? 10000LL * s.iAudioTimeShift : 0);
    if (s.bAudioFilters) audio->SetAudioFilter1(s.strAudioFilter1);
    else audio->SetAudioFilter1(nullptr);
    audio->SetAudioFiltersNotForStereo(s.bAudioFiltersNotForStereo);
}
}
