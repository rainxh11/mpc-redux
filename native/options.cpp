// MPC-BE settings bridge. Compiled in the mplayerc project, on its GUI thread.
#include "stdafx.h"
#include "MainFrm.h"
#include "options.h"
#include "mplayerc.h"
#include "MiniDump.h"
#include <clsids.h>
#include "DSUtil/DSUtil.h"
#include "DSUtil/FileHandle.h"
#include "DSUtil/HTTPAsync.h"
#include "DSUtil/text.h"
#include "SubPic/ISubPic.h"
#include <cmath>
#include <cwctype>
void canopy_apply_audio();
void canopy_distinct_audio_outputs(CAppSettings&);
void canopy_apply_option(const wchar_t* id);
HRESULT canopy_renderer(int);
void canopy_watch_subtitles(bool enabled);

namespace {
template<class Invalidate>
static void apply_forced_subtitles(bool forced, Invalidate invalidate) {
    g_bForcedSubtitle = forced;
    invalidate();
}

struct Choice { int value; const wchar_t* label; };
struct Option {
    const wchar_t* id;
    const wchar_t* group;
    const wchar_t* name;
    int type, minimum, maximum;
    int (*read)(const CAppSettings&);
    void (*write)(CAppSettings&, int);
    const Choice* choices;
    int choice_count;
    CStringW CAppSettings::*text;
};
#define READ(member) [](const CAppSettings& s) -> int { return s.member; }
#define WRITE(member) [](CAppSettings& s, int value) { s.member = value; }
#define BOOL_OPT(group, name, member) { L## #member, L##group, L##name, 0, 0, 1, READ(member), [](CAppSettings& s,int v) { s.member = (v != 0); }, nullptr, 0, nullptr }
#define INT_OPT(group, name, member, lo, hi) { L## #member, L##group, L##name, 1, lo, hi, READ(member), WRITE(member), nullptr, 0, nullptr }
#define CHOICE_OPT(group, name, member, list) { L## #member, L##group, L##name, 2, 0, 0, READ(member), WRITE(member), list, static_cast<int>(std::size(list)), nullptr }
#define TEXT_OPT(group, name, member) { L## #member, L##group, L##name, 3, 0, 0, nullptr, nullptr, nullptr, 0, &CAppSettings::member }
#define STYLE_BOOL(group, name, member) { L"substyle." L## #member, L##group, L##name, 0, 0, 1, [](const CAppSettings& s)->int { return !!s.subdefstyle.member; }, [](CAppSettings& s,int v) { s.subdefstyle.member = !!v; }, nullptr, 0, nullptr }
#define STYLE_INT(group, name, member, lo, hi) { L"substyle." L## #member, L##group, L##name, 1, lo, hi, [](const CAppSettings& s)->int { return s.subdefstyle.member; }, [](CAppSettings& s,int v) { s.subdefstyle.member = v; }, nullptr, 0, nullptr }
#define STYLE_CHOICE(group, name, member, list) { L"substyle." L## #member, L##group, L##name, 2, 0, 0, [](const CAppSettings& s)->int { return s.subdefstyle.member; }, [](CAppSettings& s,int v) { s.subdefstyle.member = static_cast<decltype(s.subdefstyle.member)>(v); }, list, static_cast<int>(std::size(list)), nullptr }
#define STYLE_ALPHA(name, i) { L"substyle.alpha" L## #i, L"Subtitle colors", L##name, 1, 0, 255, [](const CAppSettings& s)->int { return 255 - s.subdefstyle.alpha[i]; }, [](CAppSettings& s,int v) { s.subdefstyle.alpha[i] = static_cast<BYTE>(255 - v); }, nullptr, 0, nullptr }
#define STYLE_TEXT(group, name, id) { L"substyle." L##id, L##group, L##name, 3, 0, 0, nullptr, nullptr, nullptr, 0, nullptr }
static const Choice codepages[] = {{0,L"System default"},{1250,L"Central European (1250)"},{1251,L"Cyrillic (1251)"},{1253,L"Greek (1253)"},{1252,L"Western European (1252)"},{1254,L"Turkish (1254)"},{1255,L"Hebrew (1255)"},{1256,L"Arabic (1256)"},{1257,L"Baltic (1257)"},{1258,L"Vietnamese (1258)"},{1361,L"Korean Johab (1361)"},{874,L"Thai (874)"},{932,L"Japanese (932)"},{936,L"Simplified Chinese (936)"},{949,L"Korean (949)"},{950,L"Traditional Chinese (950)"},{54936,L"GB18030 (54936)"}};
static const Choice charsets[] = {{ANSI_CHARSET,L"ANSI"},{DEFAULT_CHARSET,L"Default"},{SHIFTJIS_CHARSET,L"Shift JIS"},{HANGUL_CHARSET,L"Hangul"},{GB2312_CHARSET,L"GB2312"},{CHINESEBIG5_CHARSET,L"Big5"},{JOHAB_CHARSET,L"Johab"},{HEBREW_CHARSET,L"Hebrew"},{ARABIC_CHARSET,L"Arabic"},{GREEK_CHARSET,L"Greek"},{TURKISH_CHARSET,L"Turkish"},{VIETNAMESE_CHARSET,L"Vietnamese"},{THAI_CHARSET,L"Thai"},{EASTEUROPE_CHARSET,L"East European"},{RUSSIAN_CHARSET,L"Russian"},{BALTIC_CHARSET,L"Baltic"}};
static const Choice borderStyles[] = {{0,L"Outline"},{1,L"Opaque box"}};
static const Choice relativePositions[] = {{STSStyle::WINDOW,L"Window"},{STSStyle::VIDEO,L"Video"},{STSStyle::AUTO,L"Automatic"}};
static const Choice alignment[] = {{1,L"Bottom left"},{2,L"Bottom center"},{3,L"Bottom right"},{4,L"Middle left"},{5,L"Middle center"},{6,L"Middle right"},{7,L"Top left"},{8,L"Top center"},{9,L"Top right"}};
static const Choice videoRenderer[] = {
    {VIDRNDT_EVR,L"Enhanced Video Renderer"}, {VIDRNDT_EVR_CP,L"EVR Custom Presenter"},
    {VIDRNDT_SYNC,L"Sync Renderer"}, {VIDRNDT_MPCVR,L"MPC Video Renderer"},
    {VIDRNDT_DXR,L"Haali Video Renderer"}, {VIDRNDT_MADVR,L"madVR"},
    {VIDRNDT_FRANKY,L"Franky"}, {VIDRNDT_NULL_ANY,L"Null (any)"},
    {VIDRNDT_NULL_UNCOMP,L"Null (uncompressed)"} };
static const Choice subRenderer[] = { {SUBRNDT_NONE,L"None"}, {SUBRNDT_ISR,L"Internal subtitle renderer"}, {SUBRNDT_VSFILTER,L"VSFilter"}, {SUBRNDT_XYSUBFILTER,L"XySubFilter"} };
static const Choice texture[] = { {0,L"Desktop"}, {2560,L"2560 x 1440"}, {1920,L"1920 x 1080"}, {1600,L"1600 x 900"}, {1280,L"1280 x 720"}, {1024,L"1024 x 768"}, {800,L"800 x 600"}, {640,L"640 x 480"}, {512,L"512 x 384"} };
static const Choice layout[] = { {0,L"Mono"}, {1,L"Stereo"}, {2,L"4.0"}, {3,L"5.0"}, {4,L"5.1"}, {5,L"7.1"} };
static const Choice speed[] = {{0,L"Automatic"},{1,L"1%"},{5,L"5%"},{10,L"10%"},{20,L"20%"},{25,L"25%"},{50,L"50%"},{100,L"100%"}};
static const Choice audioWindow[] = { {0,L"None"}, {1,L"Cover"}, {2,L"Hide video area"} };
static const Choice similarFiles[] = { {0,L"None"}, {1,L"Similar files"}, {2,L"All files"} };
static const Choice videoCodec[] = { {0,L"H.264"}, {1,L"VP9"}, {2,L"AV1"} };
static const Choice audioCodec[] = { {0,L"AAC"}, {1,L"Opus"} };
static const Choice startupWindow[] = { {0,L"Default"}, {1,L"Remember last"}, {2,L"Specified size"} };
static const Choice playbackWindow[] = { {0,L"Do not resize"}, {1,L"Scale to video"}, {2,L"Fit screen"}, {3,L"Fit screen for larger videos"} };
static const Option options[] = {
    BOOL_OPT("History", "Keep history", bKeepHistory),
    BOOL_OPT("History", "Remember file position", bRememberFilePos),
    BOOL_OPT("History", "Remember DVD position", bRememberDVDPos),
    BOOL_OPT("History", "Remember playlist items", bRememberPlaylistItems),
    INT_OPT("Playback", "Play count", nLoops, 1, 9999),
    CHOICE_OPT("Playback", "Speed step", nSpeedStep, speed),
    TEXT_OPT("Playback", "Preferred audio languages", strAudiosLanguageOrder),
    TEXT_OPT("Playback", "Preferred subtitle languages", strSubtitlesLanguageOrder),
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
    INT_OPT("Audio", "Volume step", nVolumeStep, 1, 10),
    INT_OPT("Audio", "Balance", nBalance, -100, 100),
    TEXT_OPT("Audio", "External audio search paths", strAudioPaths),
    BOOL_OPT("Audio", "Dual audio output", fDualAudioOutput),
    BOOL_OPT("Processing", "Channel mixer", bAudioMixer),
    CHOICE_OPT("Processing", "Channel layout", nAudioMixerLayout, layout),
    BOOL_OPT("Processing", "Decode to stereo", bAudioStereoFromDecoder),
    BOOL_OPT("Processing", "Redirect bass", bAudioBassRedirect),
    BOOL_OPT("Processing", "Automatic volume control", bAudioAutoVolumeControl),
    BOOL_OPT("Processing", "Boost quiet audio", bAudioNormBoost),
    INT_OPT("Processing", "Normalization level", iAudioNormLevel, 0, 100),
    INT_OPT("Processing", "Release time", iAudioNormRealeaseTime, 5, 10),
    BOOL_OPT("Processing", "Enable audio time shift", bAudioTimeShift),
    INT_OPT("Processing", "Audio time shift (ms)", iAudioTimeShift, APP_AUDIOTIMESHIFT_MIN, APP_AUDIOTIMESHIFT_MAX),
    BOOL_OPT("Audio", "Autoload external audio", fAutoloadAudio),
    BOOL_OPT("Audio", "Prioritize external audio", fPrioritizeExternalAudio),
    CHOICE_OPT("Subtitles", "Renderer", iSubtitleRenderer, subRenderer),
    TEXT_OPT("Subtitles", "External subtitle search paths", strSubtitlePaths),
    BOOL_OPT("Subtitles", "Reload changed files", fAutoReloadExtSubtitles),
    BOOL_OPT("Subtitles", "Use Subresync", fUseSybresync),
    BOOL_OPT("Subtitles", "Use default style", fUseDefaultSubtitlesStyle),
    BOOL_OPT("Subtitles", "Forced subtitles only", fForcedSubtitles),
    BOOL_OPT("Rendering", "Override placement", fOverridePlacement),
    INT_OPT("Rendering", "Horizontal position (%)", nHorPos, -10, 110),
    INT_OPT("Rendering", "Vertical position (%)", nVerPos, -10, 110),
    INT_OPT("Rendering", "Delay step (ms)", nSubDelayInterval, 1, 600000),
    INT_OPT("Rendering", "Buffered subpictures", m_VRSettings.SubpicSets.nCount, RS_SPCSIZE_MIN, RS_SPCSIZE_MAX),
    CHOICE_OPT("Rendering", "Maximum texture size", m_VRSettings.SubpicSets.iMaxTexWidth, texture),
    BOOL_OPT("Rendering", "Animate when buffering", m_VRSettings.SubpicSets.bAnimationWhenBuffering),
    BOOL_OPT("Rendering", "Allow dropping subpictures", m_VRSettings.SubpicSets.bAllowDrop),
    BOOL_OPT("Subtitles", "Prioritize external subtitles", fPrioritizeExternalSubtitles),
    BOOL_OPT("Subtitles", "Disable internal subtitles", fDisableInternalSubtitles),
    BOOL_OPT("Subtitles", "Auto-detect subtitle encoding", bSubtitleAutoDetectCodePage),
    CHOICE_OPT("Subtitles", "Default text encoding", iSubtitleDefaultCodePage, codepages),
    STYLE_TEXT("Subtitle font", "Font family", "fontName"),
    STYLE_TEXT("Subtitle font", "Font size", "fontSize"),
    STYLE_INT("Subtitle font", "Font weight", fontWeight, 0, 1000),
    STYLE_CHOICE("Subtitle font", "Font character set", charSet, charsets),
    STYLE_BOOL("Subtitle font", "Italic", fItalic),
    STYLE_BOOL("Subtitle font", "Underline", fUnderline),
    STYLE_BOOL("Subtitle font", "Strikeout", fStrikeOut),
    STYLE_TEXT("Subtitle font", "Character spacing", "fontSpacing"),
    STYLE_INT("Subtitle font", "Rotation (degrees)", fontAngleZ, 0, 359),
    STYLE_INT("Subtitle font", "Horizontal scale (%)", fontScaleX, -10000, 10000),
    STYLE_INT("Subtitle font", "Vertical scale (%)", fontScaleY, -10000, 10000),
    STYLE_CHOICE("Subtitle outline", "Border style", borderStyle, borderStyles),
    STYLE_TEXT("Subtitle outline", "Outline width", "outlineWidth"),
    STYLE_TEXT("Subtitle outline", "Shadow depth", "shadowDepth"),
    STYLE_CHOICE("Subtitle position", "Alignment", scrAlignment, alignment),
    STYLE_CHOICE("Subtitle position", "Relative to", relativeTo, relativePositions),
    STYLE_INT("Subtitle position", "Left margin", marginRect.left, -10000, 10000),
    STYLE_INT("Subtitle position", "Right margin", marginRect.right, -10000, 10000),
    STYLE_INT("Subtitle position", "Top margin", marginRect.top, -10000, 10000),
    STYLE_INT("Subtitle position", "Bottom margin", marginRect.bottom, -10000, 10000),
    STYLE_TEXT("Subtitle colors", "Primary color", "color0"),
    STYLE_TEXT("Subtitle colors", "Secondary color", "color1"),
    STYLE_TEXT("Subtitle colors", "Outline color", "color2"),
    STYLE_TEXT("Subtitle colors", "Shadow color", "color3"),
    STYLE_ALPHA("Primary opacity (0-255)", 0),
    STYLE_ALPHA("Secondary opacity (0-255)", 1),
    STYLE_ALPHA("Outline opacity (0-255)", 2),
    STYLE_ALPHA("Shadow opacity (0-255)", 3),
    CHOICE_OPT("Video", "Video renderer", m_VRSettings.iVideoRenderer, videoRenderer),
    BOOL_OPT("Video", "Keep aspect ratio", fKeepAspectRatio),
    BOOL_OPT("Video", "Avoid small upscales", bNoSmallUpscale),
    BOOL_OPT("Video", "Avoid small downscales", bNoSmallDownscale),
    BOOL_OPT("Video", "Compensate for monitor aspect ratio", fCompMonDeskARDiff),
    BOOL_OPT("Video", "Include subtitles in snapshots", bSnapShotSubtitles),
    BOOL_OPT("Video", "10-bit output", m_VRSettings.ExtraSets.b10BitOutput),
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
    TEXT_OPT("Online video", "yt-dlp executable", strYdlExePath),
    INT_OPT("Network", "Connect timeout (s)", iNetworkTimeout, APP_NETTIMEOUT_MIN, APP_NETTIMEOUT_MAX),
    INT_OPT("Network", "Receive timeout (s)", iNetworkReceiveTimeout, APP_NETRECEIVETIMEOUT_MIN, APP_NETRECEIVETIMEOUT_MAX),
    INT_OPT("Network", "Buffer duration (ms)", iBufferDuration, APP_BUFDURATION_MIN, APP_BUFDURATION_MAX),
    INT_OPT("Advanced", "Small jump (ms)", nJumpDistS, 1, 2147483647),
    INT_OPT("Advanced", "Medium jump (ms)", nJumpDistM, 1, 2147483647),
    INT_OPT("Advanced", "Large jump (ms)", nJumpDistL, 1, 2147483647),
    BOOL_OPT("Advanced", "Hide pointer in windowed mode", bHideWindowedMousePointer),
    BOOL_OPT("Advanced", "LCD support", fLCDSupport),
    BOOL_OPT("Advanced", "Write crash minidumps", fMiniDump),
    TEXT_OPT("Advanced", "FFmpeg executable", strFFmpegExePath),
    BOOL_OPT("Advanced", "Merge streams with FFmpeg", bFFmpegMerge),
    BOOL_OPT("Advanced", "Prevent minimize", fPreventMinimize),
    BOOL_OPT("Advanced", "Do not search in folders", fDontUseSearchInFolder),
    BOOL_OPT("Advanced", "Show zero hours", bShowZeroHours),
    BOOL_OPT("Advanced", "Show remaining time", bRemainingTime),
    BOOL_OPT("Advanced", "Show milliseconds", bShowMilliSecs),
    INT_OPT("Advanced", "Minimum playlist duration (minutes)", nMinMPlsDuration, 0, 20),
    BOOL_OPT("Advanced", "Windows media controls", bWinMediaControls),
    BOOL_OPT("Advanced", "Check for updates automatically", bUpdaterAutoCheck),
    INT_OPT("Advanced", "Update check interval (days)", nUpdaterDelay, 0, 365),
    BOOL_OPT("Advanced", "Install updates automatically on exit", bInstallOnExit),
    BOOL_OPT("On-screen display", "Show messages", ShowOSD.Enable),
    BOOL_OPT("On-screen display", "Show file name", ShowOSD.FileName),
    BOOL_OPT("On-screen display", "Show seek time", ShowOSD.SeekTime),
    TEXT_OPT("On-screen display", "Font", strOSDFont),
    INT_OPT("On-screen display", "Font size", nOSDSize, 8, 40),
    BOOL_OPT("On-screen display", "Shadow", bOSDFontShadow),
    BOOL_OPT("On-screen display", "Antialiasing", bOSDFontAA),
    BOOL_OPT("DVD", "Use default DVD path", bUseDVDPath),
    TEXT_OPT("DVD", "DVD path", strDVDPath),
    BOOL_OPT("DVD", "Closed captions", bClosedCaptions),
    BOOL_OPT("Media keys", "Use global media keys", bGlobalMedia),
    BOOL_OPT("WinLIRC", "Enable WinLIRC", bWinLirc),
    TEXT_OPT("WinLIRC", "Server address", strWinLircAddr),
    #include "filters.inc"
};
#undef BOOL_OPT
#undef INT_OPT
#undef CHOICE_OPT
void apply_minidumps(bool enabled) {
    // ParseCommandLine disables dumps for this process without changing the profile.
    for (int i = 1; enabled && i < __argc; ++i) {
        const auto* arg = __wargv[i];
        if ((*arg == L'/' || *arg == L'-') && !_wcsicmp(arg + 1, L"nominidump")) enabled = false;
    }
    CMiniDump::SetState(enabled);
}
const CAppSettings& factory_settings() {
    // ResetSettings changes process-wide state even for a temporary profile.
    static const auto& defaults = []() -> const CAppSettings& {
        const auto connect = http::connectTimeout;
        const auto receive = http::readTimeout;
        static const CAppSettings profile;
        http::connectTimeout = connect;
        http::readTimeout = receive;
        apply_minidumps(AfxGetAppSettings().fMiniDump);
        return profile;
    }();
    return defaults;
}
const Option* get_option(int index) {
    return index >= 0 && index < static_cast<int>(sizeof(options)/sizeof(options[0])) ? &options[index] : nullptr;
}
}
const CAppSettings& canopy_defaults() { return factory_settings(); }
extern "C" int32_t mpc_option_count(void) { return static_cast<int32_t>(sizeof(options)/sizeof(options[0])); }
extern "C" int32_t mpc_option_get(int32_t index, mpc_option_info* info) {
    const auto* option = get_option(index);
    if (!option || !info) return 0;
    const auto& settings = AfxGetAppSettings();
    info->id = option->id; info->group = option->group; info->name = option->name;
    info->type = option->type; info->minimum = option->minimum; info->maximum = option->maximum;
    info->value = option->read ? option->read(settings) : 0;
    info->factory = option->read ? option->read(factory_settings()) : 0;
    info->choice_count = option->choice_count;
    return 1;
}
extern "C" int32_t mpc_option_choice(int32_t index, int32_t choice_index, int32_t* value, const wchar_t** label) {
    const auto* option = get_option(index);
    if (!option || !value || !label || choice_index < 0 || choice_index >= option->choice_count) return 0;
    *value = option->choices[choice_index].value; *label = option->choices[choice_index].label;
    if (option->choices == codepages && *value == CP_ACP) {
        static const CString system = [] {
            CString name;
            name.Format(L"System default (%u)", GetSystemCodePage());
            return name;
        }();
        *label = system;
    } else if (option->choices == subRenderer) {
        const auto& s = AfxGetAppSettings();
        if (*value == SUBRNDT_ISR && !s.IsISRSelect()) {
            *label = L"Internal subtitle renderer (unavailable)";
        } else if (*value == SUBRNDT_VSFILTER && !IsCLSIDRegistered(CLSID_VSFilter_autoloading)) {
            *label = L"VSFilter (not installed)";
        } else if (*value == SUBRNDT_XYSUBFILTER) {
            if (!IsCLSIDRegistered(CLSID_XySubFilter)) *label = L"XySubFilter (not installed)";
            else if (!s.IsISRSelect() || s.m_VRSettings.iVideoRenderer == VIDRNDT_DXR)
                *label = L"XySubFilter (unavailable)";
        }
    } else if (option->choices == videoRenderer) {
        static CString labels[std::size(videoRenderer)];
        auto& name = labels[choice_index];
        if (name.IsEmpty()) {
            name = *label;
            auto hr = canopy_renderer(*value);
            if (hr == S_FALSE) name += L" (unavailable)";
            else if (FAILED(hr)) name += L" (not installed)";
        }
        *label = name;
    }
    return 1;
}
extern "C" int32_t mpc_option_set(int32_t index, int32_t value) {
    const auto* option = get_option(index);
    if (!option || !option->write) return 0;
    if (option->type == 2) {
        bool valid = false;
        for (int i = 0; i < option->choice_count; ++i) valid |= option->choices[i].value == value;
        if (!valid) return 0;
    } else if (value < option->minimum || value > option->maximum) return 0;
    auto& settings = AfxGetAppSettings();
    const bool global = !wcscmp(option->id, L"bGlobalMedia");
    if (global) AfxGetMyApp()->UnregisterHotkeys();
    option->write(settings, value);
    if (!wcscmp(option->id, L"fDualAudioOutput") && value) canopy_distinct_audio_outputs(settings);
    if (!wcscmp(option->id, L"fMiniDump")) apply_minidumps(settings.fMiniDump);
    canopy_apply_option(option->id);
    if (global) AfxGetMyApp()->RegisterHotkeys();
    if (!wcscmp(option->id, L"bWinLirc")) {
        if (settings.bWinLirc) settings.WinLircClient.Connect(settings.strWinLircAddr);
        else settings.WinLircClient.DisConnect();
    }
    auto frame = AfxGetMainFrame();
    if (!wcscmp(option->id, L"fAutoReloadExtSubtitles")) {
        canopy_watch_subtitles(settings.fAutoReloadExtSubtitles);
    } else if (!wcsncmp(option->id, L"substyle.", 9)) {
        frame->UpdateSubDefaultStyle();
    } else if (!wcscmp(option->group, L"Network")) {
        http::connectTimeout = settings.iNetworkTimeout * 1000;
        http::readTimeout = settings.iNetworkReceiveTimeout * 1000;
    } else if (!wcscmp(option->id, L"nBalance")) {
        frame->SetBalance(settings.nBalance);
    } else if (!wcscmp(option->group, L"Processing")) {
        canopy_apply_audio();
    } else if (!wcscmp(option->id, L"fForcedSubtitles")) {
        frame->ApplySubpicSettings();
        frame->UpdateSubtitle();
        apply_forced_subtitles(settings.fForcedSubtitles, [frame] { frame->InvalidateSubtitle(); });
    } else if (!wcscmp(option->group, L"Rendering") || !wcscmp(option->group, L"Subtitles")) {
        frame->ApplySubpicSettings();
        frame->UpdateSubtitle();
    } else if (!wcscmp(option->group, L"Video")) {
        frame->MoveVideoWindow();
    }
    return 1;
}
extern "C" int32_t mpc_option_text(int32_t index, int32_t factory, wchar_t* buffer, size_t n) {
    const auto* option = get_option(index);
    if (!option || !buffer || !n) return 0;
    const auto& settings = factory ? factory_settings() : AfxGetAppSettings();
    if (option->text) return wcsncpy_s(buffer, n, (settings.*option->text).GetString(), _TRUNCATE) == 0;
    const auto& style = settings.subdefstyle;
    const wchar_t* id = option->id;
    if (!wcscmp(id, L"substyle.fontName")) return wcsncpy_s(buffer, n, style.fontName.GetString(), _TRUNCATE) == 0;
    if (!wcsncmp(id, L"substyle.color", 14) && id[14] >= L'0' && id[14] <= L'3' && !id[15]) {
        const COLORREF c = style.colors[id[14] - L'0'];
        return swprintf_s(buffer, n, L"#%02X%02X%02X", GetRValue(c), GetGValue(c), GetBValue(c)) >= 0;
    }
    double value;
    if (!wcscmp(id, L"substyle.fontSize")) value = style.fontSize;
    else if (!wcscmp(id, L"substyle.fontSpacing")) value = style.fontSpacing;
    else if (!wcscmp(id, L"substyle.outlineWidth")) value = std::min(style.outlineWidthX, style.outlineWidthY);
    else if (!wcscmp(id, L"substyle.shadowDepth")) value = std::min(style.shadowDepthX, style.shadowDepthY);
    else return 0;
    return swprintf_s(buffer, n, L"%.10g", value) >= 0;
}
extern "C" int32_t mpc_option_set_text(int32_t index, const wchar_t* value) {
    const auto* option = get_option(index);
    if (!option || !value || wcslen(value) >= 4096) return 0;
    auto& settings = AfxGetAppSettings();
    if (option->text) {
        settings.*option->text = value;
        if (option->text == &CAppSettings::strFFmpegExePath || option->text == &CAppSettings::strYdlExePath)
            CleanPath(settings.*option->text);
        if (option->text == &CAppSettings::strWinLircAddr && settings.bWinLirc)
            settings.WinLircClient.Connect(settings.strWinLircAddr);
        return 1;
    }
    auto& style = settings.subdefstyle;
    const wchar_t* id = option->id;
    if (!wcscmp(id, L"substyle.fontName")) {
        if (!*value || wcslen(value) >= LF_FACESIZE) return 0;
        style.fontName = value;
    } else if (!wcsncmp(id, L"substyle.color", 14) && id[14] >= L'0' && id[14] <= L'3' && !id[15]) {
        if (wcslen(value) != 7 || value[0] != L'#') return 0;
        for (int i = 1; i < 7; ++i) if (!iswxdigit(value[i])) return 0;
        const unsigned long rgb = wcstoul(value + 1, nullptr, 16);
        style.colors[id[14] - L'0'] = RGB((rgb >> 16) & 255, (rgb >> 8) & 255, rgb & 255);
    } else {
        wchar_t* end = nullptr;
        const double number = wcstod(value, &end);
        if (end == value || *end || !std::isfinite(number)) return 0;
        if (!wcscmp(id, L"substyle.fontSize") && number > 0 && number <= 10000) style.fontSize = number;
        else if (!wcscmp(id, L"substyle.fontSpacing") && number >= -100 && number <= 100) style.fontSpacing = number;
        else if (!wcscmp(id, L"substyle.outlineWidth") && number >= 0 && number <= 100) style.outlineWidthX = style.outlineWidthY = number;
        else if (!wcscmp(id, L"substyle.shadowDepth") && number >= 0 && number <= 100) style.shadowDepthX = style.shadowDepthY = number;
        else return 0;
    }
    AfxGetMainFrame()->UpdateSubDefaultStyle();
    return 1;
}

extern "C" int32_t mpc_reset_subtitle_style() {
    AfxGetAppSettings().subdefstyle = factory_settings().subdefstyle;
    AfxGetMainFrame()->UpdateSubDefaultStyle();
    return 1;
}

extern "C" int32_t mpc_set_subtitle_opacity(uint8_t opacity) {
    for (auto& alpha : AfxGetAppSettings().subdefstyle.alpha) alpha = 255 - opacity;
    AfxGetMainFrame()->UpdateSubDefaultStyle();
    return 1;
}
