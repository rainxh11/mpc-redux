use crate::{
    APP_NAME,
    assets::Assets,
    backend::{
        Backend, ClockOption, PlaybackMenu, PlaylistOptions, RendererControls, State,
        TrackControls, VideoFraming,
    },
    file_info, media,
};
use gpui::{prelude::*, *};
use mpc_preferences::{self as prefs, Change, Input, Page, Store, Theme, TrackKind};
use mpc_stream::{Entry, EntryKind, Event, Request, StreamService};
use mpc_transport::{Action, Model, Overlay};
use service_builder::builder;
use std::{
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};
#[path = "about.rs"]
mod about;
#[path = "active_filters.rs"]
mod active_filters;
#[path = "capture.rs"]
mod capture;
#[path = "command_help.rs"]
mod command_help;
#[path = "graph_reports.rs"]
mod graph_reports;
#[path = "jump_targets.rs"]
mod jump_targets;
use jump_targets::{JumpKind, JumpTarget};
#[path = "library.rs"]
mod library;
#[path = "menu_keys.rs"]
mod menu_keys;
#[path = "navigation.rs"]
mod navigation;
#[path = "open_media.rs"]
mod open_media;
#[path = "online_video.rs"]
mod online_video;
#[path = "pan_scan.rs"]
mod pan_scan;
#[path = "panels.rs"]
mod panels;
#[path = "playlist_edit.rs"]
mod playlist_edit;
#[path = "playlist_tabs.rs"]
mod playlist_tabs;
#[path = "properties.rs"]
mod properties;
#[path = "quick_menu.rs"]
mod quick_menu;
#[path = "resync.rs"]
mod resync;
#[path = "save_copy.rs"]
mod save_copy;
#[path = "save_playlist.rs"]
mod save_playlist;
#[path = "save_subtitle.rs"]
mod save_subtitle;
#[path = "sessions.rs"]
mod sessions;
#[path = "start_screen.rs"]
mod start_screen;
#[path = "shader_selector.rs"]
mod shader_selector;
#[path = "shaders.rs"]
mod shaders;
#[path = "thumbnails.rs"]
mod thumbnails;
#[path = "track_picker.rs"]
mod track_picker;
#[path = "track_styles.rs"]
mod track_styles;
#[path = "tray_menu.rs"]
mod tray_menu;
#[path = "tuner.rs"]
mod tuner;
#[path = "updates.rs"]
mod updates;
#[path = "subsource.rs"]
mod subsource;
use subsource::Step;

#[builder]
struct Services {
    engine: Rc<Backend>,
    stream: Rc<StreamService>,
    prefs: Entity<Store>,
    updates: Entity<updates::Updates>,
}

#[derive(Clone, Copy, PartialEq)]
enum Panel {
    None,
    More,
    Tools,
    Export,
    AfterPlayback,
    VideoTracks,
    Volume,
    Clock,
    TorrentLimit,
    Renderer,
    Stereo,
    ResetRenderer,
    VideoFrame,
    AspectRatio,
    PanScan,
    View,
    WindowSize,
    OnTop,
    Repeat,
    Presets,
    Short,
    Link,
    GoTime,
    GoFrame,
    JumpTo,
    Quality,
    Files,
    Playlist,
    PlaylistItem,
    RenamePlaylistItem,
    DeletePlaylistFiles,
    PlaylistOptions,
    ClearPlaylist,
    Recent,
    Favorites,
    ClearHistory,
    Captions,
    Online(Step),
    Audio,
    AudioControls,
    SubtitleControls,
    OpenDisc,
    Disc,
}
impl Panel {
    fn adjusting_tracks(self) -> bool {
        matches!(self, Self::AudioControls | Self::SubtitleControls)
    }

    fn renderer_menu(self) -> bool {
        matches!(self, Self::Renderer | Self::Stereo | Self::ResetRenderer)
    }

    fn framing(self) -> bool {
        matches!(self, Self::VideoFrame | Self::AspectRatio | Self::PanScan)
    }

    fn playlist_menu(self) -> bool {
        matches!(
            self,
            Self::Playlist
                | Self::PlaylistItem
                | Self::PlaylistOptions
                | Self::ClearPlaylist
                | Self::RenamePlaylistItem
                | Self::DeletePlaylistFiles
        )
    }

    fn editing(self) -> bool {
        matches!(
            self,
            Self::Link | Self::GoTime | Self::GoFrame | Self::RenamePlaylistItem | Self::Online(Step::Query)
        )
    }
}

const PLAYER_MIN_HEIGHT: i32 = 216;

fn audio_height(state: &State, panel: Panel, fullscreen: bool, maximized: bool) -> i32 {
    if state.load != 2 || state.audio_only == 0 || fullscreen || maximized {
        0
    } else if panel != Panel::None || state.control_bars & 12 != 0 {
        // Give menus and the information/statistics card room to scroll.
        420
    } else {
        PLAYER_MIN_HEIGHT
    }
}

fn flybar_available(state: &State, fullscreen: bool) -> bool {
    state.flybar_enabled != 0 && (fullscreen || state.caption_mode >= 2)
}

fn exit_on_app_switch(state: &State) -> bool {
    let pinned = match state.on_top {
        1 => true,
        2 => state.play == 2,
        3 => state.play == 2 && state.audio_only == 0,
        _ => false,
    };
    state.exit_focus != 0 && !pinned
}

fn toggle_maximize(w: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SW_RESTORE, ShowWindowAsync};

    // GPUI's Windows zoom_window only requests SW_MAXIMIZE. Client buttons
    // don't receive the native caption button's automatic restore behavior.
    if w.is_maximized()
        && let Ok(RawWindowHandle::Win32(handle)) =
            HasWindowHandle::window_handle(w).map(|h| h.as_raw())
    {
        // SAFETY: the HWND belongs to this live GPUI window.
        unsafe { ShowWindowAsync(handle.hwnd.get() as _, SW_RESTORE) };
    } else {
        w.zoom_window();
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Opening {
    #[default]
    Idle,
    Resolving,
    Choosing,
    Waiting(usize),
    Native(Instant),
}

impl Opening {
    fn loading(self, load: i32) -> bool {
        match self {
            Self::Idle => load == 1,
            Self::Choosing => false,
            Self::Resolving | Self::Waiting(_) | Self::Native(_) => true,
        }
    }

    fn opened(self, previous: &State, next: &State) -> bool {
        // Until the new graph is submitted, even a load transition or playlist
        // advance belongs to the previous source.
        next.load == 2
            && match self {
                Self::Idle => previous.load != 2 || previous.playlist_id != next.playlist_id,
                Self::Native(_) => true,
                Self::Resolving | Self::Choosing | Self::Waiting(_) => false,
            }
    }
}

// Keep each user selection separate while a graph is opening. DirectVobSub
// loads the first file of each selection, the internal renderer loads them all.
#[derive(Debug, PartialEq, Eq)]
enum CaptionBatch {
    Local(Vec<PathBuf>),
    Torrent(PathBuf, usize),
}

impl CaptionBatch {
    fn files(self, direct_vobsub: bool) -> impl Iterator<Item = (PathBuf, Option<usize>)> {
        let (mut files, id) = match self {
            Self::Local(files) => (files, None),
            Self::Torrent(path, id) => (vec![path], Some(id)),
        };
        if direct_vobsub {
            files.truncate(1);
        }
        let mut seen = std::collections::HashSet::new();
        files
            .into_iter()
            .map(move |path| (media::subtitle_path(&path), id))
            .filter(move |(path, _)| seen.insert(media::subtitle_key(path)))
    }
}

// BLOOD_LAUNCH_POLICY_BEGIN
#[cfg(feature = "blood-backend")]
#[derive(Debug, PartialEq, Eq)]
enum BloodLaunchRoute {
    None,
    Captions,
    Replace,
    Append,
    AppendAndPlay,
    PlayCurrent,
    UnsupportedCompanions,
    Invalid,
}

#[cfg(feature = "blood-backend")]
fn blood_launch_route(selection: i32, groups: i32, first_groups: i32, sources: usize, audio: usize, subtitles: usize) -> BloodLaunchRoute {
    if sources == 0 && audio != 0 {
        return BloodLaunchRoute::UnsupportedCompanions;
    }
    if sources != 0 {
        let wanted = i32::from(audio != 0) | (i32::from(subtitles != 0) << 1);
        if groups < 0 || first_groups < 0 { return BloodLaunchRoute::Invalid; }
        // Multi-file native mode does not group tracks. Preserve explicitly
        // requested companions by grouping them with the first source instead.
        if groups != wanted && !(sources > 1 && groups == 0 && first_groups == wanted) {
            return BloodLaunchRoute::UnsupportedCompanions;
        }
    }
    match selection {
        0 if sources == 0 && subtitles != 0 => BloodLaunchRoute::Captions,
        0 => BloodLaunchRoute::None,
        1 if sources > 0 => BloodLaunchRoute::Replace,
        2 if sources > 0 => BloodLaunchRoute::Append,
        3 if sources > 0 => BloodLaunchRoute::AppendAndPlay,
        4 if sources == 0 => BloodLaunchRoute::PlayCurrent,
        _ => BloodLaunchRoute::Invalid,
    }
}

#[cfg(feature = "blood-backend")]
fn blood_valid_source(source: &str) -> bool {
    !source.trim().trim_matches('"').is_empty()
}

#[cfg(feature = "blood-backend")]
fn blood_first_added(before: &[(u32, String, String, bool)], after: &[(u32, String, String, bool)]) -> Option<u32> {
    let old: std::collections::HashSet<u32> = before.iter().map(|row| row.0).collect();
    after.iter().find(|row| !row.3 && !old.contains(&row.0)).map(|row| row.0)
}

#[cfg(feature = "blood-backend")]
#[derive(Default)]
struct BloodLaunchLease { pending: bool }
#[cfg(feature = "blood-backend")]
impl BloodLaunchLease {
    fn hold(&mut self) { self.pending = true; }
    fn consumed(&mut self) { self.pending = false; }
    fn supersede(&mut self) { self.pending = false; }
    fn discard(&mut self) {
        self.pending = false;
        mpc_blood_ui::discard_launch_mode();
    }
    fn cancel(&mut self) {
        if self.pending { mpc_blood_ui::discard_launch_mode(); }
        self.pending = false;
    }
}
// BLOOD_LAUNCH_POLICY_END

#[derive(Default)]
struct SourceSession {
    generation: u64,
    opening: Opening,
    fullscreen: bool,
    subtitle_job: Option<usize>,
    online_subtitles: Vec<tempfile::TempPath>,
    // Match native providers to the original torrent entry without parsing a
    // cache directory name. A new video/session drops the old associations.
    torrent_subtitles: std::collections::HashMap<usize, PathBuf>,
    // A torrent caption may finish before its video graph opens. Retain its
    // entry ID so the cache filename never becomes the visible track title.
    pending_subtitles: Vec<CaptionBatch>,
    opening_item: Option<u32>,
    recent_member: Option<String>,
    pending_tracks: Option<open_media::Tracks>,
    #[cfg(feature = "blood-backend")]
    blood_launch: BloodLaunchLease,
}

impl SourceSession {
    fn take_opening_subtitles(&mut self, playlist_id: u32) -> Vec<CaptionBatch> {
        if self
            .opening_item
            .take()
            .is_some_and(|item| item != playlist_id)
        {
            // The native playlist advanced before we saw the first loaded
            // graph. Invalidate pending dialogs and downloads as well.
            self.reset();
        }
        std::mem::take(&mut self.pending_subtitles)
    }

    fn queue_local(&mut self, files: Vec<PathBuf>) {
        if !files.is_empty() {
            self.pending_subtitles.push(CaptionBatch::Local(files));
        }
    }

    fn picker_matches(
        &self,
        generation: u64,
        target: Option<u32>,
        state: &State,
        same_path: bool,
    ) -> bool {
        self.generation == generation
            && (target.is_none() || (same_path && self.track_target(state) == target))
    }

    // Playlist navigation can change the native item without changing the
    // streaming session. Pickers opened before the first graph still belong
    // to the first choice of the same session.
    fn track_target(&self, state: &State) -> Option<u32> {
        (self.opening == Opening::Idle && state.load == 2).then_some(state.playlist_id)
    }

    // A picker belongs to the source and its first choice, even when the
    // native graph starts or finishes opening while the dialog is visible.
    fn reset(&mut self) {
        #[cfg(feature = "blood-backend")]
        self.blood_launch.cancel();
        *self = Self {
            generation: self.generation + 1,
            ..Self::default()
        };
    }

    fn fail(&mut self, source: &str, entries: &[Entry]) -> bool {
        let archive = media::is_archive(source);
        // A worker can report the same failure after the native graph has
        // already failed. Don't cover the chooser or reset it a second time.
        if archive && self.opening == Opening::Choosing {
            return false;
        }
        self.reset();
        // Keep the archive listing alive, but retire the failed graph and its
        // pending tracks. A late load transition must not replace the archive.
        if archive
            && entries
                .iter()
                .filter(|e| e.kind == EntryKind::Video)
                .nth(1)
                .is_some()
        {
            self.opening = Opening::Choosing;
        }
        true
    }

    fn select(&mut self, id: usize) -> bool {
        if self.opening == Opening::Waiting(id) {
            return false;
        }
        if !matches!(self.opening, Opening::Resolving | Opening::Choosing) {
            self.reset();
        }
        self.opening = Opening::Waiting(id);
        true
    }
}

fn torrent_track_names(entries: &[Entry], id: usize, video: Option<usize>) -> (&str, &str) {
    fn leaf(name: &str) -> &str {
        name.rsplit(['/', '\\']).next().unwrap_or(name)
    }
    let Some(track) = entries
        .iter()
        .find(|e| e.id == id && e.kind == EntryKind::Subtitle)
    else {
        return ("", "");
    };
    let name = leaf(&track.name);
    let duplicate = entries.iter().any(|e| {
        e.id != id && e.kind == EntryKind::Subtitle && name.eq_ignore_ascii_case(leaf(&e.name))
    });
    let movie = entries
        .iter()
        .find(|e| Some(e.id) == video && e.kind == EntryKind::Video)
        .map_or("", |e| leaf(&e.name));
    (if duplicate { &track.name } else { name }, movie)
}

#[derive(Clone, PartialEq)]
enum Command {
    Ui(Action),
    FullscreenWithoutModeChange,
    Show(Panel),
    File(bool),
    GoTo,
    Jump,
    JumpTarget(usize),
    AddFiles,
    PlayItem(u32),
    PlaylistEdit(u32),
    PlaylistItem(u32),
    CopyPlaylistPath,
    PastePlaylist,
    RevealPlaylistItem,
    SavePlaylistLabel,
    ReviewPlaylistDelete,
    ConfirmPlaylistDelete,
    SelectPlaylist(bool),
    Link,
    Video(usize),
    TorrentSub(usize),
    Sidecar(PathBuf),
    Track(TrackKind, i32, Option<PathBuf>),
    LoadAudio,
    Adjust(u32),
    Page(Page),
    About,
    Properties(Option<u32>),
    MediaInfo,
    OpenArchive,
    Shuffle,
    Library(sessions::Tab),
    PlaySession(sessions::Tab, usize),
    ConfirmClearHistory,
    Resync,
    Capture,
    Shaders,
    ShaderSelector,
    Help,
    OpenMedia,
    OpenFolder,
    DiscFolder,
    DiscImage,
    Optical(u16),
    RefreshDiscs,
    RefreshSubtitles,
    Online(subsource::Choice),
    Navigation,
    PlaylistTabs(u32),
    SaveCopy,
    SavePlaylist,
    SaveSubtitle,
    SaveImage(bool),
    AfterPlayback(u32),
    Playback(u32),
    RateStep(i32),
    Volume(u32),
    Clock(ClockOption),
    TorrentLimit(u32),
    Renderer(u32),
    Frame(u32),
    View(u32),
    Repeat(u32),
    Disc(u32),
    ActiveFilters(Option<usize>),
    TrackStyles,
    Tuner,
    PanScan,
    Preset(usize),
    Cancel,
    Retry,
    CloseFile,
}
fn present_tray(w: &mut Window, rows: usize) -> bool {
    Backend::present_tray(w, rows)
}

fn tray_needs_player(command: Option<&Command>) -> bool {
    !matches!(
        command,
        Some(
            Command::Playback(887..=890)
                | Command::CloseFile
                | Command::Ui(
                    Action::TogglePlay
                        | Action::ToggleMute
                        | Action::Next
                        | Action::Previous
                        | Action::Close
                )
        )
    )
}

struct Player {
    #[cfg(feature = "blood-backend")]
    surface: mpc_blood_ui::Surface,
    services: Services,
    overlay: Overlay,
    focus: FocusHandle,
    link: Entity<Input>,
    jump: crate::jump::Jump,
    panel: Panel,
    menu_keys: menu_keys::MenuKeys,
    quick_snapshot: sessions::Snapshot,
    start_snapshot: Option<sessions::Snapshot>,
    quick_error: Option<String>,
    opening_tray: Option<Task<()>>,
    destinations: jump_targets::Destinations,
    playback: PlaybackMenu,
    menu_summary: String,
    menu_volume: prefs::Slider,
    menu_rate: prefs::Slider,
    renderer: RendererControls,
    next_renderer_update: Option<Instant>,
    framing: VideoFraming,
    disc_sources: open_media::DiscSources,
    disc_scan: Option<Task<()>>,
    state: State,
    logo: Option<std::sync::Arc<RenderImage>>,
    source: String,
    title: String,
    display_title: String,
    media_title: String,
    web_video: online_video::Video,
    session: SourceSession,
    chapters: Vec<(u64, String)>,
    entries: Vec<Entry>,
    playlist: Vec<(u32, String, String, bool)>,
    playlist_paths: std::collections::HashMap<u32, String>,
    playlist_options: PlaylistOptions,
    playlist_item: Option<u32>,
    playlist_selection: playlist_edit::Selection,
    playlist_scroll: ScrollHandle,
    playlist_label: Entity<Input>,
    deletion: Option<crate::backend::Deletion>,
    playlist_search: Entity<Input>,
    playlist_query: String,
    selected: Option<(usize, u64)>,
    availability: Vec<(f64, f64)>,
    transfer: String,
    swarm: Option<(u64, mpc_stream::Swarm)>,
    notice: Option<(String, Instant)>,
    saved: Option<PathBuf>,
    local: Vec<PathBuf>,
    picker: track_picker::Picker,
    online: subsource::Picker,
    tracks: Vec<prefs::Track>,
    track_controls: TrackControls,
    next_track_update: Option<Instant>,
    picking_media: bool,
    message: String,
    error: String,
    last_input: Instant,
    last_mouse: Point<Pixels>,
    flybar_hovered: bool,
    pending_flybar_tab: Option<bool>,
    // Pre-press graph state, only needed if the click becomes a different gesture.
    click_restore: Option<i32>,
    diagnostics: Vec<(String, String)>,
    next_diagnostics: Option<Instant>,
    press: Option<Point<Pixels>>,
    right_button: bool,
    right_press: Option<Point<Pixels>>,
    preview: Option<(u64, std::sync::Arc<RenderImage>)>,
    preview_request: Option<(u64, u64, Instant)>,
    force_hide: bool,
    hidden: bool,
    compact_audio: bool,
    was_active: bool,
}

impl Player {
    fn new(services: Services, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let link = cx.new(Input::new);
        let theme = services.prefs.read(cx).theme().clone();
        crate::alerts::set_theme(&theme);
        let playlist_theme = services.prefs.read(cx).themes().player.clone();
        #[cfg(not(feature = "blood-backend"))]
        mpc_osd::set_theme(&playlist_theme, services.prefs.read(cx).appearance().reduce_transparency);
        let playlist_search = cx.new(Input::new);
        playlist_search.update(cx, |input, cx| {
            input.set_theme(&playlist_theme, cx);
            input.set_placeholder("Search playlist", cx);
        });
        Self::init_playlist_search(&playlist_search, window, cx);
        let playlist_label = cx.new(Input::new);
        playlist_label.update(cx, |input, cx| {
            input.set_theme(&theme, cx);
            input.set_placeholder("Playlist entry name", cx);
        });
        link.update(cx, |i, cx| {
            i.set_theme(&theme, cx);
            i.set_placeholder("Paste a magnet link or media URL", cx)
        });
        cx.observe(&services.updates, |this, updates, cx| {
            let updates = updates.read(cx);
            if !updates.automatic {
                return;
            }
            let message = match &updates.status {
                updates::Status::Available(version) => {
                    format!("MPC-REDUX {version} is available. Open About to view the release.")
                }
                updates::Status::Scheduled => {
                    "MPC-REDUX will update after you close the player.".into()
                }
                updates::Status::InstallFailed => {
                    "Couldn’t schedule the update. Open About to try again.".into()
                }
                _ => return,
            };
            this.show_notice(message);
            cx.notify();
        })
        .detach();
        let mut torrent = services.engine.downloads().torrent();
        services.stream.send(Request::ConfigureTorrent(torrent.clone()));
        cx.observe(&services.prefs, move |this, store, cx| {
            this.start_snapshot = None;
            let next = this.services.engine.downloads().torrent();
            if torrent != next {
                torrent = next;
                this.services.stream.send(Request::ConfigureTorrent(torrent.clone()));
            }
            this.services
                .engine
                .seek_options(store.read(cx).appearance());
            let theme = store.read(cx).theme().clone();
            crate::alerts::set_theme(&theme);
            let playlist_theme = store.read(cx).themes().player.clone();
            #[cfg(not(feature = "blood-backend"))]
            mpc_osd::set_theme(&playlist_theme, store.read(cx).appearance().reduce_transparency);
            this.link.update(cx, |i, cx| i.set_theme(&theme, cx));
            this.playlist_search
                .update(cx, |i, cx| i.set_theme(&playlist_theme, cx));
            this.playlist_label
                .update(cx, |i, cx| i.set_theme(&theme, cx));
            cx.notify();
        })
        .detach();
        let mut player = Self {
            #[cfg(feature = "blood-backend")]
            surface: Default::default(),
            services,
            overlay: Overlay::default(),
            focus,
            link,
            jump: Default::default(),
            panel: Panel::None,
            menu_keys: Default::default(),
            quick_snapshot: Default::default(),
            start_snapshot: None,
            quick_error: None,
            opening_tray: None,
            destinations: Default::default(),
            playback: PlaybackMenu::default(),
            menu_summary: String::new(),
            menu_volume: prefs::Slider::new(cx),
            menu_rate: prefs::Slider::new(cx),
            framing: VideoFraming::default(),
            renderer: Default::default(),
            next_renderer_update: None,
            disc_sources: Default::default(),
            disc_scan: None,
            state: State::default(),
            logo: None,
            source: String::new(),
            title: APP_NAME.into(),
            display_title: APP_NAME.into(),
            media_title: String::new(),
            web_video: Default::default(),
            session: SourceSession::default(),
            chapters: vec![],
            entries: vec![],
            playlist: vec![],
            playlist_paths: Default::default(),
            playlist_options: Default::default(),
            playlist_item: None,
            playlist_selection: Default::default(),
            playlist_scroll: ScrollHandle::new(),
            playlist_label,
            deletion: None,
            playlist_search,
            playlist_query: String::new(),
            selected: None,
            availability: vec![],
            transfer: String::new(),
            swarm: None,
            notice: None,
            saved: None,
            local: vec![],
            picker: Default::default(),
            online: Default::default(),
            tracks: vec![],
            track_controls: TrackControls::default(),
            next_track_update: None,
            picking_media: false,
            message: String::new(),
            error: String::new(),
            last_input: Instant::now(),
            last_mouse: point(px(0.), px(0.)),
            flybar_hovered: false,
            pending_flybar_tab: None,
            click_restore: None,
            diagnostics: vec![],
            next_diagnostics: None,
            press: None,
            right_button: false,
            right_press: None,
            preview: None,
            preview_request: None,
            force_hide: false,
            hidden: false,
            compact_audio: false,
            was_active: true,
        };
        open_media::launch(&mut player, false, cx);
        cx.spawn_in(window, async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(if cfg!(feature = "blood-backend") { 10 } else { 30 }))
                    .await;
                if !matches!(
                    cx.update(|w, cx| weak.update(cx, |p, cx| p.tick(w, cx))),
                    Ok(Ok(()))
                ) {
                    break;
                }
            }
        })
        .detach();
        player
    }
    fn wake(&mut self) {
        self.force_hide = false;
        self.last_input = Instant::now();
        self.hidden = false;
    }
    fn flybar_visible(&self, state: &State, w: &Window, cx: &App) -> bool {
        flybar_available(state, w.is_fullscreen())
            && !self.session.opening.loading(state.load)
            && !self.force_hide
            && self.panel == Panel::None
            && self.error.is_empty()
            && self.message.is_empty()
            && (state.flybar_pinned != 0
                || self.flybar_hovered && w.is_window_hovered()
                || w.last_input_was_keyboard()
                    && (self.pending_flybar_tab.is_some()
                        || self
                            .overlay
                            .flybar_focus_handle()
                            .is_some_and(|f| f.contains_focused(w, cx))))
    }
    fn reset_opening(&mut self) {
        self.session.reset();
        self.message.clear();
    }
    fn clear_selection(&mut self) {
        if self.selected.take().is_some() {
            self.services.engine.command(804)
        }
        self.availability.clear();
        self.transfer.clear();
        self.swarm = None;
        self.notice = None;
        self.saved = None;
    }
    fn fail_opening(&mut self, message: String) {
        if !self.session.fail(&self.source, &self.entries) {
            return;
        }
        self.message.clear();
        self.error = message;
        if media::is_archive(&self.source) {
            self.services.stream.send(Request::ReleaseArchiveVideo);
            self.clear_selection();
            self.set_panel(Panel::None);
            self.wake();
        }
    }
    fn replace_source(&mut self, source: String) {
        self.clear_selection();
        self.services.stream.send(Request::Cancel);
        self.entries.clear();
        self.reset_opening();
        self.set_panel(Panel::None);
        self.error.clear();
        self.click_restore = None;
        self.source = source;
    }
    fn open_paths(&mut self, paths: &[PathBuf], append: bool) {
        self.open_selection(paths, append, None);
    }
    fn open_selection(
        &mut self,
        paths: &[PathBuf],
        append: bool,
        tracks: Option<open_media::Tracks>,
    ) {
        let (videos, subtitles) = media::split_selection(paths);
        let paths = videos.as_slice();
        let Some(first) = paths.first() else {
            if !subtitles.is_empty() {
                let _ = self.load_captions(CaptionBatch::Local(subtitles));
            }
            return;
        };
        let source = first.to_string_lossy().into_owned();
        let append = append && self.state.load == 2 && self.selected.is_none();
        if paths.len() == 1 && !append {
            self.open_with_tracks(source, tracks);
            if self.error.is_empty() {
                self.session.queue_local(subtitles);
            }
        } else if paths.iter().any(|p| {
            media::is_torrent(&p.to_string_lossy())
                || media::http(&p.to_string_lossy())
                || media::is_archive(&p.to_string_lossy())
        }) {
            self.notice = Some((
                "Open an archive, torrent or URL separately from other videos.".into(),
                Instant::now() + Duration::from_secs(5),
            ));
        } else if append {
            if self.services.engine.files(paths, true, -1) {
                self.read_playlist();
                self.set_panel(Panel::Playlist);
            } else {
                self.error = "Could not add these files to the playlist.".into();
            }
        } else {
            self.replace_source(source);
            let start = tracks.map_or(-1, |t| t.start);
            let started = self.services.engine.files(paths, false, start);
            self.started(
                first
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                started,
            );
            if started {
                self.session.queue_local(subtitles);
            }
        }
    }
    #[cfg(feature = "blood-backend")]
    pub(super) fn supersede_blood_launch(&mut self) {
        // mpc_take_launch has already installed the new mode. Retire only the
        // old session's ownership without clearing that newly installed mode.
        self.session.blood_launch.supersede();
    }

    #[cfg(feature = "blood-backend")]
    fn blood_launch_error(&mut self, message: &str) {
        self.session.blood_launch.discard();
        self.error = message.into();
    }

    #[cfg(feature = "blood-backend")]
    fn blood_play_launch_item(&mut self, id: u32, captions: Vec<PathBuf>) {
        let path = self.services.engine.item_path(id);
        if path.is_empty() {
            self.blood_launch_error("The playlist item is no longer available.");
            return;
        }
        let title = Path::new(&path).file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.replace_source(path);
        let started = self.services.engine.play_item(id);
        if !started { self.session.blood_launch.discard(); }
        self.started(title, started);
        if started { self.session.queue_local(captions); }
    }

    #[cfg(feature = "blood-backend")]
    pub(super) fn open_blood_launch(&mut self, paths: &[PathBuf], append: bool, mut tracks: open_media::Tracks) {
        let (sources, captions) = media::split_selection(paths);
        if sources.first().is_some_and(|p| !blood_valid_source(&p.to_string_lossy())) {
            self.blood_launch_error("Enter a file or link to open.");
            return;
        }
        tracks.add_subtitles(captions);
        let (audio_count, subtitle_count) = tracks.companion_counts();
        let (before, _) = self.services.engine.playlist();
        let selection = mpc_blood_ui::launch_selection(append, sources.len(), before.len());
        let groups = if sources.is_empty() { 0 } else {
            mpc_blood_ui::launch_group_fields(sources.len(), audio_count, subtitle_count)
        };
        let first_groups = if sources.len() > 1 {
            mpc_blood_ui::launch_group_fields(1, audio_count, subtitle_count)
        } else { groups };
        match blood_launch_route(selection, groups, first_groups, sources.len(), audio_count, subtitle_count) {
            BloodLaunchRoute::None => self.session.blood_launch.discard(),
            BloodLaunchRoute::Captions => {
                self.session.blood_launch.discard();
                let captions = tracks.into_subtitles();
                let _ = self.load_captions(CaptionBatch::Local(captions));
            }
            BloodLaunchRoute::UnsupportedCompanions => self.blood_launch_error(
                "Choose one media file for external audio or subtitles."
            ),
            BloodLaunchRoute::Invalid => self.blood_launch_error("Could not process the launch selection."),
            BloodLaunchRoute::PlayCurrent => {
                let Some(id) = mpc_blood_ui::current_launch_entry() else {
                    self.blood_launch_error("There is no playable playlist item.");
                    return;
                };
                self.blood_play_launch_item(id, tracks.into_subtitles());
            }
            BloodLaunchRoute::Replace => {
                if sources.len() == 1 {
                    let source = sources[0].to_string_lossy().into_owned();
                    let needs_tracks = tracks.has_companions() || tracks.start >= 0;
                    self.open_with_tracks(source, needs_tracks.then_some(tracks));
                    if matches!(self.session.opening, Opening::Resolving | Opening::Choosing | Opening::Waiting(_)) {
                        self.session.blood_launch.hold();
                    } else if !self.error.is_empty() {
                        self.session.blood_launch.discard();
                    }
                } else {
                    let source = sources[0].to_string_lossy().into_owned();
                    if sources.iter().any(|p| media::is_torrent(&p.to_string_lossy()) || media::http(&p.to_string_lossy()) || media::is_archive(&p.to_string_lossy())) {
                        self.blood_launch_error("Open an archive, torrent or URL separately from other videos.");
                        return;
                    }
                    if tracks.has_companions() {
                        // The group ABI accepts one primary source. Open the
                        // first with its companions, then append remaining items.
                        self.open_with_tracks(source, Some(tracks));
                        if self.error.is_empty() && !self.services.engine.files(&sources[1..], true, -1) {
                            self.show_notice("The first item opened, but the remaining files could not be added.".into());
                        }
                    } else {
                        self.replace_source(source);
                        let started = self.services.engine.files(&sources, false, tracks.start);
                        if !started { self.session.blood_launch.discard(); }
                        self.started(sources[0].file_name().unwrap_or_default().to_string_lossy().into_owned(), started);
                    }
                }
            }
            route @ (BloodLaunchRoute::Append | BloodLaunchRoute::AppendAndPlay) => {
                if self.selected.is_some() || !self.entries.is_empty() {
                    self.blood_launch_error("Turn off Append while playing a temporary stream.");
                    return;
                }
                if sources.iter().any(|p| media::is_torrent(&p.to_string_lossy()) || media::http(&p.to_string_lossy()) || media::is_archive(&p.to_string_lossy())) {
                    self.blood_launch_error("Turn off Append to open a link, archive or torrent.");
                    return;
                }
                let grouped = tracks.has_companions();
                let added = if sources.len() == 1 || grouped {
                    tracks.append_to_playlist(&sources[0].to_string_lossy())
                } else {
                    self.services.engine.files(&sources, true, -1)
                };
                if !added {
                    self.blood_launch_error("Could not add these files to the playlist.");
                    return;
                }
                if grouped && sources.len() > 1 && !self.services.engine.files(&sources[1..], true, -1) {
                    self.blood_launch_error("The first item was added, but the remaining files could not be added.");
                    self.read_playlist();
                    return;
                }
                if route == BloodLaunchRoute::Append {
                    self.session.blood_launch.discard();
                    self.read_playlist();
                    self.set_panel(Panel::Playlist);
                    return;
                }
                let (after, _) = self.services.engine.playlist();
                let first_added = blood_first_added(&before, &after);
                let Some(id) = first_added else {
                    self.blood_launch_error("Files were added, but no playable new item was found.");
                    self.read_playlist();
                    return;
                };
                self.read_playlist();
                self.blood_play_launch_item(id, Vec::new());
            }
        }
    }

    fn open(&mut self, source: String) {
        self.open_with_tracks(source, None);
    }
    fn open_with_tracks(&mut self, source: String, tracks: Option<open_media::Tracks>) {
        let source = source.trim().trim_matches('"').to_owned();
        if source.is_empty() {
            return;
        }
        self.replace_source(source.clone());
        self.session.pending_tracks = tracks;
        self.session.opening = Opening::Resolving;
        if media::is_archive(&source) {
            let cfg = self.services.engine.downloads();
            self.services.stream.send(Request::Archive {
                path: PathBuf::from(source),
                seconds: cfg.archive_seconds,
                cap_mib: cfg.archive_cap_mib,
            });
        } else if media::is_torrent(&source) {
            self.services.stream.send(Request::Open { source });
        } else if media::direct_download(&source) {
            let cfg = self.services.engine.downloads();
            self.services.stream.send(Request::Http {
                source,
                folder: cfg.folder,
                connections: cfg.connections,
            });
        } else {
            let title = Path::new(&source)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            self.start(&source, title);
        }
    }
    fn start(&mut self, path: &str, title: String) {
        let started = match self.session.pending_tracks.take() {
            Some(tracks) => tracks.open(path),
            None => self.services.engine.open(path),
        };
        #[cfg(feature = "blood-backend")]
        {
            self.session.blood_launch.consumed();
            if !started { self.session.blood_launch.discard(); }
        }
        self.started(title, started);
    }
    fn started(&mut self, title: String, started: bool) {
        self.chapters.clear();
        self.tracks.clear();
        self.local.clear();
        self.picker = Default::default();
        self.display_title.clone_from(&title);
        self.media_title.clear();
        self.title = title;
        self.message.clear();
        self.error.clear();
        self.wake();
        if started {
            self.session.opening_item = Some(self.services.engine.state().playlist_id);
            self.session.opening = Opening::Native(Instant::now())
        } else {
            self.fail_opening("MPC-REDUX could not open this source.".into());
        }
    }
    fn stream_event(&mut self, event: Event) {
        match event {
            Event::HttpReady {
                url,
                name,
                total,
                ranged,
            } if self.session.opening == Opening::Resolving => {
                self.selected = Some((0, total.unwrap_or(0)));
                if !ranged {
                    self.notice=Some(("This link does not support range downloads. Downloading from the beginning with one connection.".into(),Instant::now()+Duration::from_secs(10)));
                }
                self.start(&url, name);
            }
            Event::NativeUrl if self.session.opening == Opening::Resolving => {
                self.start(&self.source.clone(), "Online video".into());
            }
            Event::Saved { path } => {
                if self.notice.is_none() {
                    self.notice = Some((
                        format!("Saved to {}", path.display()),
                        Instant::now() + Duration::from_secs(5),
                    ));
                }
                self.saved = Some(path);
            }
            Event::Opened { entries } if self.session.opening == Opening::Resolving => {
                self.entries = entries;
                let member = self.session.recent_member.take();
                if let Some(id) = crate::recent::select(&self.entries, member.as_deref()) {
                    self.choose(id);
                } else if self.entries.iter().any(|e| e.kind == EntryKind::Video) {
                    self.session.opening = Opening::Choosing;
                    self.message.clear();
                    self.set_panel(Panel::Files);
                } else {
                    self.reset_opening();
                    self.error = "No supported video files in this torrent.".into();
                }
            }
            Event::PlaybackReady { id, url, bytes }
                if self.session.opening == Opening::Waiting(id) =>
            {
                if let Some(entry) = self.entries.iter().find(|e| e.id == id) {
                    self.selected = Some((id, bytes));
                    self.availability.clear();
                    self.transfer.clear();
                    self.swarm = None;
                    self.notice = None;
                    self.saved = None;
                    self.start(&url, entry.name.clone());
                }
            }
            Event::CheckingCache { id, checked, total }
                if self.selected.is_some_and(|(selected, _)| selected == id) =>
            {
                self.transfer = format!(
                    "Checking cache   {} / {}",
                    media::size_label(checked),
                    media::size_label(total)
                );
            }
            Event::Progress {
                id,
                downloaded,
                total,
                bytes_per_second,
                swarm,
            } if self.selected.is_some_and(|(selected, _)| selected == id) => {
                if let Some(total) = total {
                    self.selected = Some((id, total));
                }
                self.swarm = swarm.map(|stats| (bytes_per_second, stats));
                self.transfer = if self.swarm.is_some() {
                    format!("{} / {}", media::size_label(downloaded), media::size_label(total.unwrap_or_default()))
                } else {
                    media::transfer_label(downloaded, total, bytes_per_second)
                };
            }
            Event::Buffered { id, span, capacity } => {
                if let Some((current, size)) = self.selected
                    && current == id
                {
                    self.transfer = format!(
                        "RAM buffer   {} / {}",
                        media::size_label(span.end.saturating_sub(span.start)),
                        media::size_label(capacity as u64)
                    );
                    self.availability = media::fractions(&[span], size);
                }
            }
            Event::VerifiedSpans { id, spans } => {
                if let Some((current, size)) = self.selected
                    && current == id
                {
                    self.availability = media::fractions(&spans, size);
                }
            }
            Event::SubtitleReady { id, path } if self.session.subtitle_job == Some(id) => {
                self.stop_subtitle_job();
                let _ = self.load_captions(CaptionBatch::Torrent(path, id));
            }
            Event::SubtitleFailed { id, message } if self.session.subtitle_job == Some(id) => {
                self.stop_subtitle_job();
                self.track_notice(format!("Could not download subtitles. {message}"));
            }
            Event::Error { message } => self.fail_opening(message),
            _ => {}
        }
    }
    fn choose(&mut self, id: usize) {
        if !self.session.select(id) {
            return;
        }
        self.error.clear();
        self.message.clear();
        self.set_panel(Panel::None);
        self.services.stream.send(Request::SelectVideo { id });
        // SelectVideo cancels the worker's previous subtitle request, including
        // one made in the chooser before the first video was selected.
        if let Some(id) = self.session.subtitle_job {
            self.services.stream.send(Request::DownloadSubtitle { id });
        }
    }
    fn stop_subtitle_job(&mut self) {
        if self.session.subtitle_job.take().is_some() && self.session.opening == Opening::Idle {
            self.message.clear();
        }
    }
    fn show_notice(&mut self, message: String) {
        self.wake();
        self.notice = Some((message, Instant::now() + Duration::from_secs(6)));
    }
    // None means the original graph went away. Do not change the replacement UI.
    fn load_captions(&mut self, batch: CaptionBatch) -> Option<bool> {
        if self.session.opening != Opening::Idle {
            self.picker.error = None;
            self.session.pending_subtitles.push(batch);
            if self.session.opening == Opening::Choosing && self.panel == Panel::None {
                self.set_panel(Panel::Files);
            }
            Some(true)
        } else if self.state.load == 2 && self.error.is_empty() {
            let loaded = self.attach_subtitles(self.state.playlist_id, [batch])?;
            if loaded {
                self.stop_subtitle_job();
            }
            Some(loaded)
        } else {
            self.track_notice("Open a video before loading subtitles.".into());
            Some(false)
        }
    }
    fn attach_subtitles(
        &mut self,
        playlist_id: u32,
        batches: impl IntoIterator<Item = CaptionBatch>,
    ) -> Option<bool> {
        let engine = &self.services.engine;
        let current = || self.session.track_target(&engine.state()) == Some(playlist_id);
        let controls = engine.track_controls().unwrap_or_default();
        if !current() {
            return None;
        }
        if controls.can_load_subtitle == 0 {
            self.track_notice("This video cannot load external subtitles.".into());
            return Some(false);
        }
        let files = batches
            .into_iter()
            .flat_map(|batch| batch.files(controls.direct_vobsub != 0));
        let report = track_picker::subtitle_report(
            files,
            &self.entries,
            self.selected.map(|(id, _)| id),
            current,
            |path, original, video| {
                engine.subtitle(playlist_id, &path.to_string_lossy(), original, video)
            },
        )?;
        self.session.torrent_subtitles.extend(report.torrents);
        self.picker.error = None;
        if let Some(message) = report.notice {
            self.track_notice(message);
        }
        Some(report.loaded)
    }
    fn tick(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Err(error) = graph_reports::poll(&self.services.prefs, w, cx) {
            self.show_notice(error.to_string());
        }
        let active = w.is_window_active();
        if !self.services.prefs.read(cx).is_open(cx) {
            self.services.engine.release_settings();
        }
        if self.was_active && !active {
            self.press = None;
            self.right_button = false;
            self.right_press = None;
            self.services.engine.hold(false, 0);
            self.click_restore = None;
            self.overlay.cancel();
        }
        self.was_active = active;
        let mut dirty = false;
        if self
            .notice
            .as_ref()
            .is_some_and(|(_, end)| Instant::now() >= *end)
        {
            self.notice = None;
            dirty = true;
        }
        while let Some(event) = self.services.stream.poll() {
            self.stream_event(event);
            dirty = true;
        }
        for _ in 0..32 {
            let id = self.services.engine.next();
            if id == 0 {
                break;
            }
            self.native_command(id, w, cx);
            if matches!(
                self.panel,
                Panel::VideoTracks | Panel::More | Panel::Short
            ) && matches!(id, 887..=896 | 967 | 2400..=2499 | 0x10013)
            {
                self.playback = self.services.engine.playback_menu();
            }
            dirty = true;
        }
        if let Some((generation, ms, start)) = self.preview_request {
            if self.session.generation != generation || start.elapsed() > Duration::from_millis(850)
            {
                if self.session.generation == generation {
                    self.services.engine.end_preview();
                }
                self.preview_request = None;
            } else if start.elapsed() >= Duration::from_millis(75)
                && let Some(image) = self.services.engine.preview_frame()
            {
                self.services.engine.end_preview();
                self.preview = Some((ms, image));
                self.preview_request = None;
                dirty = true;
            }
        }
        let next = self.services.engine.state();
        #[cfg(feature = "blood-backend")]
        {
            if next.load != 2 || next.audio_only != 0 {
                self.surface.clear(w);
            } else {
                dirty |= self.surface.changed(w);
            }
        }
        if self.state.logo_revision != next.logo_revision {
            if let Some(old) = self.logo.take() {
                let _ = w.drop_image(old);
            }
            self.logo = self.services.engine.player_logo();
            dirty = true;
        }
        let loaded = next.load == 2;
        if !loaded || self.state.playlist_id != next.playlist_id {
            self.click_restore = None;
            // A stream ordinal belongs to one graph only.
            if matches!(
                self.panel,
                Panel::VideoTracks | Panel::Repeat | Panel::JumpTo | Panel::Quality
            ) || self.panel.framing()
                || self.panel.renderer_menu()
                || self.panel.adjusting_tracks()
                || (self.picker.has_graph() && self.panel.track_kind().is_some())
            {
                self.show(Panel::None, w, cx);
            }
        }
        if self.panel.renderer_menu()
            && self
                .next_renderer_update
                .is_none_or(|t| Instant::now() >= t)
        {
            let previous = self.renderer;
            if !self.read_renderer() {
                self.show(Panel::None, w, cx);
                dirty = true;
            } else {
                dirty |= previous != self.renderer;
            }
        }
        if (self.panel.adjusting_tracks() || self.panel.track_kind().is_some())
            && self.next_track_update.is_none_or(|t| Instant::now() >= t)
        {
            let previous = self.track_controls;
            self.read_track_controls();
            dirty |= previous != self.track_controls;
        }
        // The native renderer can also change via hotkeys or the web interface.
        // Only query its transform state while these controls are visible.
        if self.panel.framing() {
            match self.services.engine.video_framing() {
                Some(frame) if self.framing != frame => {
                    self.framing = frame;
                    dirty = true;
                }
                None => self.show(Panel::None, w, cx),
                _ => {}
            }
        }
        // MPC-BE's Info and Statistics bars are clipped with the owner. Reuse
        // their formatted metadata and renderer counters in the GPUI surface.
        if !loaded || next.control_bars & 12 == 0 {
            self.diagnostics.clear();
            self.next_diagnostics = None;
        } else if self.state.control_bars != next.control_bars
            || self.next_diagnostics.is_none_or(|t| Instant::now() >= t)
        {
            let mut lines = vec![];
            if next.control_bars & 4 != 0 {
                lines.extend(self.services.engine.information(false));
            }
            if next.control_bars & 8 != 0 {
                lines.extend(self.services.engine.information(true));
            }
            dirty |= lines != self.diagnostics;
            self.diagnostics = lines;
            self.next_diagnostics = Some(Instant::now() + Duration::from_millis(500));
        }
        if w.is_fullscreen() && next.exit_end != 0 && self.state.ended == 0 && next.ended != 0 {
            w.toggle_fullscreen()
        }
        let compact = self.services.engine.audio_height(audio_height(
            &next,
            self.panel,
            w.is_fullscreen(),
            w.is_maximized(),
        ));
        if self.compact_audio != compact {
            self.compact_audio = compact;
            self.wake();
            dirty = true;
        }
        self.services.engine.sync(
            loaded,
            self.panel.editing() || self.playlist_search_focused(w, cx),
            self.playlist_input(),
            w,
            cx,
        );
        self.services.engine.update_taskbar(&next);
        let opened = self.session.opening.opened(&self.state, &next);
        if opened && !cfg!(feature = "blood-backend") {
            self.web_video = online_video::Video::read();
        } else if !loaded && self.state.load == 2 {
            self.web_video = Default::default();
        }
        if loaded
            && next.duration > 0
            && (opened || self.state.duration != next.duration)
            && let Some((id, _)) = self.selected
            && media::is_archive(&self.source)
        {
            self.services.stream.send(Request::ArchiveDuration {
                id,
                ms: next.duration as u64,
            });
        }
        if opened
            && self.selected.is_none()
            && !media::http(&self.source)
            && !media::is_torrent(&self.source)
        {
            let path = self.services.engine.path();
            let path_changed = !path.is_empty() && path != self.source;
            if path_changed || self.state.playlist_id != next.playlist_id {
                if path_changed {
                    self.source = path;
                }
                if self.session.opening == Opening::Idle {
                    self.reset_opening();
                }
                self.local.clear();
                self.picker = Default::default();
                self.tracks.clear();
            }
            if self.panel == Panel::Playlist {
                self.read_playlist();
            }
        }
        if opened
            || loaded
                && (next.title_style != self.state.title_style
                    || next.seek_style != self.state.seek_style)
        {
            // Keep the selected name for loopback streams. The native graph only sees a private endpoint.
            let selected = if !self.web_video.title.is_empty() {
                Some(self.web_video.title.as_str())
            } else if self.selected.is_some()
                || media::http(&self.source)
                || media::is_torrent(&self.source)
            {
                Some(self.title.as_str())
            } else {
                None
            };
            let title = match (next.title_style, selected) {
                (0, _) => String::new(),
                (_, Some(name)) => name.to_owned(),
                (style, None) => self.services.engine.bar(style),
            };
            (self.display_title, self.media_title) =
                if next.seek_style != 0 && !self.web_video.title.is_empty() {
                    (self.web_video.title.clone(), self.web_video.byline())
                } else {
                    media::playback_header(next.seek_style, selected, |style| {
                        self.services.engine.bar(style)
                    })
                };
            if title.is_empty() {
                w.set_window_title(APP_NAME)
            } else {
                w.set_window_title(&format!("{title} · {APP_NAME}"))
            }
        }
        if opened {
            self.start_snapshot = None;
            if self.selected.is_some() && self.session.opening_item == Some(next.playlist_id) {
                sessions::remember_stream(&self.source, &self.title);
            }
            let fullscreen = std::mem::take(&mut self.session.fullscreen);
            if (next.launch_fullscreen != 0 || fullscreen && next.audio_only == 0)
                && !w.is_fullscreen()
            {
                // Launch fullscreen is already handled by CheckMediaInfoFps.
                self.services
                    .engine
                    .toggle_fullscreen(w, next.launch_fullscreen == 0);
            }
            self.session.opening = Opening::Idle;
            self.message.clear();
            let pending = self.session.take_opening_subtitles(next.playlist_id);
            if !pending.is_empty() {
                let _ = self.attach_subtitles(next.playlist_id, pending);
            }
            self.chapters = self
                .services
                .engine
                .chapters()
                .into_iter()
                .map(|c| (c.start_ms, c.title))
                .collect();
            self.refresh(false, cx);

            dirty = true;
        } else if let Opening::Native(since) = self.session.opening {
            if next.load == 0 && since.elapsed() > Duration::from_millis(800) {
                let mut message = self.services.engine.status();
                if message.is_empty() {
                    message = "Playback could not start.".into()
                }
                self.fail_opening(message);
                dirty = true;
            }
        }
        if !loaded && self.state.load == 2 {
            self.start_snapshot = None;
            self.refresh(false, cx);
            dirty = true;
        }
        let idle = match (w.is_fullscreen(), next.timeout) {
            (true, -1) => false,
            (true, n) if n > 0 => self.last_input.elapsed() >= Duration::from_secs(n as u64),
            _ => self.last_input.elapsed() >= Duration::from_millis(2200),
        };
        let hide = !self.web_video.expanded && !self.session.opening.loading(next.load) && (self.force_hide
            || !self.compact_audio
                && next.play == 2
                && self.panel == Panel::None
                && self.error.is_empty()
                && self.message.is_empty()
                && !self.overlay.busy()
                && (w.is_fullscreen() && next.show_bars == 0 || idle));
        // Windows reports mouse leave via the window hover flag, even when
        // the last hitbox was an occluding button. Require fresh movement on open.
        if opened || !w.is_window_hovered() || !flybar_available(&next, w.is_fullscreen()) {
            dirty |= std::mem::take(&mut self.flybar_hovered);
        }
        let flybar = self.flybar_visible(&next, w, cx);
        if hide
            && (w.is_fullscreen() || next.hide_cursor != 0)
            && active
            && !(flybar && self.flybar_hovered)
        {
            self.services.engine.hide_cursor();
        }
        if self.hidden != hide {
            self.hidden = hide;
            dirty = true;
        }
        if self.state != next
            && (!hide
                || self.state.load != next.load
                || self.state.flybar_enabled != next.flybar_enabled
                || self.state.flybar_pinned != next.flybar_pinned
                || self.state.caption_mode != next.caption_mode)
        {
            dirty = true;
        }
        if matches!(self.panel, Panel::More | Panel::Short)
            && (self.state.load != next.load || self.state.playlist_id != next.playlist_id)
        {
            self.read_menu();
        }
        self.state = next;
        if matches!(self.panel, Panel::JumpTo | Panel::Quality) {
            dirty |= self.refresh_jump(false);
        }
        if self.panel.track_kind().is_some() {
            dirty |= self.refresh_picker(opened, cx);
        }
        if dirty {
            cx.notify()
        }
    }
    fn refresh(&mut self, opening: bool, cx: &mut Context<Self>) {
        let snapshot = self
            .services
            .engine
            .settings(opening || self.services.prefs.read(cx).is_open(cx));
        self.services
            .prefs
            .update(cx, |s, cx| s.replace(snapshot, cx));
    }
    fn read_renderer(&mut self) -> bool {
        let Some(controls) = self.services.engine.renderer_controls() else {
            return false;
        };
        self.renderer = controls;
        // Query third-party presenters only while the menu is open.
        self.next_renderer_update = Some(Instant::now() + Duration::from_millis(250));
        true
    }
    fn read_track_controls(&mut self) {
        self.track_controls = self.services.engine.track_controls().unwrap_or_default();
        self.next_track_update = Some(Instant::now() + Duration::from_millis(250));
    }
    fn read_menu(&mut self) {
        self.playback = self.services.engine.playback_menu();
        self.playlist_options = self.services.engine.playlist_options();
        self.menu_summary = file_info::menu_summary();
    }

    fn set_panel(&mut self, panel: Panel) {
        // Source changes (including asynchronous file choice) start a new route.
        self.menu_keys = Default::default();
        self.apply_panel(panel);
    }

    fn apply_panel(&mut self, panel: Panel) {
        self.menu_volume.stop();
        self.menu_rate.stop();
        if matches!(panel, Panel::More | Panel::Short) {
            self.read_menu();
        }
        if matches!(self.panel, Panel::Online(_)) {
            self.online.cancel();
            if !matches!(panel, Panel::Online(_)) {
                self.online = Default::default();
            }
        }
        self.quick_error = None;
        // Keep the exact history revision being confirmed. Only a new
        // menu (including a return from confirmation) reads the library.
        match panel {
            Panel::Recent => self.quick_snapshot = sessions::quick(sessions::Tab::History),
            Panel::Favorites => self.quick_snapshot = sessions::quick(sessions::Tab::Files),
            Panel::ClearHistory => {}
            _ if self.panel.quick_menu() => self.quick_snapshot = Default::default(),
            _ => {}
        }
        if panel == Panel::Files && self.session.opening == Opening::Choosing {
            self.error.clear();
        }
        if matches!(self.panel, Panel::JumpTo | Panel::Quality) {
            self.destinations.clear();
        }
        self.panel = panel;
        self.services.engine.set_menu_keys(
            panel.uses_menu_keys()
                || (self.menu_keys.parent().is_some()
                    && matches!(panel, Panel::Playlist | Panel::DeletePlaylistFiles)),
        );
        if matches!(panel, Panel::JumpTo | Panel::Quality) {
            self.refresh_jump(true);
        }
    }

    fn show(&mut self, panel: Panel, w: &mut Window, cx: &mut Context<Self>) {
        if panel == Panel::Online(Step::Query) && !matches!(self.panel, Panel::Online(_)) {
            if !self.start_subsource() {
                cx.notify();
                return;
            }
        }
        if panel == Panel::ClearHistory
            && (self.panel != Panel::Recent || self.quick_snapshot.history.is_empty())
        {
            return;
        }
        if panel != Panel::DeletePlaylistFiles {
            self.deletion = None;
        }
        let panel = if panel == Panel::Playlist && !self.entries.is_empty() {
            Panel::Files
        } else {
            panel
        };
        if panel == Panel::Playlist {
            if !self.panel.playlist_menu() {
                self.playlist_selection = Default::default();
                self.clear_playlist_search(cx);
            }
            self.read_playlist();
        }
        if panel == Panel::RenamePlaylistItem {
            let Some(id) = self.playlist_selection.single() else {
                return;
            };
            let Some(row) = self.playlist.iter().find(|row| row.0 == id) else {
                return;
            };
            if self.playlist_options.explorer() || row.3 || self.selected.is_some() {
                return;
            }
            self.playlist_item = Some(id);
            self.playlist_label
                .update(cx, |input, cx| input.reset(row.1.clone(), cx));
        }
        if panel == Panel::VideoTracks {
            self.playback = self.services.engine.playback_menu();
        }
        if panel.renderer_menu() {
            if !self.read_renderer() {
                self.show(Panel::None, w, cx);
                return;
            }
        }
        if panel.framing() {
            let Some(frame) = self.services.engine.video_framing() else {
                self.show(Panel::None, w, cx);
                return;
            };
            self.framing = frame;
        }
        if panel.adjusting_tracks() || panel.track_kind().is_some() {
            self.read_track_controls();
        }
        if panel == Panel::OpenDisc {
            self.disc_sources = open_media::DiscSources::current();
            self.scan_discs(cx);
        } else {
            self.disc_scan = None;
        }
        self.menu_keys = self.menu_keys.transition(self.panel, panel);
        self.apply_panel(panel);
        self.services.engine.sync(
            self.state.load == 2,
            panel.editing(),
            self.playlist_input(),
            w,
            cx,
        );
        if panel == Panel::RenamePlaylistItem {
            w.focus(&self.playlist_label.read(cx).focus.clone(), cx);
        } else if panel.editing() {
            self.jump.error = None;
            let (value, hint) = match panel {
                Panel::Online(Step::Query) => (self.online.query.clone(), "Movie or TV series title"),
                Panel::GoTime => (self.jump.initial(false), "hh:mm:ss.mmm"),
                Panel::GoFrame => (self.jump.initial(true), "Frame, fps"),
                _ => (String::new(), "Paste a magnet link or media URL"),
            };
            self.link.update(cx, |i, cx| {
                i.set_placeholder(hint, cx);
                i.reset(value, cx);
            });
            w.focus(&self.link.read(cx).focus.clone(), cx);
        } else {
            w.focus(&self.focus, cx);
        }
        self.picker = Default::default();
        self.local.clear();
        if panel.track_kind().is_some() {
            self.refresh_picker(true, cx);
        }
    }
    fn scan_discs(&mut self, cx: &mut Context<Self>) {
        if !self.disc_sources.optical || self.disc_sources.scanning {
            return;
        }
        self.disc_sources.scanning = true;
        let scan = cx
            .background_executor()
            .spawn(async { open_media::DiscSources::scan() });
        self.disc_scan = Some(cx.spawn(async move |weak, cx| {
            let result = scan.await;
            let _ = weak.update(cx, |this, cx| {
                if this.panel != Panel::OpenDisc {
                    return;
                }
                this.disc_sources.scanning = false;
                match result {
                    Ok(drives) => this.disc_sources.drives = drives,
                    Err(message) => {
                        this.disc_sources.drives.clear();
                        this.show_notice(message.into());
                    }
                }
                cx.notify();
            });
        }));
    }

    fn pick_source(&mut self, disc: Option<bool>, w: &mut Window, cx: &mut Context<Self>) {
        if self.picking_media {
            return;
        }
        let generation = self.session.generation;
        let picker = match disc {
            Some(image) => open_media::pick_disc(w, image),
            None => open_media::pick_archive(w),
        };
        let dialog = match picker {
            Ok(dialog) => dialog,
            Err(message) => {
                self.show_notice(message.into());
                return;
            }
        };
        self.picking_media = true;
        cx.spawn(async move |weak, cx| {
            while !dialog.is_finished() {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            }
            let result = dialog.join();
            let _ = weak.update(cx, |this, cx| {
                this.picking_media = false;
                if this.session.generation != generation {
                    return;
                }
                let opened = match result {
                    Ok((0, _)) => return,
                    Ok((1, files)) if files.len() == 1 => match disc {
                        Some(image) => open_media::open_disc(&files[0], image),
                        None => {
                            this.open_paths(&files, false);
                            Ok(())
                        }
                    },
                    _ => Err("Could not read the selected media."),
                };
                if let Err(message) = opened {
                    this.show_notice(message.into());
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn pick_tracks(&mut self, kind: TrackKind, w: &mut Window, cx: &mut Context<Self>) {
        if self.picking_media {
            return;
        }
        let engine = &self.services.engine;
        let current = engine.state();
        let target = self.session.track_target(&current);
        let controls = engine.track_controls().unwrap_or_default();
        let allowed = match kind {
            TrackKind::Audio => target.is_some() && controls.can_load_audio != 0,
            TrackKind::Subtitle => self.session.can_load_subtitle(&current, &controls),
        };
        if !allowed {
            if self.panel.track_kind() == Some(kind) {
                self.read_track_controls();
                self.track_notice(
                    match kind {
                        TrackKind::Audio => "This source cannot load external audio.",
                        TrackKind::Subtitle => "This source cannot load external subtitles.",
                    }
                    .into(),
                );
            }
            return;
        }
        let source = engine.path();
        let initial = if let Some(saved) = &self.saved {
            saved.to_string_lossy()
        } else if target.is_none() || media::is_archive(&self.source) {
            self.source.as_str().into()
        } else {
            source.as_str().into()
        };
        let generation = self.session.generation;
        let dialog = match open_media::pick_tracks(kind, &initial, w) {
            Ok(dialog) => dialog,
            Err(message) => {
                self.track_notice(message.into());
                return;
            }
        };
        if self.session.opening == Opening::Choosing {
            self.set_panel(Panel::Files);
        }
        self.picking_media = true;
        cx.spawn_in(w, async move |weak, cx| {
            while !dialog.is_finished() {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            }
            let result = dialog.join();
            let _ = cx.update(|w, cx| {
                weak.update(cx, |this, cx| {
                    this.picking_media = false;
                    let still_current = |player: &Player| {
                        player.session.picker_matches(
                            generation,
                            target,
                            &player.services.engine.state(),
                            player.services.engine.path() == source,
                        )
                    };
                    if !still_current(this) {
                        return;
                    }
                    match result {
                        Ok((0, _)) => return,
                        Ok((1, files)) if !files.is_empty() => {
                            if kind == TrackKind::Subtitle {
                                if this.load_captions(CaptionBatch::Local(files)).is_none()
                                    || !still_current(this)
                                {
                                    return;
                                }
                                this.refresh_picker(true, cx);
                                if this.services.prefs.read(cx).is_open(cx) {
                                    this.refresh(false, cx);
                                }
                                cx.notify();
                                return;
                            }
                            let Some(playlist_id) = target else { return };
                            let results = this.services.engine.load_audio(playlist_id, &files);
                            // The native graph can change during RenderAudioFile.
                            // Never show results or open a menu on the next item.
                            let Some(report) = track_picker::audio_report(&files, &results) else {
                                return;
                            };
                            if !still_current(this) {
                                return;
                            }
                            if this.panel == Panel::Audio {
                                this.picker.error = None;
                                this.read_track_controls();
                                this.refresh_picker(true, cx);
                            } else if report.attached {
                                this.show(Panel::Audio, w, cx);
                            }
                            if report.attached && this.services.prefs.read(cx).is_open(cx) {
                                this.refresh(false, cx);
                            }
                            if let Some(message) = report.notice {
                                this.track_notice(message);
                            }
                        }
                        _ => this.track_notice(
                            match kind {
                                TrackKind::Audio => "Could not open the audio file picker.",
                                TrackKind::Subtitle => "Could not open the subtitle file picker.",
                            }
                            .into(),
                        ),
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }
    fn pick(&mut self, append: bool, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(
                if append {
                    "Add to playlist"
                } else {
                    "Open video, archive or torrent"
                }
                .into(),
            ),
        });
        let generation = self.session.generation;
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(paths))) = picker.await
                && !paths.is_empty()
            {
                let _ = weak.update(cx, |this, cx| {
                    if this.session.generation != generation {
                        return;
                    }
                    this.open_paths(&paths, append);
                    cx.notify()
                });
            }
        })
        .detach();
    }
    fn toggle_playback(&mut self, cx: &mut Context<Self>) -> Option<i32> {
        let previous = self.services.engine.toggle_playback()?;
        // Paint the button on this frame. The normal snapshot reconciles any
        // asynchronous graph change or rejected command.
        self.state.play = if previous == 2 { 1 } else { 2 };
        self.wake();
        cx.notify();
        Some(previous)
    }
    fn restore_click(&mut self, cx: &mut Context<Self>) {
        if let Some(previous) = self.click_restore.take() {
            self.services.engine.command(match previous {
                2 => 887, // Play
                1 => 888, // Pause
                _ => 890, // Stop
            });
            self.state.play = previous;
            cx.notify();
        }
    }
    fn dismiss_tray(&mut self, cx: &mut Context<Self>) {
        // A second click can arrive while GPUI is still creating the popup.
        // Cancel the pending task and also retire any already-created view.
        self.opening_tray = None;
        if let Some(handle) = cx
            .windows()
            .iter()
            .find_map(|h| h.downcast::<tray_menu::TrayMenu>())
        {
            let _ = handle.update(cx, |menu, w, cx| menu.close(w, cx));
        }
    }

    fn open_tray(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_tray(cx);
        let open = tray_menu::open(self, w, cx);
        self.opening_tray = Some(cx.spawn(async move |weak, cx| {
            if let Err(err) = open.await {
                let _ = weak.update(cx, |this, cx| {
                    this.show_notice(format!("Could not open the tray menu: {err}"));
                    cx.notify();
                });
            }
        }));
    }

    fn tray_action(&mut self, command: Option<Command>, w: &mut Window, cx: &mut Context<Self>) {
        if tray_needs_player(command.as_ref()) {
            self.services.engine.restore_player();
            self.wake();
        }
        match command {
            None => cx.notify(),
            Some(Command::Playback(id)) => {
                // The active graph can change while the menu is visible.
                if self.services.engine.playback_menu().allows(id) {
                    self.services.engine.command(id);
                }
            }
            Some(command) => self.dispatch(command, w, cx),
        }
    }

    fn native_command(&mut self, id: i32, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(command) = quick_menu::native_command(id) {
            self.dispatch(command, w, cx);
            return;
        }
        let cmd = match id {
            0x10017 if self.panel == Panel::Playlist => Command::PastePlaylist,
            0x10017 => return,
            0x10013 => {
                // The native input handler already changed playback. The
                // snapshot after draining commands supplies the button state.
                self.click_restore = None;
                self.wake();
                return;
            }
            0x10012 => {
                if w.is_fullscreen() && exit_on_app_switch(&self.services.engine.state()) {
                    w.toggle_fullscreen();
                }
                return;
            }
            0x1001a => {
                // History was cleared or edited from a modeless window.
                self.start_snapshot = None;
                return;
            }
            0x10014 => {
                open_media::launch(self, true, cx);
                return;
            }
            0x10003 | 0x10015 => {
                // A library or command-line action already replaced the graph.
                // Only retire the previous stream.
                let path = self.services.engine.path();
                self.selected = None;
                self.replace_source(path.clone());
                self.session.fullscreen = id == 0x10015;
                self.started(
                    Path::new(&path)
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    true,
                );
                return;
            }
            0x40000000..=0x7fffffff => Command::Properties(Some(id as u32 & 0x3fffffff)),
            814 => Command::Properties(None),
            975 if self.selected.is_some() => {
                self.show_notice("Open the saved file to add this stream to Favorites.".into());
                return;
            }
            0x10002 => {
                let paths = self.services.engine.take_drop();
                self.show(Panel::None, w, cx);
                self.open_paths(&paths, false);
                return;
            }
            1210 if self.panel == Panel::Playlist => Command::PastePlaylist,
            1210 => {
                let Some(paths) = media::read_clipboard(cx) else {
                    self.services.engine.command(1210);
                    return;
                };
                let state = self.services.engine.state();
                if media::append_paste(&paths, state.has_playlist != 0 || state.load != 0) {
                    let options = self.services.engine.playlist_options();
                    if self.session.opening != Opening::Idle || !matches!(state.load, 0 | 2) {
                        self.show_notice(
                            "Wait until the player finishes opening or closing media.".into(),
                        );
                    } else if self.selected.is_some() || !options.valid || options.explorer() {
                        self.show_notice("Switch to a regular playlist to add files.".into());
                    } else if self.services.engine.files(&paths, true, -1) {
                        self.show(Panel::Playlist, w, cx);
                    } else {
                        self.show_notice("Could not add these files to the playlist.".into());
                    }
                } else {
                    self.show(Panel::None, w, cx);
                    self.open_paths(&paths, false);
                }
                return;
            }
            832..=834 | 968 | 1038 => {
                if w.is_fullscreen() {
                    w.toggle_fullscreen();
                    let engine = self.services.engine.clone();
                    w.on_next_frame(move |w, cx| engine.zoom(id, w, cx));
                } else {
                    self.services.engine.zoom(id, w, cx);
                }
                self.wake();
                return;
            }
            830 => Command::Ui(Action::Fullscreen),
            831 => Command::FullscreenWithoutModeChange,
            889 => {
                // A shortcut or remote command must leave the open panel alone.
                self.click_restore = None;
                self.toggle_playback(cx);
                return;
            }
            823 => Command::Resync,
            825 => Command::Capture,
            826 => Command::Shaders,
            951 => Command::ActiveFilters(None),
            0x20000..=0x2ffff => Command::ActiveFilters(Some((id - 0x20000) as usize)),
            1039 => Command::ShaderSelector,
            1172 => Command::TrackStyles,
            974 => Command::Tuner,
            0x10004 => Command::PanScan,
            824 => Command::Show(
                if self.panel.playlist_menu() || self.panel == Panel::Files {
                    Panel::None
                } else {
                    Panel::Playlist
                },
            ),
            815 => Command::Ui(Action::Settings),
            0xe140 => Command::About,
            939 => {
                cx.open_url("https://github.com/rainxh11/mpc-redux");
                return;
            }
            1032 | 0x10016 => {
                let automatic = id == 0x10016;
                self.services
                    .updates
                    .update(cx, |updates, cx| updates.check(automatic, cx));
                if !automatic {
                    self.show(Panel::None, w, cx);
                    self.show_about(true, w, cx);
                }
                return;
            }
            1160 => Command::Page(Page::Audio),
            1170 => Command::Page(Page::Subtitles),
            0x10000 => {
                // The separate Formats editor closed and the native profile
                // has been merged. Refresh the existing window in place.
                self.refresh(false, cx);
                return;
            }
            0x10001 => {
                let (position, duration, rate, frame) = self.services.engine.goto_info();
                self.jump = crate::jump::Jump {
                    position,
                    duration,
                    rate,
                    error: None,
                };
                Command::Show(if frame { Panel::GoFrame } else { Panel::GoTime })
            }
            969 => Command::File(false),
            800 => Command::OpenMedia,
            801 => Command::DiscFolder,
            1090 => Command::DiscImage,
            1016 => Command::OpenFolder,
            1009 => Command::Navigation,
            // OnFileOpenDevice requests Channels without dismissing another player panel.
            0x10018 => {
                if let Err(e) = navigation::open(
                    navigation::Request::Device,
                    self.services.prefs.clone(),
                    self.services.engine.clone(),
                    w,
                    cx,
                ) {
                    self.show_notice(e.to_string());
                }
                return;
            }
            0x10009..=0x1000d => Command::PlaylistTabs(id as u32),
            805 => Command::SaveCopy,
            0x10007 => Command::SavePlaylist,
            0x10008 => {
                self.dismiss_tray(cx);
                self.tray_action(None, w, cx);
                return;
            }
            0x10019 => {
                self.open_tray(w, cx);
                return;
            }
            806 | 808 => Command::SaveImage(id == 808),
            810 => Command::SaveSubtitle,
            941 => Command::Help,
            1003 => Command::Show(Panel::AfterPlayback),
            809 => Command::File(true),
            1000 => Command::Show(Panel::Audio),
            1035 => Command::LoadAudio,
            1001 => Command::Show(Panel::Captions),
            1002 => Command::Show(Panel::JumpTo),
            816 => Command::Ui(Action::Close),
            949 => Command::Show(Panel::More),
            950 => Command::Show(Panel::Short),
            804 => Command::CloseFile,
            944 | 0x10010 | 0x10011 => {
                let minimize = id != 0x10011;
                if id == 944 {
                    // The boss key deliberately pauses *before* minimizing.
                    // It must stay paused when the user restores the window.
                    if self.services.engine.state().play == 2 {
                        self.services.engine.command(888);
                    }
                    self.show(Panel::None, w, cx);
                } else {
                    // EOF already closed the native graph. A replacement source
                    // may have started resolving before we drained this event.
                    if self.session.opening != Opening::Idle
                        || self.services.engine.state().load != 0
                    {
                        return;
                    }
                    self.retire_file(w);
                }
                if w.is_fullscreen() && (id == 944 || self.state.exit_end != 0) {
                    w.toggle_fullscreen();
                    if minimize {
                        w.on_next_frame(|w, _| w.minimize_window());
                    }
                } else if minimize {
                    w.minimize_window();
                }
                return;
            }
            _ => {
                self.wake();
                #[cfg(feature = "blood-backend")]
                if matches!(id, 919..=922) { self.session.blood_launch.cancel(); }
                self.services.engine.command(id as u32);
                return;
            }
        };
        self.dispatch(cmd, w, cx)
    }
    fn dispatch(&mut self, cmd: Command, w: &mut Window, cx: &mut Context<Self>) {
        if self.panel == Panel::Quality && matches!(cmd, Command::Ui(Action::Quality)) {
            self.show(Panel::None, w, cx);
            return;
        }
        if let Command::Ui(action @ (Action::Preview(_) | Action::TogglePreview)) = cmd {
            if let Some((_, old)) = self.preview.take() {
                let _ = w.drop_image(old);
            }
            if self.preview_request.take().is_some() {
                self.services.engine.end_preview();
            }
            if let Action::Preview(target) = action {
                self.preview_request = target
                    .filter(|&ms| self.services.engine.request_preview(ms))
                    .map(|ms| (self.session.generation, ms, Instant::now()));
            } else {
                self.wake();
                self.state.can_preview = self.services.engine.toggle_preview().into();
                cx.notify();
            }
            return;
        }
        self.wake();
        self.click_restore = None;
        let stale = match &cmd {
            Command::Track(kind, id, path) => !self.valid_track_choice(*kind, *id, path.as_deref()),
            Command::TorrentSub(id) => {
                self.panel != Panel::Captions
                    || !self
                        .entries
                        .iter()
                        .any(|e| e.id == *id && e.kind == EntryKind::Subtitle)
            }
            Command::Sidecar(path) => !self.valid_sidecar(path),
            _ => false,
        };
        if stale {
            self.refresh_picker(true, cx);
            if self.panel.track_kind().is_some() {
                self.track_notice(
                    "That track is no longer available. Choose another track.".into(),
                );
            }
            cx.notify();
            return;
        }
        let keep_playlist = matches!(
            cmd,
            Command::Ui(Action::Fullscreen) | Command::FullscreenWithoutModeChange
        ) && self.panel == Panel::Playlist
            && (w.is_fullscreen() || !self.playlist_options.checked(17));
        let quick_control = matches!(self.panel, Panel::More | Panel::Short)
            && matches!(
                cmd,
                Command::Shuffle
                    | Command::Playback(890..=892 | 967)
                    | Command::RateStep(_)
                    | Command::Ui(
                        Action::TogglePlay
                            | Action::ToggleMute
                            | Action::Back10
                            | Action::Forward10
                            | Action::SetVolume(_)
                    )
            );
        if self.panel != Panel::None
            && !quick_control
            && !keep_playlist
            && !(self.panel == Panel::Captions && matches!(cmd, Command::File(true)))
            && !(self.panel == Panel::Audio && matches!(cmd, Command::LoadAudio))
            && !matches!(
                cmd,
                Command::Show(_)
                    // The native Go To handler queues the time/frame panel.
                    | Command::GoTo
                    | Command::Online(_)
                    | Command::PlaySession(..)
                    | Command::ConfirmClearHistory
                    | Command::Track(..)
                    | Command::Sidecar(_)
                    | Command::Jump
                    | Command::JumpTarget(_)
                    | Command::Frame(861..=876)
                    | Command::Adjust(_)
                    | Command::Volume(_)
                    | Command::Clock(_)
                    | Command::Renderer(_)
                    | Command::PlaylistEdit(_)
                    | Command::PlaylistItem(_)
                    | Command::CopyPlaylistPath
                    | Command::SavePlaylistLabel
                    | Command::ReviewPlaylistDelete
                    | Command::ConfirmPlaylistDelete
                    | Command::PastePlaylist
                    | Command::RevealPlaylistItem
                    | Command::SelectPlaylist(_)
                    | Command::RefreshDiscs
                    | Command::RefreshSubtitles
            )
        {
            self.show(Panel::None, w, cx)
        }
        match cmd {
            Command::Online(choice) => self.subsource_choice(choice, w, cx),
            Command::FullscreenWithoutModeChange => {
                self.services.engine.toggle_fullscreen(w, false)
            }
            Command::Ui(action) => match action {
                Action::TogglePlay => {
                    self.toggle_playback(cx);
                }
                #[cfg(not(feature = "blood-backend"))]
                Action::Next => self.services.engine.command(922),
                #[cfg(feature = "blood-backend")]
                Action::Next => {
                    self.session.blood_launch.cancel();
                    self.services.engine.command(922)
                }
                #[cfg(not(feature = "blood-backend"))]
                Action::Previous => self.services.engine.command(921),
                #[cfg(feature = "blood-backend")]
                Action::Previous => {
                    self.session.blood_launch.cancel();
                    self.services.engine.command(921)
                }
                Action::Seek(ms) => self.services.engine.seek(ms as i64),
                Action::Back10 => self.services.engine.seek(self.state.pos - 10000),
                Action::Forward10 => self
                    .services
                    .engine
                    .seek((self.state.pos + 10000).min(self.state.duration)),
                Action::SetVolume(v) => self.services.engine.volume(v),
                Action::VolumeWheel(direction) => self.services.engine.volume_wheel(direction),
                Action::TorrentLimit => self.show(Panel::TorrentLimit, w, cx),
                Action::Quality => self.show(Panel::Quality, w, cx),
                Action::TimeMenu => self.show(Panel::Clock, w, cx),
                Action::ToggleRemainingTime => self.toggle_clock(ClockOption::Remaining, cx),
                Action::ToggleMute => self.services.engine.command(909),
                Action::Subtitles => self.show(Panel::Captions, w, cx),
                Action::More => self.show(Panel::More, w, cx),
                Action::Settings => {
                    self.refresh(true, cx);
                    if let Err(e) =
                        Store::dialog_owner(w).open_settings(self.services.prefs.clone(), None, cx)
                    {
                        self.error = e.to_string()
                    }
                }
                Action::Minimize => self.services.engine.minimize(),
                Action::Properties => return self.dispatch(Command::Properties(None), w, cx),
                Action::ToggleFlybarPin => self.services.engine.toggle_flybar_pin(),
                Action::Maximize if w.is_fullscreen() => {
                    w.toggle_fullscreen();
                    w.on_next_frame(|w, _| toggle_maximize(w));
                }
                Action::Maximize => toggle_maximize(w),
                Action::Fullscreen => self.services.engine.toggle_fullscreen(w, true),
                Action::Close => w.remove_window(),
                Action::Preview(_) | Action::TogglePreview => unreachable!(),
            },
            Command::Page(page) => {
                self.refresh(true, cx);
                if let Err(e) = Store::dialog_owner(w).open_settings(
                    self.services.prefs.clone(),
                    Some(page),
                    cx,
                ) {
                    self.error = e.to_string()
                }
            }
            Command::Resync => resync::toggle(
                self.services.prefs.clone(),
                self.services.engine.clone(),
                w,
                cx,
            ),
            Command::Capture => capture::toggle(
                self.services.prefs.clone(),
                self.services.engine.clone(),
                w,
                cx,
            ),
            Command::Shaders => shaders::toggle(
                self.services.prefs.clone(),
                self.services.engine.clone(),
                w,
                cx,
            ),
            Command::Properties(_) | Command::MediaInfo => {
                let id = if let Command::Properties(id) = cmd {
                    id
                } else {
                    None
                };
                let info = match id {
                    Some(id) if id != self.state.playlist_id => {
                        file_info::Info::playlist(self.services.engine.item_path(id).into())
                    }
                    _ => file_info::current(
                        &self.source,
                        self.selected.map(|(_, size)| (self.title.as_str(), size)),
                        self.saved.as_deref(),
                    ),
                };
                if let Err(e) = info.and_then(|info| {
                    properties::open(
                        info,
                        matches!(cmd, Command::MediaInfo),
                        self.services.prefs.clone(),
                        w,
                        cx,
                    )
                    .map_err(|e| e.to_string())
                }) {
                    self.show_notice(e);
                }
            }
            Command::PlaySession(..) | Command::ConfirmClearHistory => {
                let Some(action) = quick_menu::action(self.panel, &self.quick_snapshot, &cmd)
                else {
                    return;
                };
                match sessions::change(&self.quick_snapshot, action) {
                    Ok(()) if matches!(cmd, Command::ConfirmClearHistory) => {
                        self.show(Panel::Recent, w, cx)
                    }
                    Ok(()) => self.show(Panel::None, w, cx),
                    Err(message) => {
                        // A concurrent library edit can invalidate the snapshot.
                        // Refresh the list and require a new explicit choice.
                        let panel = if self.panel == Panel::Favorites {
                            Panel::Favorites
                        } else {
                            Panel::Recent
                        };
                        self.show(panel, w, cx);
                        self.quick_error = Some(message);
                    }
                }
            }
            Command::Library(tab) => {
                if tab == sessions::Tab::Add && self.selected.is_some() {
                    self.show_notice("Open the saved file to add this stream to Favorites.".into());
                } else if let Err(e) = library::open(tab, self.services.prefs.clone(), w, cx) {
                    self.show_notice(e.to_string());
                }
            }
            Command::ActiveFilters(index) => {
                if let Err(e) = active_filters::open(self.services.prefs.clone(), w, cx, index) {
                    self.show_notice(e.to_string())
                }
            }
            Command::ShaderSelector => {
                if let Err(e) = shader_selector::open(self.services.prefs.clone(), w, cx) {
                    self.show_notice(e.to_string())
                }
            }
            Command::TrackStyles => {
                if let Err(e) = track_styles::open(self.services.prefs.clone(), w, cx) {
                    self.show_notice(e.to_string())
                }
            }
            Command::Tuner => {
                if let Err(e) = tuner::open(
                    self.services.prefs.clone(),
                    self.services.engine.clone(),
                    w,
                    cx,
                ) {
                    self.show_notice(e.to_string())
                }
            }
            Command::PanScan => pan_scan::open(
                self.services.prefs.clone(),
                self.services.engine.clone(),
                w,
                cx,
            ),
            Command::Preset(index) => {
                if !pan_scan::activate(index) {
                    self.show_notice("Unable to apply the selected preset.".into())
                }
            }
            Command::Help => command_help::open(self.services.prefs.clone(), w, cx),
            Command::AfterPlayback(id) => self.services.engine.command(id),
            Command::TorrentLimit(kib) => {
                match self.services.engine.change(Change::Set {
                    id: "torrent.limit_kib".into(),
                    value: prefs::Value::Int(kib.into()),
                }) {
                    Ok(()) => self.refresh(false, cx),
                    Err(message) => self.error = message,
                }
            }
            Command::Clock(option) => self.toggle_clock(option, cx),
            Command::Volume(id) => {
                if (907..=909).contains(&id) {
                    self.services.engine.command(id);
                    let updated = self.services.engine.state();
                    self.state.volume = updated.volume;
                    self.state.muted = updated.muted;
                }
            }
            Command::JumpTarget(index) => {
                if self.jump_to(index) {
                    self.show(Panel::None, w, cx);
                } else if matches!(self.panel, Panel::JumpTo | Panel::Quality) {
                    self.refresh_jump(true);
                    self.show_notice("This destination is no longer available.".into());
                }
            }
            Command::LoadAudio => self.pick_tracks(TrackKind::Audio, w, cx),
            Command::Adjust(id) => {
                if self
                    .services
                    .engine
                    .track_controls()
                    .is_some_and(|s| s.allows(id))
                {
                    self.services.engine.command(id);
                    self.read_track_controls();
                    if self.services.prefs.read(cx).is_open(cx) {
                        self.refresh(false, cx);
                    }
                }
            }
            Command::View(id) => {
                // Window zoom targets GPUI and exits fullscreen first. Keep the
                // menu and keyboard paths together, including native topmost toggles.
                self.native_command(id as i32, w, cx);
                if matches!(id, 817..=822 | 827..=829 | 883..=886) {
                    self.refresh(false, cx);
                }
            }
            Command::Renderer(id) => {
                // The active graph can change while a menu is open. Recheck
                // both the source and the presenter before sending a command.
                let current = self.services.engine.state();
                if self.panel.renderer_menu()
                    && (id != 1075 || self.panel == Panel::ResetRenderer)
                    && current.playlist_id == self.state.playlist_id
                    && self.read_renderer()
                    && self.renderer.allows(id)
                {
                    self.services.engine.command(id);
                    if id == 1075 {
                        self.show(Panel::Renderer, w, cx);
                    } else {
                        self.read_renderer();
                    }
                    if self.services.prefs.read(cx).is_open(cx) {
                        self.refresh(false, cx);
                    }
                } else {
                    self.show(Panel::None, w, cx);
                }
            }
            Command::Frame(id) => {
                let engine = &self.services.engine;
                if let Some(before) = engine.video_framing()
                    && before.allows(id)
                {
                    engine.command(id);
                    if matches!(id, 844 | 845) {
                        self.refresh(false, cx);
                    } else if matches!(id, 880..=882)
                        && let Some(after) = engine.video_framing()
                        && before.rotation == after.rotation
                        && before.flipped == after.flipped
                    {
                        self.show_notice(
                            "The active video renderer could not apply this change.".into(),
                        );
                    }
                }
            }
            Command::Shuffle => {
                if let Err(message) =
                    self.services
                        .engine
                        .playlist_edit(self.playlist_options, 9, None)
                {
                    self.show_notice(message.into());
                }
                self.playlist_options = self.services.engine.playlist_options();
                self.refresh(false, cx);
            }
            Command::RateStep(delta) => {
                let ticks = if delta == 0 {
                    20
                } else {
                    (self.playback.rate * 20.).round() as i32 + delta
                };
                self.set_menu_rate(ticks, cx);
            }
            Command::Playback(id) => {
                if self.playback.allows(id) {
                    if id == 889 {
                        self.toggle_playback(cx);
                    } else {
                        self.services.engine.command(id);
                        if matches!(id, 890..=892 | 967) {
                            self.playback = self.services.engine.playback_menu();
                            if id == 967 {
                                self.refresh(false, cx);
                            }
                        }
                    }
                }
            }
            Command::Repeat(id) => {
                if self.state.can_repeat != 0 {
                    self.services.engine.command(id);
                }
            }
            Command::Disc(id) => {
                if self.state.dvd != 0 && self.services.engine.dvd_commands().contains(&id) {
                    self.services.engine.command(id);
                } else {
                    self.show_notice("This DVD action is unavailable here.".into());
                }
            }
            Command::SaveImage(sheet) => {
                if let Err(e) = thumbnails::open(sheet, self.services.prefs.clone(), w, cx) {
                    self.show_notice(e.to_string())
                }
            }
            Command::SavePlaylist => {
                if self.selected.is_some() {
                    self.show_notice("Open a saved file to export a playlist.".into());
                } else {
                    save_playlist::open(self.services.prefs.clone(), w, cx);
                }
            }
            Command::SaveCopy => {
                if let Err(e) = save_copy::open(self.services.prefs.clone(), w, cx) {
                    self.show_notice(e.to_string())
                }
            }
            Command::SaveSubtitle => {
                let stream_name = self.selected.map(|_| self.title.as_str());
                if let Err(e) = save_subtitle::open(self.services.prefs.clone(), stream_name, w, cx)
                {
                    self.show_notice(e.to_string())
                }
            }
            Command::RefreshDiscs => self.scan_discs(cx),
            Command::RefreshSubtitles => self.rescan_subtitles(cx),
            Command::DiscFolder => self.pick_source(Some(false), w, cx),
            Command::DiscImage => self.pick_source(Some(true), w, cx),
            Command::OpenArchive => self.pick_source(None, w, cx),
            Command::Optical(letter) => {
                if self
                    .disc_sources
                    .drives
                    .iter()
                    .any(|(drive, _)| *drive == letter)
                    && let Err(message) = open_media::open_drive(letter)
                {
                    self.show_notice(message.into());
                }
            }
            Command::OpenFolder => {
                if let Err(e) = open_media::folder(self.services.prefs.clone(), w, cx) {
                    self.show_notice(e.to_string());
                }
            }
            Command::Navigation => {
                if let Err(e) = navigation::open(
                    navigation::Request::Toggle,
                    self.services.prefs.clone(),
                    self.services.engine.clone(),
                    w,
                    cx,
                ) {
                    self.show_notice(e.to_string());
                }
            }
            Command::PlaylistTabs(command) => {
                playlist_tabs::open(command, self.services.prefs.clone(), w, cx)
            }
            Command::OpenMedia => {
                if let Err(e) = open_media::open(self.services.prefs.clone(), w, cx) {
                    self.show_notice(e.to_string())
                }
            }
            Command::About => self.show_about(false, w, cx),
            Command::GoTo => self.services.engine.command(893),
            Command::Jump => {
                let frames = self.panel == Panel::GoFrame;
                match self.jump.target(&self.link.read(cx).content, frames) {
                    Ok(ticks) if self.services.engine.goto_seek(ticks, frames) => {
                        self.show(Panel::None, w, cx);
                    }
                    Ok(_) => self.jump.error = Some("Seeking is unavailable for this source."),
                    Err(reason) => self.jump.error = Some(reason),
                }
            }
            Command::Link => self.open(self.link.read(cx).content.clone()),
            Command::Show(p) => self.show(p, w, cx),
            Command::File(true) => self.pick_tracks(TrackKind::Subtitle, w, cx),
            Command::File(false) => self.pick(false, cx),
            Command::AddFiles => self.pick(self.selected.is_none(), cx),
            Command::PlaylistItem(id) => {
                if self.panel == Panel::Playlist
                    && self.playlist_options.valid
                    && self.selected.is_none()
                    && self.playlist.iter().any(|row| row.0 == id)
                {
                    if !self.playlist_selection.contains(id) {
                        self.playlist_selection.select(id);
                    }
                    self.playlist_item = Some(id);
                    self.show(Panel::PlaylistItem, w, cx);
                }
            }
            Command::PlaylistEdit(action) => self.edit_playlist(action, w, cx),
            Command::CopyPlaylistPath => self.copy_playlist_path(w, cx),
            Command::SavePlaylistLabel => self.save_playlist_label(w, cx),
            Command::ReviewPlaylistDelete => self.review_playlist_delete(w, cx),
            Command::ConfirmPlaylistDelete => self.confirm_playlist_delete(w, cx),
            Command::RevealPlaylistItem => self.reveal_playlist_item(w, cx),
            Command::PastePlaylist => self.paste_playlist(w, cx),
            Command::SelectPlaylist(all) => self.select_playlist(all, w, cx),
            Command::PlayItem(id) => {
                if self.selected.is_none() && playlist_tabs::navigate(id) {
                    self.show(Panel::Playlist, w, cx);
                    return;
                }
                #[cfg(feature = "blood-backend")]
                if self.selected.is_none() { self.session.blood_launch.cancel(); }
                if self.selected.is_some() {
                    self.services.engine.seek(0);
                    self.services.engine.command(887);
                } else if self.services.engine.play_item(id) {
                    self.replace_source(self.services.engine.path());
                    self.started(self.title.clone(), true);
                } else {
                    self.error = "Could not play this playlist item.".into();
                }
            }
            Command::Sidecar(path) => {
                let Some(loaded) = self.load_captions(CaptionBatch::Local(vec![path])) else {
                    return;
                };
                if loaded {
                    let next = if self.session.opening == Opening::Choosing {
                        Panel::Files
                    } else {
                        Panel::None
                    };
                    self.show(next, w, cx);
                } else {
                    self.read_track_controls();
                    self.refresh_picker(true, cx);
                }
                if self.services.prefs.read(cx).is_open(cx) {
                    self.refresh(false, cx);
                }
            }
            Command::Track(kind, id, _) => {
                let engine = &self.services.engine;
                let result = engine.change(Change::SelectTrack { kind, id });
                if self
                    .picker
                    .selection_result(result, &mut self.tracks, || engine.tracks(kind))
                {
                    if kind == TrackKind::Subtitle {
                        self.stop_subtitle_job();
                    }
                    self.show(Panel::None, w, cx);
                } else {
                    self.read_track_controls();
                }
                if self.services.prefs.read(cx).is_open(cx) {
                    self.refresh(false, cx);
                }
            }
            Command::Video(id) => self.choose(id),
            Command::TorrentSub(id) => {
                if self.session.opening == Opening::Idle {
                    self.message = "Downloading subtitles…".into();
                } else if self.session.opening == Opening::Choosing {
                    self.set_panel(Panel::Files);
                }
                self.session.subtitle_job = Some(id);
                self.services.stream.send(Request::DownloadSubtitle { id })
            }
            Command::Retry => self.open(self.source.clone()),
            Command::CloseFile | Command::Cancel => {
                self.services.engine.command(804);
                if w.is_fullscreen() && self.state.exit_end != 0 {
                    w.toggle_fullscreen();
                }
                self.retire_file(w);
            }
        }
        cx.notify();
    }
    fn toggle_clock(&mut self, option: ClockOption, cx: &mut Context<Self>) {
        let value = self.services.engine.toggle_clock(option);
        match option {
            ClockOption::Remaining => self.state.remaining_time = value,
            ClockOption::Milliseconds => self.state.show_milliseconds = value,
        }
        if self.services.prefs.read(cx).is_open(cx) {
            self.refresh(false, cx);
        }
    }

    fn show_about(&self, show_updates: bool, w: &Window, cx: &mut Context<Self>) {
        about::open(
            self.services.prefs.clone(),
            self.services.updates.clone(),
            show_updates,
            w,
            cx,
        );
    }
    fn retire_file(&mut self, w: &mut Window) {
        self.selected = None;
        self.replace_source(String::new());
        self.title = APP_NAME.into();
        self.display_title = APP_NAME.into();
        self.media_title.clear();
        w.set_window_title(APP_NAME);
    }
}

// BLOOD_LAUNCH_TESTS_BEGIN
#[cfg(all(test, feature = "blood-backend"))]
mod blood_launch_dispatch_tests {
    use super::{BloodLaunchRoute, blood_first_added, blood_launch_route, blood_valid_source};
    #[test]
    fn routes_append_current_and_caption_only_without_losing_companions() {
        assert_eq!(blood_launch_route(0, 0, 0, 0, 0, 1), BloodLaunchRoute::Captions);
        assert_eq!(blood_launch_route(4, 0, 0, 0, 0, 1), BloodLaunchRoute::PlayCurrent);
        assert_eq!(blood_launch_route(0, 0, 0, 0, 0, 0), BloodLaunchRoute::None);
        assert_eq!(blood_launch_route(1, 3, 3, 1, 1, 1), BloodLaunchRoute::Replace);
        assert_eq!(blood_launch_route(2, 3, 3, 1, 1, 1), BloodLaunchRoute::Append);
        assert_eq!(blood_launch_route(3, 0, 0, 2, 0, 0), BloodLaunchRoute::AppendAndPlay);
        assert_eq!(blood_launch_route(1, 0, 3, 2, 1, 1), BloodLaunchRoute::Replace);
        assert_eq!(blood_launch_route(0, 0, 0, 0, 1, 0), BloodLaunchRoute::UnsupportedCompanions);
        assert_eq!(blood_launch_route(-1, 0, 0, 1, 0, 0), BloodLaunchRoute::Invalid);
        assert_eq!(blood_launch_route(1, 0, 0, 0, 0, 0), BloodLaunchRoute::Invalid);
        assert_eq!(blood_launch_route(3, 0, 0, 0, 0, 0), BloodLaunchRoute::Invalid);
        assert_eq!(blood_launch_route(4, 0, 0, 1, 0, 0), BloodLaunchRoute::Invalid);
        assert_eq!(blood_launch_route(1, 0, 0, 2, 1, 0), BloodLaunchRoute::UnsupportedCompanions);
    }
    #[test]
    fn blank_source_cannot_leave_a_pending_launch_mode() {
        assert!(!blood_valid_source("   "));
        assert!(!blood_valid_source("\"\""));
        assert!(blood_valid_source("C:\\movie.mkv"));
    }
    #[test]
    fn first_added_uses_stable_ids_and_ignores_folders() {
        let row = |id, folder| (id, String::new(), String::new(), folder);
        let before = vec![row(10, false), row(12, false)];
        let after = vec![row(12, false), row(20, true), row(10, false), row(22, false), row(21, false)];
        assert_eq!(blood_first_added(&before, &after), Some(22));
        assert_eq!(blood_first_added(&before, &before), None);
    }
}
// BLOOD_LAUNCH_TESTS_END

#[cfg_attr(not(test), unsafe(no_mangle))]
#[cfg_attr(test, allow(dead_code))]
pub extern "C" fn canopy_run() -> i32 {
    std::panic::set_hook(Box::new(|info| {
        // A second panic at a non-unwinding window callback would otherwise
        // overwrite the actual failure with "cannot unwind".
        static REPORTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !REPORTED.swap(true, std::sync::atomic::Ordering::Relaxed)
            && let Ok(path) = std::env::current_exe()
        {
            let _ = std::fs::write(path.with_extension("panic.log"), info.to_string());
        }
    }));
    std::panic::catch_unwind(|| {
        if std::env::var_os("MPC_REDUX_REPORT_ONLY").as_deref() == Some(std::ffi::OsStr::new("1")) {
            if let Some(path) = std::env::var_os("MPC_REDUX_LIBRARY_REPORT")
                && sessions::report(Path::new(&path)).is_err()
            {
                return 1;
            }
            return Backend::report_only();
        }
        let status = Rc::new(std::cell::Cell::new(1));
        let result = status.clone();
        let app = gpui_platform::application().with_assets(Assets);
        app.run(move |cx| {
            // GPUI can start headless, e.g. in a noninteractive Windows session.
            // Let MFC unwind its startup and close the hidden frame normally.
            if cx.graphical_environment().is_none() {
                cx.quit();
                return;
            }
            mpc_typography::fonts::register(cx);
            let mut size0 = size(px(1120.), px(630.));
            let display_id = Backend::startup_display(cx);
            #[cfg(feature = "blood-backend")]
            if mpc_blood_ui::secondary_required() && display_id.is_none() {
                cx.quit();
                return;
            }
            if let Some(display) = display_id
                .and_then(|id| cx.find_display(id))
                .or_else(|| cx.primary_display())
            {
                let bounds = display.bounds().size;
                let ratio = (f32::from(bounds.width) * 0.85 / 1120.)
                    .min(f32::from(bounds.height) * 0.85 / 630.)
                    .min(1.);
                size0 = size(px(1120. * ratio), px(630. * ratio));
            }
            let options = WindowOptions {
                // Let the backend establish the owner chain before Explorer
                // sees the player for the first time.
                show: false,
                display_id,
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    display_id, size0, cx,
                ))),
                window_min_size: Some(size(px(360.), px(PLAYER_MIN_HEIGHT as f32))),
                titlebar: Some(TitlebarOptions {
                    title: Some(APP_NAME.into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                window_background: WindowBackgroundAppearance::Transparent,
                ..Default::default()
            };
            let player = cx.open_window(options, |w, cx| {
                let engine = Rc::new(Backend::new(w).expect("attach player window"));
                w.activate_window();
                let native = engine.clone();
                let store = cx.new(|_| {
                    let reload = engine.clone();
                    engine
                        .preferences(engine.settings(false), move |change, _| {
                            native.change(change)
                        })
                        .with_subtitle_preview(Backend::subtitle_sample)
                        .with_logo_preview(Backend::logo_preview)
                        .with_dialog_action(Backend::is_dialog_action, Backend::open_dialog_action)
                        .with_reload(move || reload.settings(true))
                });
                Store::follow_system(&store, w, cx);
                let prefs = store.clone();
                cx.on_app_quit({
                    let prefs = prefs.clone();
                    move |cx| {
                        let _ = prefs.update(cx, |s, _| s.flush());
                        async {}
                    }
                })
                .detach();
                w.on_window_should_close(cx, move |_, cx| {
                    let _ = store.update(cx, |s, _| s.flush());
                    true
                });
                let stream = Rc::new(StreamService::new());
                let shutdown = stream.clone();
                cx.on_app_quit(move |_| {
                    shutdown.shutdown();
                    async {}
                })
                .detach();
                let services = Services::builder()
                    .engine(engine)
                    .stream(stream)
                    .prefs(prefs)
                    .updates(cx.new(|_| updates::Updates::default()))
                    .build()
                    .expect("player dependencies");
                cx.new(|cx| Player::new(services, w, cx))
            });
            cx.spawn(async move |cx| {
                let player = match player.await {
                    Ok(player) => player,
                    Err(error) => {
                        eprintln!("Could not open player window: {error:#}");
                        cx.update(|cx| cx.quit());
                        return;
                    }
                };
                result.set(0);
                cx.update(|cx| {
                    cx.on_window_closed(move |cx, id| {
                        if id == player.window_id() {
                            cx.quit()
                        }
                    })
                    .detach();
                    cx.activate(true);
                });
            })
            .detach();
        });
        status.get()
    })
    .unwrap_or(1)
}

#[cfg(test)]
mod tray_tests {
    use super::{Action, Command, Panel, tray_needs_player};

    #[test]
    fn controls_and_exit_leave_minimized_video_alone() {
        for id in 887..=890 {
            assert!(!tray_needs_player(Some(&Command::Playback(id))));
        }
        for action in [
            Action::TogglePlay,
            Action::ToggleMute,
            Action::Previous,
            Action::Next,
            Action::Close,
        ] {
            assert!(!tray_needs_player(Some(&Command::Ui(action))));
        }
        assert!(!tray_needs_player(Some(&Command::CloseFile)));
    }

    #[test]
    fn explicit_restore_and_commands_requiring_the_visible_player_restore_it() {
        assert!(tray_needs_player(None));
        for command in [
            Command::Show(Panel::Captions),
            Command::Show(Panel::Link),
            Command::Show(Panel::Audio),
            Command::Show(Panel::VideoTracks),
            Command::Ui(Action::Fullscreen),
            Command::Ui(Action::Settings),
            Command::About,
            Command::File(false),
        ] {
            assert!(tray_needs_player(Some(&command)));
        }
    }
}

#[cfg(test)]
mod compact_audio_tests {
    use super::{Model, PLAYER_MIN_HEIGHT, Panel, State, audio_height};

    #[test]
    fn compact_audio_requires_loaded_windowed_audio_and_makes_room_for_menus() {
        let mut state = State {
            audio_only: 1,
            ..State::default()
        };
        for load in [0, 1, 3] {
            state.load = load;
            assert_eq!(audio_height(&state, Panel::None, false, false), 0);
        }
        state.load = 2;
        assert_eq!(audio_height(&state, Panel::None, true, false), 0);
        assert_eq!(audio_height(&state, Panel::None, false, true), 0);
        for play in [0, 1, 2] {
            state.play = play;
            assert_eq!(
                audio_height(&state, Panel::None, false, false),
                PLAYER_MIN_HEIGHT
            );
        }
        assert!(audio_height(&state, Panel::Playlist, false, false) > PLAYER_MIN_HEIGHT);
        state.control_bars = 8;
        assert!(audio_height(&state, Panel::None, false, false) > PLAYER_MIN_HEIGHT);
        state.audio_only = 0;
        assert_eq!(audio_height(&state, Panel::None, false, false), 0);
    }

    #[test]
    fn compact_audio_fits_caption_and_largest_transport_with_wrapped_status() {
        let model = Model {
            toolbar_size: 48,
            duration_ms: Some(60_000),
            repeat_a: Some(1_000),
            repeat_b: Some(12_000),
            transfer: "1.5 MB/s".into(),
            ..Default::default()
        };
        let height = PLAYER_MIN_HEIGHT as f32;
        for width in [360., 520., 1120.] {
            assert!(48. + model.footer_height(width, height) <= height);
        }
    }
}

#[cfg(test)]
mod opening_tests {
    use super::{
        CaptionBatch, Entry, EntryKind, Instant, Opening, PathBuf, SourceSession, State,
        torrent_track_names,
    };

    #[test]
    fn track_pickers_follow_the_native_playlist_even_within_one_session() {
        let session = SourceSession::default();
        let mut state = State {
            load: 2,
            playlist_id: 13,
            ..State::default()
        };
        let target = session.track_target(&state);
        assert_eq!(target, Some(13));
        assert!(session.picker_matches(0, target, &state, true));
        assert!(!session.picker_matches(1, target, &state, true));
        assert!(!session.picker_matches(0, target, &state, false));
        assert!(session.picker_matches(0, None, &state, false));
        state.playlist_id = 14;
        assert!(!session.picker_matches(0, target, &state, true));
        assert_ne!(session.track_target(&state), target);
        state.load = 3;
        assert_eq!(session.track_target(&state), None);
        state.load = 2;
        for opening in [
            Opening::Resolving,
            Opening::Choosing,
            Opening::Waiting(1),
            Opening::Native(Instant::now()),
        ] {
            let pending = SourceSession {
                opening,
                ..SourceSession::default()
            };
            assert_eq!(pending.track_target(&state), None);
        }
    }

    #[test]
    fn torrent_subtitles_keep_their_native_name_and_distinguish_duplicate_files() {
        let entry = |id, kind, name: &str| Entry {
            id,
            kind,
            name: name.to_owned(),
            bytes: 40,
        };
        let entries = [
            entry(2, EntryKind::Video, "Season 1/Movie.mkv"),
            entry(4, EntryKind::Subtitle, "Captions/Movie.en.hi.srt"),
            entry(7, EntryKind::Subtitle, "Arabic/Film.ass"),
            entry(9, EntryKind::Subtitle, "French/film.ASS"),
        ];
        assert_eq!(
            torrent_track_names(&entries, 4, Some(2)),
            ("Movie.en.hi.srt", "Movie.mkv")
        );
        assert_eq!(
            torrent_track_names(&entries, 7, Some(2)),
            ("Arabic/Film.ass", "Movie.mkv")
        );
        assert_eq!(
            torrent_track_names(&entries, 9, None),
            ("French/film.ASS", "")
        );
        assert_eq!(torrent_track_names(&entries, 2, Some(2)), ("", ""));
        assert_eq!(torrent_track_names(&entries, 10, None), ("", ""));
    }

    #[test]
    fn fullscreen_switch_obeys_each_topmost_mode() {
        for (play, audio_only, expected) in [
            (2, 0, [true, false, false, false]),
            (2, 1, [true, false, false, true]),
            (1, 0, [true, false, true, true]),
            (0, 0, [true, false, true, true]),
        ] {
            for (on_top, exit) in expected.into_iter().enumerate() {
                let mut state = State {
                    play,
                    audio_only,
                    on_top: on_top as i32,
                    exit_focus: 1,
                    ..Default::default()
                };
                assert_eq!(super::exit_on_app_switch(&state), exit);
                state.exit_focus = 0;
                assert!(!super::exit_on_app_switch(&state));
            }
        }
    }

    #[test]
    fn queued_subtitles_cannot_follow_a_playlist_replacement_during_open() {
        let queued = || SourceSession {
            opening_item: Some(11),
            pending_subtitles: vec![
                CaptionBatch::Local(vec!["local.srt".into()]),
                CaptionBatch::Torrent("cached.srt".into(), 4),
            ],
            subtitle_job: Some(7),
            ..Default::default()
        };
        let mut session = queued();
        assert_eq!(
            session.take_opening_subtitles(11),
            queued().pending_subtitles
        );
        assert!(session.take_opening_subtitles(11).is_empty());
        assert_eq!(session.subtitle_job, Some(7));
        let mut session = queued();
        let generation = session.generation;
        assert!(session.take_opening_subtitles(12).is_empty());
        assert!(session.subtitle_job.is_none());
        assert_ne!(session.generation, generation);
        assert!(session.take_opening_subtitles(11).is_empty());
    }

    #[test]
    fn subtitle_batches_keep_selection_order_and_directvobsub_uses_the_first_file() {
        let batch = || {
            CaptionBatch::Local(vec![
                "First.srt".into(),
                "FIRST.srt".into(),
                "another.custom".into(),
            ])
        };
        assert_eq!(
            batch().files(false).collect::<Vec<_>>(),
            [("First.srt".into(), None), ("another.custom".into(), None)]
        );
        assert_eq!(
            batch().files(true).collect::<Vec<_>>(),
            [("First.srt".into(), None)]
        );
        let torrent = CaptionBatch::Torrent("caption.srt".into(), 42);
        assert_eq!(
            torrent.files(true).collect::<Vec<_>>(),
            [("caption.srt".into(), Some(42))]
        );
    }

    #[test]
    fn archive_failure_before_or_after_playback_ready_allows_another_choice() {
        let entries = [4, 12].map(|id| Entry {
            id,
            kind: EntryKind::Video,
            bytes: 16,
            name: format!("{id}.mkv"),
        });
        for opening in [
            Opening::Waiting(4),
            Opening::Native(Instant::now()),
            Opening::Idle,
        ] {
            let mut session = SourceSession {
                opening,
                pending_subtitles: vec![CaptionBatch::Local(vec!["failed.srt".into()])],
                ..SourceSession::default()
            };
            assert!(session.fail("videos.zip", &entries));
            assert_eq!(session.opening, Opening::Choosing);
            assert!(session.pending_subtitles.is_empty());
            let loaded = State {
                load: 2,
                ..State::default()
            };
            assert!(!session.opening.opened(&State::default(), &loaded));
            let generation = session.generation;
            assert!(!session.fail("videos.zip", &entries));
            assert!(session.select(12));
            assert_eq!(session.opening, Opening::Waiting(12));
            assert_eq!(session.generation, generation);
        }
    }

    #[test]
    fn only_listed_archives_with_multiple_videos_offer_recovery() {
        let mut entries = [1, 2].map(|id| Entry {
            id,
            kind: EntryKind::Video,
            bytes: 16,
            name: format!("{id}.mkv"),
        });
        let mut session = SourceSession::default();
        assert!(session.fail("videos.torrent", &entries));
        assert_eq!(session.opening, Opening::Idle);
        entries[1].kind = EntryKind::Subtitle;
        for entries in [&entries[..], &entries[..1], &[]] {
            assert!(session.fail("videos.rar", entries));
            assert_eq!(session.opening, Opening::Idle);
        }
    }

    #[test]
    fn previous_graph_cannot_complete_a_pending_stream() {
        let loaded = State {
            load: 2,
            playlist_id: 7,
            ..State::default()
        };
        let advanced = State {
            playlist_id: 8,
            ..loaded
        };
        for phase in [Opening::Resolving, Opening::Choosing, Opening::Waiting(4)] {
            assert!(!phase.opened(&State::default(), &loaded));
            assert!(!phase.opened(&loaded, &loaded));
            assert!(!phase.opened(&loaded, &advanced));
        }
        let native = Opening::Native(Instant::now());
        assert!(!native.opened(&loaded, &State::default()));
        assert!(native.opened(&loaded, &loaded));
        assert!(!Opening::Idle.opened(&loaded, &loaded));
        assert!(Opening::Idle.opened(&loaded, &advanced));
    }

    #[test]
    fn first_video_inherits_captions_but_switching_during_buffering_discards_them() {
        for opening in [Opening::Resolving, Opening::Choosing] {
            let mut session = SourceSession {
                opening,
                fullscreen: true,
                pending_subtitles: vec![CaptionBatch::Torrent("first.srt".into(), 12)],
                subtitle_job: Some(17),
                ..SourceSession::default()
            };
            let picker = session.generation;
            assert!(session.select(3));
            assert!(!session.select(3));
            assert_eq!(session.generation, picker);
            assert!(session.fullscreen);
            assert_eq!(
                session.pending_subtitles,
                [CaptionBatch::Torrent("first.srt".into(), 12)]
            );
            assert_eq!(session.subtitle_job, Some(17));

            assert!(session.select(8));
            assert_eq!(session.opening, Opening::Waiting(8));
            assert_ne!(session.generation, picker);
            assert!(!session.fullscreen);
            assert!(session.pending_subtitles.is_empty());
            assert_eq!(session.subtitle_job, None);
        }
    }

    #[test]
    fn reset_invalidates_picker_and_pending_captions_at_every_phase() {
        for opening in [
            Opening::Resolving,
            Opening::Choosing,
            Opening::Waiting(2),
            Opening::Native(Instant::now()),
            Opening::Idle,
        ] {
            let mut session = SourceSession {
                opening,
                subtitle_job: Some(7),
                torrent_subtitles: [(7, PathBuf::from("old/subtitle.srt"))].into(),
                pending_subtitles: vec![CaptionBatch::Local(vec!["old.srt".into()])],
                ..SourceSession::default()
            };
            let picker = session.generation;
            session.reset();
            assert_ne!(session.generation, picker);
            assert_eq!(session.opening, Opening::Idle);
            assert!(session.torrent_subtitles.is_empty());
            assert!(session.pending_subtitles.is_empty());
            assert_eq!(session.subtitle_job, None);
        }
    }
}
