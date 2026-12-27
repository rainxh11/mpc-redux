//! Full Open media dialog. The player resolves sources before MPC receives
//! a playlist item, so companion tracks follow even asynchronous opens.
use super::{Input, Panel, Player, Store, Theme, media, panels::icon, properties::button};
use gpui::{prelude::*, *};
use mpc_typography::{Type, Typeset};
use std::{ffi::c_void, path::PathBuf};

const SOURCE: usize = 0;
const AUDIO: usize = 1;
const SUBS: usize = 2;
const LABELS: [&str; 3] = ["Media file or link", "External audio", "Subtitles"];
const PROMPTS: [&str; 3] = ["Open media", "Choose audio files", "Choose subtitles"];
const HINTS: [&str; 3] = [
    "File, URL, magnet link, torrent or archive",
    "Optional audio files",
    "Optional subtitle files",
];

unsafe extern "C" {
    fn mpc_open_options(
        context: *mut c_void,
        visit: extern "C" fn(*mut c_void, i32, *const u16, usize),
    ) -> i32;
    fn mpc_open_clipboard(enabled: i32);
    fn mpc_open_supports_tracks(path: *const u16) -> i32;
    fn mpc_open_group(
        source: *const u16,
        tracks: *const *const u16,
        audio: usize,
        subtitles: usize,
        append: i32,
    ) -> i32;
}

type History = [Vec<String>; 3];

fn temporary_url(value: &str) -> bool {
    let Some((_, host)) = value.split_once("://") else {
        return false;
    };
    let host = host
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    ["127.0.0.1", "localhost", "[::1]"].into_iter().any(|name| {
        host == name
            || host
                .strip_prefix(name)
                .is_some_and(|suffix| suffix.starts_with(':'))
    })
}

fn options() -> (History, bool) {
    extern "C" fn visit(context: *mut c_void, field: i32, path: *const u16, len: usize) {
        // SAFETY: The callback is synchronous. MPC owns the string and
        // the caller uniquely borrows the result until the visit ends.
        let history = unsafe { &mut *context.cast::<History>() };
        let value = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(path, len) });
        if let Some(list) = history.get_mut(field as usize)
            && !temporary_url(&value)
            && !list.contains(&value)
        {
            list.push(value);
        }
    }
    let mut history = History::default();
    let paste = unsafe { mpc_open_options((&mut history as *mut History).cast(), visit) };
    (history, paste != 0)
}

fn clipboard_link(text: &str) -> Option<String> {
    let text = text.trim();
    if text.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let (scheme, body) = text.split_once(':')?;
    let url = scheme.len() > 1
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
        && body.strip_prefix("//").is_some_and(|rest| !rest.is_empty());
    (url || (scheme.eq_ignore_ascii_case("magnet") && body.starts_with('?')))
        .then(|| text.to_string())
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub(super) struct Tracks {
    audio: Vec<PathBuf>,
    subtitles: Vec<PathBuf>,
}

impl Tracks {
    pub(super) fn open(self, source: &str) -> bool {
        self.submit(source, false)
    }

    fn submit(&self, source: &str, append: bool) -> bool {
        let names: Vec<_> = self
            .audio
            .iter()
            .chain(&self.subtitles)
            .map(|p| wide(&p.to_string_lossy()))
            .collect();
        let ptrs: Vec<_> = names.iter().map(|name| name.as_ptr()).collect();
        // SAFETY: MPC copies the source and all track paths during this call.
        unsafe {
            mpc_open_group(
                wide(source).as_ptr(),
                ptrs.as_ptr(),
                self.audio.len(),
                self.subtitles.len(),
                append.into(),
            ) != 0
        }
    }

    fn is_empty(&self) -> bool {
        self.audio.is_empty() && self.subtitles.is_empty()
    }
}

struct Selection {
    sources: Vec<PathBuf>,
    tracks: Tracks,
}

fn paths(value: &str) -> Vec<PathBuf> {
    value
        .split(['|', '\r', '\n'])
        .map(|p| p.trim().trim_matches('"'))
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .collect()
}

fn managed(source: &str) -> bool {
    media::is_archive(source) || media::is_torrent(source) || media::direct_download(source)
}

impl Selection {
    fn parse(fields: [&str; 3], append: bool) -> Result<Self, &'static str> {
        if fields.iter().any(|s| s.contains('\0')) {
            return Err("A path contains an invalid character.");
        }
        let (sources, mut subtitles) = media::split_selection(&paths(fields[SOURCE]));
        let audio = paths(fields[AUDIO]);
        for path in paths(fields[SUBS]) {
            let path = media::subtitle_path(&path);
            if !subtitles
                .iter()
                .any(|p| p.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
            {
                subtitles.push(path);
            }
        }
        let tracks = Tracks { audio, subtitles };
        if sources.is_empty() {
            return Err("Enter a file or link to open.");
        }
        if sources.len() > 1 && !tracks.is_empty() {
            return Err("Choose one media file for external audio or subtitles.");
        }
        if sources.len() > 1
            && sources.iter().any(|p| {
                let s = p.to_string_lossy();
                managed(&s) || media::http(&s)
            })
        {
            return Err("Open a link, torrent or archive separately.");
        }
        if append && managed(&sources[0].to_string_lossy()) {
            return Err("Turn off Append to open a download, archive or torrent.");
        }
        Ok(Self { sources, tracks })
    }

    fn play(self, player: &mut Player, append: bool) -> Result<(), &'static str> {
        if matches!(player.state.load, 1 | 3) {
            return Err("Wait until the player finishes opening or closing media.");
        }
        if append && (player.selected.is_some() || !player.entries.is_empty()) {
            return Err("Turn off Append while playing a temporary stream.");
        }
        let source = self.sources[0].to_string_lossy().into_owned();
        if !self.tracks.is_empty()
            && unsafe { mpc_open_supports_tracks(wide(&source).as_ptr()) == 0 }
        {
            return Err("This format does not support external tracks.");
        }
        if append {
            // Explicit Append must also preserve an idle playlist.
            let added = if self.sources.len() > 1 {
                player.services.engine.files(&self.sources, true)
            } else {
                self.tracks.submit(&source, true)
            };
            if !added {
                return Err("Could not add these files to the playlist.");
            }
            player.playlist = player.services.engine.playlist();
            player.panel = Panel::Playlist;
        } else if self.sources.len() > 1 {
            player.open_paths(&self.sources, false);
        } else {
            player.open_with_tracks(source, Some(self.tracks));
        }
        Ok(())
    }
}

pub(super) fn open(store: Entity<Store>, player: &Window, cx: &mut App) -> anyhow::Result<()> {
    let owner = Store::dialog_owner(player).capture(cx);
    if let Some(handle) = cx.windows().iter().find_map(|w| w.downcast::<OpenMedia>()) {
        handle.update(cx, |_, w, cx| {
            owner.attach(w, cx);
            w.activate_window();
        })?;
        return Ok(());
    }
    let target = player
        .window_handle()
        .downcast::<Player>()
        .ok_or_else(|| anyhow::anyhow!("The player window is unavailable."))?;
    let min = size(px(548.), px(408.));
    let mut initial = size(px(680.), px(440.));
    if let Some(display) = player.display(cx).or_else(|| cx.primary_display()) {
        let area = display.visible_bounds().size;
        initial.width = initial.width.min((area.width - px(32.)).max(min.width));
        initial.height = initial.height.min((area.height - px(32.)).max(min.height));
    }
    let window = WindowOptions {
        display_id: owner.display_id,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            owner.display_id,
            initial,
            cx,
        ))),
        window_min_size: Some(min),
        titlebar: Some(TitlebarOptions {
            title: Some("Open media".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    cx.open_window(window, move |w, cx| {
        owner.attach(w, cx);
        cx.new(|cx| OpenMedia::new(store, target, w, cx))
    })
    .detach_and_log_err(cx);
    Ok(())
}

struct OpenMedia {
    store: Entity<Store>,
    target: WindowHandle<Player>,
    focus: FocusHandle,
    fields: [Entity<Input>; 3],
    history: History,
    recent: Option<(usize, usize)>,
    scroll: ScrollHandle,
    paste: bool,
    append: bool,
    error: &'static str,
}

impl OpenMedia {
    fn new(
        store: Entity<Store>,
        target: WindowHandle<Player>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (history, paste) = options();
        let theme = store.read(cx).theme().clone();
        let fields = HINTS.map(|placeholder| {
            let field = cx.new(Input::new);
            field.update(cx, |i, cx| {
                i.set_theme(&theme, cx);
                i.set_placeholder(placeholder, cx);
            });
            field
        });
        let link = if paste {
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .and_then(|text| clipboard_link(&text))
        } else {
            None
        };
        if let Some(source) = link.or_else(|| history[SOURCE].first().cloned()) {
            fields[SOURCE].update(cx, |i, cx| i.reset(source, cx));
        }
        w.focus(&fields[SOURCE].read(cx).focus.clone(), cx);
        cx.observe(&store, |this, store, cx| {
            let theme = store.read(cx).theme().clone();
            for field in &this.fields {
                field.update(cx, |i, cx| i.set_theme(&theme, cx));
            }
            cx.notify();
        })
        .detach();
        Self {
            store,
            target,
            focus: cx.focus_handle(),
            fields,
            history,
            recent: None,
            scroll: ScrollHandle::new(),
            paste,
            append: false,
            error: "",
        }
    }

    fn put(&mut self, field: usize, text: String, w: &mut Window, cx: &mut Context<Self>) {
        self.fields[field].update(cx, |input, cx| input.reset(text, cx));
        w.focus(&self.fields[field].read(cx).focus.clone(), cx);
        self.error = "";
        self.recent = None;
        cx.notify();
    }

    fn receive(&mut self, field: usize, files: &[PathBuf], w: &mut Window, cx: &mut Context<Self>) {
        if files.is_empty() {
            return;
        }
        let join = |paths: &[PathBuf]| {
            paths
                .iter()
                .map(|p| p.to_string_lossy())
                .collect::<Vec<_>>()
                .join(" | ")
        };
        if field == SOURCE {
            let (media, subs) = media::split_selection(files);
            if !subs.is_empty() {
                self.put(SUBS, join(&subs), w, cx);
                if media.is_empty() {
                    return;
                }
            }
            self.put(SOURCE, join(&media), w, cx);
        } else {
            self.put(field, join(files), w, cx);
        }
    }

    fn pick(&mut self, field: usize, w: &mut Window, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(PROMPTS[field].into()),
        });
        cx.spawn_in(w, async move |weak, cx| {
            if let Ok(Ok(Some(files))) = picker.await {
                let _ = cx
                    .update(|w, cx| weak.update(cx, |this, cx| this.receive(field, &files, w, cx)));
            }
        })
        .detach();
    }

    fn submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let values = self
            .fields
            .each_ref()
            .map(|field| field.read(cx).content.as_str());
        let result = Selection::parse(values, self.append).and_then(|selection| {
            self.target
                .update(cx, |player, window, cx| {
                    selection.play(player, self.append)?;
                    player.wake();
                    window.focus(&player.focus, cx);
                    window.activate_window();
                    cx.notify();
                    Ok(())
                })
                .map_err(|_| "The player window is unavailable.")?
        });
        match result {
            Ok(()) => {
                unsafe { mpc_open_clipboard(self.paste.into()) };
                w.remove_window();
            }
            Err(message) => {
                self.error = message;
                cx.notify();
            }
        }
    }

    fn show_recent(&mut self, field: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.history[field].is_empty() {
            return;
        }
        self.recent = Some((field, 0));
        self.scroll = ScrollHandle::new();
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some((field, _)) = self.recent.take() {
            w.focus(&self.fields[field].read(cx).focus.clone(), cx);
            cx.notify();
        } else {
            w.remove_window();
        }
    }

    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        let field = self
            .fields
            .iter()
            .position(|f| f.read(cx).focus.is_focused(w));
        match key {
            "escape" => self.back(w, cx),
            "tab" if mods.shift => w.focus_prev(cx),
            "tab" => w.focus_next(cx),
            _ if self.recent.is_some() => {
                let (field, current) = self.recent.unwrap();
                let last = self.history[field].len() - 1;
                let next = match key {
                    "up" => current.saturating_sub(1),
                    "down" => (current + 1).min(last),
                    "home" => 0,
                    "end" => last,
                    "enter" if self.focus.is_focused(w) && !event.is_held => {
                        self.put(field, self.history[field][current].clone(), w, cx);
                        w.prevent_default();
                        cx.stop_propagation();
                        return;
                    }
                    _ => return,
                };
                self.recent = Some((field, next));
                self.scroll.scroll_to_item(next);
                w.focus(&self.focus, cx);
                cx.notify();
            }
            "enter" if !event.is_held && (field.is_some() || self.focus.is_focused(w)) => {
                self.submit(w, cx)
            }
            "o" if mods.control && !event.is_held => self.pick(field.unwrap_or(SOURCE), w, cx),
            "down" if mods.alt => self.show_recent(field.unwrap_or(SOURCE), w, cx),
            "v" if mods.control && field.is_some() => {
                // Leave normal text paste and partial URL edits to Input.
                let Some(item) = cx.read_from_clipboard() else {
                    return;
                };
                if !item
                    .entries
                    .iter()
                    .any(|entry| matches!(entry, ClipboardEntry::ExternalPaths(_)))
                    && !item.text().is_some_and(|s| s.lines().count() > 1)
                {
                    return;
                }
                let Some(files) = media::clipboard_paths(&item) else {
                    return;
                };
                self.receive(field.unwrap(), &files, w, cx);
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }
}

fn row() -> Div {
    div().flex().flex_none().items_center()
}

impl OpenMedia {
    fn field(&self, i: usize, t: &Theme, w: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let field = &self.fields[i];
        let focus = field.read(cx).focus.clone();
        let focused = focus.is_focused(w);
        let label = LABELS[i];
        let accent = t.accent;
        let history = ["recent-media", "recent-audio", "recent-subs"][i];
        let recent_label = ["Recent media", "Recent audio", "Recent subtitles"][i];
        let browse = ["browse-media", "browse-audio", "browse-subs"][i];
        let input = row()
            .id(("media-input", i))
            .flex_1()
            .min_w_0()
            .h(px(36.))
            .bg(rgb(t.raised))
            .border_1()
            .border_color(rgb(if focused { t.accent } else { t.edge }))
            .rounded(px(8.))
            .pl(px(10.))
            .pr(px(3.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(20.))
                    .cursor_text()
                    .on_mouse_down(MouseButton::Left, move |_, w, cx| w.focus(&focus, cx))
                    .child(field.clone()),
            )
            .when(!self.history[i].is_empty(), |s| {
                s.child(
                    button(history, recent_label, t)
                        .size(px(28.))
                        .px(px(0.))
                        .child(icon("history", t.muted, 16.))
                        .on_click(cx.listener(move |this, _, w, cx| this.show_recent(i, w, cx))),
                )
            });
        div()
            .id(("media-row", i))
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(5.))
            .rounded(px(8.))
            .drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(rgb(accent).opacity(0.16)))
            .on_drop(cx.listener(move |this, files: &ExternalPaths, w, cx| {
                this.receive(i, &files.0, w, cx);
                cx.stop_propagation();
            }))
            .child(
                row()
                    .gap(px(7.))
                    .typeset(Type::Label)
                    .child(icon(["video", "volume", "subtitles"][i], t.muted, 15.))
                    .child(label),
            )
            .child(
                row().gap(px(8.)).child(input).child(
                    button(browse, PROMPTS[i], t)
                        .bg(rgb(t.raised))
                        .child(icon("folder", t.text, 16.))
                        .child("Browse…")
                        .on_click(cx.listener(move |this, _, w, cx| this.pick(i, w, cx))),
                ),
            )
    }

    fn form(&self, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        let toggles = row().gap(px(14.)).children(
            [
                ("append", "Append to playlist", self.append),
                ("paste", "Paste link from clipboard on open", self.paste),
            ]
            .into_iter()
            .map(|(id, label, checked)| {
                button(id, label, t)
                    .px(px(3.))
                    .aria_selected(checked)
                    .child(
                        div()
                            .size(px(17.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(rgb(if checked { t.accent } else { t.muted }))
                            .when(checked, |s| {
                                s.bg(rgb(t.accent)).child(icon("check", t.on_accent, 15.))
                            }),
                    )
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if id == "append" {
                            this.append = !this.append;
                        } else {
                            this.paste = !this.paste;
                        }
                        this.error = "";
                        cx.notify();
                    }))
            }),
        );
        let action = if self.append { "Append" } else { "Open" };
        let footer = row()
            .px(px(18.))
            .py(px(12.))
            .gap(px(8.))
            .border_t_1()
            .border_color(rgb(t.edge))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .typeset(Type::Help)
                    .text_color(rgb(if self.error.is_empty() {
                        t.muted
                    } else {
                        t.accent
                    }))
                    .child(if self.error.is_empty() {
                        "Drop files onto a field or use Browse."
                    } else {
                        self.error
                    }),
            )
            .child(
                button("cancel", "Cancel", t)
                    .child("Cancel")
                    .on_click(|_, w, _| w.remove_window()),
            )
            .child(
                button("submit", action, t)
                    .min_w(px(88.))
                    .bg(rgb(t.accent))
                    .text_color(rgb(t.on_accent))
                    .hover(|s| s.bg(rgb(t.accent).opacity(0.88)))
                    .child(action)
                    .on_click(cx.listener(|this, _, w, cx| this.submit(w, cx))),
            );
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id("open-form")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap(px(14.))
                    .px(px(18.))
                    .pt(px(16.))
                    .pb(px(8.))
                    .children((0..3).map(|i| self.field(i, t, w, cx)))
                    .child(toggles),
            )
            .child(footer)
    }

    fn recents(&self, field: usize, selected: usize, t: &Theme, cx: &Context<Self>) -> Div {
        let list = &self.history[field];
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                row()
                    .px(px(12.))
                    .py(px(8.))
                    .gap(px(12.))
                    .child(
                        button("back", "Back", t)
                            .child(icon("chevron-left", t.text, 16.))
                            .child("Back")
                            .on_click(cx.listener(|this, _, w, cx| this.back(w, cx))),
                    )
                    .child(
                        div()
                            .typeset(Type::Help)
                            .text_color(rgb(t.muted))
                            .child(["Recent media", "Recent audio", "Recent subtitles"][field]),
                    ),
            )
            .child(
                div()
                    .id("recent-items")
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .bg(rgb(t.base))
                    .children(list.iter().enumerate().map(|(i, path)| {
                        row()
                            .id(("recent", i))
                            .role(Role::Button)
                            .aria_label(path.clone())
                            .aria_selected(i == selected)
                            .cursor_pointer()
                            .h(px(38.))
                            .gap(px(8.))
                            .px(px(18.))
                            .when(i == selected, |s| s.bg(rgb(t.accent).opacity(0.15)))
                            .hover(|s| s.bg(rgb(t.text).opacity(0.08)))
                            .child(icon(
                                "history",
                                if i == selected { t.accent } else { t.muted },
                                15.,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_ellipsis_middle()
                                    .child(path.clone()),
                            )
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.put(field, this.history[field][i].clone(), w, cx)
                            }))
                    })),
            )
    }
}

impl Render for OpenMedia {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.store.read(cx).theme();
        let header = row()
            .h(px(48.))
            .pl(px(18.))
            .pr(px(8.))
            .gap(px(10.))
            .border_b_1()
            .border_color(rgb(t.edge))
            .child(icon("folder", t.accent, 19.))
            .child(
                row()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag)
                    .typeset(Type::WindowTitle)
                    .child("Open media"),
            )
            .child(
                button("close", "Close Open media", t)
                    .hover(|s| s.bg(rgb(0xb42336)))
                    .child(icon("close", t.text, 17.))
                    .on_click(|_, w, _| w.remove_window()),
            );
        div()
            .id("open-media")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .on_drop(cx.listener(|this, files: &ExternalPaths, w, cx| {
                this.receive(SOURCE, &files.0, w, cx)
            }))
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .typeset(Type::Label)
            .bg(rgb(t.panel))
            .text_color(rgb(t.text))
            .child(header)
            .child(match self.recent {
                Some((field, selected)) => self.recents(field, selected, t, cx),
                None => self.form(t, w, cx),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn selection_keeps_tracks_grouped_and_deduplicates_subtitles() {
        let item = Selection::parse(
            [
                r#""Movie 1.mkv" | "Movie 1.srt""#,
                "a.flac|b.ac3",
                "movie 1.srt|other.ass",
            ],
            false,
        )
        .unwrap();
        assert_eq!(item.sources, [PathBuf::from("Movie 1.mkv")]);
        assert_eq!(
            item.tracks.audio,
            [PathBuf::from("a.flac"), PathBuf::from("b.ac3")]
        );
        assert_eq!(
            item.tracks.subtitles,
            [PathBuf::from("Movie 1.srt"), PathBuf::from("other.ass")]
        );
        assert!(Selection::parse(["a.mkv|b.mkv", "c.ac3", ""], false).is_err());
    }

    #[test]
    fn managed_sources_go_through_the_player_individually() {
        for source in [
            "https://host/video.mp4",
            "magnet:?xt=test",
            "video.torrent",
            "video.r00",
            "video.zip",
        ] {
            assert!(Selection::parse([source, "audio.mka", "movie.srt"], false).is_ok());
            assert!(Selection::parse([source, "", ""], true).is_err());
        }
        assert!(Selection::parse(["a.mkv|b.mkv", "", ""], true).is_ok());
    }

    #[test]
    fn clipboard_requires_a_link_and_history_omits_loopback() {
        assert_eq!(
            clipboard_link("  magnet:?xt=urn:btih:abc  ").as_deref(),
            Some("magnet:?xt=urn:btih:abc")
        );
        assert!(clipboard_link(r"C:\film.mkv").is_none());
        assert!(clipboard_link("https://site/video\nextra text").is_none());
        assert!(temporary_url("http://127.0.0.1:4444/media"));
        assert!(!temporary_url("https://localhost.example/video"));
    }
}
