#[path = "settings_timeline.rs"]
pub mod timeline;
#[path = "settings_menu.rs"]
pub mod menu;
#[path = "settings_formats.rs"]
mod formats;
#[path = "settings_hotkeys.rs"]
mod hotkeys;
#[path = "settings_mouse.rs"]
mod mouse;
#[path = "settings_sidecar.rs"]
mod sidecar_preferences;
#[path = "settings_dialog.rs"]
mod dialog;
use std::{cell::{Cell, RefCell}, ffi::c_void, path::PathBuf};

unsafe extern "C" {
    fn redux_settings_dialog_kind(id: *const u8, len: usize) -> i32;
    fn redux_settings_dialog_eligible(id: *const u8, len: usize, present: i32, owner: i64) -> i32;
    fn redux_settings_dvd_folder_len(path: *const u8, len: usize) -> i64;
    fn redux_settings_dvd_valid(path: *const u8, len: usize) -> i32;
    fn redux_settings_dvd_encode(path: *const u8, len: usize, out: *mut u8, cap: usize) -> i64;
    fn redux_settings_dvd_decode(line: *const u8, len: usize, out: *mut u8, cap: usize) -> i64;
    fn redux_settings_subtitle_export_style(value: i32) -> i32;
    fn redux_settings_output_alias(key: *const u8, len: usize) -> i32;
    fn redux_settings_output_kind(key: *const u8, len: usize) -> i32;
    fn redux_settings_output_valid(kind: i32, value: i32) -> i32;
    fn redux_settings_output_effective(kind: i32, value: i32, fallback: i32) -> i32;
    fn redux_settings_timeline_alias(key: *const u8, len: usize) -> i32;
    fn redux_settings_storage_export(kind: i32, format: i32, values: *const i32, values_len: usize, key: *const u8, key_len: usize, text: *const u8, text_len: usize, out: *mut u8, out_len: usize) -> i64;
    fn redux_settings_storage_mouse(input: *const u8, len: usize, values: *mut i32, values_len: usize) -> i32;
    fn redux_settings_storage_parse_i32(input: *const u8, len: usize, value: *mut i32, value_len: usize) -> i32;
    fn redux_settings_storage_record(kind: i32, values: *const i32, values_len: usize, text: *const u8, text_len: usize, out: *mut u8, out_len: usize) -> i64;
    fn redux_settings_profile_record(line: *const u8, len: usize) -> i32;
    fn redux_settings_profile_alias_valid(alias: *const u8, len: usize) -> i32;
    fn redux_settings_profile_binding_key(id: i32, fullscreen: i32, key: i32) -> i32;
    fn redux_settings_migration_endpoint_valid(id: *const u8, len: usize) -> i32;
    fn redux_settings_migration_binding_persist(
        key: i32,
        factory: i32,
        media: i32,
        original_media: i32,
        repeat: i32,
        alias_len: usize,
    ) -> i32;
    fn redux_settings_value_get(
        values: *const i32,
        values_len: usize,
        present: *const i32,
        present_len: usize,
        index: u64,
        fallback: i32,
    ) -> i32;
    fn redux_settings_value_set(
        values: *mut i32,
        values_len: usize,
        present: *mut i32,
        present_len: usize,
        index: u64,
        value: i32,
        lo: i32,
        hi: i32,
        step: i32,
    ) -> i32;
    fn redux_settings_remote_matches(
        command: *const u8,
        command_len: usize,
        alias: *const u8,
        alias_len: usize,
        repeat: i32,
        every: i32,
    ) -> i32;
    fn redux_settings_resolve(
        ids: *const i32,
        ids_len: usize,
        keys: *const i32,
        keys_len: usize,
        key: i32,
        mods: i32,
        character: i32,
    ) -> i32;
    fn redux_settings_bind(
        ids: *const i32,
        ids_len: usize,
        keys: *mut i32,
        keys_len: usize,
        id: i32,
        packed: i32,
        clear: *const i32,
        clear_len: usize,
    ) -> i32;
    fn redux_settings_reset(
        ids: *const i32,
        ids_len: usize,
        keys: *mut i32,
        keys_len: usize,
        factory: *const i32,
        factory_len: usize,
        selected: *const i32,
        selected_len: usize,
    ) -> i32;
    fn redux_settings_compat_alias(key: *const u8, len: usize) -> i32;
    fn redux_settings_compat_valid(kind: i32, value: i32, low: i32, high: i32, legacy: i32) -> i32;
    fn redux_settings_compat_persist(present: i32, old: i32, value: i32) -> i32;
    fn redux_settings_compat_array_persist(
        old: *const i32,
        old_len: usize,
        value: *const i32,
        value_len: usize,
    ) -> i32;
    fn redux_settings_compat_text_persist(
        old: *const u8,
        old_len: usize,
        value: *const u8,
        value_len: usize,
    ) -> i32;
    fn redux_settings_effects_supported(kind: i32) -> i32;
    fn redux_settings_media_valid(kind: i32, value: i32) -> i32;
    fn redux_settings_media_enabled(kind: i32, replaygain: i32, normalize: i32) -> i32;
    fn redux_settings_media_persist(kind: i32, old: i32, value: i32) -> i32;
    fn redux_settings_valid_integer(value: i32, low: i32, high: i32) -> i32;
    fn redux_settings_binding_matches(packed: i32, key: i32, mods: i32, character: i32) -> i32;
}

struct OptionDef {
    id: &'static str,
    group: &'static str,
    name: &'static str,
    min: i32,
    max: i32,
    default: i32,
}
const OPTIONS: &[OptionDef] = &[
    OptionDef {
        id: "bWinLirc",
        group: "WinLIRC",
        name: "Enable WinLIRC",
        min: 0,
        max: 1,
        default: 0,
    },
    OptionDef {
        id: "nLoops",
        group: "Playback",
        name: "Play count",
        min: 1,
        max: 9999,
        default: 1,
    },
    OptionDef {
        id: "fLoopForever",
        group: "Playback",
        name: "Loop forever",
        min: 0,
        max: 1,
        default: 0,
    },
    OptionDef {
        id: "fRewind",
        group: "Playback",
        name: "Rewind after playback",
        min: 0,
        max: 1,
        default: 0,
    },
    OptionDef {
        id: "nVolumeStep",
        group: "Audio",
        name: "Volume step",
        min: 1,
        max: 10,
        default: 5,
    },
    OptionDef {
        id: "fKeepAspectRatio",
        group: "Video",
        name: "Keep aspect ratio",
        min: 0,
        max: 1,
        default: 1,
    },
    OptionDef {
        id: "fLaunchfullscreen",
        group: "Fullscreen",
        name: "Launch in fullscreen",
        min: 0,
        max: 1,
        default: 0,
    },
    OptionDef {
        id: "fExitFullScreenAtFocusLost",
        group: "Fullscreen",
        name: "Exit fullscreen on focus loss",
        min: 0,
        max: 1,
        default: 0,
    },
    OptionDef {
        id: "fExitFullScreenAtTheEnd",
        group: "Fullscreen",
        name: "Exit fullscreen at end",
        min: 0,
        max: 1,
        default: 1,
    },
    OptionDef {
        id: "fShowBarsWhenFullScreen",
        group: "Fullscreen",
        name: "Show controls in fullscreen",
        min: 0,
        max: 1,
        default: 1,
    },
    OptionDef {
        id: "bUseDarkTheme",
        group: "Interface",
        name: "Use dark theme",
        min: 0,
        max: 1,
        default: 1,
    },
    OptionDef {
        id: "bDarkMenu",
        group: "Interface",
        name: "Dark menus",
        min: 0,
        max: 1,
        default: 1,
    },
    OptionDef {
        id: "bDarkTitle",
        group: "Interface",
        name: "Dark title bar",
        min: 0,
        max: 1,
        default: 1,
    },
    OptionDef {
        id: "bDarkDialogs",
        group: "Interface",
        name: "Dark dialogs",
        min: 0,
        max: 1,
        default: 0,
    },
    OptionDef {
        id: "nThemeBrightness",
        group: "Interface",
        name: "Brightness",
        min: 0,
        max: 100,
        default: 15,
    },
    OptionDef {
        id: "nThemeRed",
        group: "Interface",
        name: "Red",
        min: 0,
        max: 255,
        default: 255,
    },
    OptionDef {
        id: "nThemeGreen",
        group: "Interface",
        name: "Green",
        min: 0,
        max: 255,
        default: 255,
    },
    OptionDef {
        id: "nThemeBlue",
        group: "Interface",
        name: "Blue",
        min: 0,
        max: 255,
        default: 255,
    },
];
const EXTRA: &[OptionDef] = &[
    OptionDef { id: "bAudioTimeShift", group: "Processing", name: "Enable audio time shift", min: 0, max: 1, default: 0 },
    OptionDef { id: "iAudioTimeShift", group: "Processing", name: "Audio time shift (ms)", min: -600000, max: 600000, default: 0 },
    OptionDef {
        id: "bSubSaveExternalStyleFile",
        group: "Subtitles",
        name: "Save external subtitle style",
        min: 0,
        max: 1,
        default: 0,
    },
    OptionDef {
        id: "bStartMainTitle",
        group: "DVD",
        name: "Start at the DVD title menu",
        min: 0,
        max: 1,
        default: 0,
    },
    OptionDef {
        id: "audio_pcm_dither",
        group: "Audio",
        name: "Dither stereo 16-bit PCM",
        min: 0,
        max: 1,
        default: 1,
    },
    OptionDef {
        id: "nPlaybackWindowMode",
        group: "Window size",
        name: "Playback window mode",
        min: 0,
        max: 3,
        default: 0,
    },
    OptionDef {
        id: "bRemainingTime",
        group: "Player",
        name: "Show remaining time",
        min: 0,
        max: 1,
        default: 0,
    },
    OptionDef {
        id: "bShowMilliSecs",
        group: "Player",
        name: "Show milliseconds",
        min: 0,
        max: 1,
        default: 0,
    },
    OptionDef {
        id: "iCaptionMenuMode",
        group: "Player",
        name: "Caption and menu mode",
        min: 0,
        max: 3,
        default: 0,
    },
    OptionDef {
        id: "nCS",
        group: "Player",
        name: "Visible control bars",
        min: 0,
        max: 31,
        default: 19,
    },
    OptionDef {
        id: "fFlybarOnTop",
        group: "Player",
        name: "Pin flybar",
        min: 0,
        max: 1,
        default: 0,
    },
    OptionDef {
        id: "fChapterMarker",
        group: "Player",
        name: "Chapter markers",
        min: 0,
        max: 1,
        default: 0,
    },
    OptionDef {
        id: "fSmartSeek",
        group: "Player",
        name: "Seek previews",
        min: 0,
        max: 1,
        default: 0,
    },
    OptionDef {
        id: "bBitstreamAC3",
        group: "Audio",
        name: "AC-3 passthrough",
        min: 0,
        max: 1,
        default: 0,
    },
    OptionDef {
        id: "bBitstreamEAC3",
        group: "Audio",
        name: "E-AC-3 passthrough",
        min: 0,
        max: 1,
        default: 0,
    },
    OptionDef {
        id: "bBitstreamDTS",
        group: "Audio",
        name: "DTS passthrough",
        min: 0,
        max: 1,
        default: 0,
    },
    OptionDef {
        id: "fUseTimeTooltip",
        group: "Player",
        name: "Show time tooltip",
        min: 0,
        max: 1,
        default: 1,
    },
    OptionDef {
        id: "nTimeTooltipPosition",
        group: "Player",
        name: "Time tooltip position",
        min: 0,
        max: 1,
        default: 0,
    },
    OptionDef {
        id: "iPlsFontPercent",
        group: "Player",
        name: "Playlist font size (%)",
        min: 100,
        max: 200,
        default: 100,
    },
    OptionDef {
        id: "fFlybar",
        group: "Player",
        name: "Show flybar",
        min: 0,
        max: 1,
        default: 1,
    },
    OptionDef {
        id: "fUseWin7TaskBar",
        group: "Player",
        name: "Taskbar thumbnail controls",
        min: 0,
        max: 1,
        default: 1,
    },
    OptionDef {
        id: "bSmartSeekOnline",
        group: "Player",
        name: "Seek preview for online media",
        min: 0,
        max: 1,
        default: 0,
    },
    OptionDef {
        id: "bRememberPlaylistItems",
        group: "History",
        name: "Remember playlist items",
        min: 0,
        max: 1,
        default: 1,
    },
    OptionDef {
        id: "bRememberSelectedTracks",
        group: "Playback",
        name: "Remember selected tracks",
        min: 0,
        max: 1,
        default: 0,
    },
    OptionDef {
        id: "nJumpDistS",
        group: "Playback",
        name: "Small jump (ms)",
        min: 1,
        max: i32::MAX,
        default: 1000,
    },
    OptionDef {
        id: "nJumpDistM",
        group: "Playback",
        name: "Medium jump (ms)",
        min: 1,
        max: i32::MAX,
        default: 5000,
    },
    OptionDef {
        id: "nJumpDistL",
        group: "Playback",
        name: "Large jump (ms)",
        min: 1,
        max: i32::MAX,
        default: 20000,
    },
    OptionDef {
        id: "video_hwdecode",
        group: "Video",
        name: "Hardware video decoding",
        min: 0,
        max: 1,
        default: 1,
    },
    OptionDef {
        id: "video_deinterlace",
        group: "Video",
        name: "Deinterlacing",
        min: 0,
        max: 2,
        default: 0,
    },
    OptionDef {
        id: "audio_replaygain",
        group: "Processing",
        name: "ReplayGain",
        min: 0,
        max: 2,
        default: 0,
    },
    OptionDef {
        id: "audio_replaygain_preamp_cdb",
        group: "Processing",
        name: "ReplayGain preamp (dB)",
        min: -2000,
        max: 2000,
        default: 0,
    },
    OptionDef {
        id: "audio_norm_limit",
        group: "Processing",
        name: "Normalization target (%)",
        min: 1,
        max: 100,
        default: 75,
    },
    OptionDef {
        id: "fullscreen_refresh_match",
        group: "Fullscreen",
        name: "Match display refresh rate",
        min: 0,
        max: 1,
        default: 0,
    },
    OptionDef {
        id: "audio_prefetch_ms",
        group: "Playback",
        name: "Audio prefetch (ms)",
        min: 20,
        max: 250,
        default: 150,
    },
    OptionDef {
        id: "video_prefetch_frames",
        group: "Playback",
        name: "Video prefetch (frames)",
        min: 1,
        max: 8,
        default: 8,
    },
    OptionDef {
        id: "fAutoloadAudio",
        group: "Audio",
        name: "Autoload external audio",
        min: 0,
        max: 1,
        default: 1,
    },
    OptionDef {
        id: "iSubtitleRenderer",
        group: "Subtitles",
        name: "Autoload external subtitles",
        min: 0,
        max: 1,
        default: 1,
    },
    OptionDef {
        id: "fForcedSubtitles",
        group: "Subtitles",
        name: "Forced subtitles only",
        min: 0,
        max: 1,
        default: 0,
    },
    OptionDef {
        id: "nAudioWindowMode",
        group: "Playback",
        name: "Audio-only window",
        min: 0,
        max: 2,
        default: 0,
    },
    OptionDef {
        id: "nAutoFitFactor",
        group: "Window size",
        name: "Fit screen size (%)",
        min: 20,
        max: 80,
        default: 50,
    },
    OptionDef {
        id: "bShowZeroHours",
        group: "Interface",
        name: "Always show hours",
        min: 0,
        max: 1,
        default: 0,
    },
    OptionDef {
        id: "iTitleBarTextStyle",
        group: "Interface",
        name: "Title bar text",
        min: 0,
        max: 3,
        default: 1,
    },
    OptionDef {
        id: "iSeekBarTextStyle",
        group: "Interface",
        name: "Playback header",
        min: 0,
        max: 3,
        default: 2,
    },
    OptionDef {
        id: "video_scaler",
        group: "Video",
        name: "Video scaling filter",
        min: 0,
        max: 3,
        default: 0,
    },
    OptionDef {
        id: "audio_crossfeed",
        group: "Processing",
        name: "Headphone crossfeed (%)",
        min: 0,
        max: 100,
        default: 0,
    },
    OptionDef {
        id: "audio_width",
        group: "Processing",
        name: "Stereo width (%)",
        min: 0,
        max: 200,
        default: 100,
    },
    OptionDef {
        id: "audio_bass",
        group: "Processing",
        name: "Bass (dB)",
        min: -12,
        max: 12,
        default: 0,
    },
    OptionDef {
        id: "audio_treble",
        group: "Processing",
        name: "Treble (dB)",
        min: -12,
        max: 12,
        default: 0,
    },
    OptionDef {
        id: "KeepHistory",
        group: "History",
        name: "Keep history",
        min: 0,
        max: 1,
        default: 1,
    },
    OptionDef {
        id: "SubDelayInterval",
        group: "Rendering",
        name: "Subtitle delay step (ms)",
        min: 1,
        max: 60000,
        default: 500,
    },
    OptionDef {
        id: "audio_pitch_preserving",
        group: "Processing",
        name: "Preserve pitch when changing speed",
        min: 0,
        max: 1,
        default: 1,
    },
    OptionDef {
        id: "bGlobalShortcuts",
        group: "Media keys",
        name: "Enable selected global shortcuts",
        min: 0,
        max: 1,
        default: 0,
    },
    OptionDef {
        id: "audio_gain_cdb",
        group: "Processing",
        name: "Gain (dB)",
        min: -6000,
        max: 2000,
        default: 0,
    },
    OptionDef {
        id: "nBalance",
        group: "Audio",
        name: "Balance",
        min: -100,
        max: 100,
        default: 0,
    },
    OptionDef {
        id: "bAudioAutoVolumeControl",
        group: "Processing",
        name: "Automatic volume",
        min: 0,
        max: 1,
        default: 0,
    },
    OptionDef {
        id: "video_brightness",
        group: "Color correction",
        name: "Brightness",
        min: -100,
        max: 100,
        default: 0,
    },
    OptionDef {
        id: "video_contrast",
        group: "Color correction",
        name: "Contrast",
        min: 0,
        max: 400,
        default: 100,
    },
    OptionDef {
        id: "video_saturation",
        group: "Color correction",
        name: "Saturation",
        min: 0,
        max: 400,
        default: 100,
    },
    OptionDef {
        id: "video_hue",
        group: "Color correction",
        name: "Hue (degrees)",
        min: -180,
        max: 180,
        default: 0,
    },
    OptionDef {
        id: "iSmartSeekSize",
        group: "Player",
        name: "Seek preview size (%)",
        min: 5,
        max: 30,
        default: 15,
    },
    OptionDef {
        id: "nShowBarsWhenFullScreenTimeOut",
        group: "Fullscreen",
        name: "Controls timeout (seconds)",
        min: -1,
        max: 10,
        default: 0,
    },
    OptionDef {
        id: "iToolbarSize",
        group: "Player",
        name: "Toolbar size (pixels)",
        min: 24,
        max: 48,
        default: 24,
    },
];
fn canonical_key(key: &str) -> &str {
    match unsafe { redux_settings_output_alias(key.as_ptr(), key.len()) } {
        1 => return "nBalance",
        2 => return "bAudioAutoVolumeControl",
        3 => return "audio_norm_limit",
        _ => {},
    }
    match unsafe { redux_settings_timeline_alias(key.as_ptr(), key.len()) } {
        1 => return "fSmartSeek",
        2 => return "fChapterMarker",
        _ => {},
    }
    match unsafe { redux_settings_compat_alias(key.as_ptr(), key.len()) } {
        1 => "KeepHistory",
        2 => "SubDelayInterval",
        _ => key,
    }
}
fn compat_kind(key: &str) -> i32 {
    match canonical_key(key) {
        "iToolbarSize" => 1,
        "nAutoFitFactor" => 2,
        "nAudioWindowMode" => 3,
        _ => 0,
    }
}
fn compat_valid(def: &OptionDef, value: i32, legacy: bool) -> bool {
    let output_kind = unsafe { redux_settings_output_kind(def.id.as_ptr(), def.id.len()) };
    (unsafe {
        redux_settings_compat_valid(compat_kind(def.id), value, def.min, def.max, legacy as i32)
            != 0
    }) && media_kind(def.id)
        .is_none_or(|kind| unsafe { redux_settings_media_valid(kind, value) != 0 })
        && (output_kind == 0 || unsafe { redux_settings_output_valid(output_kind, value) != 0 })
}
fn numeric_write_needed(key: &str, value: i32) -> bool {
    STATE.with(|cell| {
        let s = cell.borrow();
        let Some(i) = index_of(key) else { return false };
        unsafe { redux_settings_compat_persist(s.present[i], s.values[i], value) != 0 }
    })
}
fn text_write_needed(old: &str, value: &str) -> bool {
    unsafe {
        redux_settings_compat_text_persist(old.as_ptr(), old.len(), value.as_ptr(), value.len())
            != 0
    }
}
fn definition(key: &str) -> Option<&'static OptionDef> {
    let key = canonical_key(key);
    OPTIONS.iter().chain(EXTRA).find(|o| o.id == key)
}
fn index_of(key: &str) -> Option<usize> {
    let key = canonical_key(key);
    OPTIONS.iter().chain(EXTRA).position(|o| o.id == key)
}
fn get_st(s: &State, key: &str, fallback: i32) -> i32 {
    let Some(i) = index_of(key) else {
        return fallback;
    };
    unsafe {
        redux_settings_value_get(
            s.values.as_ptr(),
            s.values.len(),
            s.present.as_ptr(),
            s.present.len(),
            i as u64,
            fallback,
        )
    }
}
fn put_st(s: &mut State, key: &str, value: i32) -> bool {
    put_st_mode(s, key, value, false)
}
fn put_st_mode(s: &mut State, key: &str, value: i32, legacy: bool) -> bool {
    let Some(i) = index_of(key) else { return false };
    let o = definition(key).unwrap();
    if !compat_valid(o, value, legacy) {
        return false;
    }
    let high = if legacy && compat_kind(o.id) == 2 {
        100
    } else {
        o.max
    };
    unsafe {
        redux_settings_value_set(
            s.values.as_mut_ptr(),
            s.values.len(),
            s.present.as_mut_ptr(),
            s.present.len(),
            i as u64,
            value,
            o.min,
            high,
            if compat_kind(o.id) == 1 { 4 } else { 1 },
        ) != 0
    }
}
fn saved_values(s: &State) -> impl Iterator<Item = (&'static str, i32)> + '_ {
    OPTIONS
        .iter()
        .chain(EXTRA)
        .enumerate()
        .filter_map(|(i, o)| {
            if s.present[i] != 0 {
                Some((o.id, s.values[i]))
            } else {
                None
            }
        })
}
#[derive(Clone)]
struct Binding {
    id: i32,
    key: i32,
    factory: i32,
    media: i32,
    original_media: i32,
    repeat: i32,
    alias: String,
    name: String,
}
struct State {
    values: Vec<i32>,
    present: Vec<i32>,
    bindings: Vec<Binding>,
    labels: Vec<(Vec<u16>, Vec<u16>, Vec<u16>)>,
    catalog_error: Vec<u16>,
    lirc_address: String,
    dvd_path: String,
    endpoint: String,
    sidecar: [String; 4],
    mouse: Vec<i32>,
    formats: Vec<String>,
    global: std::collections::BTreeSet<i32>,
    passthrough: Vec<String>,
    profile_error: Option<String>,
}
#[cfg(not(test))]
fn path() -> Option<PathBuf> {
    Some(crate::profile_dir().join("blood-settings-v1.txt"))
}
#[cfg(test)]
struct PrivateTestProfile {
    root: PathBuf,
    base: PathBuf,
    owned: bool,
}
#[cfg(test)]
impl Drop for PrivateTestProfile {
    fn drop(&mut self) {
        if !self.owned {
            return;
        }
        // Only remove a unique directory we created beneath the verified scratch root.
        if let (Ok(base), Ok(root)) = (
            std::fs::canonicalize(&self.base),
            std::fs::canonicalize(&self.root),
        ) {
            if root.starts_with(&base)
                && root != base
                && root
                    .file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.starts_with("case-"))
            {
                let _ = std::fs::remove_dir_all(root);
            }
        }
    }
}
#[cfg(test)]
fn private_test_profile() -> PrivateTestProfile {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let base = std::env::current_dir()
        .expect("working directory")
        .join(".cache/blood-settings-compat/profiles");
    std::fs::create_dir_all(&base).expect("create isolated settings scratch root");
    let base = std::fs::canonicalize(base).expect("resolve isolated settings scratch root");
    if std::env::var_os("BLOOD_SETTINGS_SHARED_TEST").is_some() {
        let root = PathBuf::from(
            std::env::var_os("BLOOD_SETTINGS_TEST").expect("shared test profile required"),
        );
        let root = std::fs::canonicalize(root).expect("resolve shared test profile");
        assert!(
            root.starts_with(&base) && root != base,
            "shared test profile must stay inside settings scratch"
        );
        return PrivateTestProfile {
            root,
            base,
            owned: false,
        };
    }
    let root = base.join(format!(
        "case-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&root).expect("create unique private settings test profile");
    PrivateTestProfile {
        root,
        base,
        owned: true,
    }
}
#[cfg(test)]
thread_local! {static TEST_PROFILE:PrivateTestProfile=private_test_profile();}
#[cfg(test)]
fn path() -> Option<PathBuf> {
    Some(TEST_PROFILE.with(|profile| profile.root.join("blood-settings-v1.txt")))
}

fn media_kind(key: &str) -> Option<i32> {
    let key = canonical_key(key);
    let kind = unsafe { redux_settings_output_kind(key.as_ptr(), key.len()) };
    (10..=18).contains(&kind).then_some(kind - 10)
}
fn effects_supported(key: &str) -> bool {
    let kind = i32::from(matches!(
        key,
        "bBitstreamAC3" | "bBitstreamEAC3" | "bBitstreamDTS"
    ));
    unsafe { redux_settings_effects_supported(kind) != 0 }
}
fn media_enabled(key: &str) -> bool {
    media_kind(key).is_none_or(|kind| unsafe {
        redux_settings_media_enabled(
            kind,
            get("audio_replaygain", 0),
            get("bAudioAutoVolumeControl", 0),
        ) != 0
    })
}
fn valid(def: &OptionDef, value: i32) -> bool {
    compat_valid(def, value, false)
}
fn storage_i32(input: &str) -> Option<i32> {
    let mut value = [0i32; 1];
    (unsafe { redux_settings_storage_parse_i32(input.as_ptr(), input.len(), value.as_mut_ptr(), value.len()) } == 1).then_some(value[0])
}
fn storage_mouse(input: &str) -> Option<Vec<i32>> {
    let mut values = [0i32; 36];
    (unsafe { redux_settings_storage_mouse(input.as_ptr(), input.len(), values.as_mut_ptr(), values.len()) } == 1).then(|| values.to_vec())
}
fn storage_index(input: &str) -> Option<usize> {
    if input.starts_with('-') { return None; }
    usize::try_from(storage_i32(input)?).ok()
}
fn storage_append(out: &mut String, kind: i32, values: &[i32], text: &str) -> Result<(), String> {
    let cap = text.len().checked_add(values.len() * 12 + 8).ok_or("Settings record too long")?;
    let mut bytes = vec![0u8; cap];
    let n = unsafe { redux_settings_storage_record(kind, values.as_ptr(), values.len(), text.as_ptr(), text.len(), bytes.as_mut_ptr(), bytes.len()) };
    let n = usize::try_from(n).ok().filter(|n| *n <= bytes.len()).ok_or("Could not serialize settings record")?;
    let line = std::str::from_utf8(&bytes[..n]).map_err(|_| "Invalid UTF-8 settings record")?;
    out.push_str(line);
    Ok(())
}
fn storage_export(out: &mut String, kind: i32, format: i32, values: &[i32], key: &str, text: &str) -> Result<(), String> {
    let cap = text.len().checked_mul(2).and_then(|n| n.checked_add(key.len())).and_then(|n| n.checked_add(values.len() * 12 + 256)).ok_or("Settings export record too long")?;
    let mut bytes = vec![0u8; cap];
    let n = unsafe { redux_settings_storage_export(kind, format, values.as_ptr(), values.len(), key.as_ptr(), key.len(), text.as_ptr(), text.len(), bytes.as_mut_ptr(), bytes.len()) };
    let n = usize::try_from(n).ok().filter(|n| *n <= bytes.len()).ok_or("Could not serialize settings export")?;
    out.push_str(std::str::from_utf8(&bytes[..n]).map_err(|_| "Invalid UTF-8 settings export")?);
    Ok(())
}
fn initial() -> State {
    let bindings = include_str!("../data/settings-bindings.tsv")
        .lines()
        .filter_map(|line| {
            let mut p = line.splitn(4, '\t');
            let id = p.next()?.parse().ok()?;
            let key = p.next()?.parse().ok()?;
            let media = p.next()?.parse().ok()?;
            Some(Binding {
                id,
                key: if id == 831 { 13 } else { key },
                factory: key,
                media,
                original_media: media,
                repeat: 5,
                alias: String::new(),
                name: p.next()?.to_owned(),
            })
        })
        .collect();
    let labels = OPTIONS
        .iter()
        .chain(LEGACY_EXTRA.iter().filter_map(|key| definition(key)))
        .map(|o| (crate::wide(o.id), crate::wide(o.group), crate::wide(o.name)))
        .chain(std::iter::once((
            crate::wide("strWinLircAddr"),
            crate::wide("WinLIRC"),
            crate::wide("Server address"),
        )))
        .collect();
    let mut s = State {
        values: vec![0; OPTIONS.len() + EXTRA.len()],
        present: vec![0; OPTIONS.len() + EXTRA.len()],
        bindings,
        labels,
        catalog_error: crate::wide("This setting is unavailable in the Blood backend."),
        lirc_address: "127.0.0.1:8765".into(),
        dvd_path: String::new(),
        endpoint: String::new(),
        sidecar: sidecar_preferences::DEFAULTS.map(str::to_owned),
        mouse: mouse::defaults(),
        formats: formats::defaults(),
        global: std::collections::BTreeSet::new(),
        passthrough: Vec::new(),
        profile_error: None,
    };
    let content = path().and_then(|path| match std::fs::read_to_string(path) {
        Ok(content) => Some(content),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => {
            s.profile_error = Some(format!("Could not read Blood settings: {e}"));
            None
        }
    });
    if let Some(content) = content {
        for line in content.lines() {
            if line.starts_with("d\t") {
                let mut bytes = vec![0; line.len() / 2];
                let n = unsafe { redux_settings_dvd_decode(line.as_ptr(), line.len(), bytes.as_mut_ptr(), bytes.len()) };
                if let Ok(n) = usize::try_from(n) {
                    bytes.truncate(n);
                    if let Ok(value) = String::from_utf8(bytes) { s.dvd_path = value; continue; }
                }
            }
            let kind = unsafe { redux_settings_profile_record(line.as_ptr(), line.len()) };
            let mut p = line.split('\t');
            let _tag = p.next();
            let consumed = match kind {
                1 => match (
                    p.next(),
                    p.next().and_then(storage_i32),
                    p.next(),
                ) {
                    (Some(k), Some(v), None) => put_st_mode(&mut s, k, v, true),
                    _ => false,
                },
                2 => {
                    let parsed = (
                        p.next().and_then(storage_i32),
                        p.next().and_then(storage_i32),
                        p.next().and_then(storage_i32),
                        p.next().and_then(storage_i32),
                        p.next(),
                        p.next(),
                    );
                    if let (Some(id), Some(key), Some(media), Some(repeat), Some(alias), None) =
                        parsed
                    {
                        if unsafe { redux_settings_profile_alias_valid(alias.as_ptr(), alias.len()) } == 0 {
                            false
                        } else if let Some(binding) = s.bindings.iter_mut().find(|b| b.id == id) {
                            let decision = unsafe { redux_settings_profile_binding_key(id, fullscreen_id(), key) };
                            if decision < 0 {
                                false
                            } else {
                                if decision == 1 {
                                    binding.key = key
                                }
                                binding.media = media;
                                binding.repeat = repeat;
                                binding.alias = alias.to_owned();
                                true
                            }
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                }
                3 => match (
                    p.next().and_then(storage_index),
                    p.next(),
                    p.next(),
                ) {
                    (Some(i), Some(value), None) if i < 4 => {
                        if let Ok(value) = sidecar_preferences::normalize(i, value) {
                            s.sidecar[i] = value;
                            true
                        } else {
                            false
                        }
                    }
                    _ => false,
                },
                4 => match (p.next(), p.next()) {
                    (Some(value), None) => {
                        if let Some(mouse) = storage_mouse(value) {
                            s.mouse = mouse;
                            true
                        } else {
                            false
                        }
                    }
                    _ => false,
                },
                5 => match (p.next(), p.next()) {
                    (Some(id), None) if valid_endpoint(id) => {
                        s.endpoint = id.to_owned();
                        true
                    }
                    _ => false,
                },
                6 => match (p.next().and_then(storage_i32), p.next()) {
                    (Some(id), None)
                        if s.bindings
                            .iter()
                            .any(|b| b.id == id && b.id != fullscreen_id()) =>
                    {
                        s.global.insert(id);
                        true
                    }
                    _ => false,
                },
                7 => match (
                    p.next().and_then(storage_index),
                    p.next(),
                    p.next(),
                ) {
                    (Some(i), Some(exts), None) if i < s.formats.len() => {
                        if let Ok(value) = formats::normalize(exts) {
                            s.formats[i] = value;
                            true
                        } else {
                            false
                        }
                    }
                    _ => false,
                },
                8 => match (p.next(), p.next()) {
                    (Some(address), None) if valid_lirc_address(address) => {
                        s.lirc_address = address.to_owned();
                        true
                    }
                    _ => false,
                },
                _ => false,
            };
            if !consumed {
                s.passthrough.push(line.to_owned())
            }
        }
    }

    s
}
thread_local! { static STATE: RefCell<State> = RefCell::new(initial()); }
fn valid_endpoint(id: &str) -> bool {
    unsafe { redux_settings_migration_endpoint_valid(id.as_ptr(), id.len()) != 0 }
}
/// Restore a saved endpoint. An unavailable device falls back to the system
/// default for this run while retaining its saved ID for later recovery.
pub fn restore_endpoint() -> bool {
    let _discovery = DISCOVERY.lock().unwrap_or_else(|e| e.into_inner());
    let id = STATE.with(|s| s.borrow().endpoint.clone());
    if crate::endpoints::set(&id) {
        true
    } else {
        crate::endpoints::set("");
        false
    }
}
/// Apply the persisted mouse configuration on the player thread at startup.
pub fn restore_mouse_config() -> bool {
    let values = STATE.with(|s| s.borrow().mouse.clone());
    mouse::apply(&values)
}
/// Persist the input adapter's current configuration on the next flush.
pub fn capture_mouse_config() -> bool {
    let values = mouse::from_config(crate::input::mouse_config());
    if !mouse::valid(&values) {
        return false;
    }
    STATE.with(|s| s.borrow_mut().mouse = values);
    true
}
fn change_mouse(index: usize, value: i32) -> bool {
    let mut values = STATE.with(|s| s.borrow().mouse.clone());
    if index >= values.len() {
        return false;
    }
    values[index] = value;
    if !mouse::apply(&values) {
        return false;
    }
    STATE.with(|s| s.borrow_mut().mouse = values);
    true
}
/// Comma-separated preferred language tags in priority order.
pub fn languages(audio: bool) -> String {
    STATE.with(|s| s.borrow().sidecar[if audio { 0 } else { 1 }].clone())
}
/// Validated relative local folder patterns, without absolute or parent paths.
pub fn folders(audio: bool) -> Vec<PathBuf> {
    STATE.with(|s| sidecar_preferences::paths(&s.borrow().sidecar[if audio { 2 } else { 3 }]))
}
pub fn supports_extension(path: &str) -> bool {
    STATE.with(|s| formats::matches(path, &s.borrow().formats))
}
pub fn extensions(audio_only: bool) -> Vec<String> {
    STATE.with(|s| {
        let s = s.borrow();
        if audio_only {
            s.formats[1]
                .split_ascii_whitespace()
                .map(str::to_owned)
                .collect()
        } else {
            s.formats
                .iter()
                .flat_map(|x| x.split_ascii_whitespace().map(str::to_owned))
                .collect()
        }
    })
}
pub fn default_application(extension: &str) -> Option<PathBuf> {
    let _discovery = DISCOVERY.lock().unwrap_or_else(|e| e.into_inner());
    formats::default_executable(extension.trim_start_matches('.'))
}
pub fn attach_global_hotkeys(hwnd: isize) -> Result<(), String> {
    hotkeys::attach(hwnd)
}
pub fn detach_global_hotkeys() {
    hotkeys::detach()
}
pub fn global_hotkey_command(id: usize) -> i32 {
    hotkeys::command(id)
}
fn global_shortcut_keys() -> Vec<(i32, i32)> {
    STATE.with(|s| {
        let s = s.borrow();
        s.bindings
            .iter()
            .filter(|b| s.global.contains(&b.id) && b.key != 0)
            .map(|b| (b.id, b.key))
            .collect()
    })
}
fn select_global_shortcut(id: i32, enabled: bool) -> Result<(), String> {
    let previous = STATE
        .with(|s| {
            let mut s = s.borrow_mut();
            if id == fullscreen_id() || !s.bindings.iter().any(|b| b.id == id && b.key != 0) {
                return None;
            }
            let previous = s.global.contains(&id);
            if enabled {
                s.global.insert(id);
            } else {
                s.global.remove(&id);
            }
            Some(previous)
        })
        .ok_or("Choose a command with a nonempty shortcut")?;
    if let Err(error) = hotkeys::refresh() {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            if previous {
                s.global.insert(id);
            } else {
                s.global.remove(&id);
            }
        });
        let _ = hotkeys::refresh();
        return Err(error);
    }
    Ok(())
}
/// Whether stereo float-to-PCM16 output should apply dither.
pub fn pcm_dither() -> bool { output_value("audio_pcm_dither", 1) != 0 }
/// Request the title menu on an ordinary DVD open.
pub fn dvd_start_main_title() -> bool { get("bStartMainTitle", 0) != 0 }
pub fn get(key: &str, default: i32) -> i32 {
    STATE.with(|s| get_st(&s.borrow(), key, default))
}
/// Persist the configured switch without altering it on an I/O failure.
fn save_audio_shift_setting(key:&str, value:i32) -> Result<(), String> {
    let index=index_of(key).ok_or("Audio time-shift setting is unavailable")?;
    let old=STATE.with(|s| { let mut s=s.borrow_mut(); let old=(s.values[index],s.present[index]); if !put_st(&mut s,key,value) { return None } Some(old) }).ok_or("Invalid audio time-shift setting")?;
    if let Err(error)=save_profile() {
        STATE.with(|s| {let mut s=s.borrow_mut();s.values[index]=old.0;s.present[index]=old.1;});
        return Err(error)
    }
    Ok(())
}
pub(crate) fn save_audio_shift_enabled(enabled: bool) -> Result<(), String> { save_audio_shift_setting("bAudioTimeShift",enabled.into()) }
pub(crate) fn subtitle_export_style() -> i32 { get("bSubSaveExternalStyleFile", 0) }
pub(crate) fn subtitle_export_saved(value: i32) {
    let value = unsafe { redux_settings_subtitle_export_style(value) };
    if numeric_write_needed("bSubSaveExternalStyleFile", value) {
        set("bSubSaveExternalStyleFile", value);
        flush();
    }
}
#[cfg(test)]
pub(crate) fn reload_subtitle_export_test_profile() { STATE.with(|s| *s.borrow_mut() = initial()); }
/// Apply Blood output validation to the effective value at a consumer boundary.
pub fn output_value(key: &str, fallback: i32) -> i32 {
    validated_output(key, get(key, fallback), fallback)
}
/// Preserve a consumer's existing clamp before applying output policy.
pub fn output_clamped(key: &str, fallback: i32, min: i32, max: i32) -> i32 {
    validated_output(key, get(key, fallback).clamp(min, max), fallback.clamp(min, max))
}
fn validated_output(key: &str, value: i32, fallback: i32) -> i32 {
    let key = canonical_key(key);
    let kind = unsafe { redux_settings_output_kind(key.as_ptr(), key.len()) };
    if kind == 0 { return value; }
    unsafe { redux_settings_output_effective(kind, value, fallback) }
}
pub fn set(key: &str, value: i32) {
    STATE.with(|s| {
        put_st(&mut s.borrow_mut(), key, value);
    });
}
pub fn flush() {
    if let Err(error) = save_profile() {
        crate::set_error(&error)
    }
}
fn save_profile() -> Result<(), String> {
    let Some(path) = path() else {
        return Err("Settings profile is unavailable".into());
    };
    let profile_error = STATE.with(|s| s.borrow().profile_error.clone());
    if let Some(error) = profile_error {
        return Err(error);
    }
    let content = STATE.with(|s| -> Result<String, String> {
        let s = s.borrow();
        let mut out = String::new();
        for line in &s.passthrough { storage_append(&mut out, 8, &[], line)?; }
        if !s.dvd_path.is_empty() {
            let path = s.dvd_path.as_bytes();
            let mut bytes = vec![0; path.len() * 2 + 3];
            let n = unsafe { redux_settings_dvd_encode(path.as_ptr(), path.len(), bytes.as_mut_ptr(), bytes.len()) };
            let n = usize::try_from(n).map_err(|_| "Could not serialize DVD folder")?;
            out.push_str(std::str::from_utf8(&bytes[..n]).map_err(|_| "Invalid DVD folder record")?);
        }
        if s.lirc_address != "127.0.0.1:8765" { storage_append(&mut out, 7, &[], &s.lirc_address)?; }
        for (i, value) in s.sidecar.iter().enumerate() {
            if text_write_needed(value, sidecar_preferences::DEFAULTS[i]) {
                storage_append(&mut out, 2, &[i as i32], value)?;
            }
        }
        let mouse_default = mouse::defaults();
        if unsafe { redux_settings_compat_array_persist(s.mouse.as_ptr(), s.mouse.len(), mouse_default.as_ptr(), mouse_default.len()) } != 0 {
            storage_append(&mut out, 3, &s.mouse, "")?;
        }
        if text_write_needed(&s.endpoint, "") { storage_append(&mut out, 4, &[], &s.endpoint)?; }
        for id in &s.global { storage_append(&mut out, 5, &[*id], "")?; }
        for (i, exts) in s.formats.iter().enumerate() {
            if text_write_needed(exts, formats::DEFS[i].defaults) { storage_append(&mut out, 6, &[i as i32], exts)?; }
        }
        for (k, v) in saved_values(&s) { storage_append(&mut out, 0, &[v], k)?; }
        for b in &s.bindings {
            let factory = if b.id == fullscreen_id() { 13 } else { b.factory };
            if unsafe { redux_settings_migration_binding_persist(b.key, factory, b.media, b.original_media, b.repeat, b.alias.len()) } != 0 {
                storage_append(&mut out, 1, &[b.id, b.key, b.media, b.repeat], &b.alias)?;
            }
        }
        Ok(out)
    })?;
    if let Some(dir) = path.parent() {
        let result = (|| -> std::io::Result<()> {
            use std::io::Write;
            std::fs::create_dir_all(dir)?;
            for attempt in 0..1000 {
                let temporary =
                    path.with_extension(format!("tmp-{}-{attempt}", std::process::id()));
                let mut file = match std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&temporary)
                {
                    Ok(file) => file,
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => return Err(e),
                };
                let result = (|| {
                    file.write_all(content.as_bytes())?;
                    file.sync_all()?;
                    drop(file);
                    std::fs::rename(&temporary, &path)
                })();
                if result.is_err() {
                    let _ = std::fs::remove_file(&temporary);
                }
                return result;
            }
            Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "No temporary settings filename available",
            ))
        })();
        result.map_err(|e| format!("Could not save Blood settings: {e}"))?;
    }
    Ok(())
}
fn persist_edit() -> i32 {
    match save_profile() {
        Ok(()) => 1,
        Err(e) => {
            crate::set_error(&e);
            0
        }
    }
}
fn resolve(key: i32, mods: i32, character: bool) -> i32 {
    STATE.with(|s| {
        let s = s.borrow();
        let ids: Vec<_> = s.bindings.iter().map(|b| b.id).collect();
        let keys: Vec<_> = s.bindings.iter().map(|b| b.key).collect();
        unsafe {
            redux_settings_resolve(
                ids.as_ptr(),
                ids.len(),
                keys.as_ptr(),
                keys.len(),
                key,
                mods,
                character as i32,
            )
        }
    })
}
fn fullscreen_id() -> i32 {
    831
}
pub fn resolve_key(key: i32, mods: i32) -> i32 {
    resolve(key, mods, false)
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_key_command(key: i32, mods: i32) -> i32 {
    resolve_key(key, mods)
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_character_command(key: i32, mods: i32) -> i32 {
    resolve(key, mods, true)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_key(
    index: i32,
    active: *mut i32,
    original: *mut i32,
    name: *mut u16,
    size: usize,
) -> i32 {
    if active.is_null() || original.is_null() {
        return 0;
    }
    STATE.with(|s| {
        let s = s.borrow();
        let Some(b) = usize::try_from(index).ok().and_then(|i| s.bindings.get(i)) else {
            return 0;
        };
        unsafe {
            *active = b.key;
            *original = b.factory;
            crate::write_wide(&b.name, name, size);
        };
        b.id
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_bind(id: i32, packed: i32, clear: *const i32, count: usize) -> i32 {
    if count > 0 && clear.is_null() {
        return 0;
    }
    let previous = STATE.with(|s| {
        s.borrow()
            .bindings
            .iter()
            .map(|b| b.key)
            .collect::<Vec<_>>()
    });
    let result = STATE.with(|s| {
        let mut s = s.borrow_mut();
        if count > s.bindings.len() {
            return 0;
        }
        let ids: Vec<_> = s.bindings.iter().map(|b| b.id).collect();
        let mut keys: Vec<_> = s.bindings.iter().map(|b| b.key).collect();
        let empty = std::ptr::NonNull::<i32>::dangling().as_ptr();
        let clear = if count == 0 { empty } else { clear };
        let ok = unsafe {
            redux_settings_bind(
                ids.as_ptr(),
                ids.len(),
                keys.as_mut_ptr(),
                keys.len(),
                id,
                packed,
                clear,
                count,
            )
        };
        if ok != 0 {
            for (b, key) in s.bindings.iter_mut().zip(keys) {
                b.key = key;
            }
        }
        ok
    });
    if result != 0 {
        let current = STATE.with(|s| {
            s.borrow()
                .bindings
                .iter()
                .map(|b| b.key)
                .collect::<Vec<_>>()
        });
        if unsafe {
            redux_settings_compat_array_persist(
                previous.as_ptr(),
                previous.len(),
                current.as_ptr(),
                current.len(),
            )
        } == 0
        {
            return 1;
        }
        if let Err(e) = hotkeys::refresh() {
            STATE.with(|s| {
                for (binding, key) in s.borrow_mut().bindings.iter_mut().zip(previous) {
                    binding.key = key;
                }
            });
            let _ = hotkeys::refresh();
            crate::set_error(&e);
            return 0;
        }
    }
    if result != 0 { persist_edit() } else { 0 }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_reset_bindings(selected: *const i32, count: usize) -> i32 {
    if selected.is_null() || count == 0 {
        return 0;
    }
    let previous = STATE.with(|s| {
        s.borrow()
            .bindings
            .iter()
            .map(|b| b.key)
            .collect::<Vec<_>>()
    });
    let result = STATE.with(|s| {
        let mut s = s.borrow_mut();
        if count > s.bindings.len() {
            return 0;
        }
        let ids: Vec<_> = s.bindings.iter().map(|b| b.id).collect();
        let mut keys: Vec<_> = s.bindings.iter().map(|b| b.key).collect();
        let factory: Vec<_> = s.bindings.iter().map(|b| b.factory).collect();
        let ok = unsafe {
            redux_settings_reset(
                ids.as_ptr(),
                ids.len(),
                keys.as_mut_ptr(),
                keys.len(),
                factory.as_ptr(),
                factory.len(),
                selected,
                count,
            )
        };
        if ok != 0 {
            for (b, key) in s.bindings.iter_mut().zip(keys) {
                b.key = key;
            }
        }
        ok
    });
    if result != 0 {
        let current = STATE.with(|s| {
            s.borrow()
                .bindings
                .iter()
                .map(|b| b.key)
                .collect::<Vec<_>>()
        });
        if unsafe {
            redux_settings_compat_array_persist(
                previous.as_ptr(),
                previous.len(),
                current.as_ptr(),
                current.len(),
            )
        } == 0
        {
            return 1;
        }
        if let Err(e) = hotkeys::refresh() {
            STATE.with(|s| {
                for (binding, key) in s.borrow_mut().bindings.iter_mut().zip(previous) {
                    binding.key = key;
                }
            });
            let _ = hotkeys::refresh();
            crate::set_error(&e);
            return 0;
        }
    }
    if result != 0 { persist_edit() } else { 0 }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_remote(
    index: i32,
    media: *mut i32,
    original: *mut i32,
    repeat: *mut i32,
    alias: *mut u16,
    size: usize,
) -> i32 {
    if media.is_null() || original.is_null() || repeat.is_null() {
        return 0;
    }
    STATE.with(|s| {
        let s = s.borrow();
        let Some(b) = usize::try_from(index).ok().and_then(|i| s.bindings.get(i)) else {
            return 0;
        };
        unsafe {
            *media = b.media;
            *original = b.original_media;
            *repeat = b.repeat;
            crate::write_wide(&b.alias, alias, size);
        };
        1
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_set_remote(id: i32, field: i32, value: i32, alias: *const u16) -> i32 {
    let text = if field == 1 {
        if alias.is_null() {
            return 0;
        }
        unsafe { crate::wide_string(alias) }
    } else {
        String::new()
    };
    if field == 1 && unsafe { redux_settings_profile_alias_valid(text.as_ptr(), text.len()) } == 0 {
        return 0;
    }
    let result = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let Some(b) = s.bindings.iter_mut().find(|b| b.id == id) else {
            return 0;
        };
        match field {
            0 => {
                if unsafe { redux_settings_compat_persist(1, b.media, value) } == 0 {
                    return 2;
                }
                b.media = value
            }
            1 => {
                if !text_write_needed(&b.alias, &text) {
                    return 2;
                }
                b.alias = text
            }
            2 => {
                if unsafe { redux_settings_compat_persist(1, b.repeat, value) } == 0 {
                    return 2;
                }
                b.repeat = value
            }
            _ => return 0,
        };
        1
    });
    if result == 2 {
        1
    } else if result != 0 {
        persist_edit()
    } else {
        0
    }
}

#[repr(C)]
pub struct OptionInfo {
    id: *const u16,
    group: *const u16,
    name: *const u16,
    kind: i32,
    min: i32,
    max: i32,
    value: i32,
    count: i32,
    factory: i32,
}
// Extra descriptors expose only real choice/text implementations. Their pointers
// live in thread-local storage alongside the normal legacy option labels.
const LEGACY_EXTRA: &[&str] = &[
    "nAudioWindowMode",
    "iSeekBarTextStyle",
    "nTimeTooltipPosition",
    "bBitstreamAC3",
    "bBitstreamEAC3",
    "bBitstreamDTS",
    "bAudioTimeShift",
    "iAudioTimeShift",
];
fn legacy_numeric(index: i32) -> Option<&'static OptionDef> {
    let i = usize::try_from(index).ok()?;
    if i < OPTIONS.len() {
        OPTIONS.get(i)
    } else {
        LEGACY_EXTRA
            .get(i - OPTIONS.len())
            .and_then(|key| definition(key))
    }
}
fn legacy_text_index() -> i32 {
    (OPTIONS.len() + LEGACY_EXTRA.len()) as i32
}
thread_local! {
    static OPTION_CHOICES: Vec<Vec<(i32, Vec<u16>)>> = LEGACY_EXTRA.iter().map(|key|
        catalog_choices(key).iter().map(|(v, name)| (*v, crate::wide(name))).collect()
    ).collect();
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_option_count() -> i32 {
    legacy_text_index() + 1
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_option_get(index: i32, info: *mut OptionInfo) -> i32 {
    if info.is_null() || index < 0 || index >= mpc_option_count() {
        return 0;
    }
    STATE.with(|state| {
        let s = state.borrow();
        let label = &s.labels[index as usize];
        let (kind, min, max, value, count, factory) = if index == legacy_text_index() {
            (3, 0, 0, 0, 0, 0)
        } else {
            let Some(o) = legacy_numeric(index) else {
                return 0;
            };
            let count = catalog_choices(o.id).len() as i32;
            (
                if count > 0 {
                    2
                } else if o.min == 0 && o.max == 1 {
                    0
                } else {
                    1
                },
                o.min,
                o.max,
                get_st(&s, o.id, o.default),
                count,
                o.default,
            )
        };
        unsafe {
            *info = OptionInfo {
                id: label.0.as_ptr(),
                group: label.1.as_ptr(),
                name: label.2.as_ptr(),
                kind,
                min,
                max,
                value,
                count,
                factory,
            };
        }
        1
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_option_set(index: i32, value: i32) -> i32 {
    let Some(o) = legacy_numeric(index) else {
        return 0;
    };
    let choices = catalog_choices(o.id);
    if !valid(o, value) || (!choices.is_empty() && !choices.iter().any(|c| c.0 == value)) {
        return 0;
    }
    if o.id != "bWinLirc" && !numeric_write_needed(o.id, value) {
        if matches!(o.id,"bAudioTimeShift" | "iAudioTimeShift") { crate::with_player(|p|p.apply_configured_audio_delay()); }
        return 1;
    }
    if matches!(o.id,"bAudioTimeShift" | "iAudioTimeShift") {
        return match save_audio_shift_setting(o.id,value) {
            Ok(()) => { crate::with_player(|p|p.apply_configured_audio_delay()); 1 }
            Err(error) => { crate::set_error(&error); 0 }
        }
    }
    set(o.id, value);
    if o.id == "bWinLirc" {
        mpc_winlirc_reconnect()
    }
    persist_edit()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_option_choice(
    index: i32,
    choice: i32,
    value: *mut i32,
    label: *mut *const u16,
) -> i32 {
    if value.is_null() || label.is_null() || index < OPTIONS.len() as i32 || choice < 0 {
        return 0;
    }
    OPTION_CHOICES.with(|all| {
        let Some((v, name)) = all
            .get((index as usize) - OPTIONS.len())
            .and_then(|rows| rows.get(choice as usize))
        else {
            return 0;
        };
        unsafe {
            *value = *v;
            *label = name.as_ptr();
        }
        1
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_option_text(
    index: i32,
    factory: i32,
    out: *mut u16,
    cap: usize,
) -> i32 {
    if index != legacy_text_index() || out.is_null() || cap == 0 {
        return 0;
    }
    let text = if factory != 0 {
        "127.0.0.1:8765".to_owned()
    } else {
        STATE.with(|s| s.borrow().lirc_address.clone())
    };
    unsafe { crate::write_wide(&text, out, cap) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_option_set_text(index: i32, value: *const u16) -> i32 {
    if index != legacy_text_index() || value.is_null() {
        return 0;
    }
    let text = unsafe { crate::wide_string(value) };
    if !valid_lirc_address(&text) {
        return 0;
    }
    let changed = STATE.with(|state| {
        let mut s = state.borrow_mut();
        if !text_write_needed(&s.lirc_address, &text) {
            return false;
        }
        s.lirc_address = text;
        true
    });
    if !changed {
        return 1;
    }
    if get("bWinLirc", 0) != 0 {
        mpc_winlirc_reconnect();
    }
    persist_edit()
}
#[repr(C)]
pub struct InterfaceStyle {
    dark: i32,
    menus: i32,
    title: i32,
    dialogs: i32,
    brightness: i32,
    red: i32,
    green: i32,
    blue: i32,
    face: u32,
    outline: u32,
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_interface_style(out: *mut InterfaceStyle) {
    if out.is_null() {
        return;
    }
    unsafe {
        *out = InterfaceStyle {
            dark: get("bUseDarkTheme", 1),
            menus: get("bDarkMenu", 1),
            title: get("bDarkTitle", 1),
            dialogs: get("bDarkDialogs", 0),
            brightness: get("nThemeBrightness", 15),
            red: get("nThemeRed", 255),
            green: get("nThemeGreen", 255),
            blue: get("nThemeBlue", 255),
            face: 0xffffff,
            outline: 0x868686,
        };
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_seek_defaults(previews: *mut i32, markers: *mut i32) {
    STATE.with(|s| {
        let s = s.borrow();
        unsafe {
            if !previews.is_null() {
                let v = get_st(&s, "fSmartSeek", *previews);
                *previews = v
            }
            if !markers.is_null() {
                let v = get_st(&s, "fChapterMarker", *markers);
                *markers = v
            }
        }
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_seek_options(previews: i32, markers: i32) {
    let pair = timeline::normalize_pair(previews, markers);
    set("fSmartSeek", pair[0]);
    set("fChapterMarker", pair[1])
}

thread_local! {static MEDIA_LABELS: Vec<Vec<u16>> = ["None", "BROWSER_BACKWARD", "BROWSER_FORWARD", "BROWSER_REFRESH", "BROWSER_STOP", "BROWSER_SEARCH", "BROWSER_FAVORITES", "BROWSER_HOME", "VOLUME_MUTE", "VOLUME_DOWN", "VOLUME_UP", "MEDIA_NEXTTRACK", "MEDIA_PREVIOUSTRACK", "MEDIA_STOP", "MEDIA_PLAY_PAUSE", "LAUNCH_MAIL", "LAUNCH_MEDIA_SELECT", "LAUNCH_APP1", "LAUNCH_APP2", "BASS_DOWN", "BASS_BOOST", "BASS_UP", "TREBLE_DOWN", "TREBLE_UP", "MICROPHONE_VOLUME_MUTE", "MICROPHONE_VOLUME_DOWN", "MICROPHONE_VOLUME_UP", "HELP", "FIND", "NEW", "OPEN", "CLOSE", "SAVE", "PRINT", "UNDO", "REDO", "COPY", "CUT", "PASTE", "REPLY_TO_MAIL", "FORWARD_MAIL", "SEND_MAIL", "SPELL_CHECK", "DICTATE_OR_COMMAND_CONTROL_TOGGLE", "MIC_ON_OFF_TOGGLE", "CORRECTION_LIST", "MEDIA_PLAY", "MEDIA_PAUSE", "MEDIA_RECORD", "MEDIA_FAST_FORWARD", "MEDIA_REWIND", "MEDIA_CHANNEL_UP", "MEDIA_CHANNEL_DOWN", "DELETE", "DWM_FLIP3D"].iter().map(|s|crate::wide(s)).collect();}
thread_local! {
    static MCE_LABELS: Vec<(i32, Vec<u16>)> = (0..).map_while(crate::input::mce_choice)
        .map(|(code, name)| (code, crate::wide(name))).collect();
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_media_key(index: i32, value: *mut i32, label: *mut *const u16) -> i32 {
    if value.is_null() || label.is_null() {
        return 0;
    }
    MEDIA_LABELS.with(|l| {
        let Some(i) = usize::try_from(index).ok() else {
            return 0;
        };
        if i < l.len() {
            unsafe {
                *value = i as i32;
                *label = l[i].as_ptr();
            }
            return 1;
        }
        MCE_LABELS.with(|mce| {
            let Some((code, name)) = mce.get(i - l.len()) else {
                return 0;
            };
            unsafe {
                *value = *code;
                *label = name.as_ptr();
            }
            1
        })
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_command_help(
    context: *mut c_void,
    visit: Option<unsafe extern "C" fn(*mut c_void, *const u16, usize)>,
) -> i32 {
    let Some(visit) = visit else { return 0 };
    for line in [
        "MPC-REDUX [options] [file]",
        "pathname	Open a media file or playlist",
        "/open	Open without starting playback",
        "/play	Start playback",
        "/fullscreen	Open in fullscreen",
        "/add	Append files to the playlist",
        "/clipboard	Open media from the clipboard",
        "/dub pathname	Add an external audio track",
        "/sub pathname	Add an external subtitle track",
        "/start milliseconds	Start at a position in milliseconds",
        "/startpos hh:mm:ss.mmm	Start at a time position",
    ] {
        let w = crate::wide(line);
        unsafe { visit(context, w.as_ptr(), w.len() - 1) };
    }
    1
}

thread_local! {static REMOTE:RefCell<crate::input::WinLircSession>=RefCell::new(crate::input::WinLircSession::default());}
fn valid_lirc_address(address: &str) -> bool {
    if address.len() > 255 || address.contains(['\t', '\r', '\n', ' ', '/', '@']) {
        return false;
    }
    let Some((host, port)) = address.rsplit_once(':') else {
        return false;
    };
    !host.is_empty() && port.parse::<u16>().is_ok_and(|p| p != 0)
}
/// Poll the one enabled, settings-owned connection; all command policy is
/// resolved by Blood after the REMOTE borrow has been released.
pub fn poll_winlirc() -> i32 {
    if get("bWinLirc", 0) == 0 { return 0; }
    let needs_start=REMOTE.with_borrow(|r|!r.started());
    if needs_start {mpc_winlirc_reconnect();}
    // Bound invalid/unmatched input work per UI poll; preserve subsequent lines.
    for _ in 0..64 {
        let line=REMOTE.with_borrow_mut(|r|r.take_line());
        let Ok(Some(line))=line else {return 0;};
        let Some(parsed)=crate::input::winlirc_parse_line(&line) else {continue;};
        let command=crate::input::winlirc_resolve(&parsed);
        if command>0 {return command;}
    }
    0
}
/// Map an application-command code to its assigned player command.
pub fn resolve_media_key(code: i32) -> i32 {
    if code == 0 { return 0; }
    STATE.with(|s| {
        s.borrow().bindings.iter().find(|b| b.media == code).map_or(0, |b| b.id)
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_winlirc_status() -> i32 {
    let enabled=get("bWinLirc",0)!=0;
    REMOTE.with_borrow_mut(|r|r.status(enabled))
}
/// Close without changing settings; a stopped input service stays stopped
/// until explicit reconnection or a supported settings change re-arms it.
pub fn close_winlirc() { REMOTE.with_borrow_mut(|r|r.stop()); }
#[unsafe(no_mangle)]
pub extern "C" fn mpc_winlirc_reconnect() {
    let enabled=get("bWinLirc",0)!=0;
    let address=STATE.with(|s|s.borrow().lirc_address.clone());
    crate::input::resume_remote();
    REMOTE.with_borrow_mut(|r|r.reconnect(enabled,address));
}

struct CatalogDef {
    id: &'static str,
    key: &'static str,
    help: &'static str,
    kind: i32,
}
const CATALOG_DEFS: &[CatalogDef] = &[
    CatalogDef {
        id: "network.dvd.maintitle",
        key: "bStartMainTitle",
        help: "Open the DVD title menu on the next disc open, when it is available.",
        kind: 0,
    },
    CatalogDef {
        id: "av.pcm_dither",
        key: "audio_pcm_dither",
        help: "Apply dither when converting stereo floating-point audio to 16-bit PCM. Does not affect encoded passthrough.",
        kind: 0,
    },
    CatalogDef {
        id: "av.bitstream_ac3",
        key: "bBitstreamAC3",
        help: "Request encoded audio on a supported exclusive output. Playback may use PCM when unavailable; encoded output bypasses PCM processing.",
        kind: 0,
    },
    CatalogDef {
        id: "av.bitstream_eac3",
        key: "bBitstreamEAC3",
        help: "Request encoded audio on a supported exclusive output. Playback may use PCM when unavailable; encoded output bypasses PCM processing.",
        kind: 0,
    },
    CatalogDef {
        id: "av.bitstream_dts",
        key: "bBitstreamDTS",
        help: "Request encoded audio on a supported exclusive output. Playback may use PCM when unavailable; encoded output bypasses PCM processing.",
        kind: 0,
    },
    CatalogDef {
        id: "general.tooltip",
        key: "fUseTimeTooltip",
        help: "Show the time tooltip while hovering over the seek bar.",
        kind: 0,
    },
    CatalogDef {
        id: "general.tooltipposition",
        key: "nTimeTooltipPosition",
        help: "Place the time tooltip above or below the seek bar.",
        kind: 2,
    },
    CatalogDef {
        id: "general.playlistfont",
        key: "iPlsFontPercent",
        help: "Scale playlist text and row height, in percent.",
        kind: 1,
    },
    CatalogDef {
        id: "general.flybar",
        key: "fFlybar",
        help: "Show window controls when hovering at the top of fullscreen or compact video.",
        kind: 0,
    },
    CatalogDef {
        id: "general.taskbar",
        key: "fUseWin7TaskBar",
        help: "Show playback controls in the taskbar thumbnail.",
        kind: 0,
    },
    CatalogDef {
        id: "general.smartonline",
        key: "bSmartSeekOnline",
        help: "Allow seek previews for online media when seek previews are enabled.",
        kind: 0,
    },
    CatalogDef {
        id: "av.gain",
        key: "audio_gain_cdb",
        help: "Gain in decibels.",
        kind: 4,
    },
    CatalogDef {
        id: "av.balance",
        key: "nBalance",
        help: "Stereo balance, -100 left to 100 right.",
        kind: 1,
    },
    CatalogDef {
        id: "av.autovolume",
        key: "bAudioAutoVolumeControl",
        help: "Normalize audio volume.",
        kind: 0,
    },
    CatalogDef { id: "av.audio_time_shift", key: "bAudioTimeShift", help: "Enable the configured audio time shift.", kind: 0 },
    CatalogDef { id: "av.audio_time_shift_ms", key: "iAudioTimeShift", help: "Configured audio time shift, from -600000 to 600000 milliseconds.", kind: 1 },
    CatalogDef {
        id: "av.brightness",
        key: "video_brightness",
        help: "Brightness offset, percent of full scale.",
        kind: 1,
    },
    CatalogDef {
        id: "av.contrast",
        key: "video_contrast",
        help: "Contrast multiplier in percent; 100 is unchanged.",
        kind: 1,
    },
    CatalogDef {
        id: "av.saturation",
        key: "video_saturation",
        help: "Saturation multiplier in percent; 100 is unchanged.",
        kind: 1,
    },
    CatalogDef {
        id: "av.hue",
        key: "video_hue",
        help: "Hue rotation in degrees.",
        kind: 1,
    },
    CatalogDef {
        id: "general.smartsize",
        key: "iSmartSeekSize",
        help: "Preview size as a percentage.",
        kind: 1,
    },
    CatalogDef {
        id: "av.bars_timeout",
        key: "nShowBarsWhenFullScreenTimeOut",
        help: "Controls timeout in seconds; -1 keeps controls visible.",
        kind: 1,
    },
    CatalogDef {
        id: "general.toolbarsize",
        key: "iToolbarSize",
        help: "Toolbar size in pixels: 24, 28, 32, 36, 40, 44, or 48.",
        kind: 1,
    },
    CatalogDef {
        id: "general.history",
        key: "KeepHistory",
        help: "Keep the recent file history.",
        kind: 0,
    },
    CatalogDef {
        id: "subtitles.delay_step",
        key: "SubDelayInterval",
        help: "Subtitle timing step in milliseconds.",
        kind: 1,
    },
    CatalogDef {
        id: "av.pitch",
        key: "audio_pitch_preserving",
        help: "Preserve pitch when playback speed changes.",
        kind: 0,
    },
    CatalogDef {
        id: "hotkey.global_enabled",
        key: "bGlobalShortcuts",
        help: "Register the selected global shortcuts when the player window is attached.",
        kind: 0,
    },
    CatalogDef {
        id: "general.audio_window",
        key: "nAudioWindowMode",
        help: "Hide or show the video area while playing audio-only files.",
        kind: 2,
    },
    CatalogDef {
        id: "general.fit_size",
        key: "nAutoFitFactor",
        help: "Fit-to-screen window scale percentage.",
        kind: 1,
    },
    CatalogDef {
        id: "general.zero_hours",
        key: "bShowZeroHours",
        help: "Show an hours field even when it is zero.",
        kind: 0,
    },
    CatalogDef {
        id: "general.title",
        key: "iTitleBarTextStyle",
        help: "Choose the window title text.",
        kind: 2,
    },
    CatalogDef {
        id: "general.seektext",
        key: "iSeekBarTextStyle",
        help: "Choose the playback header text.",
        kind: 2,
    },
    CatalogDef {
        id: "av.scaler",
        key: "video_scaler",
        help: "Select the video scaling filter.",
        kind: 2,
    },
    CatalogDef {
        id: "av.crossfeed",
        key: "audio_crossfeed",
        help: "Stereo headphone crossfeed percentage.",
        kind: 1,
    },
    CatalogDef {
        id: "av.width",
        key: "audio_width",
        help: "Stereo width percentage; 100 is unchanged.",
        kind: 1,
    },
    CatalogDef {
        id: "av.bass",
        key: "audio_bass",
        help: "Bass adjustment in decibels.",
        kind: 1,
    },
    CatalogDef {
        id: "av.treble",
        key: "audio_treble",
        help: "Treble adjustment in decibels.",
        kind: 1,
    },
    CatalogDef {
        id: "sidecar.autoload_audio",
        key: "fAutoloadAudio",
        help: "Automatically discover local external audio on the next media open.",
        kind: 0,
    },
    CatalogDef {
        id: "sidecar.enable_subtitles",
        key: "iSubtitleRenderer",
        help: "Automatically discover external subtitles on the next media open. Embedded and manually loaded subtitles remain available.",
        kind: 0,
    },
    CatalogDef {
        id: "sidecar.forced_subtitles",
        key: "fForcedSubtitles",
        help: "Automatically select only forced subtitles.",
        kind: 0,
    },
    CatalogDef {
        id: "sidecar.audio_languages",
        key: "strAudiosLanguageOrder",
        help: "Preferred audio language tags, in order, separated by commas.",
        kind: 3,
    },
    CatalogDef {
        id: "sidecar.subtitle_languages",
        key: "strSubtitlesLanguageOrder",
        help: "Preferred subtitle language tags, in order, separated by commas.",
        kind: 3,
    },
    CatalogDef {
        id: "sidecar.audio_folders",
        key: "strAudioPaths",
        help: "Relative audio folder patterns separated by semicolons; * is supported in the final component.",
        kind: 3,
    },
    CatalogDef {
        id: "sidecar.subtitle_folders",
        key: "strSubtitlePaths",
        help: "Relative subtitle folder patterns separated by semicolons; * is supported in the final component.",
        kind: 3,
    },
    CatalogDef {
        id: "playback.jump_small",
        key: "nJumpDistS",
        help: "Small seek jump in milliseconds.",
        kind: 1,
    },
    CatalogDef {
        id: "playback.jump_medium",
        key: "nJumpDistM",
        help: "Medium seek jump in milliseconds.",
        kind: 1,
    },
    CatalogDef {
        id: "playback.jump_large",
        key: "nJumpDistL",
        help: "Large seek jump in milliseconds.",
        kind: 1,
    },
    CatalogDef {
        id: "media.hwdecode",
        key: "video_hwdecode",
        help: "Allow hardware decoding for the next eligible file; software fallback remains available.",
        kind: 0,
    },
    CatalogDef {
        id: "media.deinterlace",
        key: "video_deinterlace",
        help: "Deinterlace video; the setting applies to the playback pipeline.",
        kind: 2,
    },
    CatalogDef {
        id: "media.replaygain",
        key: "audio_replaygain",
        help: "Apply track or album ReplayGain metadata when available.",
        kind: 2,
    },
    CatalogDef {
        id: "media.replaygain_preamp",
        key: "audio_replaygain_preamp_cdb",
        help: "ReplayGain preamp in decibels, from -20 to 20.",
        kind: 4,
    },
    CatalogDef {
        id: "media.normalization_limit",
        key: "audio_norm_limit",
        help: "Target peak percentage for automatic volume normalization.",
        kind: 1,
    },
    CatalogDef {
        id: "media.refresh_match",
        key: "fullscreen_refresh_match",
        help: "Opt in to matching display refresh when entering fullscreen.",
        kind: 0,
    },
    CatalogDef {
        id: "media.audio_prefetch",
        key: "audio_prefetch_ms",
        help: "Target queued audio duration in milliseconds.",
        kind: 1,
    },
    CatalogDef {
        id: "media.video_prefetch",
        key: "video_prefetch_frames",
        help: "Maximum queued decoded video frames.",
        kind: 1,
    },
    CatalogDef {
        id: "general.remember_playlist",
        key: "bRememberPlaylistItems",
        help: "Restore the playlist from the isolated experimental profile.",
        kind: 0,
    },
    CatalogDef {
        id: "playback.remember_tracks",
        key: "bRememberSelectedTracks",
        help: "Remember the selected audio and subtitle tracks in the isolated experimental profile.",
        kind: 0,
    },
    CatalogDef {
        id: "winlirc.address",
        key: "strWinLircAddr",
        help: "Server host and port, for example 127.0.0.1:8765.",
        kind: 3,
    },
];
fn catalog_choices(key: &str) -> &'static [(i32, &'static str)] {
    match key {
        "nTimeTooltipPosition" => &[(0, "Above"), (1, "Below")],
        "video_deinterlace" => &[(0, "Off"), (1, "Automatic"), (2, "Bob")],
        "audio_replaygain" => &[(0, "Off"), (1, "Track"), (2, "Album")],
        "video_scaler" => &[
            (0, "GPUI/default"),
            (1, "Bilinear"),
            (2, "Bicubic"),
            (3, "Lanczos"),
        ],
        "nAudioWindowMode" => &[(0, "Show video area"), (2, "Hide video area")],
        "iTitleBarTextStyle" => &[
            (0, "None"),
            (1, "File name"),
            (2, "Title"),
            (3, "Full path"),
        ],
        "iSeekBarTextStyle" => &[
            (0, "None"),
            (1, "File name"),
            (2, "File name and title"),
            (3, "Full path"),
        ],
        _ => &[],
    }
}
#[repr(C)]
pub struct CatalogInfo {
    id: *const u16,
    group: *const u16,
    name: *const u16,
    help: *const u16,
    disabled: *const u16,
    value: *const u16,
    factory: *const u16,
    kind: i32,
    count: i32,
}
struct CatalogRow {
    id: Vec<u16>,
    group: Vec<u16>,
    name: Vec<u16>,
    help: Vec<u16>,
    disabled: Vec<u16>,
    value: Vec<u16>,
    factory: Vec<u16>,
    kind: i32,
    choices: Vec<Vec<u16>>,
    choice_ids: Vec<String>,
}
// Shell association providers and endpoint enumeration can unload COM-backed
// libraries; serialize discovery to avoid racing an apartment teardown.
static DISCOVERY: std::sync::Mutex<()> = std::sync::Mutex::new(());
thread_local! {static CATALOG_EPOCH:Cell<u64>=const {Cell::new(0)}; static CATALOG:RefCell<Vec<CatalogRow>>=const {RefCell::new(Vec::new())}; static CATALOG_ERROR:RefCell<Vec<u16>>=RefCell::new(crate::wide("This option is unavailable."));}
fn set_catalog_error(msg: &str) {
    CATALOG_ERROR.with(|e| *e.borrow_mut() = crate::wide(msg));
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_catalog_open(formats: i32) -> i32 {
    let _discovery = DISCOVERY.lock().unwrap_or_else(|e| e.into_inner());
    let mut rows: Vec<CatalogRow> = if formats != 0 {
        Vec::new()
    } else {
        CATALOG_DEFS
            .iter()
            .map(|d| {
                let (group, name, current, default) = if d.key == "strWinLircAddr" {
                    (
                        "WinLIRC",
                        "Server address",
                        STATE.with(|s| s.borrow().lirc_address.clone()),
                        "127.0.0.1:8765".to_owned(),
                    )
                } else if let Some(index) = sidecar_preferences::index(d.key) {
                    let (group, name) = match index {
                        0 => ("Playback", "Preferred audio languages"),
                        1 => ("Playback", "Preferred subtitle languages"),
                        2 => ("Audio", "External audio search folders"),
                        _ => ("Subtitles", "External subtitle search folders"),
                    };
                    (
                        group,
                        name,
                        STATE.with(|s| s.borrow().sidecar[index].clone()),
                        sidecar_preferences::DEFAULTS[index].to_owned(),
                    )
                } else {
                    let o = definition(d.key).unwrap();
                    let value = get(o.id, o.default);
                    let render = |n: i32| {
                        if d.kind == 4 {
                            format!("{:.2}", n as f64 / 100.0)
                        } else if d.kind == 2 {
                            catalog_choices(d.key)
                                .iter()
                                .position(|(value, _)| *value == n)
                                .unwrap_or(0)
                                .to_string()
                        } else {
                            n.to_string()
                        }
                    };
                    (o.group, o.name, render(value), render(o.default))
                };
                CatalogRow {
                    id: crate::wide(d.id),
                    group: crate::wide(group),
                    name: crate::wide(name),
                    help: crate::wide(d.help),
                    disabled: crate::wide(if !effects_supported(d.key) {
                        "Encoded audio output is not integrated yet."
                    } else if media_enabled(d.key) {
                        ""
                    } else if d.key == "audio_replaygain_preamp_cdb" {
                        "Enable ReplayGain first."
                    } else {
                        "Enable automatic volume normalization first."
                    }),
                    value: crate::wide(&current),
                    factory: crate::wide(&default),
                    kind: d.kind,
                    choices: catalog_choices(d.key)
                        .iter()
                        .map(|(_, label)| crate::wide(label))
                        .collect(),
                    choice_ids: catalog_choices(d.key)
                        .iter()
                        .map(|(value, _)| value.to_string())
                        .collect(),
                }
            })
            .collect()
    };
    let lists = STATE.with(|s| s.borrow().formats.clone());
    for (i, def) in formats::DEFS.iter().enumerate() {
        let group = format!("Formats › {}", def.name);
        rows.push(CatalogRow{id:crate::wide(&format!("formats.category.{i}.extensions")),group:crate::wide(&group),name:crate::wide("Extensions"),help:crate::wide("File extensions used for media filtering. Changes do not alter Windows associations."),disabled:crate::wide(""),value:crate::wide(&lists[i]),factory:crate::wide(def.defaults),kind:3,choices:Vec::new(),choice_ids:Vec::new()});
        let status = formats::association_status(def.representative);
        rows.push(CatalogRow {
            id: crate::wide(&format!("formats.category.{i}.default")),
            group: crate::wide(&group),
            name: crate::wide(&format!("Windows default for .{}", def.representative)),
            help: crate::wide("Read-only Windows default application status."),
            disabled: crate::wide("Read-only"),
            value: crate::wide(&status),
            factory: crate::wide(""),
            kind: 3,
            choices: Vec::new(),
            choice_ids: Vec::new(),
        });
    }
    if formats == 0 {
        rows.push(CatalogRow { id: crate::wide("network.dvd.browse"), group: crate::wide("DVD"), name: crate::wide("Browse for DVD path"), help: crate::wide("Choose the default folder for opening a disc."), disabled: crate::wide(""), value: crate::wide(""), factory: crate::wide(""), kind: 5, choices: Vec::new(), choice_ids: Vec::new() });
        let saved = STATE.with(|s| s.borrow().endpoint.clone());
        let mut ids = vec![String::new()];
        let mut choices = vec![crate::wide("System default")];
        for (id, name) in crate::endpoints::list() {
            if !id.is_empty() && !ids.contains(&id) {
                ids.push(id);
                choices.push(crate::wide(&name));
            }
        }
        if !saved.is_empty() && !ids.contains(&saved) {
            ids.push(saved.clone());
            choices.push(crate::wide("Unavailable device"));
        }
        let current = ids.iter().position(|id| *id == saved).unwrap_or(0);
        rows.push(CatalogRow {
            id: crate::wide("av.audio_output"),
            group: crate::wide("Audio"),
            name: crate::wide("Audio output device"),
            help: crate::wide("Choose a WASAPI render endpoint or follow the system default."),
            disabled: crate::wide(""),
            value: crate::wide(&current.to_string()),
            factory: crate::wide("0"),
            kind: 2,
            choices,
            choice_ids: ids,
        });
        let (mouse_values, commands) = STATE.with(|s| {
            let s = s.borrow();
            (
                s.mouse.clone(),
                s.bindings
                    .iter()
                    .map(|b| (b.id, b.name.clone()))
                    .collect::<Vec<_>>(),
            )
        });
        let factory_mouse = mouse::defaults();
        for i in 0..mouse_values.len() {
            let (id, name, kind) = mouse::identity(i);
            let mut choices = Vec::new();
            let mut choice_ids = Vec::new();
            let (current, default) = if kind == 2 {
                choice_ids.push("0".to_string());
                choices.push(crate::wide("None"));
                for (command, label) in &commands {
                    if *command != 0 && !choice_ids.iter().any(|id| id == &command.to_string()) {
                        choice_ids.push(command.to_string());
                        choices.push(crate::wide(label));
                    }
                }
                for value in [mouse_values[i], factory_mouse[i]] {
                    let text = value.to_string();
                    if !choice_ids.contains(&text) {
                        choice_ids.push(text);
                        choices.push(crate::wide(&format!("Command {value}")));
                    }
                }
                (
                    choice_ids
                        .iter()
                        .position(|v| v == &mouse_values[i].to_string())
                        .unwrap_or(0)
                        .to_string(),
                    choice_ids
                        .iter()
                        .position(|v| v == &factory_mouse[i].to_string())
                        .unwrap_or(0)
                        .to_string(),
                )
            } else {
                (mouse_values[i].to_string(), factory_mouse[i].to_string())
            };
            rows.push(CatalogRow {
                id: crate::wide(&id),
                group: crate::wide("Mouse"),
                name: crate::wide(&name),
                help: crate::wide(if i == 6 {
                    "Hold speed: 2–4 times."
                } else if i == 7 {
                    "Hold delay: 300–500 ms."
                } else {
                    "Mouse action applied by the player."
                }),
                disabled: crate::wide(""),
                value: crate::wide(&current),
                factory: crate::wide(&default),
                kind,
                choices,
                choice_ids,
            });
        }
        let bindings = STATE.with(|s| {
            let s = s.borrow();
            s.bindings
                .iter()
                .filter(|b| b.id != fullscreen_id() && b.key != 0)
                .map(|b| (b.id, b.name.clone(), s.global.contains(&b.id)))
                .collect::<Vec<_>>()
        });
        for (id, name, enabled) in bindings {
            rows.push(CatalogRow {
                id: crate::wide(&format!("hotkey.global.{id}")),
                group: crate::wide("Media keys"),
                name: crate::wide(&format!("Global: {name}")),
                help: crate::wide(
                    "Register this shortcut globally when global shortcuts are enabled.",
                ),
                disabled: crate::wide(""),
                value: crate::wide(if enabled { "1" } else { "0" }),
                factory: crate::wide("0"),
                kind: 0,
                choices: Vec::new(),
                choice_ids: Vec::new(),
            });
        }
    }
    let count = rows.len() as i32;
    CATALOG.with(|c| *c.borrow_mut() = rows);
    CATALOG_EPOCH.with(|e| e.set(e.get().wrapping_add(1)));
    count
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_catalog_get(index: i32, info: *mut CatalogInfo) -> i32 {
    if info.is_null() {
        return 0;
    }
    CATALOG.with(|c| {
        let c = c.borrow();
        let Some(row) = usize::try_from(index).ok().and_then(|i| c.get(i)) else {
            return 0;
        };
        unsafe {
            *info = CatalogInfo {
                id: row.id.as_ptr(),
                group: row.group.as_ptr(),
                name: row.name.as_ptr(),
                help: row.help.as_ptr(),
                disabled: row.disabled.as_ptr(),
                value: row.value.as_ptr(),
                factory: row.factory.as_ptr(),
                kind: row.kind,
                count: row.choices.len() as i32,
            };
        }
        1
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_catalog_choice(i: i32, j: i32) -> *const u16 {
    CATALOG.with(|c| {
        let c = c.borrow();
        usize::try_from(i)
            .ok()
            .and_then(|i| c.get(i))
            .and_then(|r| usize::try_from(j).ok().and_then(|j| r.choices.get(j)))
            .map_or(std::ptr::null(), |s| s.as_ptr())
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_catalog_error() -> *const u16 {
    CATALOG_ERROR.with(|e| e.borrow().as_ptr())
}
fn dvd_dialog_kind(id: &str) -> i32 {
    unsafe { redux_settings_dialog_kind(id.as_ptr(), id.len()) }
}
fn catalog_has(id: &str) -> bool { CATALOG.with(|c| c.borrow().iter().any(|r| r.id == crate::wide(id))) }
pub(crate) fn dvd_source_folder(source: &str) -> Option<&str> {
    let n = unsafe { redux_settings_dvd_folder_len(source.as_ptr(), source.len()) };
    source.get(..usize::try_from(n).ok()?)
}
pub(crate) fn dvd_path() -> String { STATE.with(|s| s.borrow().dvd_path.clone()) }
pub(crate) fn set_dvd_path(value: &str) -> Result<(), String> {
    if unsafe { redux_settings_dvd_valid(value.as_ptr(), value.len()) } == 0 { return Err("Invalid DVD folder.".into()); }
    let old = STATE.with(|s| std::mem::replace(&mut s.borrow_mut().dvd_path, value.to_owned()));
    if old == value { return Ok(()); }
    if let Err(e) = save_profile() {
        STATE.with(|s| s.borrow_mut().dvd_path = old);
        return Err(e);
    }
    Ok(())
}
fn apply_dvd_dialog<F>(id: &str, owner: isize, picker: F) -> i32
where F: FnOnce(isize, &str) -> Result<Option<String>, String> {
    match unsafe { redux_settings_dialog_eligible(id.as_ptr(), id.len(), catalog_has(id) as i32, owner as i64) } {
        -1 => { set_catalog_error("This option is no longer available."); return 0; },
        1 => {},
        _ => { set_catalog_error("Open this option from the Settings window."); return 0; },
    }
    let epoch = CATALOG_EPOCH.with(Cell::get);
    let result = picker(owner, &dvd_path());
    if CATALOG_EPOCH.with(Cell::get) != epoch || !catalog_has(id) { set_catalog_error("This option is no longer available."); return 0; }
    match result {
        Ok(None) => { set_catalog_error(""); 1 },
        Ok(Some(value)) if value.is_empty() => { set_catalog_error("Could not read the selected path."); 0 },
        Ok(Some(value)) => match set_dvd_path(&value) { Ok(()) => { set_catalog_error(""); 1 }, Err(e) => { set_catalog_error(&e); 0 } },
        Err(e) => { set_catalog_error(&e); 0 },
    }
}
#[cfg(test)]
thread_local! { static DVD_TEST_PICKER: RefCell<Option<Result<Option<String>, String>>> = const { RefCell::new(None) }; }
fn pick_dvd(owner: isize, initial: &str) -> Result<Option<String>, String> {
    #[cfg(test)]
    if let Some(result) = DVD_TEST_PICKER.with(|p| p.borrow_mut().take()) { return result; }
    dialog::pick(owner, initial)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_catalog_is_dialog(id: *const u16) -> i32 {
    if id.is_null() { return 0; }
    let id = unsafe { crate::wide_string(id) };
    i32::from(catalog_has(&id) && dvd_dialog_kind(&id) != 0)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_catalog_dialog(id: *const u16, owner: isize) -> i32 {
    if id.is_null() { set_catalog_error("This option is no longer available."); return 0; }
    let id = unsafe { crate::wide_string(id) };
    apply_dvd_dialog(&id, owner, pick_dvd)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_catalog_set(id: *const u16, value: *const u16) -> i32 {
    let shift_key = if id.is_null() { None } else { match unsafe { crate::wide_string(id) }.as_str() {
        "av.audio_time_shift" => Some("bAudioTimeShift"),
        "av.audio_time_shift_ms" => Some("iAudioTimeShift"),
        _ => None,
    }};
    let shift_old = shift_key.and_then(|key|index_of(key)).map(|i|STATE.with(|s| {let s=s.borrow(); (i,s.values[i],s.present[i])}));
    let changed = unsafe { change_catalog(id, value) };
    if changed == 0 {
        return 0;
    }
    if changed == 2 {
        if shift_key.is_some() { crate::with_player(|p|p.apply_configured_audio_delay()); }
        return 1;
    }
    match save_profile() {
        Ok(()) => {
            if shift_key.is_some() { crate::with_player(|p|p.apply_configured_audio_delay()); }
            1
        },
        Err(e) => {
            if let Some((i,value,present))=shift_old { STATE.with(|s| {let mut s=s.borrow_mut();s.values[i]=value;s.present[i]=present;}); }
            set_catalog_error(&e);
            crate::set_error(&e);
            0
        }
    }
}
unsafe fn change_catalog(id: *const u16, value: *const u16) -> i32 {
    if id.is_null() || value.is_null() {
        return 0;
    }
    let id = unsafe { crate::wide_string(id) };
    let input = unsafe { crate::wide_string(value) };
    if catalog_has(&id) && dvd_dialog_kind(&id) != 0 { set_catalog_error("Open this option from the Settings window."); return 0; }
    if !CATALOG.with(|c| c.borrow().iter().any(|r| r.id == crate::wide(&id))) {
        set_catalog_error("This option is no longer available.");
        return 0;
    }
    if let Some(idx) = id
        .strip_prefix("formats.category.")
        .and_then(|s| s.strip_suffix(".extensions"))
        .and_then(|s| s.parse::<usize>().ok())
    {
        let Ok(value) = formats::normalize(&input) else {
            set_catalog_error("Invalid extension list.");
            return 0;
        };
        return STATE.with(|s| {
            let mut s = s.borrow_mut();
            if let Some(slot) = s.formats.get_mut(idx) {
                if !text_write_needed(slot, &value) {
                    return 2;
                }
                *slot = value;
                1
            } else {
                0
            }
        });
    }
    if id == "av.audio_output" {
        let choice = input.parse::<usize>().ok();
        let target = CATALOG.with(|c| {
            c.borrow()
                .iter()
                .find(|r| r.id == crate::wide(&id))
                .and_then(|r| choice.and_then(|i| r.choice_ids.get(i)))
                .cloned()
        });
        let Some(target) = target else {
            set_catalog_error("Invalid audio output device.");
            return 0;
        };
        let _discovery = DISCOVERY.lock().unwrap_or_else(|e| e.into_inner());
        if !valid_endpoint(&target) || !crate::endpoints::set(&target) {
            set_catalog_error("The selected audio output is unavailable.");
            return 0;
        }
        return STATE.with(|s| {
            let mut s = s.borrow_mut();
            if !text_write_needed(&s.endpoint, &target) {
                2
            } else {
                s.endpoint = target;
                1
            }
        });
    }
    if let Some(index) = mouse::index(&id) {
        let number = if index < 3 || index >= 8 {
            let choice = input.parse::<usize>().ok();
            CATALOG.with(|c| {
                c.borrow()
                    .iter()
                    .find(|r| r.id == crate::wide(&id))
                    .and_then(|r| choice.and_then(|i| r.choice_ids.get(i)))
                    .and_then(|s| s.parse::<i32>().ok())
            })
        } else {
            input.parse::<i32>().ok()
        };
        let Some(value) = number else {
            set_catalog_error("Invalid mouse action.");
            return 0;
        };
        let old = STATE.with(|s| s.borrow().mouse.get(index).copied());
        if !change_mouse(index, value) {
            set_catalog_error("Mouse action or hold setting is outside the supported range.");
            return 0;
        }
        return if old
            .is_some_and(|old| unsafe { redux_settings_compat_persist(1, old, value) == 0 })
        {
            2
        } else {
            1
        };
    }
    if let Some(command) = id
        .strip_prefix("hotkey.global.")
        .and_then(|v| v.parse::<i32>().ok())
    {
        let enabled = match input.as_str() {
            "1" => true,
            "0" => false,
            _ => {
                set_catalog_error("Choose on or off.");
                return 0;
            }
        };
        let old = STATE.with(|s| s.borrow().global.contains(&command));
        return match select_global_shortcut(command, enabled) {
            Ok(()) => {
                if unsafe { redux_settings_compat_persist(1, old as i32, enabled as i32) == 0 } {
                    2
                } else {
                    1
                }
            }
            Err(e) => {
                set_catalog_error(&e);
                0
            }
        };
    }
    let Some(d) = CATALOG_DEFS.iter().find(|d| d.id == id) else {
        set_catalog_error("This option is unavailable.");
        return 0;
    };
    if let Some(index) = sidecar_preferences::index(d.key) {
        let value = match sidecar_preferences::normalize(index, &input) {
            Ok(value) => value,
            Err(error) => {
                set_catalog_error(&error);
                return 0;
            }
        };
        return STATE.with(|s| {
            let mut s = s.borrow_mut();
            if !text_write_needed(&s.sidecar[index], &value) {
                2
            } else {
                s.sidecar[index] = value;
                1
            }
        });
    }
    if d.key == "strWinLircAddr" {
        if !valid_lirc_address(&input) {
            set_catalog_error("Enter a host and port.");
            return 0;
        }
        let changed = STATE.with(|s| {
            let mut s = s.borrow_mut();
            if !text_write_needed(&s.lirc_address, &input) {
                false
            } else {
                s.lirc_address = input;
                true
            }
        });
        if !changed {
            return 2;
        }
        if get("bWinLirc", 0) != 0 {
            mpc_winlirc_reconnect()
        }
        return 1;
    }
    if !effects_supported(d.key) {
        set_catalog_error("Encoded audio output is not integrated yet.");
        return 0;
    }
    let number = if d.kind == 2 {
        input
            .parse::<usize>()
            .ok()
            .and_then(|i| catalog_choices(d.key).get(i))
            .map(|(value, _)| *value)
    } else if d.kind == 4 {
        input
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && (-60.0..=20.0).contains(v))
            .map(|v| (v * 100.0).round() as i32)
    } else {
        input.parse::<i32>().ok()
    };
    let Some(value) = number else {
        set_catalog_error("Enter a valid number.");
        return 0;
    };
    let def = definition(d.key).unwrap();
    if !valid(def, value) {
        set_catalog_error("Value is outside the supported range.");
        return 0;
    }
    if let Some(kind) = media_kind(d.key) {
        if !media_enabled(d.key) {
            set_catalog_error(if kind == 3 {
                "Enable ReplayGain first."
            } else {
                "Enable automatic volume normalization first."
            });
            return 0;
        }
        let decision =
            unsafe { redux_settings_media_persist(kind, get(d.key, def.default), value) };
        if decision < 0 {
            set_catalog_error("Value is outside the supported range.");
            return 0;
        }
        if decision == 0 {
            return 2;
        }
    }
    if media_kind(d.key).is_none()
        && d.key != "bGlobalShortcuts"
        && !numeric_write_needed(d.key, value)
    {
        return 2;
    }
    if d.key == "bGlobalShortcuts" {
        let old = get(d.key, 0);
        set(d.key, value);
        if let Err(e) = hotkeys::refresh() {
            set(d.key, old);
            let _ = hotkeys::refresh();
            set_catalog_error(&e);
            return 0;
        }
    } else {
        set(d.key, value)
    }
    1
}
#[unsafe(no_mangle)]
pub extern "C" fn canopy_release_catalog() {
    CATALOG.with(|c| c.borrow_mut().clear());
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_export_settings(
    stage: *const u16,
    destination: *const u16,
    format: i32,
) -> i32 {
    if stage.is_null() || destination.is_null() {
        return 0;
    }
    if format != 0 && format != 2 {
        return -1;
    }
    let stage = PathBuf::from(unsafe { crate::wide_string(stage) });
    let destination = PathBuf::from(unsafe { crate::wide_string(destination) });
    let Some(profile) = path() else { return 0 };
    if stage == profile
        || destination == profile
        || (std::fs::canonicalize(&profile).ok().is_some_and(|p| {
            std::fs::canonicalize(&destination).ok() == Some(p.clone())
                || std::fs::canonicalize(&stage).ok() == Some(p)
        }))
    {
        return -2;
    }
    let content = STATE.with(|s| -> Result<String, String> {
        let s = s.borrow();
        let mut out = if format == 2 { String::from("# MPC-REDUX Blood settings backup\n[options]\n") } else { String::from("; MPC-REDUX Blood settings backup\n[options]\n") };
        for (k, v) in saved_values(&s) { storage_export(&mut out, 0, format, &[v], k, "")?; }
        out.push_str("\n[sidecar]\n");
        for (key, value) in ["audio_languages", "subtitle_languages", "audio_folders", "subtitle_folders"].iter().zip(&s.sidecar) {
            storage_export(&mut out, 1, format, &[], key, value)?;
        }
        out.push_str("\n[mouse]\n");
        storage_export(&mut out, 2, format, &s.mouse, "", "")?;
        out.push_str("\n[audio]\n");
        storage_export(&mut out, 3, format, &[], "", &s.endpoint)?;
        out.push_str("\n[formats]\n");
        for (i, exts) in s.formats.iter().enumerate() { storage_export(&mut out, 4, format, &[i as i32], "", exts)?; }
        out.push_str("\n[global_shortcuts]\n");
        for id in &s.global { storage_export(&mut out, 5, format, &[*id], "", "")?; }
        out.push_str("\n[winlirc]\n");
        storage_export(&mut out, 6, format, &[], "", &s.lirc_address)?;
        if format == 0 { out.push_str("\n[bindings]\n"); }
        for b in &s.bindings {
            let factory = if b.id == fullscreen_id() { 13 } else { b.factory };
            if unsafe { redux_settings_migration_binding_persist(b.key, factory, b.media, b.original_media, b.repeat, b.alias.len()) } != 0 {
                storage_export(&mut out, 7, format, &[b.id, b.key, b.media, b.repeat], "", &b.alias)?;
            }
        }
        Ok(out)
    });
    let content = match content {
        Ok(content) => content,
        Err(error) => { crate::set_error(&error); return 0; }
    };
    match std::fs::write(stage, content) {
        Ok(()) => 1,
        Err(e) => {
            crate::set_error(&format!("Could not export Blood settings: {e}"));
            0
        }
    }
}
#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "settings_audio_delay_tests.rs"]
mod audio_delay_tests;
#[cfg(test)]
#[path = "settings_dvd_tests.rs"]
mod dvd_tests;
