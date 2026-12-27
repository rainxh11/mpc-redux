//! Modeless subtitle timing editor. The native subtitle engine owns the
//! anchors and interpolated times. Edits always carry the displayed revision.
use super::{Backend, Input, Store, Theme, panels::icon};
use crate::backend::{Cue, CueSession};
use gpui::{prelude::*, *};
use mpc_typography::{Type, Typeset};
use std::{rc::Rc, time::Duration};

const SAVE_COPY: u32 = 810;
const PLAY_PAUSE: u32 = 889;
const SEPARATOR: u32 = 0x8000_0000;

pub(super) fn toggle(store: Entity<Store>, engine: Rc<Backend>, player: &Window, cx: &mut App) {
    if let Some(handle) = cx.windows().iter().find_map(|w| w.downcast::<Resync>())
        && handle.update(cx, |_, w, _| w.remove_window()).is_ok()
    {
        return;
    }
    let owner = Store::dialog_owner(player).capture(cx);
    let options = WindowOptions {
        display_id: owner.display_id,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            owner.display_id,
            size(px(1000.), px(680.)),
            cx,
        ))),
        window_min_size: Some(size(px(720.), px(440.))),
        titlebar: Some(TitlebarOptions {
            title: Some("Subtitle resync".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        owner.attach(window, cx);
        cx.new(|cx| Resync::new(store, engine, window, cx))
    })
    .detach_and_log_err(cx);
}

fn timestamp(ms: i64) -> String {
    let sign = if ms < 0 { "-" } else { "" };
    let n = ms.unsigned_abs();
    format!(
        "{sign}{:02}:{:02}:{:02}.{:03}",
        n / 3_600_000,
        n / 60_000 % 60,
        n / 1000 % 60,
        n % 1000
    )
}

// Accept both SRT commas and period-delimited fractions. Preserve a minus
// sign even when the hours component is zero.
fn parse_time(value: &str) -> Option<i32> {
    let value = value.trim();
    let (sign, value) = value.strip_prefix('-').map_or((1i64, value), |s| (-1, s));
    let (whole, fraction) = value.split_once(['.', ',']).unwrap_or((value, ""));
    let component = |s: &str| {
        if !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse::<u32>().ok().map(i64::from)
    };
    let millis = match fraction.len() {
        0 if whole == value => 0,
        1..=3 => component(fraction)? * 10i64.pow(3 - fraction.len() as u32),
        _ => return None,
    };
    let mut parts = whole.rsplit(':');
    let seconds = component(parts.next()?)?;
    let minutes = component(parts.next()?)?;
    let hours = component(parts.next().unwrap_or("0"))?;
    if seconds >= 60 || minutes >= 60 || parts.next().is_some() {
        return None;
    }
    i32::try_from(sign * (((hours * 60 + minutes) * 60 + seconds) * 1000 + millis)).ok()
}

#[derive(Clone, Copy, PartialEq)]
#[repr(i32)]
enum Action {
    ResetStart = 1,
    ResetEnd,
    AnchorStart,
    AnchorEnd,
    StartNow,
    EndNow,
    Separate,
    Start,
    End,
    Text,
    Style,
    Layer,
    Actor,
    Effect,
    ResetAll,
    Duplicate,
    Delete,
}

const SHORTCUTS: [Action; 6] = [
    Action::ResetStart,
    Action::ResetEnd,
    Action::AnchorStart,
    Action::AnchorEnd,
    Action::StartNow,
    Action::EndNow,
];

impl Action {
    fn label(self) -> &'static str {
        match self {
            Self::ResetStart => "Reset start",
            Self::ResetEnd => "Reset end",
            Self::AnchorStart => "Anchor original start",
            Self::AnchorEnd => "Anchor original end",
            Self::StartNow => "Set start to player time",
            Self::EndNow => "Set end to player time and advance",
            Self::Separate => "Toggle timing separator",
            Self::Start => "Start time",
            Self::End => "End time",
            Self::Text => "Subtitle text",
            Self::Style => "Style",
            Self::Layer => "Layer",
            Self::Actor => "Actor",
            Self::Effect => "Effect",
            Self::ResetAll => "Reset all timings",
            Self::Duplicate => "Duplicate cue",
            Self::Delete => "Delete cue",
        }
    }

    fn value(self, cue: &Cue) -> String {
        match self {
            Self::Start => timestamp(cue.start.into()),
            Self::End => timestamp(cue.end.into()),
            Self::Text => cue.text.clone(),
            Self::Style => cue.style.clone(),
            Self::Layer => cue.layer.to_string(),
            Self::Actor => cue.actor.clone(),
            Self::Effect => cue.effect.clone(),
            _ => String::new(),
        }
    }

    fn validated(self, raw: &str) -> Result<String, &'static str> {
        match self {
            Self::Start | Self::End => parse_time(raw)
                .filter(|ms| ms.unsigned_abs() < 360_000_000)
                .map(|t| t.to_string())
                .ok_or("Enter a time under 100 hours, such as 00:01:42.500."),
            Self::Layer => raw
                .trim()
                .parse::<i32>()
                .map(|n| n.to_string())
                .map_err(|_| "Enter a whole number for the layer."),
            Self::Style if raw.trim().is_empty() => Err("Enter a style name."),
            Self::Style => Ok(raw.trim().to_owned()),
            Self::Delete | Self::ResetAll => Ok(String::new()),
            _ => Ok(raw.to_owned()),
        }
    }

    fn confirm(self) -> bool {
        matches!(self, Self::Delete | Self::ResetAll)
    }
}

struct Resync {
    store: Entity<Store>,
    _session: CueSession,
    engine: Rc<Backend>,
    revision: u64,
    cues: Vec<Cue>,
    visible: Vec<usize>,
    selected: Option<usize>,
    scroll: UniformListScrollHandle,
    detail: ScrollHandle,
    focus: FocusHandle,
    query: Entity<Input>,
    value: Entity<Input>,
    editing: Option<Action>,
    error: Option<&'static str>,
    position: i64,
    playing: bool,
}

impl Resync {
    fn new(
        store: Entity<Store>,
        engine: Rc<Backend>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let theme = store.read(cx).theme().clone();
        let query = cx.new(Input::new);
        let value = cx.new(Input::new);
        query.update(cx, |i, cx| {
            i.set_theme(&theme, cx);
            i.set_placeholder("Search subtitles", cx);
        });
        value.update(cx, |i, cx| i.set_theme(&theme, cx));
        cx.observe(&store, |this, store, cx| {
            let t = store.read(cx).theme().clone();
            for input in [&this.query, &this.value] {
                input.update(cx, |i, cx| i.set_theme(&t, cx));
            }
            cx.notify();
        })
        .detach();
        cx.observe(&query, |this, _, cx| {
            this.filter(cx);
            cx.notify();
        })
        .detach();
        let session = engine.cue_session();
        let state = engine.state();
        let (revision, cues) = engine.cues();
        let mut this = Self {
            store,
            engine,
            _session: session,
            revision,
            cues,
            visible: vec![],
            selected: None,
            scroll: UniformListScrollHandle::new(),
            detail: ScrollHandle::new(),
            focus,
            query,
            value,
            editing: None,
            error: None,
            position: state.pos,
            playing: state.play == 2,
        };
        this.selected = this.nearest();
        this.filter(cx);
        cx.spawn_in(window, async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(125))
                    .await;
                if !matches!(
                    cx.update(|w, cx| weak.update(cx, |this, cx| this.tick(w, cx))),
                    Ok(Ok(()))
                ) {
                    break;
                }
            }
        })
        .detach();
        this
    }

    fn tick(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let state = self.engine.state();
        let playing = state.play == 2;
        if (state.pos, playing) != (self.position, self.playing) {
            self.position = state.pos;
            self.playing = playing;
            cx.notify();
        }
        if self.engine.cue_revision() != self.revision {
            self.reload(w, cx);
        }
    }

    fn reload(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        (self.revision, self.cues) = self.engine.cues();
        self.selected = self.nearest();
        if self.editing.take().is_some() {
            self.error = Some("The track changed. The pending edit was not applied.");
            w.focus(&self.focus, cx);
        }
        self.filter(cx);
        cx.notify();
    }

    fn nearest(&self) -> Option<usize> {
        self.cues
            .iter()
            .position(|cue| self.active(cue))
            .or_else(|| {
                self.cues
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, c)| self.position.abs_diff(c.preview_start.into()))
                    .map(|(i, _)| i)
            })
    }

    fn active(&self, cue: &Cue) -> bool {
        i64::from(cue.preview_start) <= self.position && self.position < i64::from(cue.preview_end)
    }

    fn filter(&mut self, cx: &App) {
        let q = self.query.read(cx).content.trim().to_lowercase();
        self.visible.clear();
        self.visible
            .extend(self.cues.iter().enumerate().filter_map(|(i, cue)| {
                (q.is_empty()
                    || [&cue.text, &cue.style, &cue.actor, &cue.effect]
                        .iter()
                        .any(|s| s.to_lowercase().contains(&q)))
                .then_some(i)
            }));
        let row = self
            .selected
            .and_then(|i| self.visible.binary_search(&i).ok())
            .unwrap_or(0);
        self.selected = self.visible.get(row).copied();
        self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
    }

    fn select(&mut self, row: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.editing.is_some() {
            return;
        }
        if let Some(&i) = self.visible.get(row) {
            self.selected = Some(i);
            self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
            self.detail.set_offset(Point::default());
            self.error = None;
            w.focus(&self.focus, cx);
            cx.notify();
        }
    }

    fn at_playhead(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.query.update(cx, |i, cx| i.reset(String::new(), cx));
        self.position = self.engine.state().pos;
        self.selected = self.nearest();
        self.filter(cx);
        if let Some(i) = self.selected {
            self.select(i, w, cx);
            self.scroll.scroll_to_item_strict(i, ScrollStrategy::Center);
        }
    }

    fn apply(&mut self, action: Action, value: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.selected else {
            return;
        };
        if !self.engine.cue_edit(self.revision, i, action as i32, value) {
            if self.engine.cue_revision() != self.revision {
                self.reload(w, cx);
            }
            self.error = Some("Could not apply the change. Check the selected cue and try again.");
            cx.notify();
            return;
        }
        let advance = matches!(action, Action::EndNow | Action::Duplicate);
        (self.revision, self.cues) = self.engine.cues();
        self.selected = (!self.cues.is_empty()).then(|| i.min(self.cues.len() - 1));
        self.filter(cx);
        self.cancel(w, cx);
        if advance && let Ok(row) = self.visible.binary_search(&i) {
            self.select(row + 1, w, cx);
        }
    }

    fn start(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.selected else {
            return;
        };
        let value = action.value(&self.cues[i]);
        self.editing = Some(action);
        self.error = None;
        self.detail.set_offset(Point::default());
        self.value.update(cx, |input, cx| {
            input.set_placeholder(action.label(), cx);
            input.reset(value, cx);
        });
        if action.confirm() {
            w.focus(&self.focus, cx);
        } else {
            w.focus(&self.value.read(cx).focus.clone(), cx);
        }
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = self.editing else {
            return;
        };
        match action.validated(&self.value.read(cx).content) {
            Ok(value) => self.apply(action, &value, window, cx),
            Err(message) => {
                self.error = Some(message);
                cx.notify();
            }
        }
    }

    fn cancel(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.editing = None;
        self.error = None;
        self.detail.set_offset(Point::default());
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn seek(&self) {
        if let Some(index) = self.selected {
            self.engine.seek(self.cues[index].preview_start.into());
        }
    }

    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.key.as_str();
        let ctrl = e.keystroke.modifiers.control;
        let searching = self.query.read(cx).focus.is_focused(w);
        match key {
            "escape" => w.remove_window(),
            "6" if ctrl => w.remove_window(),
            "tab" if e.keystroke.modifiers.shift => w.focus_prev(cx),
            "tab" => w.focus_next(cx),
            "enter" if self.editing.is_some() && self.value.read(cx).focus.is_focused(w) => {
                self.submit(w, cx)
            }
            _ if self.editing.is_some() => return,
            "f" if ctrl => w.focus(&self.query.read(cx).focus.clone(), cx),
            "s" if ctrl && !self.cues.is_empty() && !e.is_held => self.engine.command(SAVE_COPY),
            "up" | "down" | "pageup" | "pagedown" | "home" | "end" if !searching => {
                let Some(row) = self
                    .selected
                    .and_then(|i| self.visible.binary_search(&i).ok())
                else {
                    return;
                };
                let next = match key {
                    "up" => row.saturating_sub(1),
                    "down" => row + 1,
                    "pageup" => row.saturating_sub(8),
                    "pagedown" => row + 8,
                    "home" => 0,
                    _ => self.visible.len() - 1,
                };
                self.select(next.min(self.visible.len() - 1), w, cx);
            }
            "enter" if searching => self.select(0, w, cx),
            "space" if self.focus.is_focused(w) && !e.is_held => self.engine.command(PLAY_PAUSE),
            "enter" if self.focus.is_focused(w) => self.seek(),
            "delete" if !searching && !e.is_held => self.start(Action::Delete, w, cx),
            _ if !e.is_held && e.keystroke.modifiers == Modifiers::default() => {
                let Some(n) = ["f1", "f2", "f3", "f4", "f5", "f6"]
                    .iter()
                    .position(|s| *s == key)
                else {
                    return;
                };
                self.apply(SHORTCUTS[n], "", w, cx);
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }

    fn header(&self, t: &Theme, cx: &Context<Self>) -> Div {
        let playback = if self.playing { "Pause" } else { "Play" };
        row()
            .h(px(56.))
            .flex_none()
            .gap(px(8.))
            .px(px(12.))
            .border_b_1()
            .border_color(rgb(t.edge))
            .child(
                row()
                    .gap(px(10.))
                    .flex_1()
                    .h_full()
                    .pl(px(6.))
                    .window_control_area(WindowControlArea::Drag)
                    .child(icon("resync", t.accent, 20.))
                    .child(div().typeset(Type::WindowTitle).child("Subtitle resync")),
            )
            .child(
                button("play", playback, t)
                    .w(px(36.))
                    .child(icon(
                        if self.playing { "pause" } else { "play" },
                        t.text,
                        16.,
                    ))
                    .on_click(cx.listener(|this, _, _, _| this.engine.command(PLAY_PAUSE))),
            )
            .child(
                div()
                    .typeset(Type::ElapsedTotal)
                    .mr(px(8.))
                    .child(timestamp(self.position)),
            )
            .when(!self.cues.is_empty() && self.editing.is_none(), |d| {
                d.child(
                    primary("save-copy", "Save a copy", t)
                        .child(icon("download", t.on_accent, 16.))
                        .child("Save a copy")
                        .on_click(cx.listener(|this, _, _, _| this.engine.command(SAVE_COPY))),
                )
            })
            .child(
                button("close-resync", "Close subtitle resync", t)
                    .w(px(38.))
                    .child(icon("close", t.text, 16.))
                    .on_click(|_, w, _| w.remove_window()),
            )
    }

    fn list(&self, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        let items = uniform_list(
            "cue-list",
            self.visible.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                let t = this.store.read(cx).theme();
                range.map(|row| this.cue_row(row, t, cx)).collect()
            }),
        )
        .track_scroll(&self.scroll)
        .min_h_0()
        .flex_1();
        column()
            .flex_1()
            .min_w_0()
            .bg(rgb(t.base))
            .child(
                row()
                    .h(px(60.))
                    .flex_none()
                    .gap(px(8.))
                    .px(px(12.))
                    .when(self.editing.is_none(), |d| {
                        d.child(input(&self.query, true, t, w, cx)).child(
                            button("find-current", "Select cue at player time", t)
                                .child(icon("position", t.accent, 16.))
                                .child("Current")
                                .on_click(cx.listener(|this, _, w, cx| this.at_playhead(w, cx))),
                        )
                    })
                    .when(self.editing.is_some(), |d| {
                        d.child(help("Apply or cancel to select another cue.", t))
                    }),
            )
            .when(self.visible.is_empty(), |d| {
                d.child(
                    row()
                        .justify_center()
                        .flex_1()
                        .child(help("No matching cues.", t)),
                )
            })
            .when(!self.visible.is_empty(), |d| d.child(items))
            .child(
                row()
                    .flex_none()
                    .justify_between()
                    .h(px(38.))
                    .px(px(14.))
                    .border_t_1()
                    .border_color(rgb(t.edge))
                    .child(help(
                        format!("{} of {} cues", self.visible.len(), self.cues.len()),
                        t,
                    ))
                    .child(help("Double-click to seek", t)),
            )
    }

    fn cue_row(&self, row_number: usize, t: &Theme, cx: &Context<Self>) -> Div {
        let i = self.visible[row_number];
        let cue = &self.cues[i];
        let selected = self.selected == Some(i);
        let separated = cue.flags & SEPARATOR != 0;
        let revision = self.revision;
        let active = self.active(cue);
        let range = format!(
            "{} – {}",
            timestamp(cue.preview_start.into()),
            timestamp(cue.preview_end.into())
        );
        let text = if cue.bitmap && cue.text.is_empty() {
            "Bitmap subtitle"
        } else {
            &cue.text
        };
        let marked = cue.flags & 3 != 0;
        let mut item = row()
            .id(("cue", i))
            .size_full()
            .gap(px(10.))
            .px(px(10.))
            .role(Role::Button)
            .aria_selected(selected)
            .aria_label(format!("Cue {} · {range} · {text}", i + 1))
            .rounded(px(8.))
            .when(selected, |d| d.bg(rgb(t.accent).opacity(0.16)))
            .child(
                column()
                    .w(px(44.))
                    .flex_none()
                    .items_center()
                    .child(
                        div()
                            .typeset(Type::ChapterTime)
                            .text_color(rgb(if selected || active {
                                t.accent
                            } else {
                                t.muted
                            }))
                            .child((i + 1).to_string()),
                    )
                    .when(active, |d| d.child(icon("play", t.accent, 12.))),
            )
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        row()
                            .gap(px(6.))
                            .child(
                                div()
                                    .typeset(Type::ChapterTime)
                                    .text_color(rgb(if selected || marked {
                                        t.accent
                                    } else {
                                        t.muted
                                    }))
                                    .child(range),
                            )
                            .when(marked, |d| d.child(icon("clock", t.accent, 14.))),
                    )
                    .child(
                        div()
                            .truncate()
                            .child(display_text(text).replace('\n', " ")),
                    ),
            );
        if self.editing.is_none() {
            item = item
                .cursor_pointer()
                .when(!selected, |d| d.hover(|s| s.bg(rgb(t.raised))))
                .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                    if revision == this.revision && this.visible.get(row_number) == Some(&i) {
                        this.select(row_number, w, cx);
                        if e.click_count() == 2 {
                            this.seek();
                        }
                    }
                }));
        }
        div()
            .h(px(60.))
            .px(px(8.))
            .py(px(2.))
            .border_t_1()
            .border_color(if separated {
                rgb(t.accent)
            } else {
                rgb(t.accent).opacity(0.)
            })
            .child(item)
    }

    fn edit_field(
        &self,
        field: Action,
        value: String,
        t: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let name = field.label();
        button(name, name, t)
            .justify_between()
            .w_full()
            .child(help(name, t))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_right()
                    .child(if value.is_empty() {
                        "Add…".to_owned()
                    } else {
                        value
                    }),
            )
            .child(icon("chevron-right", t.muted, 14.))
            .on_click(cx.listener(move |this, _, w, cx| this.start(field, w, cx)))
    }

    fn timing(&self, cue: &Cue, end: bool, t: &Theme, cx: &Context<Self>) -> Div {
        let n = usize::from(end);
        let field = if end { Action::End } else { Action::Start };
        let status = if cue.flags & (1 << n) != 0 {
            "Anchored"
        } else if cue.flags & (4 << n) != 0 {
            "Adjusted"
        } else {
            "Original"
        };
        let actions = ["Reset", "Original", "Set now"]
            .into_iter()
            .enumerate()
            .map(|(k, label)| {
                let action = SHORTCUTS[k * 2 + n];
                button(action.label(), action.label(), t)
                    .flex_1()
                    .px(px(4.))
                    .bg(rgb(t.raised))
                    .when(k == 2, |d| {
                        d.bg(rgb(t.accent).opacity(0.16)).text_color(rgb(t.accent))
                    })
                    .child(label)
                    .child(
                        div()
                            .typeset(Type::Help)
                            .text_color(rgb(t.muted))
                            .child(format!("F{}", action as i32)),
                    )
                    .on_click(cx.listener(move |this, _, w, cx| this.apply(action, "", w, cx)))
            });
        column()
            .flex_none()
            .gap(px(4.))
            .child(
                row()
                    .gap(px(8.))
                    .justify_between()
                    .child(div().typeset(Type::GroupHeading).child(if end {
                        "End"
                    } else {
                        "Start"
                    }))
                    .child(help(status, t))
                    .child(
                        button(field.label(), field.label(), t)
                            .bg(rgb(t.base))
                            .child(div().typeset(Type::ChapterTime).child(field.value(cue)))
                            .child(icon("type", t.muted, 14.))
                            .on_click(cx.listener(move |this, _, w, cx| this.start(field, w, cx))),
                    ),
            )
            .child(row().gap(px(6.)).children(actions))
    }

    fn editor(&self, action: Action, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        let hint = match action {
            Action::Start | Action::End => {
                "Enter a time such as 00:01:42.500. Negative times are allowed."
            }
            Action::Delete => "Remove this cue from the current track?",
            Action::ResetAll => "Discard the timing changes for every cue in this track?",
            Action::Text => r"Use \N for a line break.",
            Action::Layer => "Higher layers appear above lower ones.",
            _ => "Press Enter to apply the change.",
        };
        column()
            .gap(px(12.))
            .flex_none()
            .child(div().typeset(Type::GroupHeading).child(action.label()))
            .when(!action.confirm(), |d| {
                d.child(input(&self.value, false, t, w, cx))
            })
            .child(help(hint, t))
            .child(
                row()
                    .gap(px(8.))
                    .justify_end()
                    .child(
                        button("cancel-edit", "Cancel", t)
                            .child("Cancel")
                            .on_click(cx.listener(|this, _, w, cx| this.cancel(w, cx))),
                    )
                    .child(
                        primary(
                            "apply-edit",
                            if action.confirm() {
                                action.label()
                            } else {
                                "Apply"
                            },
                            t,
                        )
                        .child(if action.confirm() {
                            action.label()
                        } else {
                            "Apply"
                        })
                        .on_click(cx.listener(|this, _, w, cx| this.submit(w, cx))),
                    ),
            )
    }

    fn detail(&self, i: usize, t: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let cue = &self.cues[i];
        let separated = cue.flags & SEPARATOR != 0;
        let mut detail = column()
            .gap(px(14.))
            .p(px(16.))
            .child(
                row()
                    .justify_between()
                    .child(
                        div()
                            .typeset(Type::WindowTitle)
                            .child(format!("Cue {}", i + 1)),
                    )
                    .child(
                        button("seek", "Seek to preview start", t)
                            .child(icon("timeline", t.accent, 16.))
                            .child("Seek")
                            .on_click(cx.listener(|this, _, _, _| this.seek())),
                    ),
            )
            .child(
                column()
                    .flex_none()
                    .rounded(px(10.))
                    .bg(rgb(t.base))
                    .p(px(12.))
                    .gap(px(6.))
                    .child(
                        div()
                            .typeset(Type::PreviewTime)
                            .text_color(rgb(t.accent))
                            .child(format!(
                                "{} – {}",
                                timestamp(cue.preview_start.into()),
                                timestamp(cue.preview_end.into())
                            )),
                    )
                    .child(div().child(if cue.bitmap && cue.text.is_empty() {
                        "Bitmap subtitle".into()
                    } else {
                        display_text(&cue.text)
                    })),
            );
        if let Some(action) = self.editing {
            return detail.child(self.editor(action, t, window, cx));
        }
        let separator = button("separator", Action::Separate.label(), t)
            .aria_selected(separated)
            .when(separated, |d| {
                d.text_color(rgb(t.accent)).bg(rgb(t.accent).opacity(0.16))
            })
            .child(if separated {
                "Remove separator"
            } else {
                "Add separator"
            })
            .on_click(cx.listener(|this, _, w, cx| this.apply(Action::Separate, "", w, cx)));
        let reset = button("reset-all", Action::ResetAll.label(), t)
            .child(icon("reset", t.muted, 16.))
            .child("Reset all timings")
            .on_click(cx.listener(|this, _, w, cx| this.start(Action::ResetAll, w, cx)));
        detail = detail
            .child(self.timing(cue, false, t, cx))
            .when(!cue.bitmap, |d| d.child(self.timing(cue, true, t, cx)))
            .child(help("Select a time to edit it. Original pins the unshifted time. Reset releases the anchor.", t))
            .child(column().gap(px(4.)).flex_none()
                .child(row().gap(px(6.)).child(separator).child(reset))
                .child(help("A separator starts a new timing group at this cue.", t)));
        if cue.bitmap {
            detail = detail.child(help("Bitmap subtitles support start timing only.", t));
        } else {
            detail = detail.child(
                column()
                    .flex_none()
                    .border_t_1()
                    .border_color(rgb(t.edge))
                    .pt(px(8.))
                    .children(
                        [
                            Action::Text,
                            Action::Style,
                            Action::Layer,
                            Action::Actor,
                            Action::Effect,
                        ]
                        .into_iter()
                        .map(|field| {
                            self.edit_field(field, display_text(&field.value(cue)), t, cx)
                        }),
                    ),
            );
        }
        detail.child(
            row()
                .flex_none()
                .gap(px(6.))
                .when(!cue.bitmap, |d| {
                    d.child(
                        button("duplicate", Action::Duplicate.label(), t)
                            .child(icon("plus", t.accent, 16.))
                            .child(Action::Duplicate.label())
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.apply(Action::Duplicate, "", w, cx)
                            })),
                    )
                })
                .child(
                    button("delete", Action::Delete.label(), t)
                        .child(Action::Delete.label())
                        .on_click(cx.listener(|this, _, w, cx| this.start(Action::Delete, w, cx))),
                ),
        )
    }
}

fn display_text(text: &str) -> String {
    text.replace(r"\N", "\n").replace(r"\n", "\n")
}

fn row() -> Div {
    div().flex().items_center()
}
fn column() -> Div {
    div().flex().flex_col()
}

fn button_base(id: &'static str, name: &'static str) -> Stateful<Div> {
    row()
        .id(id)
        .justify_center()
        .gap(px(6.))
        .h(px(36.))
        .px(px(9.))
        .rounded(px(8.))
        .typeset(Type::Button)
        .cursor_pointer()
        .role(Role::Button)
        .aria_label(name)
        .tab_index(0)
        .border_2()
        .border_color(transparent_black())
}

fn button(id: &'static str, name: &'static str, t: &Theme) -> Stateful<Div> {
    button_base(id, name)
        .focus_visible(|s| s.border_color(rgb(t.accent)))
        .hover(|s| s.bg(rgb(t.text).opacity(0.09)))
        .active(|s| s.bg(rgb(t.text).opacity(0.15)))
}

fn primary(id: &'static str, label: &'static str, t: &Theme) -> Stateful<Div> {
    button_base(id, label)
        .bg(rgb(t.accent))
        .text_color(rgb(t.on_accent))
        .hover(|s| s.bg(rgb(t.accent).blend(rgb(t.on_accent).opacity(0.09))))
        .active(|s| s.bg(rgb(t.accent).blend(rgb(t.on_accent).opacity(0.15))))
        .focus_visible(|s| s.border_color(rgb(t.on_accent)))
}

fn help(text: impl Into<SharedString>, t: &Theme) -> Div {
    div()
        .typeset(Type::Help)
        .text_color(rgb(t.muted))
        .child(text.into())
}

fn input(entity: &Entity<Input>, search: bool, t: &Theme, w: &Window, cx: &App) -> Div {
    let focused = entity.read(cx).focus.is_focused(w);
    row()
        .gap(px(8.))
        .min_w_0()
        .h(px(36.))
        .px(px(10.))
        .bg(rgb(t.raised))
        .rounded(px(8.))
        .border_1()
        .border_color(rgb(if focused { t.accent } else { t.edge }))
        .when(search, |d| d.flex_1().child(icon("search", t.muted, 16.)))
        .child(div().flex_1().min_w_0().h(px(20.)).child(entity.clone()))
}

impl Render for Resync {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.store.read(cx).theme();
        let width = (w.viewport_size().width * 0.4).clamp(px(354.), px(460.));
        let body = if self.cues.is_empty() {
            column()
                .flex_1()
                .items_center()
                .justify_center()
                .gap(px(10.))
                .child(icon("subtitles", t.accent, 32.))
                .child(div().typeset(Type::WindowTitle).child("No subtitle cues"))
                .child(help(
                    "Load a subtitle file or select a supported track in the player.",
                    t,
                ))
        } else {
            row()
                .items_stretch()
                .flex_1()
                .min_h_0()
                .child(self.list(t, w, cx))
                .child(
                    column()
                        .w(width)
                        .flex_none()
                        .min_h_0()
                        .border_l_1()
                        .border_color(rgb(t.edge))
                        .child(
                            column()
                                .id("cue-inspector")
                                .track_scroll(&self.detail)
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .when_some(self.selected, |d, i| {
                                    d.child(self.detail(i, t, w, cx).flex_none())
                                })
                                .when(self.selected.is_none(), |d| {
                                    d.items_center()
                                        .justify_center()
                                        .child(help("Select a cue to edit.", t))
                                }),
                        ),
                )
        };
        column()
            .id("subtitle-resync")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .size_full()
            .overflow_hidden()
            .typeset(Type::Label)
            .bg(rgb(t.panel))
            .text_color(rgb(t.text))
            .child(self.header(t, cx))
            .when_some(self.error, |d, message| {
                d.child(
                    row()
                        .flex_none()
                        .px(px(16.))
                        .py(px(8.))
                        .gap(px(8.))
                        .bg(rgb(t.raised))
                        .child(icon("warning", t.accent, 16.))
                        .child(div().flex_1().child(message))
                        .child(button("dismiss", "Dismiss", t).child("Dismiss").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.error = None;
                                cx.notify();
                            }),
                        )),
                )
            })
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, SHORTCUTS, parse_time, timestamp};

    #[test]
    fn native_actions_keep_the_six_function_keys_and_input_limits() {
        assert_eq!(SHORTCUTS.map(|action| action as i32), [1, 2, 3, 4, 5, 6]);
        assert_eq!(Action::Start.validated("-00:01.5").unwrap(), "-1500");
        assert_eq!(Action::End.validated("99:59:59.999").unwrap(), "359999999");
        assert!(Action::End.validated("100:00:00.000").is_err());
        assert!(Action::Layer.validated("1.5").is_err());
        assert!(Action::Style.validated("  ").is_err());
        assert_eq!(Action::Text.validated(r"one\Ntwo").unwrap(), r"one\Ntwo");
        assert!(Action::Delete.confirm() && Action::ResetAll.confirm());
    }

    #[test]
    fn cue_times_round_trip_and_reject_overflow() {
        for n in [i32::MIN, -1250, -1, 0, 42, 3_600_000, i32::MAX] {
            assert_eq!(parse_time(&timestamp(n.into())), Some(n));
        }
        assert_eq!(parse_time("01:02,34"), Some(62_340));
        for invalid in [
            "",
            "12",
            "1:60",
            "60:00.00",
            "00:00.",
            "1:02.0000",
            "00:00:0a",
            "596:31:23.648",
        ] {
            assert_eq!(parse_time(invalid), None);
        }
    }
}
