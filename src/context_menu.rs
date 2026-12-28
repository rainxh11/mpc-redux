//! The player menu and tray share command availability and shortcut labels.
//! Lay out the player commands by task, leaving context-specific actions in the list.
use super::*;
use mpc_typography::clock;

struct Menu<'a, 'app> {
    t: &'a Theme,
    cx: &'a Context<'app, Player>,
    keys: &'a mut menu_keys::MenuKeys,
    shortcuts: &'a [prefs::Shortcut],
    items: Vec<MenuRow>,
    index: usize,
    spacing: Spacing,
    narrow: bool,
}

#[derive(Clone, Copy)]
struct Spacing {
    compact: bool,
    row: f32,
    gap: f32,
    padding: f32,
    transport: f32,
}

impl Spacing {
    fn for_viewport(width: f32, height: f32) -> Self {
        // Include the inline rate controls in the vertical budget. Short
        // windows omit the shortcut line beneath each file action.
        let (row, gap, padding, transport) = if height >= 686. {
            (32., 10., 16., 36.)
        } else if height >= 584. {
            (27., 7., 13., 32.)
        } else {
            (24., 5., 10., 28.)
        };
        Self {
            compact: height < 584.,
            row,
            gap,
            padding,
            transport: if width < 640. { 26. } else { transport },
        }
    }
}

fn line(t: &Theme) -> Div {
    div()
        .w_full()
        .h(px(1.))
        .flex_none()
        .bg(rgb(t.edge).opacity(0.55))
}

fn row() -> Div {
    div().flex().items_center().min_w_0()
}

fn column() -> Div {
    div().flex().flex_col().min_w_0()
}

fn wash(base: u32, tint: u32, strength: f32) -> Rgba {
    rgb(base).blend(rgb(tint).opacity(strength))
}

impl Menu<'_, '_> {
    fn take(&mut self, cmd: &Command) -> Option<MenuRow> {
        let i = self.items.iter().position(|item| item.3 == *cmd)?;
        Some(self.items.remove(i))
    }

    fn button(&mut self, label: &str, hint: &str, cmd: Option<Command>) -> Stateful<Div> {
        let t = self.t;
        self.index += 1;
        let name = if hint.is_empty() {
            label.to_owned()
        } else {
            format!("{label} · {hint}")
        };
        let base = row()
            .id(("player-command", self.index))
            .relative()
            .rounded(px(8.))
            .justify_center()
            .border_1()
            .border_color(transparent_black())
            .role(Role::Button)
            .aria_label(name);
        let Some(cmd) = cmd else {
            return base.opacity(0.5);
        };
        let focused = self.keys.row(&cmd, label, None);
        let reveal = focused && self.keys.take_reveal();
        let scroll = self.keys.scroll.clone();
        base.cursor_pointer()
            .tab_index(0)
            .hover(|s| {
                s.bg(wash(t.raised, t.accent, 0.15))
                    .border_color(rgb(t.accent).opacity(0.65))
            })
            .active(|s| s.bg(wash(t.raised, t.accent, 0.25)))
            .focus_visible(|s| s.border_color(rgb(t.accent)))
            .when(focused, |s| {
                s.aria_active_descendant().child(
                    div()
                        .absolute()
                        .inset_0()
                        .border_2()
                        .rounded(px(8.))
                        .border_color(rgb(t.accent)),
                )
            })
            .when(reveal, |s| {
                s.child(
                    canvas(
                        move |bounds, w, _| {
                            let view = scroll.bounds();
                            let top = view.top() + px(6.) - bounds.top();
                            let bottom = view.bottom() - px(6.) - bounds.bottom();
                            let delta = top.max(px(0.)) + bottom.min(px(0.));
                            if delta != px(0.) {
                                let mut offset = scroll.offset();
                                offset.y += delta;
                                scroll.set_offset(offset);
                                w.request_animation_frame();
                            }
                        },
                        |_, _, _, _| (),
                    )
                    .absolute()
                    .size_full(),
                )
            })
            .on_click(self.cx.listener(move |p, _, w, cx| {
                cx.stop_propagation();
                if matches!(cmd, Command::RateStep(_)) {
                    p.menu_keys.focus_rate();
                } else {
                    p.menu_keys.clear_focus();
                }
                p.dispatch(cmd.clone(), w, cx);
            }))
    }

    fn track(
        &mut self,
        panel: Panel,
        label: &'static str,
        image: &'static str,
        tint: f32,
        enabled: bool,
    ) -> Stateful<Div> {
        let t = self.t;
        let cmd = Command::Show(panel);
        let (_, name, hint, _) =
            self.take(&cmd)
                .unwrap_or((image, label.into(), String::new(), cmd.clone()));
        let spacing = self.spacing;
        let narrow = self.narrow;
        let accent = rgb(t.accent);
        let control = self
            .button(&name, &hint, enabled.then_some(cmd))
            .flex_1()
            .h(px(if spacing.compact {
                40.
            } else {
                spacing.row + 21.
            }))
            .gap(px(if narrow { 5. } else { 9. }))
            .bg(linear_gradient(
                145.,
                linear_color_stop(wash(t.raised, t.accent, tint), 0.),
                linear_color_stop(wash(t.panel, t.accent, tint * 0.35), 1.),
            ))
            .border_color(accent.opacity(0.52))
            .when(enabled, |s| {
                s.hover(|s| {
                    s.bg(wash(t.raised, t.accent, tint + 0.06))
                        .border_color(accent)
                })
            })
            .child(icon(image, t.text, if narrow { 17. } else { 21. }))
            .child(
                div()
                    .typeset(if narrow { Type::Tooltip } else { Type::Button })
                    .child(label),
            )
            .when(!narrow && enabled, |s| {
                s.child(icon("chevron-down", t.muted, 14.))
            });
        if hint.is_empty() {
            control
        } else {
            choice_hint(control, format!("{name}   {hint}"), t.scrim)
        }
    }

    fn heading(&self, image: &'static str, name: &'static str) -> Div {
        row()
            .h(px(self.spacing.row))
            .pl(px(7.))
            .gap(px(9.))
            .child(icon(image, self.t.accent, 16.))
            .child(
                div()
                    .typeset(Type::Button)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name),
            )
    }

    fn tile(
        &mut self,
        image: &'static str,
        label: &'static str,
        item: Option<MenuRow>,
        tool: bool,
        active: Option<bool>,
    ) -> Stateful<Div> {
        let t = self.t;
        let compact = self.spacing.compact;
        let on = active == Some(true);
        let (name, hint) = item
            .as_ref()
            .map(|r| (r.1.as_str(), r.2.as_str()))
            .unwrap_or((label, ""));
        let command = item.as_ref().map(|r| r.3.clone());
        let title = if self.narrow {
            match label {
                "Open file" => "File",
                "Open URL" => "URL",
                "Open disc" => "Disc",
                "Open folder" => "Folder",
                "Save media" => "Save",
                "Open media" => "Media",
                "Add favorite" => "Favorite",
                "A–B repeat" => "A–B",
                _ => label,
            }
        } else {
            label
        };
        let height = if compact {
            45.
        } else if tool {
            self.spacing.row + 22.
        } else {
            self.spacing.row + 36.
        };
        let tile = self
            .button(name, hint, command)
            .flex_col()
            .flex_1()
            .when_some(active, |s, checked| {
                s.role(Role::CheckBox).aria_toggled(checked.into())
            })
            .h(px(height))
            .when(on, |s| s.bg(rgb(t.accent).opacity(0.13)))
            .gap(px(if compact { 3. } else { 4. }))
            .child(icon(
                image,
                if on { t.accent } else { t.text },
                if compact { 17. } else { 19. },
            ))
            .child(
                div()
                    .typeset(Type::Tooltip)
                    .whitespace_nowrap()
                    .child(title),
            )
            .when(!tool && !compact, |el| {
                el.child(
                    div()
                        .h(px(16.))
                        .typeset(Type::Tooltip)
                        .text_color(rgb(t.muted))
                        .max_w_full()
                        .truncate()
                        .child(hint.to_owned()),
                )
            });
        if title != label || tool || (compact && !hint.is_empty()) {
            choice_hint(
                tile,
                if hint.is_empty() {
                    name.to_owned()
                } else {
                    format!("{name}   {hint}")
                },
                t.scrim,
            )
        } else {
            tile
        }
    }

    fn list_item(&mut self, item: MenuRow, detail: Option<&str>) -> Stateful<Div> {
        let t = self.t;
        let (image, name, hint, cmd) = item;
        let arrow = matches!(
            cmd,
            Command::Show(_) | Command::MediaInfo | Command::Library(_)
        );
        let spacing = self.spacing;
        let label = match name.as_str() {
            "Playback tools" => "Video tools",
            "About MPC-REDUX" if self.narrow => "About",
            _ => &name,
        };
        self.button(&name, &hint, Some(cmd))
            .w_full()
            .flex_none()
            .h(px(spacing.row + if detail.is_some() { 16. } else { 0. }))
            .px(px(if self.narrow { 5. } else { 7. }))
            .gap(px(if self.narrow { 7. } else { 10. }))
            .child(icon(image, t.text, if spacing.compact { 15. } else { 16. }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().typeset(Type::Help).truncate().child(label.to_owned()))
                    .when_some(detail, |s, d| {
                        s.child(
                            div()
                                .typeset(Type::Tooltip)
                                .truncate()
                                .text_color(rgb(t.muted))
                                .child(d.to_owned()),
                        )
                    }),
            )
            .when(!hint.is_empty(), |s| {
                s.child(
                    div()
                        .flex_shrink_0()
                        .typeset(Type::Tooltip)
                        .text_color(rgb(t.muted))
                        .child(hint.clone()),
                )
            })
            .when(arrow && hint.is_empty(), |s| {
                s.child(icon("chevron-right", t.muted, 15.))
            })
    }

    fn frame_button(&mut self, id: u32, enabled: bool) -> Stateful<Div> {
        let (label, image) = if id == 892 {
            ("Previous frame", "previous-frame")
        } else {
            ("Next frame", "next-frame")
        };
        let hint = shortcut_hint(self.shortcuts, &id.to_string());
        let control = self
            .button(label, &hint, enabled.then_some(Command::Playback(id)))
            .flex_1()
            .h(px(self.spacing.row))
            .bg(rgb(self.t.raised))
            .gap(px(5.))
            .typeset(Type::Tooltip)
            .whitespace_nowrap()
            .when(!self.narrow, |s| s.child(icon(image, self.t.text, 15.)))
            .child(if self.narrow && id == 892 {
                "Prev frame"
            } else {
                label
            });
        choice_hint(control, format!("{label}   {hint}"), self.t.scrim)
    }

    fn rate_controls(&mut self, slider: &prefs::Slider, rate: f64) -> Div {
        let ticks = rate_ticks(rate);
        let t = self.t;
        let weak = self.cx.weak_entity();
        let value = speed_label(rate);
        let range = slider
            .control(
                "menu-rate",
                "Playback speed",
                ticks,
                (MIN_TICKS, MAX_TICKS),
                t,
                move |ticks, _, cx| {
                    let _ = weak.update(cx, |p, cx| {
                        p.menu_keys.focus_rate();
                        p.set_menu_rate(ticks, cx);
                    });
                },
            )
            .aria_numeric_value(ticks as f64 / 20.)
            .aria_min_numeric_value(MIN_TICKS as f64 / 20.)
            .aria_max_numeric_value(MAX_TICKS as f64 / 20.)
            .aria_numeric_value_step(0.05)
            .aria_value(value.clone())
            .flex_1()
            .h(px(28.));
        let reset = self
            .button("Normal speed", &value, Some(Command::RateStep(0)))
            .h(px(26.))
            .px(px(6.))
            .gap(px(5.))
            .bg(rgb(t.raised))
            .text_color(rgb(t.accent))
            .typeset(Type::ChapterTime)
            .child(icon("reset", t.accent, 13.))
            .child(value.trim_start_matches("Speed ").to_owned());
        let heading = self
            .heading("speed", "Playback speed")
            .child(div().flex_1())
            .child(choice_hint(reset, "Reset to 1×".into(), t.scrim));
        let mut step = |delta, name, text: &'static str| {
            let button = self
                .button(name, "", Some(Command::RateStep(delta)))
                .flex_none()
                .size(px(26.))
                .bg(rgb(t.raised))
                .text_size(px(18.))
                .child(text);
            choice_hint(button, format!("{name} by 0.05×"), t.scrim)
        };
        column().child(heading).child(
            row()
                .gap(px(6.))
                .child(step(-1, "Slower", "−"))
                .child(range)
                .child(step(1, "Faster", "+")),
        )
    }

    fn transport_button(
        &mut self,
        image: &'static str,
        label: &'static str,
        action: Action,
        enabled: bool,
    ) -> Stateful<Div> {
        let t = self.t;
        let cmd = Command::Ui(action);
        let hint = match action {
            Action::TogglePlay => shortcut_hint(self.shortcuts, "889"),
            Action::ToggleMute => shortcut_hint(self.shortcuts, "909"),
            _ => self.take(&cmd).map(|r| r.2).unwrap_or_default(),
        };
        let main = action == Action::TogglePlay;
        let size = self.spacing.transport;
        let button = self
            .button(label, &hint, enabled.then_some(cmd))
            .flex_none()
            .h(px(size))
            .w(px(if main { size + 6. } else { size }))
            .when(main, |s| {
                s.bg(rgb(t.accent))
                    .hover(|s| s.bg(wash(t.accent, t.on_accent, 0.12)))
            })
            .child(icon(
                image,
                if main { t.on_accent } else { t.text },
                if size < 30. { 16. } else { 18. },
            ));
        choice_hint(
            button,
            if hint.is_empty() {
                label.to_string()
            } else {
                format!("{label}   {hint}")
            },
            t.scrim,
        )
    }
}

// Integer twentieths avoid accumulated drift. 0.15 is the first 0.05 step
// above the native 0.125 minimum. Faster and reverse hotkeys stay independent.
const MIN_TICKS: i32 = 3;
const MAX_TICKS: i32 = 80;

fn rate_ticks(rate: f64) -> i32 {
    ((rate * 20.).round() as i32).clamp(MIN_TICKS, MAX_TICKS)
}

impl Player {
    pub(in crate::player) fn set_menu_rate(&mut self, ticks: i32, cx: &mut Context<Self>) {
        if !matches!(self.panel, Panel::More | Panel::Short) {
            return;
        }
        let ticks = ticks.clamp(MIN_TICKS, MAX_TICKS);
        let rate = ticks as f64 / 20.;
        if self.playback.rate == rate {
            return;
        }
        if self.services.engine.set_playback_rate(ticks) {
            self.playback.rate = rate;
        } else {
            self.show_notice("This playback speed is unavailable.".into());
        }
        cx.notify();
    }

    pub(super) fn context_menu(&mut self, t: &Theme, w: &Window, cx: &Context<Self>) -> AnyElement {
        let width = f32::from(w.viewport_size().width);
        let height = f32::from(w.viewport_size().height);
        let narrow = width < 616.;
        let stacked = width < 478.;
        let spacing = Spacing::for_viewport(width, height);
        let short = self.panel == Panel::Short;
        let pad_x = if narrow { 8. } else { spacing.padding };
        let gap_x = if narrow { 5. } else { 10. };
        let tile_gap = if narrow { 2. } else { 6. };
        let size = (width - 16.).min(704.);
        let state = &self.state;
        let loaded = state.load == 2;
        let video = loaded && state.audio_only == 0;
        let seek = loaded && state.duration > 0;
        let shortcuts = &self.services.prefs.read(cx).snapshot().shortcuts;
        let items = self.root_rows(self.panel, shortcuts);
        let mut menu = Menu {
            t,
            cx,
            keys: &mut self.menu_keys,
            shortcuts,
            items,
            index: 0,
            spacing,
            narrow,
        };
        let tracks = row()
            .w_full()
            .flex_none()
            .gap(px(gap_x))
            .child(menu.track(Panel::Captions, "Subtitles", "subtitles", 0.34, loaded))
            .child(menu.track(Panel::Audio, "Audio tracks", "headphones", 0.245, loaded))
            .child(menu.track(Panel::VideoTracks, "Video tracks", "filmstrip", 0.16, video));

        let divider = || {
            div()
                .flex_none()
                .h(px(23.))
                .w(px(1.))
                .bg(rgb(t.edge).opacity(0.7))
        };
        let (toggle, play_label) = if state.play == 2 {
            ("pause", "Pause")
        } else {
            ("play", "Play")
        };
        let buttons = row()
            .gap(px(if width < 440. { 1. } else { 5. }))
            .child(menu.transport_button("previous", "Previous", Action::Previous, loaded))
            .child(menu.transport_button("back-10", "Back 10 seconds", Action::Back10, seek))
            .child(menu.transport_button(toggle, play_label, Action::TogglePlay, loaded))
            .child(menu.transport_button(
                "forward-10",
                "Forward 10 seconds",
                Action::Forward10,
                seek,
            ))
            .child(menu.transport_button("next", "Next", Action::Next, loaded));
        let duration = state.duration.max(0) as u64;
        let time = |ms| {
            div()
                .flex_none()
                .typeset_scaled(Type::ChapterTime, if narrow { 0.92 } else { 1. })
                .child(clock(ms, duration))
        };
        let time_display = row()
            .gap(px(9.))
            .justify_center()
            .child(time(state.pos.max(0) as u64))
            .child(
                div()
                    .typeset(Type::ChapterTime)
                    .text_color(rgb(t.muted))
                    .child("/"),
            )
            .child(time(duration).text_color(rgb(t.muted)));
        let (speaker, volume_label) = if state.muted != 0 {
            ("mute", "Unmute")
        } else {
            ("volume", "Mute")
        };
        let weak = cx.weak_entity();
        let volume = self.menu_volume.control(
            "menu-volume",
            "Volume",
            state.volume,
            (0, 100),
            t,
            move |v, w, cx| {
                let _ = weak.update(cx, |p, cx| {
                    p.dispatch(Command::Ui(Action::SetVolume(v as u8)), w, cx)
                });
            },
        );
        let volume_command = Command::Show(Panel::Volume);
        let percent = menu.take(&volume_command).map(|r| r.2).unwrap_or_default();
        let volume_menu = menu
            .button("Volume", &percent, Some(volume_command))
            .flex_none()
            .h(px(26.))
            .px(px(3.))
            .typeset(Type::Tooltip)
            .text_color(rgb(t.muted))
            .child(percent);
        let sound = row()
            .w(px(if width < 390. {
                129.
            } else if narrow {
                148.
            } else {
                164.
            }))
            .child(menu.transport_button(speaker, volume_label, Action::ToggleMute, true))
            .child(volume.flex_1())
            .child(volume_menu);
        let fullscreen = menu.transport_button(
            if w.is_fullscreen() {
                "exit-fullscreen"
            } else {
                "fullscreen"
            },
            "Fullscreen",
            Action::Fullscreen,
            true,
        );
        let bar = column().w_full().flex_none().child(
            row()
                .w_full()
                .gap(px(if width < 680. { 5. } else { gap_x }))
                .justify_between()
                .child(buttons)
                .when(width >= 550., |s| {
                    s.child(divider()).child(time_display.flex_1())
                })
                .when(width >= 390., |s| s.child(divider()))
                .child(sound)
                .when(width >= 390., |s| s.child(divider()))
                .child(fullscreen),
        );

        let mut left = column()
            .gap(px(spacing.gap - 2.))
            .child(menu.heading("folder", "Open & Manage"));
        let archive = media::is_archive(&self.source) && !self.entries.is_empty();
        let open_items = [
            ("folder", "Open file", Command::File(false)),
            ("link", "Open URL", Command::Show(Panel::Link)),
            ("disc", "Open disc", Command::Show(Panel::OpenDisc)),
            ("folder", "Open folder", Command::OpenFolder),
            ("download", "Save media", Command::Show(Panel::Export)),
            (
                "archive",
                "Archive",
                if archive {
                    Command::Show(Panel::Files)
                } else {
                    Command::OpenArchive
                },
            ),
            ("open-media", "Open media", Command::OpenMedia),
            (
                "favorite",
                "Add favorite",
                Command::Library(sessions::Tab::Add),
            ),
        ];
        let columns = if width < 390. { 2 } else { 4 };
        let mut tiles = Vec::new();
        for (img, label, cmd) in open_items {
            let item = if cmd == Command::OpenArchive {
                Some((img, "Open archive".into(), String::new(), cmd))
            } else {
                menu.take(&cmd)
            };
            if !short || item.is_some() {
                tiles.push((img, label, item));
            }
        }
        for chunk in tiles.chunks_mut(columns) {
            let mut group = row().w_full().gap(px(tile_gap));
            for (img, label, item) in chunk {
                group = group.child(menu.tile(img, label, item.take(), false, None));
            }
            left = left.child(group);
        }

        let ab = menu.take(&Command::Show(Panel::Repeat));
        let playlist = menu.take(&Command::Show(Panel::Playlist));
        let repeat = self.playback.allows(967).then(|| {
            (
                "repeat",
                "Repeat forever".into(),
                shortcut_hint(shortcuts, "967"),
                Command::Playback(967),
            )
        });
        let shuffle = self
            .playlist_options
            .allows(9)
            .then(|| ("shuffle", "Shuffle".into(), String::new(), Command::Shuffle));
        let stop = self.playback.allows(890).then(|| {
            (
                "stop",
                "Stop".into(),
                shortcut_hint(shortcuts, "890"),
                Command::Playback(890),
            )
        });
        let mut tools = row()
            .w_full()
            .gap(px(tile_gap))
            .child(menu.tile("ab-repeat", "A–B repeat", ab, true, None))
            .child(menu.tile(
                "repeat",
                "Repeat",
                repeat,
                true,
                Some(self.playback.repeat_forever),
            ))
            .child(menu.tile(
                "shuffle",
                "Shuffle",
                shuffle,
                true,
                Some(self.playlist_options.checked(9)),
            ))
            .child(menu.tile("stop", "Stop", stop, true, None));
        if playlist.is_some() {
            tools = tools.child(menu.tile("playlist", "Playlist", playlist, true, None));
        }
        left = left
            .child(line(t))
            .child(menu.heading("play", "Playback Tools"))
            .child(tools);

        if loaded && (894..=896).any(|id| self.playback.allows(id)) {
            left = left
                .child(line(t))
                .child(menu.rate_controls(&self.menu_rate, self.playback.rate));
        }

        if let Some(props) = menu.take(&Command::Properties(None)) {
            let mut heading = menu.heading("about", "Media Info");
            if let Some((img, label, hint, cmd)) = menu.take(&Command::CloseFile) {
                heading = heading.child(div().flex_1()).child(
                    menu.button(&label, &hint, Some(cmd))
                        .px(px(5.))
                        .gap(px(4.))
                        .typeset(Type::Tooltip)
                        .text_color(rgb(t.muted))
                        .child(icon(img, t.muted, 13.))
                        .child(label),
                );
            }
            let summary = if self.menu_summary.is_empty() {
                None
            } else {
                Some(self.menu_summary.as_str())
            };
            left = left.child(line(t)).child(heading).child(
                column()
                    .child(menu.list_item(props, None))
                    .child(menu.list_item(
                        (
                            "about",
                            "Media information".into(),
                            String::new(),
                            Command::MediaInfo,
                        ),
                        summary,
                    )),
            );
        }

        let mut right = column();
        let mut added = false;
        if video {
            right = right.child(
                row()
                    .w_full()
                    .flex_none()
                    .gap(px(5.))
                    .child(menu.frame_button(892, self.playback.allows(892)))
                    .child(menu.frame_button(891, self.playback.allows(891))),
            );
            added = true;
        }
        for group in [
            vec![
                Command::Show(Panel::JumpTo),
                Command::GoTo,
                Command::Show(Panel::Disc),
            ],
            vec![
                Command::Show(Panel::VideoFrame),
                Command::Show(Panel::Renderer),
                Command::Show(Panel::Tools),
            ],
            vec![Command::Show(Panel::View), Command::CloseFile],
            vec![
                Command::Show(Panel::Files),
                Command::Show(Panel::Recent),
                Command::Library(sessions::Tab::History),
                Command::Show(Panel::Favorites),
            ],
            vec![Command::Ui(Action::Settings), Command::About],
        ] {
            let mut first = true;
            for cmd in group {
                if let Some(item) = menu.take(&cmd) {
                    if first && added {
                        right = right.child(line(t).my(px(spacing.gap * 0.6)));
                    }
                    right = right.child(menu.list_item(item, None));
                    added = true;
                    first = false;
                }
            }
        }
        // Preserve new and source-specific commands even before they have a dedicated tile.
        for item in std::mem::take(&mut menu.items) {
            right = right.child(menu.list_item(item, None));
        }
        menu.keys.finish();

        let panels = div()
            .flex()
            .w_full()
            .flex_none()
            .gap(px(gap_x))
            .when(stacked, |s| s.flex_col())
            .child(left.when(!stacked, |s| s.w(relative(0.58)).flex_none()))
            .child(
                div()
                    .flex_none()
                    .bg(rgb(t.edge).opacity(0.5))
                    .when(stacked, |s| s.h(px(1.)))
                    .when(!stacked, |s| s.w(px(1.))),
            )
            .child(right.when(!stacked, |s| s.flex_1()));
        let content = div()
            .id("context-menu")
            .flex()
            .flex_col()
            .max_h(px((height - 18.).max(1.)))
            .overflow_y_scroll()
            .track_scroll(&self.menu_keys.scroll)
            .gap(px(spacing.gap))
            .px(px(pad_x))
            .py(px(spacing.padding))
            .child(tracks)
            .child(bar)
            .child(line(t))
            .child(panels);
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .bg(rgba(0x00000066))
            .child(
                div().absolute().inset_0().id("backdrop").on_click(
                    cx.listener(|p, _, w, cx| p.dispatch(Command::Show(Panel::None), w, cx)),
                ),
            )
            .child(
                div()
                    .occlude()
                    .w(px(size))
                    .rounded(px(13.))
                    .overflow_hidden()
                    .border_1()
                    .border_color(rgb(t.edge))
                    .shadow_lg()
                    .text_color(rgb(t.text))
                    .bg(rgb(t.panel))
                    .child(content),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_TICKS, MIN_TICKS, rate_ticks};

    #[test]
    fn rate_slider_round_trips_twentieths_and_bounds_native_rates() {
        assert_eq!(rate_ticks(-16.), MIN_TICKS);
        assert_eq!(rate_ticks(0.125), MIN_TICKS);
        assert_eq!(rate_ticks(1.), 20);
        assert_eq!(rate_ticks(16.), MAX_TICKS);
        for ticks in MIN_TICKS..=MAX_TICKS {
            assert_eq!(rate_ticks(ticks as f64 * 0.05), ticks);
        }
    }
}
