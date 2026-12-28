use super::*;
use mpc_typography::{Type, Typeset};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VkKeyScanW;

#[path = "audio_menu.rs"]
mod audio_menu;
#[path = "context_menu.rs"]
mod context_menu;
#[path = "disc_menu.rs"]
mod disc_menu;
#[path = "jump_menu.rs"]
mod jump_menu;
#[path = "playlist_menu.rs"]
mod playlist_menu;
#[path = "renderer_menu.rs"]
mod renderer_menu;
#[path = "subtitle_menu.rs"]
mod subtitle_menu;
#[path = "track_menu.rs"]
mod track_menu;
#[path = "view_menu.rs"]
mod view_menu;

pub(super) fn shortcut_hint(keys: &[prefs::Shortcut], id: &str) -> String {
    let Some(binding) = keys.iter().find(|s| s.id == id) else {
        return String::new();
    };
    crate::hotkeys::display(&binding.key)
}

pub(super) type MenuRow = (&'static str, String, String, Command);

fn volume_rows(state: &State, back: Panel, keys: &[prefs::Shortcut]) -> Vec<MenuRow> {
    let mut rows = vec![(
        "chevron-left",
        "Player".into(),
        String::new(),
        Command::Show(back),
    )];
    let mute = if state.muted != 0 {
        (909, "volume", "Unmute")
    } else {
        (909, "mute", "Mute")
    };
    for (id, icon, label) in [
        (907, "arrow-up", "Volume up"),
        (908, "arrow-down", "Volume down"),
        mute,
    ] {
        rows.push((
            icon,
            label.into(),
            shortcut_hint(keys, &id.to_string()),
            Command::Volume(id),
        ));
    }
    rows
}

fn playback_entry(state: &State) -> Option<MenuRow> {
    (state.load == 2).then(|| {
        (
            "play",
            "Playback".into(),
            String::new(),
            Command::Show(Panel::Playback),
        )
    })
}

fn speed_label(rate: f64) -> String {
    // Preserve the native 0.125× step without showing floating-point noise.
    let rate = format!("{rate:.3}");
    format!(
        "Speed {}×",
        rate.trim_end_matches('0').trim_end_matches('.')
    )
}

fn playback_rows(
    state: &State,
    menu: &PlaybackMenu,
    back: Panel,
    keys: &[prefs::Shortcut],
) -> Vec<MenuRow> {
    let mut rows = vec![(
        "chevron-left",
        "Player".into(),
        String::new(),
        Command::Show(back),
    )];
    let toggle = if state.play == 2 {
        (889, "pause", "Pause")
    } else {
        (889, "play", "Play")
    };
    let repeat = if menu.repeat_forever {
        "check"
    } else {
        "repeat"
    };
    for (id, image, label) in [
        toggle,
        (890, "stop", "Stop"),
        (892, "previous", "Previous frame"),
        (891, "next", "Next frame"),
        (894, "arrow-down", "Slower"),
        (895, "arrow-up", "Faster"),
        (896, "reset", "Normal speed"),
        (967, repeat, "Repeat forever"),
    ] {
        if menu.commands.contains(&id) {
            rows.push((
                image,
                label.into(),
                shortcut_hint(keys, &id.to_string()),
                Command::Playback(id),
            ));
        }
    }
    let video = if state.dvd != 0 { "camera" } else { "video" };
    rows.extend(menu.videos.iter().map(|(id, label, selected)| {
        (
            if *selected { "check" } else { video },
            label.clone(),
            String::new(),
            Command::Playback(*id),
        )
    }));
    rows
}

fn repeat_entry(state: &State) -> Option<MenuRow> {
    (state.load == 2 && state.can_repeat != 0).then(|| {
        (
            "repeat",
            "A–B repeat".into(),
            String::new(),
            Command::Show(Panel::Repeat),
        )
    })
}

fn repeat_rows(state: &State, back: Panel, keys: &[prefs::Shortcut]) -> Vec<MenuRow> {
    let mut rows = Vec::with_capacity(4);
    rows.push((
        "chevron-left",
        "Player".into(),
        String::new(),
        Command::Show(back),
    ));
    if state.can_repeat != 0 {
        for (id, point, ms) in [
            (1202, "A", state.repeat_a_ms),
            (1203, "B", state.repeat_b_ms),
        ] {
            let (img, label) = if ms >= 0 {
                (
                    "check",
                    format!("Clear {point} · {}", crate::timecode::timestamp(ms)),
                )
            } else {
                ("position", format!("Mark {point}"))
            };
            rows.push((
                img,
                label,
                shortcut_hint(keys, &id.to_string()),
                Command::Repeat(id),
            ));
        }
        if state.repeat_a_ms >= 0 || state.repeat_b_ms >= 0 {
            rows.push((
                "reset",
                "Reset A–B".into(),
                shortcut_hint(keys, "1201"),
                Command::Repeat(1201),
            ));
        }
    }
    rows
}

fn frame_entry(state: &State) -> Option<MenuRow> {
    (state.load == 2 && state.audio_only == 0).then(|| {
        (
            "frame",
            "Video frame".into(),
            String::new(),
            Command::Show(Panel::VideoFrame),
        )
    })
}

fn frame_choice(frame: VideoFraming, id: u32) -> Option<(Role, bool)> {
    Some(match id {
        835..=842 => (Role::RadioButton, frame.size == id),
        850..=855 => (Role::RadioButton, frame.aspect == id),
        844 => (Role::CheckBox, frame.keep_aspect != 0),
        845 => (Role::CheckBox, frame.compensate != 0),
        880 => (Role::CheckBox, frame.flipped != 0),
        _ => return None,
    })
}

fn frame_rows(
    panel: Panel,
    frame: VideoFraming,
    back: Panel,
    keys: &[prefs::Shortcut],
) -> Vec<MenuRow> {
    let action = |id: u32, image: &'static str, label: &str| -> MenuRow {
        (
            image,
            label.into(),
            shortcut_hint(keys, &id.to_string()),
            Command::Frame(id),
        )
    };
    let parent = (
        "chevron-left",
        "Video frame".into(),
        String::new(),
        Command::Show(Panel::VideoFrame),
    );
    match panel {
        Panel::VideoFrame => {
            let mut rows = vec![
                (
                    "chevron-left",
                    "Player".into(),
                    String::new(),
                    Command::Show(back),
                ),
                (
                    "frame",
                    "Aspect ratio".into(),
                    String::new(),
                    Command::Show(Panel::AspectRatio),
                ),
                (
                    "position",
                    "Pan and scan".into(),
                    String::new(),
                    Command::Show(Panel::PanScan),
                ),
                action(835, "frame", "Half size"),
                action(836, "frame", "Normal size"),
                action(837, "frame", "Double size"),
                action(838, "frame", "Stretch to window"),
                action(839, "frame", "Fit inside window"),
                action(840, "frame", "Fill window"),
                action(841, "frame", "Zoom 1"),
                action(842, "frame", "Zoom 2"),
                action(844, "lock", "Keep aspect ratio"),
                action(845, "video", "Correct monitor aspect ratio"),
            ];
            if frame.allows(881) {
                rows.push(action(881, "reset", "Rotate counterclockwise"));
                rows.push(action(882, "rotate-clockwise", "Rotate clockwise"));
            }
            if frame.allows(880) {
                rows.push(action(880, "flip-horizontal", "Flip horizontally"));
            }
            rows
        }
        // Only six entries exist in the native aspect ratio table.
        Panel::AspectRatio => vec![
            parent,
            action(850, "frame", "Source"),
            action(851, "frame", "4:3"),
            action(852, "frame", "5:4"),
            action(853, "frame", "16:9"),
            action(854, "frame", "2.35:1"),
            action(855, "frame", "1.85:1"),
        ],
        Panel::PanScan => vec![
            parent,
            action(861, "reset", "Reset pan and scan"),
            action(862, "fullscreen", "Increase size"),
            action(863, "exit-fullscreen", "Decrease size"),
            action(864, "fullscreen", "Increase width"),
            action(865, "exit-fullscreen", "Decrease width"),
            action(866, "fullscreen", "Increase height"),
            action(867, "exit-fullscreen", "Decrease height"),
            action(876, "position", "Center"),
            action(868, "arrow-left", "Move left"),
            action(869, "arrow-right", "Move right"),
            action(870, "arrow-up", "Move up"),
            action(871, "arrow-down", "Move down"),
            action(872, "arrow-up-left", "Move up left"),
            action(873, "arrow-up-right", "Move up right"),
            action(874, "arrow-down-left", "Move down left"),
            action(875, "arrow-down-right", "Move down right"),
        ],
        _ => unreachable!(),
    }
}

fn native_shortcut(stroke: &Keystroke, shortcuts: &[prefs::Shortcut]) -> bool {
    // GPUI sees key-down before Windows translates it. Leave character-bound
    // fallback keys such as H to the player's WM_CHAR handler.
    let character = match stroke.key.as_str() {
        "escape" => Some(27),
        "tab" => Some(9),
        "h" if stroke.modifiers.control => Some(8),
        _ => stroke
            .key_char
            .as_deref()
            .and_then(|s| s.encode_utf16().next()),
    };
    if let Some(unit) = character {
        let alt = if stroke.modifiers.alt { "alt-" } else { "" };
        let key = format!("{alt}char-{unit:04x}");
        if shortcuts.iter().any(|s| s.key == key) {
            return true;
        }
    }
    if stroke.key == "escape" {
        // MPC-BE's AssignedKeyToCmd checks the virtual key regardless of modifiers.
        return shortcuts
            .iter()
            .any(|s| s.key.rsplit('-').next() == Some("escape"));
    }
    let mut stroke = stroke.clone();
    if let [ch] = stroke.key.as_bytes() {
        // GPUI reports the layout character and folds Shift into punctuation.
        // The native table stores the virtual key and Shift separately.
        let scan = unsafe { VkKeyScanW((*ch).into()) };
        if scan != -1 {
            stroke.key = crate::hotkeys::describe(i32::from(scan & 0xff));
            stroke.modifiers.shift |= scan & 0x100 != 0;
        }
    }
    let key = stroke.unparse(OperatingSystem::Windows);
    shortcuts.iter().any(|s| s.key == key)
}

pub(super) fn icon(name: &str, color: u32, size: f32) -> impl IntoElement + use<> {
    svg()
        .path(format!("icons/{name}.svg"))
        .size(px(size))
        .flex_shrink_0()
        .text_color(rgb(color))
}

struct ChoiceHint {
    text: SharedString,
    scrim: u32,
}

impl Render for ChoiceHint {
    fn render(&mut self, w: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w((w.viewport_size().width - px(24.)).min(px(540.)))
            .typeset(Type::Tooltip)
            .whitespace_normal()
            .px(px(10.))
            .py(px(6.))
            .rounded(px(7.))
            .bg(rgb(self.scrim))
            .border_1()
            .border_color(white().opacity(0.14))
            .text_color(white())
            .shadow_md()
            .child(self.text.clone())
    }
}

fn choice_hint(row: Stateful<Div>, text: String, scrim: u32) -> Stateful<Div> {
    let text: SharedString = text.into();
    row.tooltip_show_delay(Duration::from_millis(450))
        .tooltip(move |_, cx| {
            cx.new(|_| ChoiceHint {
                text: text.clone(),
                scrim,
            })
            .into()
        })
}

fn mouse_binding(
    load: i32,
    action: i32,
    mut flags: i32,
    mut lookup: impl FnMut(i32, i32) -> i32,
) -> i32 {
    if load == 1 && action != 4 {
        return 0;
    }
    if load != 2 {
        // mpc_mouse applies "Open recent file when idle" only to single clicks.
        flags |= 0x10000;
    }
    let command = lookup(action, flags);
    if action == 2 && command == 0 {
        // As on the film, an unassigned double click is another single press.
        lookup(1, flags)
    } else {
        command
    }
}

fn button(
    cx: &Context<Player>,
    id: impl Into<ElementId>,
    image: &str,
    name: impl Into<SharedString>,
    cmd: Command,
    theme: &Theme,
    primary: bool,
) -> Stateful<Div> {
    let name = name.into();
    let (bg, fg) = if primary {
        (theme.accent, theme.on_accent)
    } else {
        (theme.raised, theme.text)
    };
    div()
        .id(id.into())
        .role(Role::Button)
        .aria_label(name.clone())
        .tab_index(0)
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .h(px(40.))
        .px(px(14.))
        .gap(px(9.))
        .rounded(px(9.))
        .cursor_pointer()
        .typeset(Type::Button)
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .hover(move |s| s.bg(rgb(bg).blend(rgba(0xffffff16))))
        .child(icon(image, fg, 18.))
        .child(name)
        .on_click(cx.listener(move |this, _, w, cx| {
            cx.stop_propagation();
            this.dispatch(cmd.clone(), w, cx)
        }))
}

impl Player {
    fn empty(&self, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        let narrow = w.viewport_size().width < px(490.);
        let short = w.viewport_size().height < px(330.);
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(16.))
            .bg(rgb(t.base))
            .when_some(self.logo.as_ref().filter(|_| !short), |el, logo| {
                el.child(
                    img(logo.clone())
                        .size(px(100.))
                        .object_fit(ObjectFit::Contain),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.))
                    .child(div().typeset(Type::PageHeading).child("Open media"))
                    .child(
                        div()
                            .typeset(Type::Label)
                            .text_color(rgb(t.muted))
                            .child(if narrow {
                                "Drop a video, ZIP, RAR or torrent"
                            } else {
                                "Drop a video, ZIP, RAR or torrent, or paste a link"
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(button(
                        cx,
                        "open-file",
                        "folder",
                        "Open file",
                        Command::File(false),
                        t,
                        true,
                    ))
                    .child(button(
                        cx,
                        "open-link",
                        "magnet",
                        if narrow { "Link" } else { "Magnet or URL" },
                        Command::Show(Panel::Link),
                        t,
                        false,
                    )),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(14.))
                    .right(px(16.))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(button(
                        cx,
                        "preferences",
                        "settings",
                        "Settings",
                        Command::Ui(Action::Settings),
                        t,
                        false,
                    )),
            )
    }
    pub(super) fn root_rows(&self, panel: Panel, keys: &[prefs::Shortcut]) -> Vec<MenuRow> {
        let mut rows = Vec::new();
        let hint = |id: &str| shortcut_hint(keys, id);
        let archive = media::is_archive(&self.source);
        rows.push((
            "folder",
            "Open file".into(),
            hint("969"),
            Command::File(false),
        ));
        rows.push((
            "magnet",
            "Magnet or URL".into(),
            String::new(),
            Command::Show(Panel::Link),
        ));
        if panel == Panel::More {
            rows.push((
                "disc",
                "Open media…".into(),
                hint("800"),
                Command::OpenMedia,
            ));
            rows.push((
                "folder",
                "Open folder…".into(),
                hint("1016"),
                Command::OpenFolder,
            ));
            if self.state.load == 2 {
                rows.push((
                    "download",
                    "Save media".into(),
                    String::new(),
                    Command::Show(Panel::Export),
                ));
            }
        }
        rows.push((
            "disc",
            "Open disc".into(),
            String::new(),
            Command::Show(Panel::OpenDisc),
        ));
        rows.extend(playback_entry(&self.state));
        rows.push((
            if self.state.muted != 0 {
                "mute"
            } else {
                "volume"
            },
            "Volume".into(),
            format!("{}%", self.state.volume.clamp(0, 100)),
            Command::Show(Panel::Volume),
        ));
        rows.extend(repeat_entry(&self.state));
        rows.extend(frame_entry(&self.state));
        rows.push((
            "window",
            "Window".into(),
            String::new(),
            Command::Show(Panel::View),
        ));
        rows.extend(renderer_menu::entry(&self.state));
        let (image, label, target) = if archive && !self.entries.is_empty() {
            ("folder", "Archive videos", Panel::Files)
        } else {
            ("playlist", "Playlist", Panel::Playlist)
        };
        rows.push((image, label.into(), hint("824"), Command::Show(target)));
        if !archive && !self.entries.is_empty() {
            rows.push((
                "download",
                "Torrent files".into(),
                String::new(),
                Command::Show(Panel::Files),
            ))
        }
        if self.state.load == 2 {
            if self.state.dvd != 0 && !self.services.engine.dvd_commands().is_empty() {
                rows.push((
                    "disc",
                    "DVD navigation".into(),
                    String::new(),
                    Command::Show(Panel::Disc),
                ));
            }
            rows.extend([
                (
                    "subtitles",
                    "Subtitles".into(),
                    hint("1001"),
                    Command::Show(Panel::Captions),
                ),
                (
                    "volume",
                    "Audio tracks".into(),
                    hint("1000"),
                    Command::Show(Panel::Audio),
                ),
                (
                    "chapters",
                    "Jump to".into(),
                    hint("1002"),
                    Command::Show(Panel::JumpTo),
                ),
                (
                    "previous",
                    "Previous".into(),
                    hint("921"),
                    Command::Ui(Action::Previous),
                ),
                (
                    "next",
                    "Next".into(),
                    hint("922"),
                    Command::Ui(Action::Next),
                ),
                (
                    "fullscreen",
                    "Fullscreen".into(),
                    "Enter".into(),
                    Command::Ui(Action::Fullscreen),
                ),
                (
                    "close",
                    "Close media".into(),
                    hint("804"),
                    Command::CloseFile,
                ),
            ]);
        }
        if panel == Panel::More {
            if self.state.load == 2 {
                rows.push((
                    "properties",
                    "File properties".into(),
                    hint("814"),
                    Command::Properties(None),
                ));
                if self.selected.is_none() {
                    rows.push((
                        "favorite",
                        "Add favorite".into(),
                        hint("938"),
                        Command::Library(sessions::Tab::Add),
                    ));
                }
            }
            rows.push((
                "history",
                "Recent files".into(),
                hint("1006"),
                Command::Show(Panel::Recent),
            ));
            rows.push((
                "history",
                "History".into(),
                hint("1018"),
                Command::Library(sessions::Tab::History),
            ));
            rows.push((
                "favorite",
                "Favorites".into(),
                hint("936"),
                Command::Show(Panel::Favorites),
            ));
            if self.state.can_go_to() {
                rows.push(("goto", "Go to position".into(), hint("893"), Command::GoTo));
            }
            rows.push((
                "layers",
                "Playback tools".into(),
                String::new(),
                Command::Show(Panel::Tools),
            ));
        }
        rows.push((
            "settings",
            "Settings".into(),
            hint("815"),
            Command::Ui(Action::Settings),
        ));
        rows.push((
            "about",
            "About MPC-REDUX".into(),
            "Ctrl+F1".into(),
            Command::About,
        ));
        if panel == Panel::Short {
            rows.retain(|(_, _, _, cmd)| {
                !matches!(
                    cmd,
                    Command::About
                        | Command::Page(_)
                        | Command::Show(Panel::Link)
                        | Command::Ui(Action::Previous | Action::Next)
                )
            });
        }
        rows
    }

    fn panel(&mut self, t: &Theme, w: &Window, cx: &Context<Self>) -> AnyElement {
        if matches!(self.panel, Panel::More | Panel::Short) {
            return self.context_menu(t, w, cx);
        }
        let mut rows: Vec<MenuRow> = vec![];
        let menu_keys = self.panel.uses_menu_keys();
        let captions = self.panel == Panel::Captions;
        let adjusting = self.panel.adjusting_tracks();
        let framing = self.panel.framing();
        let window_menu = matches!(self.panel, Panel::View | Panel::WindowSize | Panel::OnTop);
        let renderer_menu = self.panel.renderer_menu();
        let playlist = self.panel == Panel::Playlist;
        let playlist_menu = self.panel.playlist_menu();
        let search = playlist && self.search_visible();
        let stack_playlist = playlist && w.viewport_size().width < px(350.);
        let online = matches!(self.panel, Panel::Online(_));
        let chooser = captions || online
            || matches!(
                self.panel,
                Panel::Audio
                    | Panel::Recent
                    | Panel::Favorites
                    | Panel::Files
                    | Panel::OpenDisc
                    | Panel::Disc
                    | Panel::Playback
                    | Panel::VideoTracks
                    | Panel::Speed
                    | Panel::JumpTo
            );
        let archive = media::is_archive(&self.source);
        let mut headings = Vec::new();
        let mut selected_row = None;
        let mut video_start = None;
        let keys = &self.services.prefs.read(cx).snapshot().shortcuts;
        let hint = |id: &str| shortcut_hint(keys, id);
        let title = match self.panel {
            Panel::None => return div().into_any_element(),
            Panel::Export => {
                rows.extend([
                    (
                        "chevron-left",
                        "Player".into(),
                        String::new(),
                        Command::Show(Panel::More),
                    ),
                    (
                        "download",
                        "Save a copy".into(),
                        hint("805"),
                        Command::SaveCopy,
                    ),
                    (
                        "camera",
                        "Save image".into(),
                        hint("806"),
                        Command::SaveImage(false),
                    ),
                    (
                        "layers",
                        "Save thumbnails".into(),
                        hint("808"),
                        Command::SaveImage(true),
                    ),
                    (
                        "subtitles",
                        "Save subtitles".into(),
                        hint("810"),
                        Command::SaveSubtitle,
                    ),
                ]);
                if self.selected.is_none() {
                    rows.push((
                        "playlist",
                        "Save playlist".into(),
                        String::new(),
                        Command::SavePlaylist,
                    ));
                }
                "Save media"
            }
            Panel::OpenDisc => {
                rows = disc_menu::rows(&self.disc_sources, self.disc_back, keys);
                "Open disc"
            }
            Panel::Disc => {
                rows.push((
                    "chevron-left",
                    "Player".into(),
                    String::new(),
                    Command::Show(self.menu_keys.menu_parent()),
                ));
                let allowed = self.services.engine.dvd_commands();
                for (heading, items) in [
                    (
                        "Disc menus",
                        &[
                            (924, "disc", "Root menu"),
                            (923, "video", "Title menu"),
                            (928, "chapters", "Chapter menu"),
                            (926, "volume", "Audio menu"),
                            (925, "subtitles", "Subtitle menu"),
                            (927, "camera", "Angle menu"),
                        ][..],
                    ),
                    (
                        "Navigation",
                        &[
                            (933, "check", "Activate selection"),
                            (929, "chevron-left", "Move left"),
                            (930, "chevron-right", "Move right"),
                            (931, "arrow-up", "Move up"),
                            (932, "arrow-down", "Move down"),
                            (934, "replay", "Return to previous menu"),
                            (935, "play", "Resume title"),
                        ][..],
                    ),
                ] {
                    let start = rows.len();
                    for &(id, icon, label) in items {
                        if allowed.contains(&id) {
                            rows.push((
                                icon,
                                label.into(),
                                hint(&id.to_string()),
                                Command::Disc(id),
                            ));
                        }
                    }
                    if rows.len() > start {
                        headings.push((start, heading));
                    }
                }
                "DVD navigation"
            }
            Panel::TorrentLimit => {
                let current = self.services.engine.downloads().torrent_limit_kib;
                let mut limits = vec![0, 256, 512, 1024, 2048, 4096, 8192, 16384, 32768];
                if !limits.contains(&current) {
                    limits.push(current);
                    limits.sort_unstable();
                }
                for kib in limits {
                    rows.push((
                        if kib == 0 { "speed-unlimited" } else { "speed-limited" },
                        media::limit_label(kib),
                        String::new(),
                        Command::TorrentLimit(kib),
                    ));
                }
                "Torrent download limit"
            }
            Panel::Clock => {
                rows.extend([
                    (
                        "clock",
                        "Show remaining time".into(),
                        String::new(),
                        Command::Clock(ClockOption::Remaining),
                    ),
                    (
                        "timeline",
                        "Show milliseconds".into(),
                        String::new(),
                        Command::Clock(ClockOption::Milliseconds),
                    ),
                ]);
                "Playback time"
            }
            Panel::Volume => {
                rows = volume_rows(&self.state, self.menu_keys.menu_parent(), keys);
                "Volume"
            }
            Panel::Speed => {
                rows = playback_rows(&self.state, &self.playback, self.playback_back, keys);
                rows.retain(|r| matches!(r.3, Command::Show(_) | Command::Playback(894..=896)));
                "Playback speed"
            }
            Panel::Playback | Panel::VideoTracks => {
                rows = playback_rows(&self.state, &self.playback, self.playback_back, keys);
                let tracks = self.panel == Panel::VideoTracks;
                if tracks {
                    rows.retain(|r| {
                        matches!(r.3, Command::Show(_) | Command::Playback(2400..=2499))
                    });
                    if self.playback.videos.is_empty() {
                        rows.push((
                            "check",
                            self.playback
                                .single_video
                                .clone()
                                .unwrap_or_else(|| "Current video".into()),
                            String::new(),
                            Command::Show(Panel::None),
                        ));
                        video_start = Some(1);
                        selected_row = Some(1);
                    }
                }
                if !self.playback.videos.is_empty() {
                    let start = rows.len() - self.playback.videos.len();
                    video_start = Some(start);
                    let heading = if self.state.dvd != 0 {
                        "DVD angles"
                    } else {
                        "Video streams"
                    };
                    if !tracks {
                        headings.push((start, heading));
                    }
                    selected_row = self
                        .playback
                        .videos
                        .iter()
                        .position(|row| row.2)
                        .map(|i| start + i);
                }
                if tracks && self.state.dvd != 0 {
                    "DVD angles"
                } else if tracks {
                    "Video tracks"
                } else {
                    "Playback"
                }
            }
            Panel::Repeat => {
                rows = repeat_rows(&self.state, self.repeat_back, keys);
                "A–B repeat"
            }
            Panel::VideoFrame | Panel::AspectRatio | Panel::PanScan => {
                rows = frame_rows(self.panel, self.framing, self.frame_back, keys);
                match self.panel {
                    Panel::AspectRatio => "Aspect ratio",
                    Panel::PanScan => "Pan and scan",
                    _ => "Video frame",
                }
            }
            Panel::View | Panel::WindowSize | Panel::OnTop => {
                rows = view_menu::rows(self.panel, &self.state, self.view_back, keys);
                match self.panel {
                    Panel::WindowSize => "Window size",
                    Panel::OnTop => "Always on top",
                    _ => "Window",
                }
            }
            Panel::Renderer | Panel::Stereo | Panel::ResetRenderer => {
                rows = renderer_menu::rows(self.panel, &self.renderer, self.renderer_back, keys);
                match self.panel {
                    Panel::Stereo => "Stereo 3D",
                    Panel::ResetRenderer => "Reset renderer settings",
                    _ => "Video renderer",
                }
            }
            Panel::AfterPlayback => {
                rows.push((
                    "chevron-left",
                    "Playback tools".into(),
                    String::new(),
                    Command::Show(Panel::Tools),
                ));
                for (id, label) in [
                    (948, "Do nothing"),
                    (912, "Exit player"),
                    (913, "Sleep"),
                    (914, "Hibernate"),
                    (915, "Shut down"),
                    (916, "Sign out"),
                    (917, "Lock"),
                    (1081, "Do nothing"),
                    (1077, "Exit player"),
                    (1078, "Close file"),
                    (1080, "Close file and minimize"),
                    (947, "Play next in folder"),
                    (1079, "Loop folder"),
                ] {
                    if id == 948 || id == 1081 {
                        headings.push((rows.len(), if id == 948 { "Once" } else { "Every time" }));
                    }
                    let img = if self.services.engine.after_playback_checked(id) {
                        "check"
                    } else {
                        "clock"
                    };
                    rows.push((
                        img,
                        label.into(),
                        hint(&id.to_string()),
                        Command::AfterPlayback(id),
                    ));
                }
                "After playback"
            }
            Panel::Presets => {
                rows.push((
                    "chevron-left",
                    "Playback tools".into(),
                    String::new(),
                    Command::Show(Panel::Tools),
                ));
                if self.state.load == 2 {
                    for (i, name) in pan_scan::presets().into_iter().enumerate() {
                        rows.push(("position", name, String::new(), Command::Preset(i)));
                    }
                }
                rows.push((
                    "edit",
                    "Edit presets".into(),
                    String::new(),
                    Command::PanScan,
                ));
                "Pan and scan"
            }
            Panel::Tools => {
                rows.extend([
                    (
                        "chevron-left",
                        "Player".into(),
                        String::new(),
                        Command::Show(Panel::More),
                    ),
                    (
                        "chip",
                        "Active filters".into(),
                        hint("951"),
                        Command::ActiveFilters(None),
                    ),
                    (
                        "layers",
                        "Select shaders".into(),
                        hint("1039"),
                        Command::ShaderSelector,
                    ),
                    (
                        "shaders",
                        "Shader editor".into(),
                        hint("826"),
                        Command::Shaders,
                    ),
                    (
                        "position",
                        "Pan and scan".into(),
                        String::new(),
                        Command::Show(Panel::Presets),
                    ),
                    (
                        "type",
                        "Subtitle styles".into(),
                        hint("1172"),
                        Command::TrackStyles,
                    ),
                    (
                        "resync",
                        "Subtitle timing".into(),
                        hint("823"),
                        Command::Resync,
                    ),
                    ("capture", "Capture".into(), hint("825"), Command::Capture),
                    (
                        "waveform",
                        "Channels".into(),
                        hint("1009"),
                        Command::Navigation,
                    ),
                    ("network", "Tuner scan".into(), hint("974"), Command::Tuner),
                ]);
                rows.push((
                    "playlist",
                    "Playlist tabs".into(),
                    String::new(),
                    Command::PlaylistTabs(0x10009),
                ));
                rows.push((
                    "clock",
                    "After playback".into(),
                    hint("1003"),
                    Command::Show(Panel::AfterPlayback),
                ));
                rows.push((
                    "keyboard",
                    "Command line switches".into(),
                    hint("941"),
                    Command::Help,
                ));
                "Playback tools"
            }
            Panel::More | Panel::Short => unreachable!(),
            Panel::Playlist => {
                for (id, name, duration, folder) in &self.playlist {
                    rows.push((
                        if *folder {
                            "folder"
                        } else if *id == self.state.playlist_id {
                            "play"
                        } else {
                            "video"
                        },
                        name.clone(),
                        duration.clone(),
                        Command::PlayItem(*id),
                    ));
                }
                "Playlist"
            }
            Panel::RenamePlaylistItem => "Rename entry",
            Panel::DeletePlaylistFiles => "Delete from disk",
            Panel::PlaylistOptions => {
                rows = playlist_menu::options_rows(
                    &self.playlist_options,
                    !self.playlist.is_empty(),
                    keys,
                );
                "Playlist options"
            }
            Panel::PlaylistItem => {
                rows = playlist_menu::item_rows(
                    &self.playlist_options,
                    &self.playlist,
                    self.playlist_item,
                    self.playlist_item
                        .and_then(|id| self.playlist_paths.get(&id))
                        .map(String::as_str),
                    self.playlist_selection.len(),
                );
                "Playlist item"
            }
            Panel::ClearPlaylist => {
                rows = playlist_menu::clear_rows(&self.playlist_options, !self.playlist.is_empty());
                "Clear playlist"
            }
            Panel::Recent | Panel::Favorites | Panel::ClearHistory => {
                rows = quick_menu::rows(
                    self.panel,
                    &self.quick_snapshot,
                    self.selected.is_none(),
                    keys,
                );
                match self.panel {
                    Panel::Recent => "Recent files",
                    Panel::Favorites => "Favorites",
                    _ => "Clear history?",
                }
            }
            Panel::JumpTo => {
                rows = jump_menu::rows(&self.destinations.targets, self.jump_back);
                "Jump to"
            }
            Panel::Files => {
                for e in self.entries.iter().filter(|e| e.kind == EntryKind::Video) {
                    rows.push((
                        if self.selected.is_some_and(|(id, _)| id == e.id) {
                            "check"
                        } else {
                            "play"
                        },
                        e.name.clone(),
                        media::size_label(e.bytes),
                        Command::Video(e.id),
                    ));
                }
                if archive {
                    "Choose a video in the archive"
                } else {
                    "Choose a video"
                }
            }
            Panel::Online(step) => {
                rows = self.online.rows(step);
                step.title()
            }
            Panel::Captions => {
                let choices = subtitle_menu::choices(
                    &self.tracks,
                    &self.entries,
                    &self.session.torrent_subtitles,
                    &self.local,
                    &self.picker.search,
                    archive,
                );
                rows = choices.rows;
                headings = choices.headings;
                selected_row = choices.selected;
                if self.session.track_target(&self.state).is_some() && self.track_controls.can_load_subtitle != 0 {
                    let hint = if keys.iter().any(|s| matches!(s.key.as_str(), "d" | "char-0064" | "char-0044")) {
                        ""
                    } else {
                        "D"
                    };
                    rows.push((
                        "search",
                        "Search SubSource…".into(),
                        hint.into(),
                        Command::Show(Panel::Online(Step::Query)),
                    ));
                }
                "Subtitles"
            }
            Panel::Audio => {
                let choices = audio_menu::choices(&self.tracks);
                rows = choices.rows;
                headings = choices.headings;
                selected_row = choices.selected;
                rows.extend(track_menu::audio_actions(&self.track_controls, keys));
                "Audio"
            }
            Panel::AudioControls => {
                rows = track_menu::audio_rows(&self.track_controls, keys);
                "Audio controls"
            }
            Panel::SubtitleControls => {
                rows = track_menu::subtitle_rows(&self.track_controls, keys);
                "Subtitle controls"
            }
            Panel::Link => "Open a link",
            Panel::GoTime | Panel::GoFrame => "Go to position",
        };
        let track_picker = self.panel.track_kind().is_some();
        let panel_notice = if online {
            self.online.status.as_ref()
        } else if track_picker {
            self.picker.error.as_ref()
        } else if self.panel.quick_menu() {
            self.quick_error.as_ref()
        } else {
            self.notice
                .as_ref()
                .filter(|_| playlist_menu && self.panel != Panel::DeletePlaylistFiles)
                .map(|(message, _)| message)
        };
        let reserved = if captions { 164. } else { 116. }
            + if panel_notice.is_some() { 58. } else { 0. }
            + if search { 46. } else { 0. }
            + if stack_playlist { 50. } else { 0. };
        let mut content = div()
            .id(if self.panel == Panel::Recent {
                "recent-files"
            } else if self.panel == Panel::Favorites {
                "favorites"
            } else if self.panel == Panel::ClearHistory {
                "clear-history"
            } else if online {
                "subsource-choices"
            } else if captions {
                "caption-choices"
            } else if self.panel == Panel::Audio {
                "audio-choices"
            } else if self.panel == Panel::OpenDisc {
                "open-disc-choices"
            } else if self.panel == Panel::Disc {
                "dvd-choices"
            } else if self.panel == Panel::Playback {
                "playback-choices"
            } else if self.panel == Panel::JumpTo {
                "jump-choices"
            } else if chooser {
                "video-choices"
            } else {
                match self.panel {
                    Panel::Tools => "tools",
                    Panel::Presets => "presets",
                    Panel::AfterPlayback => "after",
                    Panel::Repeat => "repeat",
                    Panel::Volume => "volume-controls",
                    Panel::TorrentLimit => "torrent-limit",
                    Panel::Clock => "playback-time",
                    Panel::VideoFrame => "video-frame",
                    Panel::AspectRatio => "aspect-ratio",
                    Panel::PanScan => "pan-scan",
                    Panel::View => "window-controls",
                    Panel::WindowSize => "window-size",
                    Panel::OnTop => "always-on-top",
                    Panel::Renderer => "video-renderer",
                    Panel::Stereo => "stereo-3d",
                    Panel::ResetRenderer => "reset-renderer",
                    Panel::Playlist => "playlist-items",
                    Panel::PlaylistItem => "playlist-item",
                    Panel::RenamePlaylistItem => "playlist-rename",
                    Panel::DeletePlaylistFiles => "playlist-delete",
                    Panel::PlaylistOptions => "playlist-options-menu",
                    Panel::ClearPlaylist => "clear-playlist",
                    Panel::AudioControls => "audio-controls",
                    Panel::SubtitleControls => "subtitle-adjustments",
                    Panel::Export => "export",
                    _ => "choices",
                }
            })
            .overflow_y_scroll()
            .when(playlist, |el| el.track_scroll(&self.playlist_scroll))
            .when(menu_keys, |el| el.track_scroll(&self.menu_keys.scroll))
            .max_h(
                (w.viewport_size().height - px(reserved)).max(px(if playlist { 44. } else { 68. })),
            )
            .flex()
            .flex_col()
            .gap(px(2.));
        let row_scale = if playlist {
            self.state.playlist_font_percent.clamp(100, 200) as f32 / 100.
        } else {
            1.
        };
        if playlist && rows.is_empty() {
            let message = if self.playlist_options.explorer() {
                "This folder is empty."
            } else {
                "Add files or drop videos here to start a playlist."
            };
            content = content.child(
                div()
                    .id("playlist-status")
                    .role(Role::Status)
                    .aria_label(message)
                    .py(px(16.))
                    .px(px(10.))
                    .typeset(Type::Help)
                    .text_color(rgb(t.muted))
                    .child(message),
            );
        }
        let hover = rgb(t.raised);
        let mut child = 0;
        for (index, (img, label, info, cmd)) in rows.into_iter().enumerate() {
            let heading: Option<SharedString> = match cmd {
                Command::JumpTarget(i) => jump_menu::heading(&self.destinations.targets, i),
                Command::RefreshDiscs => Some("Optical drives".into()),
                Command::PlaySession(sessions::Tab::Files, 0) => Some("Favorite files".into()),
                Command::PlaySession(sessions::Tab::Dvds, 0) => Some("Favorite DVDs".into()),
                Command::ConfirmClearHistory => {
                    Some("Remove all playback history? Your files will be kept.".into())
                }
                Command::Frame(835) => Some("Frame size".into()),
                Command::Frame(844) => Some("Display".into()),
                Command::Frame(862) => Some("Size".into()),
                Command::Frame(876) => Some("Position".into()),
                Command::View(817) => Some("Visible controls".into()),
                Command::View(827) => Some("Layout presets".into()),
                Command::Show(Panel::ResetRenderer) => Some("Defaults".into()),
                Command::Renderer(id) => renderer_menu::heading(&self.renderer, id),
                Command::PlaylistEdit(1) => Some("Order".into()),
                Command::PlaylistEdit(11) => Some("Cleanup".into()),
                Command::PlaylistEdit(9) => Some("Playback".into()),
                Command::PlaylistEdit(17) => Some("Display".into()),
                Command::CopyPlaylistPath if self.playlist_selection.len() > 1 => {
                    Some(format!("{} items selected", self.playlist_selection.len()).into())
                }
                Command::PlaylistEdit(12) => {
                    Some("Remove all items from this playlist? Files on disk will be kept.".into())
                }
                Command::PlayItem(id) if self.panel == Panel::PlaylistItem => self
                    .playlist
                    .iter()
                    .find(|item| item.0 == id)
                    .map(|item| item.1.clone().into()),
                Command::Adjust(id) => track_menu::heading(&self.track_controls, id),
                _ => headings
                    .iter()
                    .find(|(start, _)| *start == index)
                    .map(|(_, title)| (*title).into()),
            };
            if let Some(heading) = heading {
                child += 1;
                content = content.child(
                    div()
                        .flex_none()
                        .pt(px(10.))
                        .pb(px(3.))
                        .px(px(10.))
                        .typeset(Type::Help)
                        .text_color(rgb(t.muted))
                        .id(("choice-heading", index))
                        .when(
                            matches!(
                                self.panel,
                                Panel::Playback
                                    | Panel::OpenDisc
                                    | Panel::JumpTo
                                    | Panel::Captions
                                    | Panel::Audio
                            ) || self.panel.quick_menu()
                                || framing
                                || window_menu
                                || renderer_menu
                                || playlist_menu
                                || adjusting,
                            |label| label.role(Role::Label).aria_value(heading.clone()),
                        )
                        .child(heading),
                );
            }
            let choice_state = match &cmd {
                Command::TorrentLimit(kib) => Some((Role::RadioButton, self.services.engine.downloads().torrent_limit_kib == *kib)),
                Command::Clock(option) => Some((Role::CheckBox, self.state.clock_checked(*option))),
                Command::JumpTarget(i) => jump_menu::choice(&self.destinations.targets, *i),
                Command::Frame(id) => frame_choice(self.framing, *id),
                Command::View(id) => view_menu::choice(&self.state, *id),
                Command::Renderer(id) => renderer_menu::choice(&self.renderer, *id),
                Command::PlaylistEdit(id) => playlist_menu::choice(&self.playlist_options, *id),
                Command::Adjust(id) => track_menu::choice(&self.track_controls, *id),
                _ => None,
            };
            let current = selected_row == Some(index)
                || choice_state.is_some_and(|(_, selected)| selected)
                || match &cmd {
                    Command::PlayItem(id) => playlist && self.playlist_selection.contains(*id),
                    Command::Video(id) => self.selected.is_some_and(|(active, _)| active == *id),
                    _ => false,
                };
            // Keep the extension and the folder hierarchy independently legible.
            let track_source = (online || matches!(cmd, Command::Track(..))) && !info.is_empty();
            let (name, folder) = if track_source {
                (label.as_str(), Some(info.as_str()))
            } else if matches!(
                cmd,
                Command::Video(_) | Command::TorrentSub(_) | Command::Sidecar(_)
            ) {
                label
                    .rsplit_once(['/', '\\'])
                    .map(|(dir, file)| (file, Some(dir)))
                    .unwrap_or((&label, None))
            } else {
                (label.as_str(), None)
            };
            let video_choice = video_start.is_some_and(|start| index >= start);
            let stack_duration = playlist
                && !info.is_empty()
                && w.viewport_size().width < px(280. + 100. * row_scale);
            let interactive = playlist || menu_keys || online;
            let disabled = matches!(cmd, Command::JumpTarget(i) if !jump_menu::enabled(&self.destinations.targets, i));
            let focused = menu_keys
                && !disabled
                && self
                    .menu_keys
                    .row(&cmd, &label, Some(child), img == "chevron-left");
            child += 1;
            content = content.child(
                div()
                    .id(match &cmd {
                        Command::Optical(letter) => ("optical-drive", usize::from(*letter)).into(),
                        Command::PlayItem(id) if playlist => ("playlist-row", *id as usize).into(),
                        // Inserting a neighbor must not transfer tab focus to another file.
                        Command::Sidecar(path) => {
                            ElementId::from(std::sync::Arc::<Path>::from(path.as_path()))
                        }
                        _ => ("choice", index).into(),
                    })
                    .when(interactive, |row| {
                        let full = match &cmd {
                            Command::Sidecar(path) => path.to_string_lossy().into_owned(),
                            _ => label.clone(),
                        };
                        let row = row
                            .role(Role::Button)
                            .when(video_choice || matches!(cmd, Command::Track(..)), |row| {
                                row.role(Role::RadioButton).aria_toggled(current.into())
                            })
                            .when(matches!(cmd, Command::Playback(967)), |row| {
                                row.role(Role::CheckBox)
                                    .aria_toggled(self.playback.repeat_forever.into())
                            })
                            .when_some(choice_state, |row, (role, selected)| {
                                row.role(role).aria_toggled(selected.into())
                            })
                            .aria_label(if info.is_empty() {
                                full.clone()
                            } else {
                                format!("{full} · {info}")
                            })
                            .aria_selected(current)
                            .when(!disabled, |row| row.tab_index(0))
                            .when(menu_keys, |row| {
                                row.focus_visible(|s| s.bg(rgb(t.accent).opacity(0.18)))
                            });
                        if let Command::PlayItem(id) = cmd
                            && playlist
                            && self.selected.is_none()
                            && self.playlist_options.checked(19)
                        {
                            let path = self.playlist_paths.get(&id).map(String::as_str);
                            row.when_some(
                                playlist_menu::item_hint(full, path, img == "folder"),
                                |row, text| choice_hint(row, text, t.scrim),
                            )
                        } else if chooser && !matches!(cmd, Command::Track(_, -1, _)) {
                            let hint = if track_source {
                                format!("{full} · {info}")
                            } else {
                                full
                            };
                            choice_hint(row, hint, t.scrim)
                        } else {
                            row
                        }
                    })
                    .when(current, |row| {
                        row.bg(rgb(t.accent).opacity(0.13))
                            .text_color(rgb(t.accent))
                    })
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .flex_shrink_0()
                    .min_h(px(40. * row_scale))
                    .py(px(8.))
                    .px(px(10.))
                    .when(focused, |row| {
                        row.aria_active_descendant()
                            .border_2()
                            .border_color(rgb(t.accent))
                            .py(px(6.))
                            .px(px(8.))
                    })
                    .rounded(px(7.))
                    .when(disabled, |row| row.text_color(rgb(t.muted)).opacity(0.68))
                    .when(!disabled, |row| {
                        row.cursor_pointer().hover(move |s| s.bg(hover))
                    })
                    .child(icon(
                        if choice_state.is_some() && current {
                            "check"
                        } else {
                            img
                        },
                        t.accent,
                        18.,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .when(folder.is_some() || stack_duration, |el| {
                                el.flex().flex_col().gap(px(2.))
                            })
                            .child(
                                div()
                                    .typeset_scaled(Type::Label, row_scale)
                                    .when(playlist || chooser, |text| {
                                        text.truncate().text_ellipsis_middle()
                                    })
                                    .child(name.to_owned()),
                            )
                            .when(stack_duration, |el| {
                                el.child(
                                    div()
                                        .typeset_scaled(Type::ChapterTime, row_scale)
                                        .text_color(rgb(t.muted))
                                        .truncate()
                                        .child(info.clone()),
                                )
                            })
                            .when_some(folder, |el, dir| {
                                el.child(
                                    div()
                                        .typeset(Type::Help)
                                        .text_color(rgb(t.muted))
                                        .truncate()
                                        .text_ellipsis_middle()
                                        .child(dir.to_owned()),
                                )
                            }),
                    )
                    .when(!stack_duration && !track_source, |row| {
                        row.child(
                            div()
                                .typeset_scaled(
                                    if playlist || chooser {
                                        Type::ChapterTime
                                    } else {
                                        Type::Help
                                    },
                                    row_scale,
                                )
                                .when(playlist || chooser, |time| {
                                    time.flex_none().whitespace_nowrap()
                                })
                                .text_color(rgb(t.muted))
                                .child(info),
                        )
                    })
                    .when_some(
                        match &cmd {
                            Command::PlayItem(id) if playlist => Some(*id),
                            _ => None,
                        },
                        |row, id| {
                            playlist_menu::item_action(
                                row,
                                id,
                                &label,
                                self.selected.is_none() && self.playlist_options.valid,
                                t,
                                cx,
                            )
                        },
                    )
                    .when(!disabled, |row| {
                        row.on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                            cx.stop_propagation();
                            this.menu_keys.clear_focus();
                            if let Command::PlayItem(id) = cmd
                                && playlist
                                && this.playlist_click(id, e.modifiers(), w, cx)
                            {
                                return;
                            }
                            this.dispatch(cmd.clone(), w, cx)
                        }))
                    }),
            );
        }
        if self.panel == Panel::JumpTo
            && let Some(message) = jump_menu::status(&self.destinations.targets)
        {
            content = content.child(
                div()
                    .id("jump-status")
                    .role(Role::Status)
                    .aria_label(message)
                    .py(px(16.))
                    .px(px(10.))
                    .typeset(Type::Help)
                    .text_color(rgb(t.muted))
                    .child(message),
            );
        }
        if let Some(message) = quick_menu::status(self.panel, &self.quick_snapshot) {
            content = content.child(
                div()
                    .id("quick-status")
                    .role(Role::Status)
                    .aria_label(message)
                    .py(px(16.))
                    .px(px(10.))
                    .typeset(Type::Help)
                    .text_color(rgb(t.muted))
                    .child(message),
            );
        }
        if captions && self.picker.scanning() {
            content = content.child(
                div()
                    .id("subtitle-scan")
                    .role(Role::Status)
                    .aria_label("Looking for subtitle files…")
                    .flex_none()
                    .py(px(8.))
                    .px(px(10.))
                    .typeset(Type::Help)
                    .text_color(rgb(t.muted))
                    .child("Looking for subtitle files…"),
            );
        }
        if self.panel == Panel::OpenDisc
            && let Some(status) = disc_menu::status(&self.disc_sources)
        {
            content = content.child(
                div()
                    .id("optical-status")
                    .role(Role::Label)
                    .aria_value(status)
                    .flex_none()
                    .min_h(px(40.))
                    .py(px(8.))
                    .px(px(10.))
                    .typeset(Type::Help)
                    .text_color(rgb(t.muted))
                    .child(status),
            );
        }
        if self.panel == Panel::DeletePlaylistFiles {
            let paths = self
                .deletion
                .as_ref()
                .map(|d| d.paths())
                .unwrap_or_default();
            content = content.child(playlist_menu::deletion_review(paths, t, cx));
        } else if self.panel == Panel::RenamePlaylistItem {
            content = content.child(playlist_menu::rename_field(self, t, w, cx));
        } else if self.panel.editing() {
            let link = self.panel == Panel::Link;
            let query = self.panel == Panel::Online(Step::Query);
            let frames = self.panel == Panel::GoFrame;
            if !link && !query {
                content = content.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(button(
                            cx,
                            "goto-time",
                            "goto",
                            "Time",
                            Command::Show(Panel::GoTime),
                            t,
                            !frames,
                        ))
                        .child(button(
                            cx,
                            "goto-frame",
                            "video",
                            "Frame",
                            Command::Show(Panel::GoFrame),
                            t,
                            frames,
                        )),
                );
            }
            content = content
                .gap(px(12.))
                .px(px(6.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_shrink_0()
                        .h(px(36.))
                        .px(px(10.))
                        .border_1()
                        .border_color(rgb(t.accent))
                        .rounded(px(7.))
                        .bg(rgb(t.raised))
                        .child(div().flex_1().min_w_0().h(px(20.)).child(self.link.clone())),
                )
                .when(!link && !query, |el| {
                    el.child(
                        div()
                            .typeset(Type::Help)
                            .text_color(rgb(if self.jump.error.is_some() {
                                t.text
                            } else {
                                t.muted
                            }))
                            .child(self.jump.error.unwrap_or(if frames {
                                "Frame number, optionally followed by a comma and frame rate."
                            } else {
                                "Enter minutes and seconds, or hh:mm:ss.mmm."
                            })),
                    )
                })
                .child(button(
                    cx,
                    "link-go",
                    if query { "search" } else if link { "link" } else { "goto" },
                    if query { "Search" } else if link { "Open" } else { "Go" },
                    if query { Command::Online(subsource::Choice::Search) } else if link { Command::Link } else { Command::Jump },
                    t,
                    true,
                ));
        }
        let panel = div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000066))
            .occlude()
            .child(
                div().absolute().inset_0().id("backdrop").on_click(
                    cx.listener(|p, _, w, cx| p.dispatch(Command::Show(Panel::None), w, cx)),
                ),
            )
            .child(
                div()
                    .occlude()
                    .w(
                        (w.viewport_size().width - px(32.)).min(px(if playlist || chooser {
                            560.
                        } else {
                            472.
                        })),
                    )
                    .p(px(12.))
                    .rounded(px(14.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .bg(rgb(t.panel))
                    .text_color(rgb(t.text))
                    .border_1()
                    .border_color(rgb(t.edge).opacity(0.6))
                    .shadow_lg()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .pl(px(10.))
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_1()
                                    .typeset(Type::GroupHeading)
                                    .id("panel-title")
                                    .role(Role::Label)
                                    .aria_value(title)
                                    .child(title),
                            )
                            .when(self.panel == Panel::Volume, |header| {
                                let level = format!("{}%", self.state.volume.clamp(0, 100));
                                header.child(
                                    div()
                                        .id("volume-level")
                                        .role(Role::Label)
                                        .aria_value(format!("Volume {level}"))
                                        .typeset(Type::ChapterTime)
                                        .text_color(rgb(t.muted))
                                        .child(level),
                                )
                            })
                            .when(
                                matches!(self.panel, Panel::Playback | Panel::Speed),
                                |header| {
                                    let speed = speed_label(self.playback.rate);
                                    header.child(
                                        div()
                                            .id("playback-speed")
                                            .role(Role::Label)
                                            .aria_value(speed.clone())
                                            .typeset(Type::ChapterTime)
                                            .text_color(rgb(t.muted))
                                            .child(speed),
                                    )
                                },
                            )
                            .when(
                                self.panel == Panel::VideoFrame && self.framing.can_transform != 0,
                                |header| {
                                    let rotation = format!("Rotation {}°", self.framing.rotation);
                                    header.child(
                                        div()
                                            .id("frame-rotation")
                                            .role(Role::Label)
                                            .aria_value(rotation.clone())
                                            .typeset(Type::ChapterTime)
                                            .text_color(rgb(t.muted))
                                            .child(rotation),
                                    )
                                },
                            )
                            .when(playlist && !stack_playlist, |header| {
                                header.child(playlist_menu::header_actions(self, t, w, cx))
                            })
                            .when(captions && self.picker.can_refresh(), |header| {
                                let label = "Refresh subtitle files";
                                let command = Command::RefreshSubtitles;
                                let focused = self.menu_keys.row(&command, label, None, false);
                                let refresh =
                                    button(cx, "subtitle-refresh", "replay", "", command, t, false)
                                        .size(px(32.))
                                        .px(px(0.))
                                        .gap(px(0.))
                                        .role(Role::Button)
                                        .aria_label(label)
                                        .tab_index(0)
                                        .when(focused, |s| {
                                            s.aria_active_descendant()
                                                .border_2()
                                                .border_color(rgb(t.accent))
                                        })
                                        .focus_visible(|s| s.bg(rgb(t.accent).opacity(0.18)));
                                header.child(choice_hint(refresh, label.to_owned(), t.scrim))
                            })
                            .child(
                                div()
                                    .id("dismiss")
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(32.))
                                    .rounded(px(7.))
                                    .hover(move |s| s.bg(hover))
                                    .child(icon("close", t.text, 16.))
                                    .on_click(cx.listener(|p, _, w, cx| {
                                        p.dispatch(Command::Show(Panel::None), w, cx)
                                    })),
                            ),
                    )
                    .when(stack_playlist, |panel| {
                        panel.child(playlist_menu::header_actions(self, t, w, cx).justify_center())
                    })
                    .when(search, |panel| {
                        panel.child(playlist_menu::search_field(self, t, w, cx))
                    })
                    .when_some(panel_notice, |panel, message| {
                        panel.child(
                            div()
                                .id(if online {
                                    "subsource-status"
                                } else if track_picker {
                                    "track-notice"
                                } else if self.panel.quick_menu() {
                                    "quick-notice"
                                } else {
                                    "playlist-notice"
                                })
                                .role(Role::Status)
                                .aria_label(message.clone())
                                .rounded(px(7.))
                                .px(px(10.))
                                .py(px(6.))
                                .typeset(Type::Help)
                                .bg(rgb(t.raised))
                                .text_color(rgb(t.text))
                                .when(online || track_picker || self.panel.quick_menu(), |notice| {
                                    choice_hint(notice, message.clone(), t.scrim)
                                        .max_h(px(48.))
                                        .overflow_y_scroll()
                                })
                                .child(message.clone()),
                        )
                    })
                    .child(content)
                    .when(captions, |panel| {
                        let width = w.viewport_size().width;
                        let can_load = self
                            .session
                            .can_load_subtitle(&self.state, &self.track_controls);
                        let actions = [
                            (
                                "subtitle-load",
                                "folder",
                                if width < px(320.) { "" } else { "Load file…" },
                                "Load subtitle file…",
                                hint("809"),
                                Command::File(true),
                            ),
                            (
                                "subtitle-timing",
                                "resync",
                                if width < px(390.) { "" } else { "Timing" },
                                "Subtitle timing",
                                hint("823"),
                                Command::Resync,
                            ),
                            (
                                "subtitle-controls",
                                "advanced",
                                if width < px(530.) { "" } else { "Controls" },
                                "Subtitle controls",
                                String::new(),
                                Command::Show(Panel::SubtitleControls),
                            ),
                            (
                                "subtitle-settings",
                                "settings",
                                if width < px(460.) { "" } else { "Settings" },
                                "Subtitle settings",
                                String::new(),
                                Command::Page(Page::Subtitles),
                            ),
                        ]
                        .into_iter()
                        .filter(|(.., command)| {
                            can_load || !matches!(command, Command::File(true))
                        });
                        panel.child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(px(8.))
                                .border_t_1()
                                .border_color(rgb(t.edge))
                                .pt(px(10.))
                                .children(actions.map(
                                    |(id, image, short, label, key, command)| {
                                        let focused =
                                            self.menu_keys.row(&command, label, None, false);
                                        let tip = if key.is_empty() {
                                            label.to_owned()
                                        } else {
                                            format!("{label}   {key}")
                                        };
                                        let action =
                                            button(cx, id, image, short, command, t, false)
                                                .role(Role::Button)
                                                .aria_label(label)
                                                .tab_index(0)
                                                .when(focused, |s| {
                                                    s.aria_active_descendant()
                                                        .border_2()
                                                        .border_color(rgb(t.accent))
                                                })
                                                .focus_visible(|s| {
                                                    s.bg(rgb(t.accent).opacity(0.18))
                                                })
                                                .when(short.is_empty(), |s| {
                                                    s.gap(px(0.)).w(px(40.)).px(px(0.))
                                                })
                                                .when(!short.is_empty(), |s| s.flex_1().px(px(8.)));
                                        choice_hint(action, tip, t.scrim)
                                    },
                                )),
                        )
                    }),
            )
            .into_any_element();
        self.menu_keys.finish();
        panel
    }
    fn flybar_strip(cx: &mut Context<Self>) -> impl IntoElement + use<> {
        // Capture real motion even over occluding buttons. A one-pixel crossing
        // must redraw a paused player independently of the normal wake threshold.
        let hover = cx.listener(|p, &inside: &bool, _, cx| {
            if p.flybar_hovered != inside || (inside && p.force_hide) {
                p.flybar_hovered = inside;
                p.wake();
                cx.notify();
            }
        });
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                    if phase.capture() {
                        hover(&bounds.contains(&e.position), w, cx);
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .w_full()
        .h(px(88.))
    }
    fn mouse_flags(&self, mods: Modifiers) -> i32 {
        (i32::from(mods.control) << 3)
            | (i32::from(mods.shift) << 2)
            | (i32::from(self.right_button) << 1)
    }
    fn end_press(&mut self) {
        if self.press.take().is_some() && self.services.engine.hold(false, 0) {
            self.click_restore = None;
        }
    }
    fn mouse_command(
        &mut self,
        action: i32,
        mods: Modifiers,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A wheel or auxiliary button gesture consumes the pending right
        // click even if its chord is unassigned in the current profile.
        self.right_press = None;
        let command = mouse_binding(
            self.state.load,
            action,
            self.mouse_flags(mods),
            |action, flags| self.services.engine.mouse(action, flags),
        );
        if command != 0 {
            self.native_command(command, w, cx);
        }
    }
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.panel.uses_menu_keys() && e.keystroke.key == "escape" {
            // Capture handles plain Escape. Leave modified chords to native shortcuts.
            return;
        }
        if self.playlist_key(e, w, cx) {
            return;
        }
        let key = e.keystroke.key.as_str();
        if e.is_held {
            if key == "escape" || (key == "enter" && self.panel.editing()) {
                cx.stop_propagation();
                w.prevent_default();
            }
            return;
        }
        self.wake();
        cx.notify();
        let shortcuts = &self.services.prefs.read(cx).snapshot().shortcuts;
        match key {
            "escape" if self.panel != Panel::None => self.show(Panel::None, w, cx),
            "escape" if self.overlay.cancel() => {}
            "enter" if self.panel.editing() => {
                if !e.keystroke.modifiers.alt {
                    let cmd = if self.panel == Panel::Online(Step::Query) {
                        Command::Online(subsource::Choice::Search)
                    } else if self.panel == Panel::Link {
                        Command::Link
                    } else {
                        Command::Jump
                    };
                    self.dispatch(cmd, w, cx);
                }
            }
            _ if self.panel.editing() || !matches!(key, "escape" | "d" | "h" | "f1" | "," | "tab") => {
                return;
            }
            _ if native_shortcut(&e.keystroke, shortcuts) => return,
            "d" if matches!(self.panel, Panel::None | Panel::Captions)
                && self.state.load == 2
                && self.state.audio_only == 0
                && e.keystroke.modifiers == Modifiers::default() =>
            {
                self.dispatch(Command::Show(Panel::Online(Step::Query)), w, cx)
            }
            "tab"
                if self.panel == Panel::None
                    && self.error.is_empty()
                    && self.message.is_empty()
                    && flybar_available(&self.state, w.is_fullscreen())
                    && matches!(e.keystroke.modifiers, m if !m.modified() || m == Modifiers::shift()) =>
            {
                self.pending_flybar_tab = Some(e.keystroke.modifiers.shift);
            }
            "escape" if self.overlay.flybar_focused() && !e.keystroke.modifiers.modified() => {
                w.focus(&self.focus, cx);
            }
            "escape" if w.is_fullscreen() && !e.keystroke.modifiers.alt => {
                w.toggle_fullscreen();
                if self.state.load == 2 {
                    self.services.engine.command(888); // ID_PLAY_PAUSE, never toggle
                }
            }
            "h" if self.panel == Panel::None
                && self.state.load == 2
                && !self.compact_audio
                && e.keystroke.modifiers == Modifiers::default() =>
            {
                self.force_hide = true;
                self.hidden = true;
                self.overlay.cancel();
            }
            "f1" if e.keystroke.modifiers == Modifiers::control() => {
                self.dispatch(Command::About, w, cx)
            }
            "," if self.panel == Panel::None && e.keystroke.modifiers == Modifiers::control() => {
                self.dispatch(Command::Ui(Action::Settings), w, cx)
            }
            _ => return,
        }
        // GPUI runs before the Win32 subclass. A dismissed layer or submitted
        // field must not let the same key trigger a second action there.
        cx.stop_propagation();
        w.prevent_default();
    }
}
impl Render for Player {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = self.services.prefs.read(cx);
        let themes = store.themes();
        let t = themes.player.clone();
        let panel_theme = match self.panel {
            Panel::None | Panel::Playlist => None,
            Panel::ClearPlaylist
            | Panel::ClearHistory
            | Panel::DeletePlaylistFiles
            | Panel::ResetRenderer
            | Panel::Files => Some(themes.dialog.clone()),
            panel if panel.editing() => Some(themes.dialog.clone()),
            _ => Some(themes.menu.clone()),
        };
        let appearance = store.appearance();
        let opaque = appearance.reduce_transparency;
        let loaded = self.state.load == 2;
        let fullscreen = w.is_fullscreen();
        let maximized = w.is_maximized();
        let archive = media::is_archive(&self.source);
        let model = Model {
            title: self.display_title.clone(),
            media_title: self.media_title.clone(),
            generation: self.session.generation,
            visible: !self.hidden,
            flybar_visible: self.flybar_visible(&self.state, w, cx),
            flybar_pinned: self.state.flybar_pinned != 0,
            loaded,
            fullscreen,
            maximized,
            playing: self.state.play == 2,
            gpu_decoding: loaded && self.state.gpu_decoding != 0,
            ended: self.state.ended != 0,
            position_ms: self.state.pos.max(0) as u64,
            repeat_a: u64::try_from(self.state.repeat_a_ms).ok(),
            repeat_b: u64::try_from(self.state.repeat_b_ms).ok(),
            duration_ms: (self.state.duration > 0).then_some(self.state.duration as u64),
            live: loaded && self.state.duration <= 0,
            seekable: loaded && self.state.duration > 0,
            volume: self.state.volume.clamp(0, 100) as u8,
            muted: self.state.muted != 0,
            chapters: self.chapters.clone(),
            shortcuts: [
                (Action::TogglePlay, "889"),
                (Action::ToggleMute, "909"),
                (Action::Subtitles, "1001"),
                (Action::Settings, "815"),
                (Action::Properties, "814"),
                (Action::Next, "922"),
                (Action::Previous, "921"),
            ]
            .into_iter()
            .filter_map(|(action, id)| {
                let shortcut = store.snapshot().shortcuts.iter().find(|s| s.id == id)?;
                Some((action, crate::hotkeys::display(&shortcut.key)))
            })
            .chain([
                (Action::Back10, String::new()),
                (Action::Forward10, String::new()),
            ])
            .collect(),
            can_previous: loaded,
            can_next: loaded,
            availability: self.availability.clone(),
            archive_buffer: archive,
            transfer: self.transfer.clone(),
            torrent: self.swarm.map(|(down, swarm)| {
                let limit = self.services.engine.downloads().torrent_limit_kib;
                mpc_transport::TorrentStatus {
                    download: media::rate_label(down),
                    upload: media::rate_label(swarm.upload_bps),
                    connections: format!("{} S | {} P", swarm.seeders, swarm.peers),
                    limit: (limit != 0).then(|| media::limit_label(limit)),
                }
            }),
            chapter_markers: appearance.chapter_markers,
            seek_previews: appearance.seek_previews
                && self.state.can_preview != 0
                && !archive
                && (self.state.online_preview != 0
                    || !(media::http(&self.source) || media::is_torrent(&self.source))),
            hide_caption: !self.compact_audio && self.state.caption_mode >= 2,
            hide_seekbar: self.state.control_bars & 1 == 0,
            hide_transport: !self.compact_audio && self.state.control_bars & 2 == 0,
            toolbar_size: self.state.toolbar_size,
            hide_status: self.state.control_bars & 16 == 0,
            zero_hours: self.state.zero_hours != 0,
            remaining_time: self.state.remaining_time != 0,
            show_milliseconds: self.state.precise_clock(),
            hide_tooltip: self.state.tooltip == 0,
            tooltip_below: self.state.tooltip_position != 0,
            preview_percent: self.state.preview_size,
            preview: self.preview.clone(),
            reduce_motion: appearance.reduce_motion,
            reduce_transparency: appearance.reduce_transparency,
            accent: t.video_accent,
            ink: t.video_ink,
            scrim: t.scrim,
            light_title: themes.light_title,
            icon_face: themes.icon_face,
            icon_outline: themes.icon_outline,
            hide_backdrop: !appearance.overlay.visible(fullscreen),
            ..Default::default()
        };
        let weak = cx.weak_entity();
        let overlay = self.overlay.render(model, w, cx, move |action, w, cx| {
            let _ = weak.update(cx, |p, cx| p.dispatch(Command::Ui(action), w, cx));
        });
        // GPUI traverses the last painted frame's tab stops. Wait for the
        // newly revealed group before directing the first Tab to its pin.
        if let Some(reverse) = self.pending_flybar_tab.take()
            && let Some(scope) = self.overlay.flybar_focus_handle().cloned()
        {
            let root = self.focus.clone();
            w.on_next_frame(move |w, cx| {
                if !scope.is_rendered(w) || !w.last_input_was_keyboard() {
                    return;
                }
                if reverse {
                    w.focus_prev(cx);
                } else {
                    if root.is_focused(w) || w.focused(cx).is_none() {
                        w.focus(&scope, cx);
                    }
                    w.focus_next(cx);
                }
            });
        }
        let mut root = div()
            .id("player")
            .when(self.panel.uses_menu_keys(), |el| {
                el.role(Role::Group).aria_label("Player menu")
            })
            .when(loaded && self.panel == Panel::None, |el| {
                el.cursor_pointer()
            })
            .relative()
            .size_full()
            .overflow_hidden()
            .track_focus(&self.focus)
            .typeset(Type::Label)
            .text_color(rgb(t.text))
            .capture_key_down(cx.listener(Self::menu_key))
            .on_key_down(cx.listener(Self::key))
            .on_mouse_move(cx.listener(|p, e: &MouseMoveEvent, w, cx| {
                let dragged = |start: &Point<Pixels>| {
                    (e.position.x - start.x).abs() > px(5.)
                        || (e.position.y - start.y).abs() > px(5.)
                };
                if let Some(start) = p.press.filter(dragged) {
                    p.end_press();
                    if !w.is_fullscreen()
                        && p.services.engine.mouse(0, 0) != 0
                        && e.pressed_button == Some(MouseButton::Left)
                    {
                        p.restore_click(cx);
                        p.services.engine.begin_move(start, false, w);
                    }
                }
                if e.pressed_button == Some(MouseButton::Right)
                    && p.panel == Panel::None
                    && !w.is_fullscreen()
                    && let Some(start) = p.right_press.filter(dragged)
                {
                    p.right_press = None;
                    p.services.engine.begin_move(start, true, w);
                }
                if (e.position.x - p.last_mouse.x).abs() + (e.position.y - p.last_mouse.y).abs()
                    > px(3.)
                {
                    p.last_mouse = e.position;
                    let hidden = p.hidden;
                    p.wake();
                    if hidden {
                        cx.notify()
                    }
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|p, e: &MouseDownEvent, _, _| {
                    p.end_press();
                    p.right_button = true;
                    p.right_press = Some(e.position);
                }),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|p, e: &MouseUpEvent, w, cx| {
                    p.right_button = false;
                    if p.right_press.take().is_some() {
                        p.mouse_command(4, e.modifiers, w, cx)
                    }
                }),
            )
            .on_mouse_up(MouseButton::Left, cx.listener(|p, _, _, _| p.end_press()))
            .on_scroll(cx.listener(|p, e: &ScrollEvent, w, cx| {
                if p.panel != Panel::None {
                    return;
                }
                p.end_press();
                let d = e.delta.pixel_delta(px(16.));
                if d.x.abs() > d.y.abs() {
                    p.mouse_command(if d.x > px(0.) { 9 } else { 10 }, e.modifiers, w, cx)
                } else if d.y != px(0.) {
                    p.mouse_command(if d.y > px(0.) { 7 } else { 8 }, e.modifiers, w, cx)
                }
            }));
        for (button, action) in [
            (MouseButton::Middle, 3),
            (MouseButton::Navigate(NavigationDirection::Back), 5),
            (MouseButton::Navigate(NavigationDirection::Forward), 6),
        ] {
            root = root
                .on_mouse_down(button, cx.listener(|p, _, _, _| p.end_press()))
                .on_mouse_up(
                    button,
                    cx.listener(move |p, e: &MouseUpEvent, w, cx| {
                        if p.panel == Panel::None {
                            p.mouse_command(action, e.modifiers, w, cx)
                        }
                    }),
                );
        }
        if !loaded {
            root = root.child(self.empty(&t, w, cx).on_mouse_down(
                MouseButton::Left,
                cx.listener(|p, e: &MouseDownEvent, w, cx| {
                    if p.panel == Panel::None {
                        p.press = Some(e.position);
                        p.click_restore = None;
                        let action = if e.click_count == 2 { 2 } else { 1 };
                        p.mouse_command(action, e.modifiers, w, cx)
                    }
                }),
            ))
        } else {
            root = root.child(
                div()
                    .absolute()
                    .inset_0()
                    .id("film")
                    .when(self.compact_audio, |film| film.bg(rgb(t.scrim)))
                    .cursor_pointer()
                    .when(self.state.dvd != 0, |film| {
                        film.on_mouse_move(cx.listener(|p, e: &MouseMoveEvent, w, _| {
                            p.services.engine.dvd_pointer(e.position, w, false);
                        }))
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|p, e: &MouseDownEvent, w, cx| {
                            if p.state.dvd != 0
                                && p.services.engine.dvd_pointer(e.position, w, true)
                            {
                                p.press = None;
                                p.click_restore = None;
                                return;
                            }
                            let flags = p.mouse_flags(e.modifiers);
                            if e.click_count == 2 {
                                let double = p.services.engine.mouse(2, flags);
                                if double != 0 {
                                    if double == 889 && p.click_restore.take().is_some() {
                                        return; // The first press already toggled playback.
                                    }
                                    p.restore_click(cx);
                                    p.native_command(double, w, cx);
                                    return;
                                }
                            }
                            p.press = Some(e.position);
                            p.click_restore = None;
                            let single = p.services.engine.mouse(1, flags);
                            if single == 889 {
                                p.click_restore = p.toggle_playback(cx);
                            } else if single != 0 {
                                p.native_command(single, w, cx);
                            }
                            p.services.engine.hold(true, flags);
                        }),
                    ),
            );
        }
        if loaded && self.state.control_bars & 12 != 0 && self.panel == Panel::None {
            let top = if self.state.caption_mode >= 2 || self.hidden {
                16.
            } else {
                56.
            };
            let stats = self.state.control_bars & 8 != 0;
            let lines = self
                .diagnostics
                .iter()
                .enumerate()
                .map(|(i, (label, value))| {
                    div()
                        .id(("metric", i))
                        .flex()
                        .gap(px(10.))
                        .min_w_0()
                        .flex_none()
                        .child(
                            div()
                                .w(px(116.))
                                .truncate()
                                .typeset(Type::Help)
                                .text_color(rgb(t.muted))
                                .child(label.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .typeset(Type::Speed)
                                .child(value.clone()),
                        )
                });
            let mut card = div()
                .id("playback-information")
                .absolute()
                .top(px(top))
                .left(px(16.))
                .w((w.viewport_size().width - px(32.)).min(px(528.)))
                .max_h(
                    (w.viewport_size().height - px(top + if self.hidden { 18. } else { 128. }))
                        .max(px(72.)),
                )
                .overflow_y_scroll()
                .bg(rgb(t.panel).opacity(if opaque { 1. } else { 0.94 }))
                .border_1()
                .border_color(rgb(t.edge))
                .rounded(px(10.))
                .px(px(14.))
                .py(px(10.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(div().typeset(Type::GroupHeading).child(
                    match self.state.control_bars & 12 {
                        12 => "Media information and statistics",
                        8 => "Playback statistics",
                        _ => "Media information",
                    },
                ));
            if self.diagnostics.is_empty() {
                card = card.child(div().typeset(Type::Help).text_color(rgb(t.muted)).child(
                    if stats {
                        "Waiting for renderer statistics"
                    } else {
                        "No file metadata available"
                    },
                ));
            } else {
                card = card.children(lines);
            }
            root = root.child(card);
        }
        if flybar_available(&self.state, fullscreen) {
            root = root.child(Self::flybar_strip(cx));
        }
        if !matches!(self.panel, Panel::More | Panel::Short) {
            root = root.child(overlay);
        }
        if !fullscreen && !maximized {
            root = root.child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(rgba(0xffffff24)),
            );
        }
        if !self.error.is_empty() || !self.message.is_empty() {
            let t = self.services.prefs.read(cx).theme().clone();
            let failed = !self.error.is_empty();
            let archive_choices = failed && archive && self.session.opening == Opening::Choosing;
            let compact = archive_choices && w.viewport_size().height < px(260.);
            let message = if failed {
                self.error.clone()
            } else {
                self.message.clone()
            };
            root = root.child(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgba(0x00000066))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(if compact { 8. } else { 14. }))
                            .items_center()
                            .p(px(if compact { 8. } else { 20. }))
                            .rounded(px(14.))
                            .bg(rgb(t.panel))
                            .text_color(rgb(t.text))
                            .max_w(relative(0.9))
                            .child(icon(
                                if failed { "warning" } else { "download" },
                                t.accent,
                                24.,
                            ))
                            .child(
                                div()
                                    .id("playback-status")
                                    .role(Role::Status)
                                    .aria_label(message.clone())
                                    .max_h(px(70.))
                                    .overflow_hidden()
                                    .child(message),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .max_w_full()
                                    .justify_center()
                                    .gap(px(8.))
                                    .when(failed, |r| {
                                        r.child(button(
                                            cx,
                                            "retry",
                                            "replay",
                                            "Retry",
                                            Command::Retry,
                                            &t,
                                            true,
                                        ))
                                    })
                                    .when(archive_choices, |r| {
                                        r.child(button(
                                            cx,
                                            "archive-videos",
                                            "folder",
                                            "Archive videos",
                                            Command::Show(Panel::Files),
                                            &t,
                                            false,
                                        ))
                                    })
                                    .child(button(
                                        cx,
                                        "cancel",
                                        "close",
                                        if failed { "Dismiss" } else { "Cancel" },
                                        Command::Cancel,
                                        &t,
                                        false,
                                    )),
                            ),
                    ),
            );
        }
        if let Some((message, _)) = &self.notice
            && !self.panel.playlist_menu()
        {
            root = root.child(
                div()
                    .absolute()
                    .top(px(58.))
                    .left_0()
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .max_w(relative(0.9))
                            .px(px(16.))
                            .py(px(10.))
                            .rounded(px(10.))
                            .bg(rgb(t.raised))
                            .text_color(rgb(t.text))
                            .child(message.clone()),
                    ),
            );
        }
        if self.panel != Panel::None {
            root = root.child(self.panel(panel_theme.as_ref().unwrap_or(&t), w, cx))
        }
        // GPUI only delivers drops to hovered hitboxes. The connecting screen,
        // file chooser and transport intentionally occlude the film beneath.
        // Paint a drop-only hitbox last so clicks still reach those controls.
        root.child(div().absolute().inset_0().on_drop(cx.listener(
            |p, paths: &ExternalPaths, w, cx| {
                if !paths.0.is_empty() {
                    p.show(Panel::None, w, cx);
                    p.open_paths(&paths.0, false);
                    cx.notify()
                }
            },
        )))
    }
}

#[cfg(test)]
mod shortcut_tests {
    use super::{Keystroke, native_shortcut, prefs};

    #[test]
    fn imported_character_precedes_player_fallback_without_aliasing_virtual_keys() {
        let mut key = Keystroke::parse("h").unwrap();
        key.key_char = Some("h".into());
        let bound = |name: &str| {
            [prefs::Shortcut {
                id: "800".into(),
                label: "Open".into(),
                key: name.into(),
                default: String::new(),
            }]
        };
        assert!(native_shortcut(&key, &bound("char-0068")));
        assert!(!native_shortcut(&key, &bound("char-0048")));
        assert!(!native_shortcut(&key, &bound("numpad8")));
        assert!(native_shortcut(
            &Keystroke::parse("escape").unwrap(),
            &bound("char-001b")
        ));
    }
}

#[cfg(test)]
mod mouse_tests {
    use super::mouse_binding;

    #[test]
    fn idle_double_click_uses_its_own_binding_before_open_recent() {
        for recent in [false, true] {
            for double in [0, 830, 831, 889] {
                let mut calls = Vec::new();
                let command = mouse_binding(0, 2, 12, |action, flags| {
                    calls.push(action);
                    assert_eq!(flags, 0x10000 | 12);
                    match action {
                        2 => double,
                        1 if recent => 889,
                        1 => 0,
                        _ => unreachable!(),
                    }
                });
                if double != 0 {
                    assert_eq!(calls, [2]);
                    assert_eq!(command, double);
                } else {
                    assert_eq!(calls, [2, 1]);
                    assert_eq!(command, if recent { 889 } else { 0 });
                }
            }
        }
    }

    #[test]
    fn loading_suppresses_left_clicks_and_only_idle_sets_the_recent_flag() {
        for action in [1, 2] {
            assert_eq!(mouse_binding(1, action, 0, |_, _| panic!("loading")), 0);
        }
        for (load, expected) in [(0, 0x10000), (2, 0)] {
            assert_eq!(
                mouse_binding(load, 1, 0, |action, flags| {
                    assert_eq!(action, 1);
                    flags
                }),
                expected
            );
        }
        assert_eq!(mouse_binding(1, 4, 0, |action, _| action), 4);
    }
}

#[cfg(test)]
mod framing_tests {
    use super::{
        Command, MenuRow, Panel, Role, State, VideoFraming, frame_choice, frame_entry, frame_rows,
        prefs,
    };

    fn ids(rows: &[MenuRow]) -> Vec<u32> {
        rows.iter()
            .filter_map(|row| match row.3 {
                Command::Frame(id) => Some(id),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn only_loaded_video_offers_framing_and_back_tracks_the_player_menu() {
        let mut state = State::default();
        assert!(frame_entry(&state).is_none());
        state.load = 2;
        assert!(matches!(
            frame_entry(&state).unwrap().3,
            Command::Show(Panel::VideoFrame)
        ));
        state.audio_only = 1;
        assert!(frame_entry(&state).is_none());
        for back in [Panel::Short, Panel::More] {
            let rows = frame_rows(Panel::VideoFrame, VideoFraming::default(), back, &[]);
            assert!(matches!(rows[0].3, Command::Show(panel) if panel == back));
            assert!(matches!(rows[1].3, Command::Show(Panel::AspectRatio)));
            assert!(matches!(rows[2].3, Command::Show(Panel::PanScan)));
            for child in [Panel::AspectRatio, Panel::PanScan] {
                let rows = frame_rows(child, VideoFraming::default(), back, &[]);
                assert!(matches!(rows[0].3, Command::Show(Panel::VideoFrame)));
            }
        }
    }

    #[test]
    fn frame_controls_follow_native_choices_and_renderer_capabilities() {
        let mut frame = VideoFraming {
            size: 839,
            aspect: 853,
            keep_aspect: 1,
            flipped: 1,
            ..VideoFraming::default()
        };
        let commands = |panel, frame| ids(&frame_rows(panel, frame, Panel::More, &[]));
        let mut expected = vec![835, 836, 837, 838, 839, 840, 841, 842, 844, 845];
        assert_eq!(commands(Panel::VideoFrame, frame), expected);
        frame.can_transform = 1;
        expected.extend([881, 882]);
        assert_eq!(commands(Panel::VideoFrame, frame), expected);
        frame.can_flip = 1;
        expected.push(880);
        assert_eq!(commands(Panel::VideoFrame, frame), expected);
        assert_eq!(
            commands(Panel::AspectRatio, frame),
            [850, 851, 852, 853, 854, 855]
        );
        for id in (835..=842).chain(850..=855) {
            assert_eq!(
                frame_choice(frame, id),
                Some((Role::RadioButton, matches!(id, 839 | 853)))
            );
        }
        for (id, checked) in [(844, true), (845, false), (880, true)] {
            assert_eq!(frame_choice(frame, id), Some((Role::CheckBox, checked)));
        }
        assert!(frame_choice(frame, 882).is_none());
    }

    #[test]
    fn pan_and_scan_includes_diagonals_and_uses_configured_keypad_hints() {
        let keys = [prefs::Shortcut {
            id: "875".into(),
            key: "ctrl-numpad3".into(),
            label: String::new(),
            default: String::new(),
        }];
        let rows = frame_rows(Panel::PanScan, VideoFraming::default(), Panel::Short, &keys);
        let mut commands = ids(&rows);
        commands.sort_unstable();
        assert_eq!(commands, (861..=876).collect::<Vec<_>>());
        let row = rows
            .iter()
            .find(|row| matches!(row.3, Command::Frame(875)))
            .unwrap();
        assert_eq!(row.1, "Move down right");
        assert_eq!(row.2, "Ctrl+Numpad 3");
    }
}

#[cfg(test)]
mod playback_tests {
    use super::{
        Command, Panel, PlaybackMenu, State, playback_entry, playback_rows, prefs, repeat_entry,
        speed_label, volume_rows,
    };

    #[test]
    fn volume_tracks_mute_state_and_configured_keys_in_both_player_menus() {
        let keys = [prefs::Shortcut {
            id: "907".into(),
            key: "ctrl-up".into(),
            label: String::new(),
            default: String::new(),
        }];
        for back in [Panel::Short, Panel::More] {
            let mut state = State::default();
            let rows = volume_rows(&state, back, &keys);
            assert!(matches!(rows[0].3, Command::Show(p) if p == back));
            assert!(matches!(rows[1].3, Command::Volume(907)));
            assert_eq!(rows[1].2, "Ctrl+UP");
            assert!(matches!(rows[2].3, Command::Volume(908)));
            assert!(rows[2].2.is_empty());
            assert_eq!(rows[3].1, "Mute");
            state.muted = 1;
            state.load = 2;
            let rows = volume_rows(&state, back, &keys);
            assert!(matches!(rows[3].3, Command::Volume(909)));
            assert_eq!(rows[3].1, "Unmute");
        }
    }

    #[test]
    fn playback_and_repeat_are_independent_player_actions() {
        let mut state = State {
            load: 1,
            can_repeat: 1,
            ..State::default()
        };
        assert!(playback_entry(&state).is_none());
        state.load = 2;
        assert!(matches!(
            repeat_entry(&state).unwrap().3,
            Command::Show(Panel::Repeat)
        ));
        state.can_repeat = 0;
        let (_, label, _, command) = playback_entry(&state).unwrap();
        assert_eq!(label, "Playback");
        assert!(matches!(command, Command::Show(Panel::Playback)));
        let menu = PlaybackMenu {
            rate: 1.,
            ..PlaybackMenu::default()
        };
        for back in [Panel::More, Panel::Short] {
            let rows = playback_rows(&state, &menu, back, &[]);
            assert_eq!(rows.len(), 1);
            assert!(matches!(rows[0].3, Command::Show(panel) if panel == back));
        }
    }

    #[test]
    fn playback_actions_follow_native_availability_and_shortcuts() {
        let mut state = State {
            load: 2,
            play: 2,
            ..State::default()
        };
        let mut menu = PlaybackMenu {
            rate: 1.2,
            commands: vec![889, 890, 891, 892, 894, 895, 896, 967],
            ..PlaybackMenu::default()
        };
        let keys = [prefs::Shortcut {
            id: "895".into(),
            key: "alt-shift-f".into(),
            label: String::new(),
            default: String::new(),
        }];
        let rows = playback_rows(&state, &menu, Panel::Short, &keys);
        let actions: Vec<_> = rows[1..]
            .iter()
            .map(|(_, label, hint, cmd)| {
                let Command::Playback(id) = cmd else {
                    panic!("expected playback action")
                };
                (*id, label.as_str(), hint.as_str())
            })
            .collect();
        assert_eq!(
            actions,
            [
                (889, "Pause", ""),
                (890, "Stop", ""),
                (892, "Previous frame", ""),
                (891, "Next frame", ""),
                (894, "Slower", ""),
                (895, "Faster", "Alt+Shift+F"),
                (896, "Normal speed", ""),
                (967, "Repeat forever", ""),
            ]
        );
        assert_eq!(rows.last().unwrap().0, "repeat");
        state.play = 1;
        menu.commands = vec![889, 967];
        menu.repeat_forever = true;
        let rows = playback_rows(&state, &menu, Panel::Short, &keys);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[1].1, "Play");
        assert_eq!(rows[2].0, "check");
    }

    #[test]
    fn video_streams_and_angles_keep_native_ids_and_selection() {
        let menu = PlaybackMenu {
            rate: 1.,
            videos: vec![
                (2402, "Main / HD".into(), true),
                (2407, "Other".into(), false),
            ],
            ..PlaybackMenu::default()
        };
        for (dvd, icon) in [(0, "video"), (1, "camera")] {
            let state = State {
                load: 2,
                dvd,
                ..State::default()
            };
            let rows = playback_rows(&state, &menu, Panel::More, &[]);
            assert_eq!(rows.len(), 3);
            assert_eq!(rows[1].0, "check");
            assert_eq!(rows[1].1, "Main / HD");
            assert!(matches!(rows[1].3, Command::Playback(2402)));
            assert_eq!(rows[2].0, icon);
            assert!(matches!(rows[2].3, Command::Playback(2407)));
        }
    }

    #[test]
    fn speed_keeps_fractional_steps_and_dvd_reverse_direction() {
        assert_eq!(speed_label(0.125), "Speed 0.125×");
        assert_eq!(speed_label(1.), "Speed 1×");
        assert_eq!(speed_label(1.2000000001), "Speed 1.2×");
        assert_eq!(speed_label(-16.), "Speed -16×");
    }
}

#[cfg(test)]
mod repeat_tests {
    use super::{Command, Panel, State, prefs, repeat_entry, repeat_rows};

    fn media(a: i64, b: i64) -> State {
        State {
            load: 2,
            can_repeat: 1,
            repeat_a_ms: a,
            repeat_b_ms: b,
            ..State::default()
        }
    }

    #[test]
    fn repeat_commands_follow_each_marker_independently() {
        for (a, b, label_a, label_b, reset) in [
            (-1, -1, "Mark A", "Mark B", false),
            (0, -1, "Clear A · 00:00:00.000", "Mark B", true),
            (-1, 3_723_004, "Mark A", "Clear B · 01:02:03.004", true),
            (
                1_234,
                65_678,
                "Clear A · 00:00:01.234",
                "Clear B · 00:01:05.678",
                true,
            ),
        ] {
            let rows = repeat_rows(&media(a, b), Panel::More, &[]);
            let commands: Vec<_> = rows[1..]
                .iter()
                .map(|(_, label, hint, cmd)| {
                    let Command::Repeat(id) = cmd else {
                        panic!("expected repeat action")
                    };
                    assert!(hint.is_empty());
                    (label.as_str(), *id)
                })
                .collect();
            let mut expected = vec![(label_a, 1202), (label_b, 1203)];
            if reset {
                expected.push(("Reset A–B", 1201));
            }
            assert_eq!(commands, expected);
        }
    }

    #[test]
    fn repeat_entry_and_back_follow_availability_and_origin() {
        let mut state = media(0, 1000);
        let (_, label, _, cmd) = repeat_entry(&state).unwrap();
        assert_eq!(label, "A–B repeat");
        assert!(matches!(cmd, Command::Show(Panel::Repeat)));
        for origin in [Panel::More, Panel::Short] {
            let rows = repeat_rows(&state, origin, &[]);
            assert_eq!(rows[0].1, "Player");
            assert!(matches!(rows[0].3, Command::Show(panel) if panel == origin));
        }
        state.load = 0;
        assert!(repeat_entry(&state).is_none());
        state.load = 2;
        state.can_repeat = 0;
        assert!(repeat_entry(&state).is_none());
        let rows = repeat_rows(&state, Panel::Short, &[]);
        assert_eq!(rows.len(), 1);
        assert!(matches!(rows[0].3, Command::Show(Panel::Short)));
    }

    #[test]
    fn repeat_hints_use_configured_bindings() {
        let mut keys = [("1201", "ctrl-shift-r"), ("1203", "]"), ("1202", "[")].map(|(id, key)| {
            prefs::Shortcut {
                id: id.into(),
                key: key.into(),
                label: String::new(),
                default: String::new(),
            }
        });
        let rows = repeat_rows(&media(0, -1), Panel::Short, &keys);
        let hints: Vec<_> = rows.iter().map(|row| row.2.as_str()).collect();
        assert_eq!(hints, ["", "[", "]", "Ctrl+Shift+R"]);

        keys[0].key = "alt-pageup".into();
        keys[1].key = "shift-numpad-add".into();
        keys[2].key = "ctrl--".into();
        let rows = repeat_rows(&media(-1, 1000), Panel::More, &keys);
        let hints: Vec<_> = rows.iter().map(|row| row.2.as_str()).collect();
        assert_eq!(hints, ["", "Ctrl+-", "Shift+Numpad Add", "Alt+PgUp"]);
    }
}
