#include <cstdint>
#include <cstdlib>
#include <iostream>
#include <sstream>
#include <string>
#include <vector>

constexpr int SPK_STEREO = 1;
#include "../native/audio_processing.h"

struct FilterString {
    std::string value;
    operator const char*() const { return value.c_str(); }
};

struct Settings {
    bool bAudioMixer = false;
    int nAudioMixerLayout = SPK_STEREO;
    bool bAudioStereoFromDecoder = false, bAudioBassRedirect = false;
    double dAudioCenter_dB = 0, dAudioSurround_dB = 0, dAudioGain_dB = 0;
    bool bAudioAutoVolumeControl = false, bAudioNormBoost = true;
    int iAudioNormLevel = 75, iAudioNormRealeaseTime = 8;
    int iAudioSampleFormats = 30;
    bool bAudioTimeShift = false;
    int iAudioTimeShift = 0;
    bool bAudioFilters = false;
    FilterString strAudioFilter1;
    bool bAudioFiltersNotForStereo = false;
};

struct Spy {
    std::vector<std::string> calls;
    template<class... Args> void record(const char* name, Args... args) {
        std::ostringstream stream;
        stream << name;
        ((stream << '|' << args), ...);
        calls.push_back(stream.str());
    }
    void Flt_SetBool(const char* key, bool value) { record("decoder", key, value); }
    void SetChannelMixer(bool enabled, int layout) { record("mixer", enabled, layout); }
    void SetBassRedirect(bool enabled) { record("bass", enabled); }
    void SetLevels(double center, double surround) { record("levels", center, surround); }
    void SetAudioGain(double gain) { record("gain", gain); }
    void SetAutoVolumeControl(bool enabled, bool boost, int level, int release) { record("auto", enabled, boost, level, release); }
    void SetOutputFormats(int formats) { record("formats", formats); }
    void SetAudioTimeShift(std::int64_t delay) { record("delay", delay); }
    void SetAudioFilter1(const char* filter) { record("filter", filter ? filter : "<null>"); }
    void SetAudioFiltersNotForStereo(bool enabled) { record("nonstereo", enabled); }
};

static void require(bool value, const char* message) {
    if (!value) { std::cerr << "FAIL: " << message << '\n'; std::exit(1); }
}

static Spy expected(const Settings& s) {
    Spy result;
    auto* pEFC = &result;
    auto* pASF = &result;
#include "audio_processing_expected.inc"
    return result;
}

static Spy actual(const Settings& s) {
    Spy result;
    audio_processing::apply_decoder(s, &result);
    audio_processing::apply_switcher(s, &result);
    return result;
}

static void compare(const Settings& s) {
    const auto original = expected(s);
    const auto port = actual(s);
    require(original.calls.size() == 10, "original statements were extracted completely");
    if (original.calls != port.calls) {
        std::cerr << "Original calls:\n";
        for (const auto& call : original.calls) std::cerr << call << '\n';
        std::cerr << "Port calls:\n";
        for (const auto& call : port.calls) std::cerr << call << '\n';
        std::exit(1);
    }
}

int main() {
    Settings settings;
    audio_processing::apply_decoder(settings, static_cast<Spy*>(nullptr));
    audio_processing::apply_switcher(settings, static_cast<Spy*>(nullptr));
    compare(settings);
    for (bool mixer : {false, true}) {
        for (int layout : {SPK_STEREO, 4}) {
            for (bool stereo : {false, true}) {
                settings.bAudioMixer = mixer;
                settings.nAudioMixerLayout = layout;
                settings.bAudioStereoFromDecoder = stereo;
                const auto result = actual(settings);
                require(result.calls[0] == (mixer && layout == SPK_STEREO && stereo
                    ? "decoder|stereodownmix|1" : "decoder|stereodownmix|0"), "decoder stereo predicate");
                compare(settings);
            }
        }
    }
    settings.bAudioBassRedirect = true;
    settings.dAudioCenter_dB = -2.5;
    settings.dAudioSurround_dB = 3.5;
    settings.dAudioGain_dB = 6.0;
    settings.bAudioAutoVolumeControl = true;
    settings.bAudioNormBoost = false;
    settings.iAudioNormLevel = 63;
    settings.iAudioNormRealeaseTime = 9;
    settings.iAudioSampleFormats = 8;
    settings.bAudioTimeShift = true;
    settings.iAudioTimeShift = -1234;
    settings.bAudioFilters = true;
    settings.strAudioFilter1.value = "compand=example";
    settings.bAudioFiltersNotForStereo = true;
    compare(settings);
    auto values = actual(settings).calls;
    require(values[3] == "levels|-2.5|3.5", "live levels");
    require(values[4] == "gain|6", "live gain");
    require(values[6] == "formats|8", "live sample formats");
    require(values[7] == "delay|-12340000", "signed delay converted to 100 ns units");
    require(values[8] == "filter|compand=example", "enabled filter");
    settings.bAudioFilters = false;
    settings.bAudioTimeShift = false;
    compare(settings);
    values = actual(settings).calls;
    require(values[7] == "delay|0" && values[8] == "filter|<null>", "disabled delay and filter");
    std::cout << "Audio processing matches native OnApply calls\n";
}
