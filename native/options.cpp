// MPC-BE settings bridge. Compiled in the mplayerc project, on its GUI thread.
#include "stdafx.h"
#include "MainFrm.h"
#include "options.h"

namespace {
struct Choice { int value; const wchar_t* label; };
struct Option {
    const wchar_t* id;
    const wchar_t* group;
    const wchar_t* name;
    int type, minimum, maximum;
    bool CAppSettings::*boolean;
    int CAppSettings::*integer;
    const Choice* choices;
    int choice_count;
};
#define BOOL_OPT(group, name, member) { L## #member, L##group, L##name, 0, 0, 1, &CAppSettings::member, nullptr, nullptr, 0 }
#define INT_OPT(group, name, member, lo, hi) { L## #member, L##group, L##name, 1, lo, hi, nullptr, &CAppSettings::member, nullptr, 0 }
#define CHOICE_OPT(group, name, member, list) { L## #member, L##group, L##name, 2, 0, 0, nullptr, &CAppSettings::member, list, static_cast<int>(sizeof(list)/sizeof(list[0])) }
static const Choice audioWindow[] = { {0,L"None"}, {1,L"Cover"}, {2,L"Hide window"} };
static const Choice similarFiles[] = { {0,L"None"}, {1,L"Similar files"}, {2,L"All files"} };
static const Choice videoCodec[] = { {0,L"H.264"}, {1,L"VP9"}, {2,L"AV1"} };
static const Choice audioCodec[] = { {0,L"AAC"}, {1,L"Opus"} };
static const Choice startupWindow[] = { {0,L"Default"}, {1,L"Remember last"}, {2,L"Specified size"} };
static const Choice playbackWindow[] = { {0,L"Do not resize"}, {1,L"Scale to video"}, {2,L"Fit screen"}, {3,L"Fit screen for larger videos"} };
static const Option options[] = {
    BOOL_OPT("Playback", "Loop forever", fLoopForever),
    BOOL_OPT("Playback", "Rewind after playback", fRewind),
    BOOL_OPT("Playback", "Keep playback speed", bSpeedNotReset),
    BOOL_OPT("Playback", "Use built-in track selection", fUseInternalSelectTrackLogic),
    BOOL_OPT("Playback", "Remember selected tracks", bRememberSelectedTracks),
    BOOL_OPT("Playback", "Open files on a worker thread", fEnableWorkerThreadForOpening),
    BOOL_OPT("Playback", "Report failed pins", fReportFailedPins),
    BOOL_OPT("Playback", "Fast seek", fFastSeek),
    BOOL_OPT("Playback", "Pause minimized video", bPauseMinimizedVideo),
    CHOICE_OPT("Playback", "Audio window", nAudioWindowMode, audioWindow),
    CHOICE_OPT("Playback", "Add files from folder", nAddSimilarFiles, similarFiles),
    BOOL_OPT("Audio", "Autoload external audio", fAutoloadAudio),
    BOOL_OPT("Audio", "Prioritize external audio", fPrioritizeExternalAudio),
    BOOL_OPT("Subtitles", "Prioritize external subtitles", fPrioritizeExternalSubtitles),
    BOOL_OPT("Subtitles", "Disable internal subtitles", fDisableInternalSubtitles),
    BOOL_OPT("Subtitles", "Auto-detect subtitle encoding", bSubtitleAutoDetectCodePage),
    BOOL_OPT("Fullscreen", "Launch in fullscreen", fLaunchfullscreen),
    BOOL_OPT("Fullscreen", "Show controls in fullscreen", fShowBarsWhenFullScreen),
    BOOL_OPT("Fullscreen", "Exit fullscreen at end", fExitFullScreenAtTheEnd),
    BOOL_OPT("Fullscreen", "Exit fullscreen on focus loss", fExitFullScreenAtFocusLost),
    BOOL_OPT("Fullscreen", "Restore display mode on exit", fRestoreResAfterExit),
    CHOICE_OPT("Window size", "Startup window size", nStartupWindowMode, startupWindow),
    CHOICE_OPT("Window size", "Playback window size", nPlaybackWindowMode, playbackWindow),
    INT_OPT("Window size", "Fit screen margin percent", nAutoFitFactor, 20, 80),
    BOOL_OPT("Window size", "Reset size after closing file", bResetWindowAfterClosingFile),
    BOOL_OPT("Window size", "Remember window position", bRememberWindowPos),
    BOOL_OPT("Window size", "Limit window proportions", bLimitWindowProportions),
    BOOL_OPT("Window size", "Snap to desktop edges", bSnapToDesktopEdges),
    BOOL_OPT("Online video", "Enable yt-dlp", bYdlEnable),
    CHOICE_OPT("Online video", "Preferred video codec", iYdlVcodec, videoCodec),
    CHOICE_OPT("Online video", "Preferred audio codec", iYdlAcodec, audioCodec),
    BOOL_OPT("Online video", "Allow high frame rate", bYdlHighFps),
    BOOL_OPT("Online video", "Allow HDR", bYdlHDR),
    BOOL_OPT("Online video", "Prefer high audio bitrate", bYdlHighBitrate),
    BOOL_OPT("Online video", "Load playlists", bYdlLoadPlaylist),
    BOOL_OPT("Online video", "Use built-in YouTube playlist parser", bYoutubePlaylistParser),
    BOOL_OPT("Advanced", "Prevent minimize", fPreventMinimize),
    BOOL_OPT("Advanced", "Do not search in folders", fDontUseSearchInFolder),
    BOOL_OPT("Advanced", "Show zero hours", bShowZeroHours),
    INT_OPT("Advanced", "Minimum playlist duration (minutes)", nMinMPlsDuration, 0, 20),
    BOOL_OPT("Advanced", "Windows media controls", bWinMediaControls),
    BOOL_OPT("Advanced", "Check for updates automatically", bUpdaterAutoCheck),
    INT_OPT("Advanced", "Update check interval (days)", nUpdaterDelay, 1, 365),
};
#undef BOOL_OPT
#undef INT_OPT
#undef CHOICE_OPT
const Option* get_option(int index) {
    return index >= 0 && index < static_cast<int>(sizeof(options)/sizeof(options[0])) ? &options[index] : nullptr;
}
}
extern "C" int32_t mpc_option_count(void) { return static_cast<int32_t>(sizeof(options)/sizeof(options[0])); }
extern "C" int32_t mpc_option_get(int32_t index, mpc_option_info* info) {
    const auto* option = get_option(index);
    if (!option || !info) return 0;
    const auto& settings = AfxGetAppSettings();
    info->id = option->id; info->group = option->group; info->name = option->name;
    info->type = option->type; info->minimum = option->minimum; info->maximum = option->maximum;
    info->value = option->boolean ? (settings.*option->boolean ? 1 : 0) : settings.*option->integer;
    static const CAppSettings defaults;
    info->factory = option->boolean ? (defaults.*option->boolean ? 1 : 0) : defaults.*option->integer;
    info->choice_count = option->choice_count;
    return 1;
}
extern "C" int32_t mpc_option_choice(int32_t index, int32_t choice_index, int32_t* value, const wchar_t** label) {
    const auto* option = get_option(index);
    if (!option || !value || !label || choice_index < 0 || choice_index >= option->choice_count) return 0;
    *value = option->choices[choice_index].value; *label = option->choices[choice_index].label;
    return 1;
}
extern "C" int32_t mpc_option_set(int32_t index, int32_t value) {
    const auto* option = get_option(index);
    if (!option) return 0;
    if (option->type == 2) {
        bool valid = false;
        for (int i = 0; i < option->choice_count; ++i) valid |= option->choices[i].value == value;
        if (!valid) return 0;
    } else if (value < option->minimum || value > option->maximum) return 0;
    auto& settings = AfxGetAppSettings();
    if (option->boolean) settings.*option->boolean = value != 0;
    else settings.*option->integer = value;
    return 1;
}
extern "C" int32_t mpc_options_open_original(void) {
    auto* window = AfxGetMainWnd();
    if (!window || !::IsWindow(window->GetSafeHwnd())) return 0;
    return window->PostMessageW(WM_COMMAND, ID_VIEW_OPTIONS) ? 1 : 0;
}

