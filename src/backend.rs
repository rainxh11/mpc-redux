//! All FFI is confined to the owning MFC apartment. The handle is !Send and !Sync.
#[path = "catalog.rs"]
mod catalog;
#[path = "cues.rs"]
mod cues;
#[path = "playlist_delete.rs"]
mod playlist_delete;
#[path = "profile_export.rs"]
mod profile_export;
#[path = "subtitle_search.rs"]
mod subtitle_search;
pub use playlist_delete::Deletion;
#[cfg(feature = "native")]
pub(crate) use subtitle_search::SubtitleSearch;
#[path = "taskbar.rs"]
mod taskbar;
use crate::hotkeys;
pub use cues::{Cue, CueSession};
use gpui::{App, Window};
use mpc_preferences::{
    Appearance, Change, Chapter, InterfaceStyle, Page, Setting, Shortcut, Snapshot, Store, Theme,
    Track, TrackKind, Value, WinLircStatus,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{collections::HashMap, ffi::c_void, ptr};

#[derive(Clone, Copy, Default, Debug, PartialEq)]
#[repr(C)]
pub struct State {
    pub load: i32,
    pub play: i32,
    pub pos: i64,
    pub duration: i64,
    pub volume: i32,
    pub muted: i32,
    pub delay: i32,
    pub volume_step: i32,
    pub launch_fullscreen: i32,
    pub exit_focus: i32,
    pub exit_end: i32,
    pub ended: i32,
    pub show_bars: i32,
    pub control_bars: i32,
    pub caption_mode: i32,
    pub zero_hours: i32,
    pub remaining_time: i32,
    pub show_milliseconds: i32,
    pub resync_open: i32,
    pub playlist_id: u32,
    pub timeout: i32,
    pub title_style: i32,
    pub seek_style: i32,
    pub tooltip: i32,
    pub tooltip_position: i32,
    pub preview_size: i32,
    pub online_preview: i32,
    pub can_preview: i32,
    pub hide_cursor: i32,
    pub gpu_decoding: i32,
    pub playlist_font_percent: i32,
    pub toolbar_size: i32,
    pub logo_revision: u32,
    pub flybar_enabled: i32,
    pub flybar_pinned: i32,
    pub on_top: i32,
    pub audio_only: i32,
    pub dvd: i32,
    pub taskbar_enabled: i32,
    pub has_playlist: i32,
    pub can_skip: i32,
    pub dvd_menu: i32,
    pub can_repeat: i32,
    pub repeat_a_ms: i64,
    pub repeat_b_ms: i64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ClockOption {
    Remaining,
    Milliseconds,
}

impl State {
    pub fn can_go_to(&self) -> bool {
        // can_repeat identifies loaded file and DVD graphs, excluding capture.
        self.load == 2 && self.can_repeat != 0 && self.dvd_menu == 0
    }
    pub fn clock_checked(&self, option: ClockOption) -> bool {
        match option {
            ClockOption::Remaining => self.remaining_time != 0,
            ClockOption::Milliseconds => self.show_milliseconds != 0,
        }
    }
    pub fn precise_clock(&self) -> bool {
        self.show_milliseconds != 0 || self.resync_open != 0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct VideoFraming {
    pub size: u32,
    pub aspect: u32,
    pub keep_aspect: i32,
    pub compensate: i32,
    pub can_transform: i32,
    pub can_flip: i32,
    pub flipped: i32,
    pub rotation: i32,
}

impl VideoFraming {
    pub fn allows(self, id: u32) -> bool {
        match id {
            835..=842 | 844..=845 | 850..=855 | 861..=876 => true,
            880 => self.can_flip != 0,
            881 | 882 => self.can_transform != 0,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RendererControls {
    pub can_evr: i32,
    pub can_sync: i32,
    pub can_stats: i32,
    pub can_reset_stats: i32,
    pub stats_enabled: i32,
    pub tearing: i32,
    pub exclusive: i32,
    pub correction: i32,
    pub vsync: i32,
    pub internal: i32,
    pub stereo: i32,
    pub swapped: i32,
    pub stats: i32,
    pub offset_ms: f64,
}

impl RendererControls {
    pub fn allows(self, id: u32) -> bool {
        match id {
            1040 => self.can_reset_stats != 0,
            1041 | 1075 => self.can_evr != 0 || self.can_sync != 0,
            1042 => self.can_stats != 0,
            1046 | 1053 | 1066 | 1067 => self.can_evr != 0,
            1070 | 1071 => self.can_sync != 0,
            1110..=1115 | 1120 => true,
            _ => false,
        }
    }

    pub fn checked(self, id: u32) -> bool {
        self.allows(id)
            && match id {
                1041 => self.tearing != 0,
                1042 => self.stats_enabled != 0,
                1046 => self.exclusive != 0,
                1053 => self.correction != 0,
                1066 => self.vsync != 0,
                1067 => self.internal != 0,
                1110..=1115 => self.stereo == id as i32,
                1120 => self.swapped != 0,
                _ => false,
            }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SubtitleLoad {
    Failed,
    Selected,
    Stale,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AudioLoad {
    Failed,
    Selected,
    AlreadyAttached,
    NotSelected,
    Stale,
}

impl From<u8> for AudioLoad {
    fn from(value: u8) -> Self {
        // mpc_audio_load in native/bridge.h. Never assume an FFI byte is a
        // valid Rust discriminant, even when the native call was interrupted.
        match value {
            1 => Self::Selected,
            2 => Self::AlreadyAttached,
            3 => Self::NotSelected,
            4 => Self::Stale,
            _ => Self::Failed,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct TrackControls {
    pub can_load_audio: i32,
    pub can_audio: i32,
    pub audio_delay: i32,
    pub audio_shift: i32,
    pub auto_volume: i32,
    pub subtitle_delay: i32,
    pub subtitle_step: i32,
    pub can_delay: i32,
    pub can_reload: i32,
    pub can_style: i32,
    pub enabled: i32,
    pub default_style: i32,
    pub forced_only: i32,
    pub stereo: i32,
    pub can_position: i32,
    pub can_resize: i32,
    pub can_load_subtitle: i32,
    pub direct_vobsub: i32,
    pub gain: f64,
    pub center: f64,
}

impl TrackControls {
    pub fn allows(self, id: u32) -> bool {
        match id {
            905 | 906 | 994 | 995 | 1150 | 1151 => self.can_audio != 0,
            970..=973 => self.can_audio != 0 && self.auto_volume == 0,
            1100..=1104 => self.can_position != 0,
            1107 | 1108 => self.can_resize != 0,
            1171 | 1175..=1179 => true,
            1173 => self.can_reload != 0,
            24000 | 24001 => self.can_delay != 0,
            _ => false,
        }
    }
}

type PlaylistRows = (Vec<(u32, String, String, bool)>, HashMap<u32, String>);

struct TrackRows {
    kind: TrackKind,
    rows: Vec<Track>,
}

impl TrackRows {
    fn new(kind: TrackKind) -> Self {
        Self {
            kind,
            rows: Vec::new(),
        }
    }

    unsafe extern "C" fn visit(
        ctx: *mut c_void,
        id: i32,
        name: *const u16,
        selected: i32,
        external: i32,
        path: *const u16,
    ) {
        // SAFETY: the caller passes a live TrackRows for the collection.
        // Both native strings are borrowed only for the duration of this visit.
        let (this, name, path) = unsafe { (&mut *ctx.cast::<Self>(), label(name), label(path)) };
        let name = if name.trim().is_empty() {
            let kind = match this.kind {
                TrackKind::Audio => "Audio",
                TrackKind::Subtitle => "Subtitle",
            };
            format!("{kind} {}", id.saturating_add(1))
        } else {
            name
        };
        let label = match this.kind {
            TrackKind::Audio => name,
            TrackKind::Subtitle => {
                let source = if external != 0 {
                    "External"
                } else {
                    "Embedded"
                };
                format!("{source}  ·  {name}")
            }
        };
        this.rows.push(Track {
            kind: this.kind,
            id,
            label,
            selected: selected != 0,
            path: (external != 0 && !path.is_empty()).then(|| path.into()),
        });
    }

    fn finish(mut self, complete: bool) -> Vec<Track> {
        if !complete {
            self.rows.clear();
        }
        if self.kind == TrackKind::Audio {
            return self.rows;
        }
        // Native stream names are often just a language. Qualify repeated
        // names within each group, keeping the actual selector ordinal.
        let mut names = HashMap::new();
        for row in &self.rows {
            *names.entry(row.label.trim().to_lowercase()).or_insert(0) += 1;
        }
        for row in &mut self.rows {
            if names[&row.label.trim().to_lowercase()] > 1
                && let Some((source, name)) = row.label.split_once("  ·  ")
            {
                row.label = format!("{source}  ·  Track {} · {name}", row.id.saturating_add(1));
            }
        }
        let off = !self.rows.iter().any(|row| row.selected);
        self.rows.push(Track {
            kind: TrackKind::Subtitle,
            id: -1,
            label: "Off".into(),
            selected: off,
            path: None,
        });
        self.rows
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlaylistOptions {
    pub tab_id: u32,
    pub flags: u32,
    pub sort: u32,
    pub valid: bool,
}

impl PlaylistOptions {
    // Native Explorer marks a child with ">" and stores the *current*
    // directory with "<" for its parent entry. Neither marker is a path.
    pub fn path(path: String, directory: bool) -> Option<String> {
        if path.is_empty() || path.starts_with("http://127.0.0.1:") {
            return None;
        }
        if !directory {
            return Some(path);
        }
        if let Some(current) = path.strip_suffix('<') {
            let parent = std::path::Path::new(current).parent()?;
            return (!parent.as_os_str().is_empty()).then(|| parent.to_string_lossy().into_owned());
        }
        if path.ends_with(':') {
            return Some(format!("{path}\\"));
        }
        Some(path.trim_end_matches('>').to_owned())
    }

    pub fn explorer(self) -> bool {
        self.flags & 1 != 0
    }
    pub fn allows(self, action: u32) -> bool {
        self.valid
            && match action {
                1 | 6 | 9 | 14 | 15 | 17..=19 => true,
                2..=4 | 10 => self.explorer(),
                5 | 7 | 8 | 11..=13 | 16 | 20 | 21 => !self.explorer(),
                _ => false,
            }
    }
    pub fn checked(self, action: u32) -> bool {
        self.allows(action)
            && match action {
                1..=4 => self.explorer() && self.sort == action,
                6 => self.explorer() && self.flags & 4 != 0,
                9 => self.flags & 2 != 0,
                14..=19 => self.flags & (1 << (action - 11)) != 0,
                _ => false,
            }
    }
}

#[derive(Default)]
pub struct PlaybackMenu {
    pub rate: f64,
    pub repeat_forever: bool,
    pub commands: Vec<u32>,
    pub videos: Vec<(u32, String, bool)>,
    pub single_video: Option<String>,
}

impl PlaybackMenu {
    unsafe extern "C" fn visit(ctx: *mut c_void, id: u32, name: *const u16, selected: i32) {
        // SAFETY: The frame calls us synchronously on the owning thread.
        // Copy the optional name before the provider releases its string.
        unsafe {
            (*ctx.cast::<Self>()).add(id, (!name.is_null()).then(|| label(name)), selected != 0);
        }
    }

    fn add(&mut self, id: u32, name: Option<String>, selected: bool) {
        if let Some(mut name) = name {
            if name.trim().is_empty() {
                name = format!("Video {}", self.videos.len() + 1);
            }
            self.videos.push((id, name, selected));
        } else {
            self.commands.push(id);
            if id == 967 {
                self.repeat_forever = selected;
            }
        }
    }

    pub fn allows(&self, id: u32) -> bool {
        self.commands.contains(&id) || self.videos.iter().any(|row| row.0 == id)
    }

    fn finish(mut self, rate: f64) -> Self {
        self.rate = rate;
        if self.videos.len() == 1 {
            self.single_video = self.videos.pop().map(|row| row.1);
        }
        self
    }
}

#[cfg(test)]
mod playback_bridge_tests {
    use super::{PlaybackMenu, RendererControls, TrackControls, VideoFraming, ptr};

    #[test]
    fn goto_follows_the_graph_domain_even_without_duration_or_taskbar_buttons() {
        let mut state = super::State {
            load: 2,
            can_repeat: 1,
            ..Default::default()
        };
        assert!(state.can_go_to());
        state.dvd = 1;
        assert!(state.can_go_to());
        state.dvd_menu = 1;
        state.duration = 120_000;
        assert!(!state.can_go_to());
        state.dvd_menu = 0;
        state.dvd = 0;
        state.can_repeat = 0;
        assert!(!state.can_go_to());
    }

    #[test]
    fn audio_snapshot_keeps_long_identity_and_drops_failed_enumerations() {
        use super::{TrackKind, TrackRows, wide};
        let origin = format!(r"D:\Dubs\{}\音声.wav", "nested\\".repeat(600));
        for complete in [true, false] {
            let mut audio = TrackRows::new(TrackKind::Audio);
            let ctx = ptr::from_mut(&mut audio).cast();
            unsafe {
                TrackRows::visit(ctx, 0, ptr::null(), 0, 0, ptr::null());
                TrackRows::visit(
                    ctx,
                    1,
                    wide("音声.wav").as_ptr(),
                    1,
                    1,
                    wide(&origin).as_ptr(),
                );
            }
            let rows = audio.finish(complete);
            if !complete {
                assert!(rows.is_empty());
                continue;
            }
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0].label, "Audio 1");
            assert!(!rows[0].selected && rows[0].path.is_none());
            assert_eq!(rows[1].kind, TrackKind::Audio);
            assert_eq!(rows[1].id, 1);
            assert_eq!(rows[1].label, "音声.wav");
            assert!(rows[1].selected);
            assert_eq!(rows[1].path.as_deref(), Some(std::path::Path::new(&origin)));
        }
    }

    #[test]
    fn subtitle_snapshot_copies_every_ordinal_and_keeps_the_selected_source() {
        use super::{TrackKind, TrackRows, wide};
        let mut rows = TrackRows::new(super::TrackKind::Subtitle);
        let context = ptr::from_mut(&mut rows).cast();
        for (id, label, selected, external) in
            [(0, "日本語", 0, 1), (1, "日本語", 1, 0), (2, "", 0, 0)]
        {
            let name = wide(label);
            unsafe {
                TrackRows::visit(context, id, name.as_ptr(), selected, external, ptr::null());
            }
        }
        let rows = rows.finish(true);
        assert!(rows.iter().all(|r| r.kind == TrackKind::Subtitle));
        assert_eq!(
            rows.iter()
                .map(|r| (r.id, r.label.as_str(), r.selected))
                .collect::<Vec<_>>(),
            [
                (0, "External  ·  日本語", false),
                (1, "Embedded  ·  日本語", true),
                (2, "Embedded  ·  Subtitle 3", false),
                (-1, "Off", false)
            ]
        );
    }

    #[test]
    fn duplicate_track_names_keep_native_ordinals_and_private_file_origins() {
        use super::{TrackRows, wide};
        let mut rows = TrackRows::new(super::TrackKind::Subtitle);
        for (id, origin) in [
            (0, ""),
            (1, ""),
            (2, "one/subtitle.srt"),
            (3, "two/subtitle.srt"),
        ] {
            let name = wide(if id == 1 { "english" } else { "English" });
            let path = wide(origin);
            unsafe {
                TrackRows::visit(
                    ptr::from_mut(&mut rows).cast(),
                    id,
                    name.as_ptr(),
                    i32::from(id == 3),
                    i32::from(!origin.is_empty()),
                    path.as_ptr(),
                );
            }
        }
        let tracks = rows.finish(true);
        assert_eq!(tracks[0].label, "Embedded  ·  Track 1 · English");
        assert_eq!(tracks[1].label, "Embedded  ·  Track 2 · english");
        assert_eq!(tracks[2].label, "External  ·  Track 3 · English");
        assert_eq!(tracks[3].label, "External  ·  Track 4 · English");
        assert_eq!(
            tracks[2].path.as_deref(),
            Some(std::path::Path::new("one/subtitle.srt"))
        );
        assert_eq!(
            tracks[3].path.as_deref(),
            Some(std::path::Path::new("two/subtitle.srt"))
        );
        assert!(tracks[3].selected && !tracks[4].selected);
        assert!(tracks[0].path.is_none() && tracks[4].path.is_none());
    }

    #[test]
    fn hidden_and_incomplete_subtitle_lists_do_not_claim_an_active_track() {
        use super::TrackRows;
        for complete in [false, true] {
            let mut rows = TrackRows::new(super::TrackKind::Subtitle);
            unsafe {
                TrackRows::visit(
                    ptr::from_mut(&mut rows).cast(),
                    0,
                    ptr::null(),
                    i32::from(!complete),
                    0,
                    ptr::null(),
                );
            }
            let rows = rows.finish(complete);
            assert_eq!(rows.len(), if complete { 2 } else { 1 });
            assert_eq!(
                rows.iter()
                    .filter(|r| r.selected)
                    .map(|r| r.id)
                    .collect::<Vec<_>>(),
                [-1]
            );
        }
    }

    #[test]
    fn explorer_markers_and_internal_stream_urls_are_not_copyable_paths() {
        use super::PlaylistOptions;
        let path = |value: &str| PlaylistOptions::path(value.to_owned(), true);
        assert_eq!(path("D:").as_deref(), Some(r"D:\"));
        assert_eq!(path(r"D:\Media\TV>").as_deref(), Some(r"D:\Media\TV"));
        assert_eq!(path(r"D:\Media\TV<").as_deref(), Some(r"D:\Media"));
        assert_eq!(path("D:<"), None);
        assert!(PlaylistOptions::path("http://127.0.0.1:8000/file".into(), false).is_none());
    }

    #[test]
    fn renderer_commands_follow_the_current_presenter() {
        assert_eq!(std::mem::size_of::<RendererControls>(), 64);
        assert_eq!(std::mem::offset_of!(RendererControls, offset_ms), 56);
        let mut controls = RendererControls {
            can_stats: 1,
            stats_enabled: 1,
            stats: -1,
            vsync: 1,
            stereo: 1114,
            ..Default::default()
        };
        assert!(controls.checked(1042));
        assert!(!controls.checked(1066));
        assert!(!controls.allows(1075));
        assert_eq!(
            (1110..=1120)
                .filter(|id| controls.checked(*id))
                .collect::<Vec<_>>(),
            [1114]
        );
        controls.can_sync = 1;
        assert!(
            [1041, 1070, 1071, 1075]
                .into_iter()
                .all(|id| controls.allows(id))
        );
        assert!(!controls.allows(1053));
        controls.can_sync = 0;
        controls.can_evr = 1;
        assert!(controls.checked(1066));
        assert!(
            [1041, 1046, 1053, 1067, 1075]
                .into_iter()
                .all(|id| controls.allows(id))
        );
        assert!(!controls.allows(1070) && !controls.allows(1116));
    }

    #[test]
    fn track_adjustments_follow_the_graph_and_automatic_volume_setting() {
        let mut controls = TrackControls::default();
        assert_eq!(std::mem::size_of::<TrackControls>(), 88);
        for id in [905, 906, 994, 995, 970, 1150, 1173, 1100, 1107, 24000] {
            assert!(!controls.allows(id));
        }
        controls.can_audio = 1;
        controls.can_delay = 1;
        controls.can_position = 1;
        assert!((970..=973).all(|id| controls.allows(id)));
        assert!(controls.allows(24001) && controls.allows(1104));
        assert!(!controls.allows(1108));
        controls.auto_volume = 1;
        assert!((970..=973).all(|id| !controls.allows(id)));
        assert!(controls.allows(994) && controls.allows(1151));
        assert!(!controls.allows(1035) && !controls.allows(1172));
    }

    #[test]
    fn framing_respects_renderer_capabilities_and_the_six_native_ratio_entries() {
        let mut frame = VideoFraming::default();
        assert!((850..=855).all(|id| frame.allows(id)));
        assert!((856..=858).all(|id| !frame.allows(id)));
        assert!((861..=876).all(|id| frame.allows(id)));
        assert!((880..=882).all(|id| !frame.allows(id)));
        frame.can_transform = 1;
        assert!(!frame.allows(880) && frame.allows(881) && frame.allows(882));
        frame.can_flip = 1;
        assert!(frame.allows(880));
        assert!(!frame.allows(889));
    }

    #[test]
    fn preserves_native_ordinals_and_copies_temporary_stream_labels() {
        let mut menu = PlaybackMenu::default();
        let ctx = ptr::from_mut(&mut menu).cast();
        let label: Vec<u16> = "日本語".encode_utf16().chain([0]).collect();
        unsafe {
            PlaybackMenu::visit(ctx, 967, ptr::null(), 1);
            PlaybackMenu::visit(ctx, 2400, [0].as_ptr(), 0);
            PlaybackMenu::visit(ctx, 2401, label.as_ptr(), 1);
        }
        drop(label);
        let menu = menu.finish(1.2);
        assert_eq!(menu.rate, 1.2);
        assert!(menu.repeat_forever && menu.allows(967));
        assert_eq!(
            menu.videos,
            [
                (2400, "Video 1".into(), false),
                (2401, "日本語".into(), true)
            ]
        );
        assert!(menu.allows(2401));
        assert!(!menu.allows(2402) && !menu.allows(890));
    }

    #[test]
    fn hides_and_disallows_a_single_video_choice() {
        let mut menu = PlaybackMenu::default();
        menu.add(889, None, false);
        menu.add(2400, Some("Camera".into()), true);
        let menu = menu.finish(1.0);
        assert!(menu.videos.is_empty() && !menu.allows(2400));
        assert!(menu.allows(889));
    }
}

#[derive(Default)]
#[repr(C)]
struct OptionInfo {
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
unsafe extern "C" {
    fn mpc_frame_hwnd() -> *mut c_void;
    fn mpc_files(paths: *const *const u16, count: usize, append: i32, start: i64) -> i32;
    fn mpc_playlist_options(tab_id: *mut u32, flags: *mut u32, sort: *mut u32) -> i32;
    fn mpc_playlist_edit(tab_id: u32, action: u32, item_id: u32) -> i32;
    fn mpc_playlist_rename(tab_id: u32, item_id: u32, label: *const u16) -> i32;
    fn mpc_playlist_remove(tab_id: u32, ids: *const u32, count: u32) -> i32;
    fn mpc_playlist_copy(tab_id: u32, ids: *const u32, count: u32) -> i32;
    fn mpc_playlist_paste(tab_id: u32) -> i32;
    fn mpc_playlist_reveal(tab_id: u32, item_id: u32) -> i32;
    fn mpc_playlist(
        context: *mut c_void,
        visitor: unsafe extern "C" fn(*mut c_void, u32, *const u16, *const u16, i32, *const u16),
    );
    fn mpc_play_item(id: u32) -> i32;
    fn mpc_after_playback_checked(id: u32) -> i32;
    fn mpc_item_path(id: u32, b: *mut u16, n: usize) -> i32;
    fn mpc_get_path(b: *mut u16, n: usize) -> i32;
    fn mpc_open(path: *const u16) -> i32;
    fn mpc_reset_bindings(ids: *const i32, count: usize) -> i32;
    fn mpc_mouse(action: i32, flags: i32) -> i32;
    fn mpc_begin_move(x: i32, y: i32, right: i32);
    fn mpc_dvd_pointer(hwnd: *mut c_void, x: i32, y: i32, activate: i32) -> i32;
    fn mpc_dvd_commands() -> u32;
    fn mpc_hold(start: i32, flags: i32) -> i32;
    fn mpc_toggle_playback() -> i32;
    fn mpc_command(id: u32) -> i32;
    fn mpc_get_video_framing(framing: *mut VideoFraming) -> i32;
    fn mpc_get_renderer_controls(controls: *mut RendererControls) -> i32;
    fn mpc_get_track_controls(controls: *mut TrackControls) -> i32;
    fn mpc_load_audio(playlist_id: u32, paths: *const *const u16, count: usize, results: *mut u8);
    fn mpc_playback_menu(
        context: *mut c_void,
        visitor: unsafe extern "C" fn(*mut c_void, u32, *const u16, i32),
    ) -> f64;
    fn mpc_set_playback_rate(ticks: i32) -> i32;
    fn mpc_get_snapshot(s: *mut State) -> i32;
    fn mpc_toggle_flybar_pin();
    fn mpc_toggle_clock(milliseconds: i32) -> i32;
    fn mpc_logo(
        path: *const u16,
        bgra: *mut u8,
        capacity: usize,
        width: *mut u32,
        height: *mut u32,
    ) -> i32;
    fn mpc_get_error(b: *mut u16, n: usize) -> i32;
    fn mpc_goto_info(position: *mut i64, duration: *mut i64, fps: *mut f64) -> i32;
    fn mpc_goto_seek(ticks: i64, by_frame: i32) -> i32;
    fn mpc_seek(ms: i64) -> i32;
    fn mpc_set_volume(v: i32) -> i32;
    fn mpc_set_mute(v: i32) -> i32;
    fn mpc_volume_wheel(fallback: i32);
    fn mpc_set_subtitle_delay(v: i32) -> i32;
    fn mpc_subtitle_sample(out: *mut u8, bytes: usize) -> i32;
    fn mpc_seek_defaults(previews: *mut i32, markers: *mut i32);
    fn mpc_interface_style(out: *mut InterfaceStyle);
    fn mpc_seek_options(previews: i32, markers: i32);
    fn mpc_toggle_preview() -> i32;
    fn mpc_end_preview();
    fn mpc_preview_seek(ms: i64) -> i32;
    fn mpc_preview_frame(out: *mut u8, size: usize) -> i32;
    fn mpc_load_subtitle(
        playlist_id: u32,
        path: *const u16,
        original: *const u16,
        video: *const u16,
    ) -> i32;
    fn mpc_subtitle_off() -> i32;
    fn mpc_select_subtitle_track(i: i32) -> i32;
    fn mpc_select_audio_track(i: i32) -> i32;
    fn mpc_subtitle_tracks(
        context: *mut c_void,
        visit: unsafe extern "C" fn(*mut c_void, i32, *const u16, i32, i32, *const u16),
    ) -> i32;
    fn mpc_audio_tracks(
        context: *mut c_void,
        visit: unsafe extern "C" fn(*mut c_void, i32, *const u16, i32, i32, *const u16),
    ) -> i32;
    fn mpc_chapter_count() -> i32;
    fn mpc_chapter(i: i32, ms: *mut i64, b: *mut u16, n: usize) -> i32;
    fn mpc_information(stats: i32, i: i32, out: *mut u16, size: usize) -> i32;
    fn mpc_zoom_window(hwnd: *mut c_void, id: i32);
    fn mpc_hide_cursor(hwnd: *mut c_void);
    fn canopy_release_catalog();
    fn mpc_attach(hwnd: *mut c_void) -> i32;
    fn mpc_prepare_fullscreen(match_rate: i32);
    fn mpc_audio_height(client_dip: i32) -> i32;
    fn mpc_align(hwnd: *mut c_void, visible: i32, fullscreen: i32);
    fn mpc_minimize_window(hwnd: *mut c_void);
    fn mpc_restore_player(hwnd: *mut c_void);
    fn mpc_present_tray(hwnd: *mut c_void, rows: i32) -> i32;
    fn mpc_bar(style: i32, out: *mut u16, size: usize) -> i32;
    fn mpc_editing(active: i32, playlist: i32, explorer: i32, multiple: i32);
    fn mpc_menu_keys(active: i32);
    fn mpc_take_drop(ctx: *mut c_void, visit: unsafe extern "C" fn(*mut c_void, *const u16, usize));
    fn mpc_next_command() -> i32;
    fn mpc_winlirc_status() -> i32;
    fn mpc_winlirc_reconnect();
    fn mpc_key(i: i32, key: *mut i32, original: *mut i32, name: *mut u16, n: usize) -> i32;
    fn mpc_key_command(key: i32, mods: i32) -> i32;
    fn mpc_character_command(unit: i32, mods: i32) -> i32;
    fn mpc_bind(id: i32, key: i32, clear: *const i32, count: usize) -> i32;
    fn mpc_media_key(i: i32, value: *mut i32, label: *mut *const u16) -> i32;
    fn mpc_remote(
        i: i32,
        media: *mut i32,
        original: *mut i32,
        repeat: *mut i32,
        alias: *mut u16,
        n: usize,
    ) -> i32;
    fn mpc_set_remote(id: i32, field: i32, value: i32, alias: *const u16) -> i32;
    fn mpc_reset_subtitle_style() -> i32;
    fn mpc_set_subtitle_opacity(opacity: u8) -> i32;
    fn mpc_option_count() -> i32;
    fn mpc_option_get(i: i32, info: *mut OptionInfo) -> i32;
    fn mpc_option_choice(i: i32, j: i32, value: *mut i32, label: *mut *const u16) -> i32;
    fn mpc_option_text(i: i32, factory: i32, b: *mut u16, n: usize) -> i32;
    fn mpc_option_set_text(i: i32, value: *const u16) -> i32;
    fn mpc_option_set(i: i32, v: i32) -> i32;
}

pub struct Backend(
    *mut c_void,
    std::cell::RefCell<crate::settings::Downloads>,
    std::path::PathBuf,
    std::cell::RefCell<taskbar::Taskbar>,
);

fn text(f: impl FnOnce(*mut u16, usize) -> i32) -> String {
    let mut buffer = vec![0; 4096];
    f(buffer.as_mut_ptr(), buffer.len());
    String::from_utf16_lossy(&buffer[..buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len())])
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub(crate) unsafe fn label(s: *const u16) -> String {
    if s.is_null() {
        return String::new();
    }
    // SAFETY: callers supply a valid NUL-terminated string for this call.
    unsafe {
        let mut n = 0;
        while *s.add(n) != 0 {
            n += 1
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(s, n))
    }
}
fn checked(ok: i32) -> Result<(), String> {
    (ok != 0)
        .then_some(())
        .ok_or_else(|| "MPC-BE could not apply this change.".to_string())
}

impl Backend {
    /// MPC-BE has already resolved the saved position and /monitor switch
    /// before GPUI creates its first window. Use the same Windows HMONITOR.
    pub fn startup_display(cx: &App) -> Option<gpui::DisplayId> {
        use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
        let frame = unsafe { mpc_frame_hwnd() };
        if frame.is_null() {
            return None;
        }
        let monitor = unsafe { MonitorFromWindow(frame, MONITOR_DEFAULTTONEAREST) };
        cx.find_display(gpui::DisplayId::new(monitor as u64))
            .map(|display| display.id())
    }

    pub fn toggle_flybar_pin(&self) {
        unsafe { mpc_toggle_flybar_pin() }
    }
    pub fn toggle_clock(&self, option: ClockOption) -> i32 {
        unsafe { mpc_toggle_clock((option == ClockOption::Milliseconds).into()) }
    }
    pub fn player_logo(&self) -> Option<std::sync::Arc<gpui::RenderImage>> {
        Self::logo(None)
    }
    pub fn logo_preview(path: &str) -> Option<std::sync::Arc<gpui::RenderImage>> {
        Self::logo(Some(path))
    }
    fn logo(path: Option<&str>) -> Option<std::sync::Arc<gpui::RenderImage>> {
        let path = path.map(wide);
        let mut pixels = vec![0; 512 * 512 * 4];
        let (mut width, mut height) = (0, 0);
        // SAFETY: the path and output buffers stay live for this synchronous STA call.
        let ok = unsafe {
            mpc_logo(
                path.as_ref().map_or(ptr::null(), |path| path.as_ptr()),
                pixels.as_mut_ptr(),
                pixels.len(),
                &mut width,
                &mut height,
            )
        };
        if ok == 0 || !(1..=512).contains(&width) || !(1..=512).contains(&height) {
            return None;
        }
        pixels.truncate((width * height * 4) as usize);
        let frame = image::Frame::new(image::RgbaImage::from_raw(width, height, pixels)?);
        Some(std::sync::Arc::new(gpui::RenderImage::new(vec![frame])))
    }
    pub fn preferences(
        &self,
        snapshot: Snapshot,
        handler: impl FnMut(Change, &mut App) -> Result<(), String> + 'static,
    ) -> Store {
        let path = mpc_preferences::config::config_path()
            .unwrap_or_else(|| mpc_preferences::config::legacy_path("appearance.json"));
        let defaults = Appearance::default();
        let mut previews = i32::from(defaults.seek_previews);
        let mut markers = i32::from(defaults.chapter_markers);
        unsafe { mpc_seek_defaults(&mut previews, &mut markers) };
        let store = Store::from_profile(path, snapshot, previews != 0, markers != 0, handler);
        self.seek_options(store.appearance());
        store.with_winlirc(Self::winlirc_status, Self::reconnect_winlirc)
    }
    fn winlirc_status() -> WinLircStatus {
        // SAFETY: Settings and the native socket both live on the player's STA.
        match unsafe { mpc_winlirc_status() } {
            -1 => WinLircStatus::Off,
            1 => WinLircStatus::Connected,
            2 => WinLircStatus::Connecting,
            _ => WinLircStatus::Disconnected,
        }
    }
    fn reconnect_winlirc() -> Result<(), String> {
        // SAFETY: this synchronous Settings action runs on the same STA.
        unsafe { mpc_winlirc_reconnect() };
        match Self::winlirc_status() {
            WinLircStatus::Off => Err("Enable WinLIRC to connect.".into()),
            WinLircStatus::Disconnected => {
                Err("Could not connect to WinLIRC. Check the server address and port.".into())
            }
            _ => Ok(()),
        }
    }
    pub fn seek_options(&self, appearance: &Appearance) {
        unsafe {
            mpc_seek_options(
                appearance.seek_previews.into(),
                appearance.chapter_markers.into(),
            )
        }
    }
    pub fn toggle_preview(&self) -> bool {
        unsafe { mpc_toggle_preview() != 0 }
    }
    pub fn end_preview(&self) {
        unsafe { mpc_end_preview() }
    }
    pub fn request_preview(&self, ms: u64) -> bool {
        unsafe { mpc_preview_seek(ms as i64) != 0 }
    }
    pub fn subtitle_sample() -> Option<std::sync::Arc<gpui::RenderImage>> {
        let mut pixels = vec![0; 800 * 450 * 4];
        // SAFETY: Synchronous STA call with the exact size of the BGRA target.
        if unsafe { mpc_subtitle_sample(pixels.as_mut_ptr(), pixels.len()) } == 0 {
            return None;
        }
        let frame = image::Frame::new(image::RgbaImage::from_raw(800, 450, pixels)?);
        Some(std::sync::Arc::new(gpui::RenderImage::new(vec![frame])))
    }
    pub fn preview_frame(&self) -> Option<std::sync::Arc<gpui::RenderImage>> {
        // GPUI accepts premultiplied BGRA, including the transparent letterbox.
        let mut pixels = vec![0; 320 * 180 * 4];
        if unsafe { mpc_preview_frame(pixels.as_mut_ptr(), pixels.len()) } == 0 {
            return None;
        }
        let frame = image::Frame::new(image::RgbaImage::from_raw(320, 180, pixels)?);
        Some(std::sync::Arc::new(gpui::RenderImage::new(vec![frame])))
    }
    pub fn new(window: &gpui::Window) -> anyhow::Result<Self> {
        let RawWindowHandle::Win32(h) = HasWindowHandle::window_handle(window)
            .map_err(|e| anyhow::anyhow!("Window handle unavailable {e:?}"))?
            .as_raw()
        else {
            anyhow::bail!("Windows player required")
        };
        let hwnd = h.hwnd.get() as *mut c_void;
        // SAFETY: the GPUI window and native frame are live on this thread.
        anyhow::ensure!(
            unsafe { mpc_attach(hwnd) } != 0,
            "Cannot attach keyboard input"
        );
        Ok(Self::from_window(hwnd))
    }
    fn from_window(hwnd: *mut c_void) -> Self {
        let path = mpc_preferences::config::config_path()
            .unwrap_or_else(|| mpc_preferences::config::legacy_path("downloads.json"));
        Self(
            hwnd,
            crate::settings::Downloads::load(&path).into(),
            path,
            Default::default(),
        )
    }
    // The native frame and profile already exist at CMPlayerCApp::Run.
    // Read the same expanded snapshot as Settings without a GPUI window.
    pub fn report_only() -> i32 {
        let frame = unsafe { mpc_frame_hwnd() };
        if frame.is_null() {
            return 1;
        }
        let backend = Self::from_window(frame);
        if let Some(path) = std::env::var_os("MPC_REDUX_SUBTITLE_SEARCH_REPORT")
            && backend
                .subtitle_search()
                .report(std::path::Path::new(&path))
                .is_err()
        {
            return 1;
        }
        if let Some(path) = std::env::var_os("MPC_REDUX_WINLIRC_REPORT")
            && backend.winlirc_report(std::path::Path::new(&path)).is_err()
        {
            return 1;
        }
        if let Some(path) = std::env::var_os("MPC_REDUX_SHORTCUT_REPORT")
            && backend
                .shortcut_report(std::path::Path::new(&path))
                .is_err()
        {
            return 1;
        }
        if let Some(path) = std::env::var_os("MPC_REDUX_AUDIO_REPORT")
            && backend.audio_report(std::path::Path::new(&path)).is_err()
        {
            return 1;
        }
        if let Some(path) = std::env::var_os("MPC_REDUX_EXPORT_REPORT") {
            let path = std::path::PathBuf::from(path);
            if Self::isolated_profile(&path).is_err()
                || path.file_name() != Some(std::ffi::OsStr::new("backup.ini"))
                || backend
                    .change(Change::ExportSettings(path.with_extension("reg")))
                    .is_ok()
                || backend.change(Change::ExportSettings(path)).is_err()
            {
                return 1;
            }
        }
        let snapshot = backend.settings(true);
        let invalid = snapshot.shortcuts.is_empty()
            || snapshot
                .options
                .iter()
                .any(|option| option.id == "catalog.retry");
        if let Some(path) = std::env::var_os("MPC_REDUX_DIALOG_REPORT") {
            let path = std::path::PathBuf::from(path);
            if Self::isolated_profile(&path).is_err() {
                return 1;
            }
            let mut dialogs = serde_json::Map::new();
            for option in &snapshot.options {
                if let Value::Action { confirm } = option.value
                    && Self::is_dialog_action(&option.id)
                {
                    // A missing owner must never open a shell or provider window.
                    if Self::open_dialog_action(&option.id, 0).is_ok() {
                        return 1;
                    }
                    dialogs.insert(option.id.clone(), serde_json::json!(confirm));
                }
            }
            if std::fs::write(path, serde_json::Value::Object(dialogs).to_string()).is_err() {
                return 1;
            }
        }
        let store = backend.preferences(snapshot, |_, _| unreachable!());
        if let Some(path) = std::env::var_os("MPC_REDUX_CLOCK_REPORT") {
            let clock = || {
                let state = backend.state();
                [
                    state.remaining_time,
                    state.show_milliseconds,
                    state.precise_clock().into(),
                ]
            };
            let initial = clock();
            let editor = backend.cue_session();
            let editing = clock();
            drop(editor);
            let closed = clock();
            backend.toggle_clock(ClockOption::Remaining);
            let countdown = clock();
            backend.toggle_clock(ClockOption::Milliseconds);
            let precision = clock();
            backend.toggle_clock(ClockOption::Milliseconds);
            backend.toggle_clock(ClockOption::Remaining);
            let report =
                serde_json::json!([initial, editing, closed, countdown, precision, clock()]);
            if std::fs::write(path, report.to_string()).is_err() {
                return 1;
            }
        }
        if let Some(path) = std::env::var_os("MPC_REDUX_VOLUME_REPORT") {
            // Exercise the actual toolbar on the hidden report frame. No GPUI
            // render or profile reload occurs between consecutive wheel inputs.
            let level = || {
                let s = backend.state();
                [s.volume, s.muted]
            };
            let initial = level();
            let mut levels = vec![initial];
            backend.volume_wheel(1);
            levels.push(level());
            for _ in 0..3 {
                backend.volume_wheel(-1);
            }
            levels.push(level());
            for id in [907, 908, 909, 909] {
                backend.command(id);
                levels.push(level());
            }
            for (value, direction) in [(99, 1), (1, -1), (37, 0)] {
                backend.volume(value);
                backend.volume_wheel(direction);
                levels.push(level());
            }
            backend.volume(initial[0] as u8);
            backend.mute(initial[1] != 0);
            levels.push(level());
            if std::fs::write(path, serde_json::json!(levels).to_string()).is_err() {
                return 1;
            }
        }
        if let Some(path) = std::env::var_os("MPC_REDUX_INTERFACE_REPORT") {
            let theme = |t: &Theme| {
                serde_json::json!({
                    "base": t.base, "panel": t.panel, "text": t.text,
                    "scrim": t.scrim, "light": t.light
                })
            };
            let t = store.themes();
            let report = serde_json::json!({
                "player": theme(&t.player), "menu": theme(&t.menu), "dialog": theme(&t.dialog),
                "light_title": t.light_title, "icon_face": t.icon_face, "icon_outline": t.icon_outline
            });
            if std::fs::write(path, report.to_string()).is_err() {
                return 1;
            }
        }
        i32::from(invalid)
    }

    pub(crate) fn isolated_profile(path: &std::path::Path) -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        if !exe.with_extension("ini").is_file()
            || exe.parent() != path.parent()
            || exe.parent()
                != std::env::var_os("LOCALAPPDATA")
                    .as_deref()
                    .map(std::path::Path::new)
        {
            return Err("Expected an isolated settings profile".into());
        }
        Ok(())
    }

    fn audio_report(&self, path: &std::path::Path) -> Result<(), String> {
        Self::isolated_profile(path)?;
        let capture = || {
            let mut rows = serde_json::Map::new();
            for setting in self.settings(true).options {
                if matches!(
                    setting.id.as_str(),
                    "catalog.av.audio_renderer"
                        | "catalog.av.audio_renderer2"
                        | "catalog.av.audio_properties"
                        | "catalog.av.mar_device"
                        | "catalog.av.filter_name"
                        | "catalog.av.filter"
                        | "catalog.av.gain"
                        | "catalog.av.filters"
                ) {
                    let value = match setting.value {
                        Value::Choice(i) => serde_json::json!(i),
                        Value::Text(s) => serde_json::json!(s),
                        Value::Float(x) => serde_json::json!(x),
                        Value::Bool(b) => serde_json::json!(b),
                        Value::Action { confirm } => serde_json::json!(confirm),
                        _ => continue,
                    };
                    rows.insert(
                        setting.id,
                        serde_json::json!({
                            "value": value, "choices": setting.choices,
                            "disabled": setting.unavailable.is_some()
                        }),
                    );
                }
            }
            rows
        };
        let mut states = vec![capture()];
        if std::env::var_os("MPC_REDUX_EDIT_AUDIO").is_some() {
            let action = Value::Action { confirm: false };
            for (key, value) in [
                ("audio_renderer", Value::Choice(1)),
                ("stereo_preset", action.clone()),
                ("processing_default", action),
                ("filters", Value::Bool(true)),
                ("filter_name", Value::Choice(1)),
                ("filter", Value::Text("attacks=0.3:decays=0.8".into())),
                ("gain", Value::Float(2.5)),
            ] {
                self.change(Change::Set {
                    id: format!("catalog.av.{key}"),
                    value,
                })?;
                states.push(capture());
            }
        }
        std::fs::write(path, serde_json::json!(states).to_string()).map_err(|e| e.to_string())
    }

    // Probe the same table the player resolves on key-down. Edits are
    // restricted to a disposable copy with its own adjacent INI profile.
    fn winlirc_report(&self, path: &std::path::Path) -> Result<(), String> {
        use std::time::{Duration, Instant};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, MSG, PM_REMOVE, PeekMessageW,
        };

        Self::isolated_profile(path)?;
        if std::env::var_os("MPC_REDUX_EDIT_WINLIRC").is_some() {
            for (id, value) in [
                ("alias.889", Value::Text("Movie Toggle".into())),
                ("repeat.889", Value::Int(2)),
            ] {
                self.change(Change::Set {
                    id: id.into(),
                    value,
                })?;
            }
        }
        // Run only MFC socket notifications (afxpriv.h) in the hidden test
        // frame. Record the queued IDs without running player commands.
        let mut traces = Vec::new();
        for attempt in 0..2 {
            if attempt > 0 {
                Self::reconnect_winlirc()?;
            }
            let mut commands = Vec::new();
            let mut connected = false;
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                match Self::winlirc_status() {
                    WinLircStatus::Connected => connected = true,
                    WinLircStatus::Off | WinLircStatus::Disconnected => break,
                    WinLircStatus::Connecting => {}
                }
                let mut msg = MSG::default();
                // SAFETY: PeekMessage initializes msg before dispatch on this STA.
                unsafe {
                    if PeekMessageW(&mut msg, ptr::null_mut(), 0x0373, 0x0374, PM_REMOVE) != 0 {
                        DispatchMessageW(&msg);
                    } else {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                }
                while let command @ 1.. = self.next() {
                    commands.push(command);
                }
            }
            if !connected || Self::winlirc_status() != WinLircStatus::Disconnected {
                return Err("WinLIRC connection did not complete".into());
            }
            traces.push(commands);
        }
        std::fs::write(path, serde_json::json!(traces).to_string()).map_err(|e| e.to_string())
    }
    fn shortcut_report(&self, path: &std::path::Path) -> Result<(), String> {
        let resolve = || {
            // SAFETY: report_only runs on the native app thread with a live frame.
            unsafe {
                let mut commands = [
                    (32, 0),
                    (229, 0),
                    (13, 0),
                    (13, 16),
                    (13, 8),
                    (27, 0),
                    (46, 0),
                    (8, 0),
                    (107, 12),
                ]
                .into_iter()
                .map(|(key, mods)| mpc_key_command(key, mods))
                .collect::<Vec<_>>();
                commands.extend([
                    mpc_key_command(97, 0),
                    mpc_character_command(97, 0),
                    mpc_character_command(65, 4),
                    mpc_character_command(97, 16),
                    mpc_character_command(0x03bb, 0),
                ]);
                commands
            }
        };
        let mut rows = vec![resolve()];
        if std::env::var_os("MPC_REDUX_EDIT_SHORTCUTS").is_some() {
            Self::isolated_profile(path)?;
            let bind = |id: &str, key: &str, clear: &[&str]| {
                self.change(Change::Bind {
                    id: id.into(),
                    key: key.into(),
                    clear: clear.iter().map(|s| s.to_string()).collect(),
                })
            };
            bind("800", "space", &["889"])?;
            rows.push(resolve());
            self.change(Change::ResetBindings(vec!["889".into()]))?;
            rows.push(resolve());
            bind("889", "space", &["800"])?;
            rows.push(resolve());
            bind("800", "escape", &[])?;
            bind("969", "delete", &[])?;
            bind("810", "backspace", &[])?;
            bind("1002", "ctrl-shift-numpad-add", &[])?;
            if bind("831", "f9", &[]).is_ok() || bind("800", "alt-enter", &[]).is_ok() {
                return Err("Reserved fullscreen shortcut was reassigned".into());
            }
            rows.push(resolve());
        }
        std::fs::write(path, serde_json::json!(rows).to_string()).map_err(|e| e.to_string())
    }
    pub fn downloads(&self) -> crate::settings::Downloads {
        self.1.borrow().clone()
    }
    fn sync_viewport(window: &mut Window, cx: &mut App) {
        // SetWindowPos delivers WM_SIZE synchronously. GPUI's Windows backend
        // updates bounds, but its resize callback can't re-enter this window
        // during a player update. Refresh the cached layout before drawing.
        if window.bounds().size != window.viewport_size() {
            window.bounds_changed(cx);
        }
    }
    pub fn zoom(&self, id: i32, window: &mut Window, cx: &mut App) {
        unsafe { mpc_zoom_window(self.0, id) }
        Self::sync_viewport(window, cx);
    }
    pub fn restore_player(&self) {
        // SAFETY: the player owns this HWND on the STA. Restoring via GPUI's
        // activate_window would synthesize system-wide Alt key events.
        unsafe { mpc_restore_player(self.0) }
    }
    pub fn present_tray(window: &Window, rows: usize) -> bool {
        let Ok(RawWindowHandle::Win32(handle)) =
            HasWindowHandle::window_handle(window).map(|h| h.as_raw())
        else {
            return false;
        };
        // SAFETY: the popup is live on the same thread as the tray callback.
        unsafe { mpc_present_tray(handle.hwnd.get() as _, rows.min(32) as i32) != 0 }
    }
    pub fn minimize(&self) {
        unsafe { mpc_minimize_window(self.0) }
    }
    pub fn information(&self, stats: bool) -> Vec<(String, String)> {
        let mut lines = vec![];
        for i in 0.. {
            let mut present = 0;
            let line = text(|b, n| {
                present = unsafe { mpc_information(stats.into(), i, b, n) };
                present
            });
            if present == 0 {
                break;
            }
            if let Some((label, value)) = line.split_once('\t') {
                lines.push((label.to_owned(), value.to_owned()));
            }
        }
        lines
    }
    pub fn hide_cursor(&self) {
        unsafe { mpc_hide_cursor(self.0) }
    }
    pub fn bar(&self, style: i32) -> String {
        unsafe { text(|b, n| mpc_bar(style, b, n)) }
    }
    pub fn toggle_fullscreen(&self, window: &mut Window, match_rate: bool) {
        if !window.is_fullscreen() {
            // SAFETY: the display policy and the next GPUI transition belong to this STA.
            unsafe { mpc_prepare_fullscreen(match_rate.into()) }
        }
        window.toggle_fullscreen();
    }
    pub fn audio_height(&self, client_dip: i32) -> bool {
        // SAFETY: only Player calls this on the MFC thread, immediately before sync.
        unsafe { mpc_audio_height(client_dip) != 0 }
    }
    pub fn set_menu_keys(&self, active: bool) {
        // SAFETY: Player updates menu ownership synchronously on the MFC thread.
        unsafe { mpc_menu_keys(active.into()) }
    }
    pub fn sync(
        &self,
        visible: bool,
        editing: bool,
        playlist: Option<(PlaylistOptions, usize)>,
        window: &mut Window,
        cx: &mut App,
    ) {
        // SAFETY: accessed only by Player on its owner thread, before window destruction.
        unsafe {
            mpc_editing(
                editing.into(),
                playlist.is_some().into(),
                playlist
                    .is_some_and(|(options, _)| options.explorer())
                    .into(),
                playlist.is_some_and(|(_, count)| count > 1).into(),
            );
            mpc_align(self.0, visible.into(), window.is_fullscreen().into())
        }
        Self::sync_viewport(window, cx);
    }
    pub fn take_drop(&self) -> Vec<std::path::PathBuf> {
        use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
        unsafe extern "C" fn visit(ctx: *mut c_void, path: *const u16, len: usize) {
            // SAFETY: The STA owns the batch until this synchronous visitor returns.
            let path = OsString::from_wide(unsafe { std::slice::from_raw_parts(path, len) });
            unsafe { (*ctx.cast::<Vec<PathBuf>>()).push(path.into()) }
        }
        let mut paths = Vec::new();
        unsafe { mpc_take_drop(ptr::from_mut(&mut paths).cast(), visit) };
        paths
    }
    pub fn next(&self) -> i32 {
        unsafe { mpc_next_command() }
    }
    pub fn mouse(&self, action: i32, flags: i32) -> i32 {
        unsafe { mpc_mouse(action, flags) }
    }
    pub fn begin_move(&self, start: gpui::Point<gpui::Pixels>, right: bool, window: &Window) {
        let physical = |v| (f32::from(v) * window.scale_factor()).round() as i32;
        // The native input subclass finishes dispatching this mouse move before repositioning.
        unsafe { mpc_begin_move(physical(start.x), physical(start.y), right.into()) }
    }
    pub fn dvd_commands(&self) -> Vec<u32> {
        // The native mask starts at ID_NAVIGATE_TITLEMENU and ends at MENU_LEAVE.
        let allowed = unsafe { mpc_dvd_commands() };
        (923..=935)
            .filter(|id| allowed & (1 << (id - 923)) != 0)
            .collect()
    }
    pub fn dvd_pointer(
        &self,
        at: gpui::Point<gpui::Pixels>,
        window: &Window,
        activate: bool,
    ) -> bool {
        let physical = |v| (f32::from(v) * window.scale_factor()).round() as i32;
        // SAFETY: the event belongs to this live window on the graph's GUI thread.
        unsafe { mpc_dvd_pointer(self.0, physical(at.x), physical(at.y), activate.into()) != 0 }
    }
    pub fn hold(&self, start: bool, flags: i32) -> bool {
        unsafe { mpc_hold(start.into(), flags) != 0 }
    }
    pub fn toggle_playback(&self) -> Option<i32> {
        let previous = unsafe { mpc_toggle_playback() };
        (previous >= 0).then_some(previous)
    }
    pub fn command(&self, id: u32) {
        unsafe {
            mpc_command(id);
        }
    }
    pub fn video_framing(&self) -> Option<VideoFraming> {
        let mut frame = VideoFraming::default();
        (unsafe { mpc_get_video_framing(&mut frame) } != 0).then_some(frame)
    }
    pub fn renderer_controls(&self) -> Option<RendererControls> {
        let mut controls = RendererControls::default();
        (unsafe { mpc_get_renderer_controls(&mut controls) } != 0).then_some(controls)
    }
    pub fn track_controls(&self) -> Option<TrackControls> {
        let mut controls = TrackControls::default();
        (unsafe { mpc_get_track_controls(&mut controls) } != 0).then_some(controls)
    }
    pub fn load_audio(&self, playlist_id: u32, paths: &[std::path::PathBuf]) -> Vec<AudioLoad> {
        use std::os::windows::ffi::OsStrExt;
        let names: Vec<Vec<u16>> = paths
            .iter()
            .map(|p| p.as_os_str().encode_wide().chain([0]).collect())
            .collect();
        let pointers: Vec<_> = names.iter().map(|s| s.as_ptr()).collect();
        let mut results = vec![0u8; pointers.len()];
        // SAFETY: Both arrays have one entry per path. The call is synchronous
        // and the playlist copies the UTF-16 filenames before returning.
        unsafe {
            mpc_load_audio(
                playlist_id,
                pointers.as_ptr(),
                pointers.len(),
                results.as_mut_ptr(),
            )
        };
        results.into_iter().map(AudioLoad::from).collect()
    }
    pub fn set_playback_rate(&self, ticks: i32) -> bool {
        // SAFETY: Synchronous on the frame thread, with no borrowed arguments.
        unsafe { mpc_set_playback_rate(ticks) != 0 }
    }
    pub fn playback_menu(&self) -> PlaybackMenu {
        let mut menu = PlaybackMenu::default();
        let rate =
            unsafe { mpc_playback_menu(ptr::from_mut(&mut menu).cast(), PlaybackMenu::visit) };
        menu.finish(rate)
    }
    pub fn files(&self, paths: &[std::path::PathBuf], append: bool, start: i64) -> bool {
        use std::os::windows::ffi::OsStrExt;
        let names: Vec<Vec<u16>> = paths
            .iter()
            .map(|p| p.as_os_str().encode_wide().chain([0]).collect())
            .collect();
        let ptrs: Vec<_> = names.iter().map(|s| s.as_ptr()).collect();
        // SAFETY: the native call copies path strings before returning.
        unsafe { mpc_files(ptrs.as_ptr(), ptrs.len(), append.into(), start) != 0 }
    }
    pub fn playlist_options(&self) -> PlaylistOptions {
        let mut state = PlaylistOptions::default();
        state.valid = unsafe {
            mpc_playlist_options(&mut state.tab_id, &mut state.flags, &mut state.sort) != 0
        };
        state
    }
    pub fn playlist_edit(
        &self,
        options: PlaylistOptions,
        action: u32,
        item: Option<u32>,
    ) -> Result<bool, &'static str> {
        if !options.allows(action) || (matches!(action, 13 | 20 | 21) && item.is_none()) {
            return Err("This action is unavailable for the current playlist.");
        }
        // The native side verifies the active tab and resolves item IDs again.
        Self::edit_result(unsafe {
            mpc_playlist_edit(options.tab_id, action, item.unwrap_or_default())
        })
    }
    fn edit_result(result: i32) -> Result<bool, &'static str> {
        match result {
            1 => Ok(false),
            2 => Ok(true),
            -1 => Err("The playlist changed. Select an item and try again."),
            _ => Err("Could not edit the playlist."),
        }
    }
    pub fn playlist_rename(&self, tab: u32, item: u32, label: &str) -> Result<bool, &'static str> {
        if label.contains(['\r', '\n', '\0']) {
            return Err("Enter a single-line playlist name.");
        }
        Self::edit_result(unsafe { mpc_playlist_rename(tab, item, wide(label).as_ptr()) })
    }
    pub fn playlist_remove(&self, tab: u32, items: &[u32]) -> Result<bool, &'static str> {
        let count = u32::try_from(items.len()).map_err(|_| "Too many entries selected.")?;
        Self::edit_result(unsafe { mpc_playlist_remove(tab, items.as_ptr(), count) })
    }
    pub fn playlist_copy(&self, tab: u32, items: &[u32]) -> bool {
        let Ok(count) = u32::try_from(items.len()) else {
            return false;
        };
        unsafe { mpc_playlist_copy(tab, items.as_ptr(), count) == 1 }
    }
    pub fn playlist_paste(&self, tab: u32) -> bool {
        unsafe { mpc_playlist_paste(tab) == 1 }
    }
    pub fn playlist_reveal(&self, tab: u32, item: u32) -> bool {
        unsafe { mpc_playlist_reveal(tab, item) == 1 }
    }
    pub fn playlist(&self) -> PlaylistRows {
        unsafe extern "C" fn visit(
            ctx: *mut c_void,
            id: u32,
            name: *const u16,
            duration: *const u16,
            folder: i32,
            path: *const u16,
        ) {
            // SAFETY: the native visitor borrows these strings for this call.
            // Collect paths here to avoid a second linear search for each row.
            unsafe {
                let rows = &mut *ctx.cast::<PlaylistRows>();
                rows.0.push((id, label(name), label(duration), folder != 0));
                if let Some(path) = PlaylistOptions::path(label(path), folder != 0) {
                    rows.1.insert(id, path);
                }
            }
        }
        let mut rows = PlaylistRows::default();
        unsafe { mpc_playlist(ptr::from_mut(&mut rows).cast(), visit) };
        rows
    }
    pub fn play_item(&self, id: u32) -> bool {
        unsafe { mpc_play_item(id) != 0 }
    }
    pub fn after_playback_checked(&self, id: u32) -> bool {
        unsafe { mpc_after_playback_checked(id) != 0 }
    }
    pub fn item_path(&self, id: u32) -> String {
        text(|b, n| unsafe { mpc_item_path(id, b, n) })
    }
    pub fn path(&self) -> String {
        text(|b, n| unsafe { mpc_get_path(b, n) })
    }
    pub fn open(&self, path: &str) -> bool {
        !path.contains('\0') && unsafe { mpc_open(wide(path).as_ptr()) != 0 }
    }
    pub fn subtitle(
        &self,
        playlist_id: u32,
        path: &str,
        original: &str,
        video: &str,
    ) -> SubtitleLoad {
        if [path, original, video].iter().any(|s| s.contains('\0')) {
            return SubtitleLoad::Failed;
        }
        // SAFETY: the UTF-16 buffers live through the synchronous call on the playback STA.
        match unsafe {
            mpc_load_subtitle(
                playlist_id,
                wide(path).as_ptr(),
                wide(original).as_ptr(),
                wide(video).as_ptr(),
            )
        } {
            1 => SubtitleLoad::Selected,
            -1 => SubtitleLoad::Stale,
            _ => SubtitleLoad::Failed,
        }
    }
    pub fn goto_info(&self) -> (i64, i64, f64, bool) {
        let (mut pos, mut duration, mut fps) = (0, 0, 0.);
        let frame = unsafe { mpc_goto_info(&mut pos, &mut duration, &mut fps) };
        (pos.max(0), duration, fps, frame != 0)
    }
    pub fn goto_seek(&self, ticks: i64, by_frame: bool) -> bool {
        unsafe { mpc_goto_seek(ticks, by_frame.into()) != 0 }
    }
    pub fn seek(&self, ms: i64) {
        unsafe {
            mpc_seek(ms.max(0));
        }
    }
    pub fn volume(&self, v: u8) {
        unsafe {
            mpc_set_volume(v.min(100).into());
        }
    }
    pub fn volume_wheel(&self, direction: i8) {
        unsafe { mpc_volume_wheel(direction.into()) }
    }
    fn mute(&self, on: bool) {
        unsafe {
            mpc_set_mute(on.into());
        }
    }
    pub fn status(&self) -> String {
        text(|b, n| unsafe { mpc_get_error(b, n) })
    }
    pub fn update_taskbar(&self, snapshot: &State) {
        self.3.borrow_mut().sync(self.0, snapshot);
    }
    pub fn state(&self) -> State {
        let mut s = State::default();
        unsafe {
            mpc_get_snapshot(&mut s);
        }
        s
    }
    pub fn tracks(&self, kind: TrackKind) -> Vec<Track> {
        let mut rows = TrackRows::new(kind);
        let context = ptr::from_mut(&mut rows).cast();
        // SAFETY: native enumeration visits each row synchronously on this graph thread.
        let complete = unsafe {
            match kind {
                TrackKind::Audio => mpc_audio_tracks(context, TrackRows::visit),
                TrackKind::Subtitle => mpc_subtitle_tracks(context, TrackRows::visit),
            }
        };
        rows.finish(complete != 0)
    }
    pub fn chapters(&self) -> Vec<Chapter> {
        let mut chapters = Vec::new();
        unsafe {
            for i in 0..mpc_chapter_count() {
                let mut ms = -1;
                let title = text(|b, n| mpc_chapter(i, &mut ms, b, n));
                if ms >= 0 {
                    chapters.push(Chapter {
                        start_ms: ms as u64,
                        title,
                    })
                }
            }
        }
        chapters.sort_by_key(|c| c.start_ms);
        chapters
    }
    pub fn release_settings(&self) {
        // The catalog can retain the active decoder and audio renderer through COM.
        unsafe { canopy_release_catalog() }
    }
    pub fn settings(&self, expanded: bool) -> Snapshot {
        let mut s = Snapshot::default();
        // The first frame and the compact snapshot after closing Settings
        // need the same colors without enumerating devices and filter catalogs.
        unsafe { mpc_interface_style(&mut s.interface) };
        s.options.extend(self.1.borrow().options());
        if expanded {
            let key = crate::subsource_key::read();
            let status = Value::Text(if matches!(key, Ok(Some(_))) { "Saved" } else { "Add key" }.into());
            s.options.push(Setting {
                id: "subsource.key".into(),
                page: Page::Subtitles,
                group: "Online subtitles".into(),
                label: "SubSource API key".into(),
                description: "Get a free key from your SubSource dashboard under API. Saved in Windows Credential Manager. Leave blank to remove it.".into(),
                value: status.clone(),
                default: status,
                choices: vec![],
                unavailable: key.err(),
            });
        }
        // SAFETY: all descriptors are static and native calls use caller-owned out parameters.
        unsafe {
            for i in 0..mpc_option_count() {
                let mut opt = OptionInfo::default();
                if mpc_option_get(i, &mut opt) == 0 {
                    continue;
                }
                let group = label(opt.group);
                let page = catalog::page(&group);
                let mut choices = vec![];
                let mut selected = 0;
                let mut default_choice = 0;
                for j in 0..opt.count {
                    let (mut value, mut name) = (0, ptr::null());
                    if mpc_option_choice(i, j, &mut value, &mut name) != 0 {
                        if value == opt.factory {
                            default_choice = choices.len()
                        }
                        if value == opt.value {
                            selected = choices.len()
                        }
                        choices.push(label(name));
                    }
                }
                let value = match opt.kind {
                    0 => Value::Bool(opt.value != 0),
                    2 => Value::Choice(selected),
                    3 => Value::Text(text(|b, n| mpc_option_text(i, 0, b, n))),
                    _ => Value::Int(opt.value.into()),
                };
                let description = match label(opt.id).as_str() {
                    "nUpdaterDelay" => "Use 0 to check at every startup, or choose 1–365 days.".into(),
                    "bInstallOnExit" => "Install new versions after closing the player. Scoop installations update through Scoop.".into(),
                    "strWinLircAddr" => "Host and port, for example 127.0.0.1:8765".into(),
                    "bPauseMinimizedVideo" => "Resume on restore only if minimizing paused playback.".into(),
                    "fPreventMinimize" => "Applies when fullscreen moves the player to another monitor.".into(),
                    "bRemainingTime" => "Count down to the end of the video. Click the playback time to switch modes.".into(),
                    "bShowMilliSecs" => "Show three decimal places. Subtitle resync always shows milliseconds while open.".into(),
                    "fUseDefaultSubtitlesStyle" => "Override styles defined by the subtitle file.".into(),
                    "bSubtitleAutoDetectCodePage" => "Detect the character encoding of external text subtitles.".into(),
                    "iSubtitleDefaultCodePage" => "Used when detection is off or fails. Reopen the subtitle file after changing this.".into(),
                    "substyle.fontWeight" => "400 is regular, 700 is bold.".into(),
                    "substyle.fontSize" => "Size in points. Decimal values are supported.".into(),
                    "substyle.charSet" => "Windows character set used to choose matching glyphs.".into(),
                    "substyle.fontSpacing" => "Extra space between characters.".into(),
                    "substyle.color0" => "Main dialogue text.".into(),
                    "substyle.color1" => "Secondary text and karaoke highlighting.".into(),
                    "substyle.color3" => "Also used for the opaque background.".into(),
                    "fOverridePlacement" => "Use the horizontal and vertical percentages instead of the track position.".into(),
                    _ if opt.kind == 1 => format!("{} – {}",opt.min,opt.max),
                    _ => String::new()
                };
                s.options.push(Setting {
                    id: i.to_string(),
                    page,
                    group,
                    label: label(opt.name),
                    description,
                    default: match opt.kind {
                        0 => Value::Bool(opt.factory != 0),
                        2 => Value::Choice(default_choice),
                        3 => Value::Text(text(|b, n| mpc_option_text(i, 1, b, n))),
                        _ => Value::Int(opt.factory.into()),
                    },
                    value,
                    choices,
                    unavailable: None,
                });
            }
            s.options.push(Setting {
                id: "subtitle.link".into(),
                page: Page::Subtitles,
                group: "Subtitle colors".into(),
                label: "Link opacity controls".into(),
                description: "Start at the average opacity and adjust all four colors together."
                    .into(),
                value: Value::Bool(false),
                default: Value::Bool(false),
                choices: vec![],
                unavailable: None,
            });
            let mut codes = vec![];
            for i in 0.. {
                let (mut code, mut name) = (0, ptr::null());
                if mpc_media_key(i, &mut code, &mut name) == 0 {
                    break;
                }
                codes.push(code);
                s.media_keys.push(hotkeys::media_label(&label(name)));
            }
            let choice =
                |key| Value::Choice(codes.iter().position(|v| *v == key).unwrap_or(usize::MAX));
            let report = expanded
                .then(|| std::env::var_os("MPC_REDUX_BINDINGS_REPORT"))
                .flatten();
            let mut bindings = String::new();
            for i in 0.. {
                let (mut key, mut original, mut id) = (0, 0, 0);
                let name = text(|b, n| {
                    id = mpc_key(i, &mut key, &mut original, b, n);
                    id
                });
                if id == 0 {
                    break;
                }
                let (mut media, mut factory, mut repeat) = (0, 0, 0);
                let alias = text(|b, n| mpc_remote(i, &mut media, &mut factory, &mut repeat, b, n));
                if report.is_some() {
                    use std::fmt::Write;
                    let _ = writeln!(bindings, "{id}\t{key}\t{original}\t{media}\t{factory}");
                }
                let remote = |prefix: &str, group: &str, label: String, value, default| Setting {
                    id: format!("{prefix}.{id}"),
                    page: Page::Hotkeys,
                    group: group.into(),
                    label,
                    description: String::new(),
                    value,
                    default,
                    choices: vec![],
                    unavailable: None,
                };
                s.options.extend([
                    remote(
                        "media",
                        "Media keys",
                        name.clone(),
                        choice(media),
                        choice(factory),
                    ),
                    remote(
                        "alias",
                        "WinLIRC",
                        name.clone(),
                        Value::Text(alias),
                        Value::Text(String::new()),
                    ),
                    remote(
                        "repeat",
                        "WinLIRC",
                        format!("{name} · Repeat interval"),
                        Value::Int(repeat.into()),
                        Value::Int(5),
                    ),
                ]);
                s.shortcuts.push(Shortcut {
                    id: id.to_string(),
                    label: name,
                    key: hotkeys::describe(key),
                    default: hotkeys::describe(original),
                });
            }
            if let Some(path) = report {
                let _ = std::fs::write(path, bindings);
            }
        }
        if self.state().load == 2 {
            s.tracks = self.tracks(TrackKind::Audio);
            s.tracks.extend(self.tracks(TrackKind::Subtitle));
            s.chapters = self.chapters();
            s.options.push(Setting {
                id: "delay".into(),
                page: Page::Subtitles,
                group: "Timing".into(),
                label: "Subtitle delay (ms)".into(),
                description: "Negative values show captions earlier.".into(),
                value: Value::Int(self.state().delay.into()),
                default: Value::Int(0),
                choices: vec![],
                unavailable: None,
            });
        }
        if expanded {
            catalog::append(&mut s);
            if let Some(report) = std::env::var_os("MPC_REDUX_SETTINGS_REPORT") {
                let rows = s
                    .options
                    .iter()
                    .map(|item| {
                        format!(
                            "{:?}\t{}\t{}\t{}\t{}",
                            item.page,
                            item.id,
                            item.group.split(" › ").next().unwrap_or(""),
                            item.label,
                            item.choices.len()
                        )
                    })
                    .collect::<Vec<_>>();
                let _ = std::fs::write(report, rows.join("\n"));
            }
        }
        s
    }
    pub fn change(&self, change: Change) -> Result<(), String> {
        let index = |id: &str| id.parse::<i32>().map_err(|_| "Unknown setting".to_string());
        // SAFETY: native setters validate indices and ranges. No pointer escapes this call.
        unsafe {
            match change {
                Change::ExportSettings(path) => profile_export::save(&path),
                Change::ResetBindings(ids) => {
                    let ids = ids
                        .iter()
                        .map(|s| index(s))
                        .collect::<Result<Vec<_>, _>>()?;
                    checked(mpc_reset_bindings(ids.as_ptr(), ids.len()))
                }
                Change::FilterGroup { group, enabled } => {
                    if !matches!(
                        group.as_str(),
                        "Source filters" | "Video decoders" | "Audio decoders"
                    ) {
                        return Err("Unknown filter group".into());
                    }
                    for i in 0..mpc_option_count() {
                        let mut info = OptionInfo::default();
                        if mpc_option_get(i, &mut info) != 0 && label(info.group) == group {
                            checked(mpc_option_set(i, enabled.into()))?;
                        }
                    }
                    Ok(())
                }
                Change::ResetSubtitleStyle => checked(mpc_reset_subtitle_style()),
                Change::SetSubtitleOpacity(n) => checked(mpc_set_subtitle_opacity(n)),
                Change::Bind { id, key, clear } => {
                    let id = index(&id)?;
                    if id == 831 || clear.iter().any(|k| k == "831") {
                        return Err("Enter is reserved for fullscreen.".into());
                    }
                    let code = hotkeys::encode(&key)?;
                    let clear = clear
                        .iter()
                        .map(|c| index(c))
                        .collect::<Result<Vec<_>, _>>()?;
                    checked(mpc_bind(id, code, clear.as_ptr(), clear.len()))
                }
                Change::SelectTrack { kind, id } => {
                    let (ok, message) = match (kind, id) {
                        (TrackKind::Audio, _) => (
                            mpc_select_audio_track(id),
                            "Could not select this audio track.",
                        ),
                        (TrackKind::Subtitle, -1) => {
                            (mpc_subtitle_off(), "Could not turn off subtitles.")
                        }
                        (TrackKind::Subtitle, _) => (
                            mpc_select_subtitle_track(id),
                            "Could not select this subtitle track.",
                        ),
                    };
                    (ok != 0).then_some(()).ok_or_else(|| message.to_owned())
                }
                Change::Seek(ms) => checked(mpc_seek(ms as i64)),
                Change::Set { id, value } => {
                    if id == "subsource.key" {
                        let Value::Text(key) = value else { return Err("Expected an API key.".into()) };
                        return crate::subsource_key::save(&key);
                    }
                    if let Some(key) = id.strip_prefix("catalog.") {
                        return catalog::set(key, value);
                    }
                    if id.starts_with("http.") || id.starts_with("archive.") || id.starts_with("torrent.") {
                        return self.1.borrow_mut().change(&self.2, &id, value);
                    }
                    if let Some((prefix, command)) = id.split_once('.') {
                        let command = index(command)?;
                        return match (prefix, value) {
                            ("media", Value::Choice(i)) => {
                                let (mut code, mut label) = (0, ptr::null());
                                checked(mpc_media_key(
                                    i.try_into().map_err(|_| "Invalid media key")?,
                                    &mut code,
                                    &mut label,
                                ))?;
                                checked(mpc_set_remote(command, 0, code, ptr::null()))
                            }
                            ("alias", Value::Text(alias)) => {
                                let alias = hotkeys::remote_name(&alias)?;
                                checked(mpc_set_remote(command, 1, 0, wide(&alias).as_ptr()))
                            }
                            ("repeat", Value::Int(n)) => checked(mpc_set_remote(
                                command,
                                2,
                                n.try_into().map_err(|_| "Outside supported range")?,
                                ptr::null(),
                            )),
                            _ => Err("Invalid remote control setting".into()),
                        };
                    }
                    let v = match value {
                        Value::Text(s) if !s.contains('\0') => {
                            return checked(mpc_option_set_text(index(&id)?, wide(&s).as_ptr()));
                        }
                        Value::Bool(v) => v.into(),
                        Value::Int(v) => i32::try_from(v).map_err(|_| "Outside supported range")?,
                        Value::Choice(j) => {
                            let mut v = 0;
                            let mut p = ptr::null();
                            checked(mpc_option_choice(index(&id)?, j as i32, &mut v, &mut p))?;
                            v
                        }
                        _ => return Err("Unsupported option".into()),
                    };
                    if id == "delay" {
                        checked(mpc_set_subtitle_delay(v))
                    } else {
                        checked(mpc_option_set(index(&id)?, v))
                    }
                }
            }
        }
    }
}
