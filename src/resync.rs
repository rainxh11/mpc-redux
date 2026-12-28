//! Modeless subtitle timing editor. The native subtitle engine owns the
//! anchors and interpolated times. Edits always carry the displayed revision.
use super::{Backend, Input, Store, Theme, panels::icon};
use crate::backend::{Cue, CueSession};
use gpui::{prelude::*, *};
use mpc_typography::{Type, Typeset};
use std::{collections::BTreeSet, rc::Rc, time::Duration};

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
    let mut initial = size(px(1000.), px(680.));
    if let Some(display) = player.display(cx) {
        let area = display.visible_bounds().size;
        initial.width = initial.width.min((area.width - px(32.)).max(px(720.)));
        initial.height = initial.height.min((area.height - px(32.)).max(px(440.)));
    }
    let options = WindowOptions {
        display_id: owner.display_id,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            owner.display_id,
            initial,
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
    mpc_preferences::open_dialog(cx, options, move |window, cx| {
        owner.attach(window, cx);
        cx.new(|cx| Resync::new(store, engine, window, cx))
    })
    .detach_and_log_err(cx);
}

use crate::timecode::{parse_time, timestamp};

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
    LayerDown,
    LayerUp,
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
            Self::EndNow => "Set end to player time",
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
            Self::LayerDown => "Decrease layer by one",
            Self::LayerUp => "Increase layer by one",
        }
    }

    fn selection_label(self, count: usize) -> &'static str {
        match (self, count) {
            (Self::EndNow, 1) => "Set end to player time and advance",
            (Self::Duplicate, 2..) => "Duplicate cues",
            (Self::Delete, 2..) => "Delete cues",
            _ => self.label(),
        }
    }

    fn allowed(self, count: usize, bitmap: bool) -> bool {
        if count == 0 || (count > 1 && matches!(self, Self::Start | Self::End | Self::Text)) {
            return false;
        }
        !bitmap
            || SHORTCUTS.contains(&self)
            || matches!(
                self,
                Self::Start | Self::Separate | Self::Delete | Self::ResetAll
            )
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

    fn choices(self, cues: &[Cue], styles: impl FnOnce() -> Vec<String>) -> Vec<String> {
        match self {
            // Include named styles even when no cue uses them yet.
            Self::Style => {
                let mut names = styles();
                names.sort_unstable();
                names.dedup();
                names
            }
            Self::Actor | Self::Effect => cues
                .iter()
                .map(|cue| {
                    if self == Self::Actor {
                        &cue.actor
                    } else {
                        &cue.effect
                    }
                })
                .filter(|s| !s.trim().is_empty())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .cloned()
                .collect(),
            _ => Vec::new(),
        }
    }
}

fn adjacent_choice(choices: &[String], draft: &str, down: bool) -> Option<usize> {
    let last = choices.len().checked_sub(1)?;
    Some(
        match (choices.binary_search_by(|s| s.as_str().cmp(draft)), down) {
            (Ok(i), true) => (i + 1).min(last),
            (Err(i), true) => i.min(last),
            (Ok(i) | Err(i), false) => i.saturating_sub(1),
        },
    )
}

#[derive(Default)]
struct Selection {
    // Only the cursor and range anchor use filtered row numbers. Native edits
    // take sorted, unique indices into the displayed subtitle revision.
    visible: Vec<usize>,
    indices: BTreeSet<usize>,
    cursor: usize,
    anchor: usize,
}

impl Selection {
    fn primary(&self) -> Option<usize> {
        self.visible
            .get(self.cursor)
            .filter(|i| self.indices.contains(i))
            .or_else(|| self.indices.first())
            .copied()
    }

    fn choose(&mut self, row: usize, toggle: bool, range: bool) {
        let Some(&index) = self.visible.get(row) else {
            return;
        };
        self.cursor = row;
        if !toggle {
            self.indices.clear();
        }
        if range {
            self.indices
                .extend(&self.visible[self.anchor.min(row)..=self.anchor.max(row)]);
        } else {
            self.anchor = row;
            if !self.indices.insert(index) {
                self.indices.remove(&index);
            }
        }
    }

    fn all(&mut self) {
        self.indices = self.visible.iter().copied().collect();
    }

    fn navigate(&mut self, key: &str, ctrl: bool, shift: bool) {
        let Some(last) = self.visible.len().checked_sub(1) else {
            return;
        };
        let row = match key {
            "up" => self.cursor.saturating_sub(1),
            "down" => self.cursor + 1,
            "pageup" => self.cursor.saturating_sub(8),
            "pagedown" => self.cursor + 8,
            "home" => 0,
            "end" => last,
            _ => return,
        }
        .min(last);
        if ctrl && !shift {
            self.cursor = row;
        } else {
            self.choose(row, ctrl, shift);
        }
    }

    fn reset(&mut self, visible: Vec<usize>, preferred: Option<usize>) {
        let row = preferred
            .and_then(|i| visible.binary_search(&i).ok())
            .unwrap_or(0);
        *self = Self {
            visible,
            ..Default::default()
        };
        self.choose(row, false, false);
    }

    fn targets(&self, action: Action, bitmap: bool) -> Vec<usize> {
        if !action.allowed(self.indices.len(), bitmap) {
            return vec![];
        }
        if action == Action::ResetAll {
            return self.primary().into_iter().collect();
        }
        self.indices.iter().copied().collect()
    }

    fn after_edit(&mut self, action: Action, visible: Vec<usize>) {
        let Some(&first) = self.indices.first() else {
            return self.reset(visible, None);
        };
        match action {
            Action::Delete => {
                // The first survivor slides into the first removed slot.
                let row = visible
                    .partition_point(|&i| i < first)
                    .min(visible.len().saturating_sub(1));
                let next = visible.get(row).copied();
                self.reset(visible, next);
            }
            Action::Duplicate => {
                // Each earlier insertion shifts the next copy by one.
                let copies: BTreeSet<_> = self
                    .indices
                    .iter()
                    .enumerate()
                    .map(|(offset, &i)| i + offset + 1)
                    .filter(|i| visible.binary_search(i).is_ok())
                    .collect();
                self.reset(visible, copies.first().copied());
                self.indices = copies;
            }
            Action::EndNow if self.indices.len() == 1 => {
                let next = visible
                    .get(visible.partition_point(|&i| i <= first))
                    .copied();
                self.reset(visible, next.or(Some(first)));
            }
            _ if self.visible != visible => self.reset(visible, self.primary()),
            _ => {}
        }
    }

    fn shared_value(&self, field: Action, cues: &[Cue]) -> Option<String> {
        let cue = &cues[self.primary()?];
        self.indices
            .iter()
            .all(|&i| match field {
                Action::Layer => cues[i].layer == cue.layer,
                Action::Style => cues[i].style == cue.style,
                Action::Actor => cues[i].actor == cue.actor,
                Action::Effect => cues[i].effect == cue.effect,
                _ => self.indices.len() == 1,
            })
            .then(|| field.value(cue))
    }
}

fn matching(cues: &[Cue], query: &str) -> Vec<usize> {
    cues.iter()
        .enumerate()
        .filter_map(|(i, cue)| {
            (query.is_empty()
                || [&cue.text, &cue.style, &cue.actor, &cue.effect]
                    .iter()
                    .any(|s| s.to_lowercase().contains(query)))
            .then_some(i)
        })
        .collect()
}

struct Resync {
    store: Entity<Store>,
    _session: CueSession,
    engine: Rc<Backend>,
    revision: u64,
    font_revision: u64,
    cues: Vec<Cue>,
    selection: Selection,
    filter: String,
    scroll: UniformListScrollHandle,
    detail: ScrollHandle,
    focus: FocusHandle,
    query: Entity<Input>,
    value: Entity<Input>,
    editing: Option<Action>,
    choices: Vec<String>,
    choice_scroll: UniformListScrollHandle,
    error: Option<SharedString>,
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
        cx.observe(&query, |this, query, cx| {
            let filter = query.read(cx).content.trim().to_lowercase();
            if filter != this.filter {
                this.filter = filter;
                this.reset_selection(this.selection.primary());
                cx.notify();
            }
        })
        .detach();
        cx.observe(&value, |this, _, cx| {
            if !this.choices.is_empty() {
                cx.notify();
            }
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
            font_revision: 0,
            cues,
            selection: Selection::default(),
            filter: String::new(),
            scroll: UniformListScrollHandle::new(),
            detail: ScrollHandle::new(),
            focus,
            query,
            value,
            editing: None,
            choices: Vec::new(),
            choice_scroll: UniformListScrollHandle::new(),
            error: None,
            position: state.pos,
            playing: state.play == 2,
        };
        this.reset_selection(this.nearest());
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
        } else if self.engine.refresh_cue_fonts(
            self.revision,
            &mut self.font_revision,
            &mut self.cues,
        ) {
            cx.notify();
        }
    }

    fn reload(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        (self.revision, self.cues) = self.engine.cues();
        self.reset_selection(self.nearest());
        if self.editing.take().is_some() {
            self.choices.clear();
            self.error = Some("The track changed. The pending edit was not applied.".into());
            w.focus(&self.focus, cx);
        }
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

    fn reset_selection(&mut self, preferred: Option<usize>) {
        self.selection
            .reset(matching(&self.cues, &self.filter), preferred);
        self.reveal();
    }

    fn reveal(&mut self) {
        if !self.selection.visible.is_empty() {
            self.scroll
                .scroll_to_item(self.selection.cursor, ScrollStrategy::Nearest);
        }
        self.detail.set_offset(Point::default());
        self.error = None;
    }

    fn select(
        &mut self,
        row: usize,
        toggle: bool,
        range: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editing.is_some() {
            return;
        }
        self.selection.choose(row, toggle, range);
        self.reveal();
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn select_all(&mut self, all: bool, w: &mut Window, cx: &mut Context<Self>) {
        if all {
            self.selection.all();
        } else {
            self.selection.indices.clear();
        }
        self.reveal();
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn at_playhead(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.filter.clear();
        self.query.update(cx, |i, cx| i.reset(String::new(), cx));
        self.position = self.engine.state().pos;
        self.reset_selection(self.nearest());
        if let Some(i) = self.selection.primary() {
            self.scroll.scroll_to_item_strict(i, ScrollStrategy::Center);
        }
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn apply(&mut self, action: Action, value: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.selection.primary() else {
            return;
        };
        let indices = self.selection.targets(action, self.cues[i].bitmap);
        if indices.is_empty() {
            return;
        }
        if !self
            .engine
            .cue_edit(self.revision, &indices, action as i32, value)
        {
            if self.engine.cue_revision() != self.revision {
                self.reload(w, cx);
            } else {
                self.error =
                    Some("Could not apply the change. Check the selection and try again.".into());
            }
            cx.notify();
            return;
        }
        (self.revision, self.cues) = self.engine.cues();
        self.selection
            .after_edit(action, matching(&self.cues, &self.filter));
        self.reveal();
        self.cancel(w, cx);
    }

    fn start(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.selection.primary() else {
            return;
        };
        if !action.allowed(self.selection.indices.len(), self.cues[i].bitmap) {
            return;
        }
        if self.engine.cue_revision() != self.revision {
            self.reload(w, cx);
            return;
        }
        let value = self.selection.shared_value(action, &self.cues);
        self.choices = action.choices(&self.cues, || self.engine.cue_styles(self.revision));
        self.choice_scroll = UniformListScrollHandle::new();
        if let Some(name) = &value
            && let Ok(index) = self.choices.binary_search(name)
        {
            self.choice_scroll
                .scroll_to_item(index, ScrollStrategy::Nearest);
        }
        self.editing = Some(action);
        self.error = None;
        self.detail.set_offset(Point::default());
        self.value.update(cx, |input, cx| {
            input.set_placeholder(
                if value.is_some() {
                    action.label()
                } else {
                    "Mixed values"
                },
                cx,
            );
            input.reset(value.unwrap_or_default(), cx);
        });
        if action.confirm() {
            w.focus(&self.focus, cx);
        } else {
            w.focus(&self.value.read(cx).focus.clone(), cx);
        }
        cx.notify();
    }

    fn choose_value(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.choices.get(index) else {
            return;
        };
        // Keep the choice in the draft until the user explicitly applies it.
        self.value
            .update(cx, |input, cx| input.reset(name.clone(), cx));
        self.choice_scroll
            .scroll_to_item(index, ScrollStrategy::Nearest);
        self.error = None;
        w.focus(&self.value.read(cx).focus.clone(), cx);
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = self.editing else {
            return;
        };
        match action.validated(&self.value.read(cx).content) {
            Ok(value) => self.apply(action, &value, window, cx),
            Err(message) => {
                self.error = Some(message.into());
                cx.notify();
            }
        }
    }

    fn cancel(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.editing = None;
        self.choices.clear();
        self.error = None;
        self.detail.set_offset(Point::default());
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn seek(&self) {
        if let Some(index) = self.selection.primary() {
            self.engine.seek(self.cues[index].preview_start.into());
        }
    }

    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.key.as_str();
        let ctrl = e.keystroke.modifiers.control;
        let shift = e.keystroke.modifiers.shift;
        let searching = self.query.read(cx).focus.is_focused(w);
        match key {
            "escape" if self.editing.is_some() => self.cancel(w, cx),
            "escape" => w.remove_window(),
            "6" if ctrl => w.remove_window(),
            "tab" if shift => w.focus_prev(cx),
            "tab" => w.focus_next(cx),
            "enter" if self.editing.is_some() && self.value.read(cx).focus.is_focused(w) => {
                self.submit(w, cx)
            }
            "up" | "down"
                if self.editing.is_some()
                    && self.value.read(cx).focus.is_focused(w)
                    && e.keystroke.modifiers == Modifiers::default() =>
            {
                let Some(index) =
                    adjacent_choice(&self.choices, &self.value.read(cx).content, key == "down")
                else {
                    return;
                };
                self.choose_value(index, w, cx);
            }
            _ if self.editing.is_some() => return,
            "f" if ctrl => w.focus(&self.query.read(cx).focus.clone(), cx),
            "s" if ctrl && !self.cues.is_empty() && !e.is_held => self.engine.command(SAVE_COPY),
            "enter" | "down" if searching => self.select(0, false, false, w, cx),
            _ if searching => return,
            "a" if ctrl && !e.is_held => self.select_all(true, w, cx),
            "space" if ctrl && !e.is_held => self.select(self.selection.cursor, true, false, w, cx),
            "up" | "down" | "pageup" | "pagedown" | "home" | "end" => {
                self.selection.navigate(key, ctrl, shift);
                self.reveal();
                w.focus(&self.focus, cx);
                cx.notify();
            }
            "space" if self.focus.is_focused(w) && !e.is_held => self.engine.command(PLAY_PAUSE),
            "enter" if self.focus.is_focused(w) => self.seek(),
            "delete" if !e.is_held => self.start(Action::Delete, w, cx),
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
            self.selection.visible.len(),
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
                        d.child(help("Apply or cancel to change the selection.", t))
                    }),
            )
            .when(self.selection.visible.is_empty(), |d| {
                d.child(
                    row()
                        .justify_center()
                        .flex_1()
                        .child(help("No matching cues.", t)),
                )
            })
            .when(!self.selection.visible.is_empty(), |d| d.child(items))
            .when(
                self.editing.is_none() && !self.selection.visible.is_empty(),
                |d| {
                    d.child(
                        help(
                            "Ctrl+click to toggle · Shift+click for a range · Double-click to seek",
                            t,
                        )
                        .flex_none()
                        .px(px(14.))
                        .py(px(5.)),
                    )
                },
            )
            .child(
                row()
                    .flex_none()
                    .justify_between()
                    .h(px(38.))
                    .px(px(14.))
                    .border_t_1()
                    .border_color(rgb(t.edge))
                    .child(help(
                        format!(
                            "{} selected · {} of {} cues",
                            self.selection.indices.len(),
                            self.selection.visible.len(),
                            self.cues.len()
                        ),
                        t,
                    ))
                    .when(
                        self.editing.is_none() && !self.selection.visible.is_empty(),
                        |d| {
                            d.child(
                                row()
                                    .child(
                                        button("all", "Select all visible cues", t)
                                            .child("Select all")
                                            .on_click(cx.listener(|this, _, w, cx| {
                                                this.select_all(true, w, cx)
                                            })),
                                    )
                                    .child(
                                        button("clear", "Clear selection", t)
                                            .child("Clear")
                                            .on_click(cx.listener(|this, _, w, cx| {
                                                this.select_all(false, w, cx)
                                            })),
                                    ),
                            )
                        },
                    ),
            )
    }

    fn cue_row(&self, row_number: usize, t: &Theme, cx: &Context<Self>) -> Div {
        let i = self.selection.visible[row_number];
        let cue = &self.cues[i];
        let selected = self.selection.indices.contains(&i);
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
            .border_1()
            .border_color(
                rgb(t.accent).opacity(if row_number == self.selection.cursor {
                    0.75
                } else {
                    0.
                }),
            )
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
                    if revision == this.revision
                        && this.selection.visible.get(row_number) == Some(&i)
                    {
                        let mods = e.modifiers();
                        this.select(row_number, mods.control, mods.shift, w, cx);
                        if e.click_count() == 2 && !mods.control && !mods.shift {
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

    fn edit_field(&self, field: Action, t: &Theme, cx: &Context<Self>) -> Div {
        let name = field.label();
        let value = match self.selection.shared_value(field, &self.cues) {
            Some(value) if value.is_empty() => "Add…".to_owned(),
            Some(value) => display_text(&value),
            None => "Mixed values".to_owned(),
        };
        let edit = button(name, name, t)
            .justify_between()
            .flex_1()
            .min_w_0()
            .child(help(name, t))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_right()
                    .child(value),
            )
            .child(icon("chevron-right", t.muted, 14.))
            .on_click(cx.listener(move |this, _, w, cx| this.start(field, w, cx)));
        row()
            .gap(px(4.))
            .child(edit)
            .when(field == Action::Layer, |d| {
                d.children(
                    [(Action::LayerDown, "−1"), (Action::LayerUp, "+1")]
                        .into_iter()
                        .map(|(action, label)| {
                            button(action.label(), action.label(), t)
                                .bg(rgb(t.raised))
                                .child(label)
                                .on_click(
                                    cx.listener(move |this, _, w, cx| {
                                        this.apply(action, "", w, cx)
                                    }),
                                )
                        }),
                )
            })
    }

    fn style_info(&self, i: usize, t: &Theme, cx: &Context<Self>) -> Div {
        let cue = &self.cues[i];
        let revision = self.revision;
        let encoding = super::track_styles::CHARSETS
            .iter()
            .find(|(n, _)| *n == cue.charset)
            .map(|(_, label)| format!("{label} ({})", cue.charset))
            .unwrap_or_else(|| format!("Charset {}", cue.charset));
        row()
            .pl(px(10.))
            .gap(px(6.))
            .child(help(cue.font.clone(), t).min_w_0().flex_1().truncate())
            .child(help(encoding, t))
            .child(
                button("edit-style", "Edit style", t)
                    .bg(rgb(t.raised))
                    .child("Edit style")
                    .on_click(cx.listener(move |this, _, w, cx| {
                        if this.revision != revision
                            || this.selection.primary() != Some(i)
                            || this.selection.indices.len() != 1
                            || this.editing.is_some()
                        {
                            return;
                        }
                        if this.engine.cue_revision() != revision {
                            this.reload(w, cx);
                            return;
                        }
                        this.error = super::track_styles::open_named(
                            this.store.clone(),
                            w,
                            cx,
                            &this.cues[i].style,
                        )
                        .err()
                        .map(|e| e.to_string().into());
                        cx.notify();
                    })),
            )
    }

    fn timing(&self, cue: &Cue, end: bool, t: &Theme, cx: &Context<Self>) -> Div {
        let count = self.selection.indices.len();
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
                button(action.label(), action.selection_label(count), t)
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
                    .when(count == 1, |d| {
                        d.child(help(status, t)).child(
                            button(field.label(), field.label(), t)
                                .bg(rgb(t.base))
                                .child(div().typeset(Type::ChapterTime).child(field.value(cue)))
                                .child(icon("type", t.muted, 14.))
                                .on_click(
                                    cx.listener(move |this, _, w, cx| this.start(field, w, cx)),
                                ),
                        )
                    }),
            )
            .child(row().gap(px(6.)).children(actions))
    }

    fn choice_row(&self, index: usize, t: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let name = &self.choices[index];
        let selected = *name == self.value.read(cx).content;
        let revision = self.revision;
        let action = self.editing;
        row()
            .id(("metadata-choice", index))
            .h(px(36.))
            .px(px(10.))
            .rounded(px(8.))
            .cursor_pointer()
            .role(Role::Button)
            .aria_label(name.clone())
            .aria_selected(selected)
            .hover(|s| s.bg(rgb(t.text).opacity(0.09)))
            .when(selected, |d| {
                d.bg(rgb(t.accent).opacity(0.16)).text_color(rgb(t.accent))
            })
            .child(div().flex_1().min_w_0().truncate().child(name.clone()))
            .on_click(cx.listener(move |this, _, w, cx| {
                if this.revision == revision && this.editing == action {
                    this.choose_value(index, w, cx);
                }
            }))
    }

    fn editor(&self, action: Action, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        let count = self.selection.indices.len();
        let label = action.selection_label(count);
        let apply = if action.confirm() { label } else { "Apply" };
        let hint = match action {
            Action::Start | Action::End => {
                "Enter a time such as 00:01:42.500. Negative times are allowed."
            }
            Action::Delete => "Remove this cue from the current track?",
            Action::ResetAll => "Discard the timing changes for every cue in this track?",
            Action::Text => r"Use \N for a line break.",
            Action::Actor | Action::Effect if count > 1 => {
                "Leave blank to clear this field on every selected cue."
            }
            _ if count > 1 => "This value will replace the field on every selected cue.",
            Action::Layer => "Higher layers appear above lower ones.",
            _ => "Press Enter to apply the change.",
        };
        column()
            .gap(px(12.))
            .flex_none()
            .child(div().typeset(Type::GroupHeading).child(label))
            .when(!action.confirm(), |d| {
                d.child(input(&self.value, false, t, w, cx))
            })
            .child(if action == Action::Delete && count > 1 {
                help(
                    format!("Remove all {count} selected cues from the current track?"),
                    t,
                )
            } else {
                help(hint, t)
            })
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
                        primary("apply-edit", apply, t)
                            .child(apply)
                            .on_click(cx.listener(|this, _, w, cx| this.submit(w, cx))),
                    ),
            )
            .when(!self.choices.is_empty(), |d| {
                d.child(help(
                    "Type a value or choose from this track with ↑ and ↓.",
                    t,
                ))
                .child(
                    uniform_list(
                        "metadata-choices",
                        self.choices.len(),
                        cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                            let t = this.store.read(cx).theme();
                            range.map(|i| this.choice_row(i, t, cx)).collect()
                        }),
                    )
                    .track_scroll(&self.choice_scroll)
                    .h(px((36 * self.choices.len().min(5)) as f32))
                    .bg(rgb(t.base)),
                )
            })
    }

    fn detail(&self, i: usize, t: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let count = self.selection.indices.len();
        let bulk = count > 1;
        let cue = &self.cues[i];
        let separated = !bulk && cue.flags & SEPARATOR != 0;
        let mut detail = column()
            .gap(px(14.))
            .p(px(16.))
            .child(
                row()
                    .justify_between()
                    .child(div().typeset(Type::WindowTitle).child(if bulk {
                        format!("{count} cues selected")
                    } else {
                        format!("Cue {}", i + 1)
                    }))
                    .child(
                        button("seek", "Seek to preview start", t)
                            .child(icon("timeline", t.accent, 16.))
                            .child("Seek")
                            .on_click(cx.listener(|this, _, _, _| this.seek())),
                    ),
            )
            .when(!bulk, |d| {
                d.child(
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
                )
            });
        if let Some(action) = self.editing {
            return detail.child(self.editor(action, t, window, cx));
        }
        let separator = button("separator", Action::Separate.label(), t)
            .aria_selected(separated)
            .when(separated, |d| {
                d.text_color(rgb(t.accent)).bg(rgb(t.accent).opacity(0.16))
            })
            .child(if bulk {
                "Toggle separators"
            } else if separated {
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
            .child(help(if bulk {
                "Set now uses the same player time for all selected cues. Original pins each cue to its own original time."
            } else {
                "Select a time to edit it. Original pins the unshifted time. Reset releases the anchor."
            }, t))
            .child(column().gap(px(4.)).flex_none()
                .child(row().gap(px(6.)).child(separator).child(reset))
                .child(help(if bulk { "Toggle flips each selected separator. Reset all timings affects the entire track." } else { "A separator starts a new timing group at this cue." }, t)));
        if cue.bitmap {
            detail = detail.child(help(
                "Bitmap cues allow direct start edits. Use F2, F4 or F6 for end timing.",
                t,
            ));
        } else {
            detail = detail.child(
                column()
                    .flex_none()
                    .border_t_1()
                    .border_color(rgb(t.edge))
                    .pt(px(8.))
                    .when(!bulk, |d| d.child(self.edit_field(Action::Text, t, cx)))
                    .child(self.edit_field(Action::Style, t, cx))
                    .when(!bulk, |d| d.child(self.style_info(i, t, cx)))
                    .children(
                        [Action::Layer, Action::Actor, Action::Effect]
                            .into_iter()
                            .map(|field| self.edit_field(field, t, cx)),
                    ),
            );
        }
        detail.child(
            row()
                .flex_none()
                .gap(px(6.))
                .when(!cue.bitmap, |d| {
                    d.child(
                        button("duplicate", Action::Duplicate.selection_label(count), t)
                            .child(icon("plus", t.accent, 16.))
                            .child(Action::Duplicate.selection_label(count))
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.apply(Action::Duplicate, "", w, cx)
                            })),
                    )
                })
                .child(
                    button("delete", Action::Delete.selection_label(count), t)
                        .child(Action::Delete.selection_label(count))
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
                                .when_some(self.selection.primary(), |d, i| {
                                    d.child(self.detail(i, t, w, cx).flex_none())
                                })
                                .when(self.selection.indices.is_empty(), |d| {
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
            .when_some(self.error.clone(), |d, message| {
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
    use super::{Action, Cue, SHORTCUTS, Selection, adjacent_choice, matching};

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
        assert_eq!([Action::LayerDown as i32, Action::LayerUp as i32], [18, 19]);
    }

    #[test]
    fn ranges_and_toggles_follow_visible_rows_and_send_sorted_unique_indices() {
        let mut s = Selection::default();
        s.reset(vec![1, 3, 8, 9, 13], Some(9));
        s.choose(0, true, false);
        assert_eq!(s.targets(Action::Delete, false), [1, 9]);
        s.choose(2, true, true);
        assert_eq!(s.targets(Action::Separate, false), [1, 3, 8, 9]);
        s.choose(1, false, true);
        assert_eq!(s.targets(Action::Style, false), [1, 3]);
        s.navigate("end", false, false);
        s.navigate("up", false, true);
        s.navigate("up", false, true);
        assert_eq!(s.targets(Action::StartNow, false), [8, 9, 13]);
        s.navigate("down", false, true);
        assert_eq!(s.targets(Action::StartNow, false), [9, 13]);
        s.navigate("pageup", true, false);
        assert_eq!(s.cursor, 0);
        assert_eq!(s.targets(Action::StartNow, false), [9, 13]);
        s.choose(s.cursor, true, false);
        assert_eq!(s.targets(Action::StartNow, false), [1, 9, 13]);
        s.choose(0, false, false);
        s.choose(0, true, false);
        assert_eq!(s.primary(), None);
        assert!(s.targets(Action::Delete, false).is_empty());
    }

    #[test]
    fn select_all_drops_stale_indices_on_filter_and_revision_changes() {
        let mut s = Selection::default();
        s.reset(vec![0, 1, 2, 3, 4], Some(4));
        s.all();
        s.reset(vec![1, 3], s.primary());
        assert_eq!(s.targets(Action::Actor, false), [1]);
        s.all();
        assert_eq!(s.targets(Action::Actor, false), [1, 3]);
        s.after_edit(Action::Actor, vec![3]);
        assert_eq!(s.targets(Action::Actor, false), [3]);
        s.reset(vec![0, 1, 2, 3, 4], s.primary());
        assert_eq!(s.targets(Action::Actor, false), [3]);
        s.all();
        s.reset(vec![0, 1, 2, 3, 4], Some(2));
        assert_eq!(s.targets(Action::Actor, false), [2]);
        s.reset(vec![], None);
        s.navigate("end", false, true);
        s.all();
        assert_eq!(s.primary(), None);
    }

    #[test]
    fn only_single_f6_advances_to_the_next_visible_cue() {
        let mut s = Selection::default();
        s.reset(vec![1, 5, 7], Some(5));
        for action in SHORTCUTS {
            s.after_edit(action, s.visible.clone());
            assert_eq!(
                s.primary(),
                Some(if action == Action::EndNow { 7 } else { 5 })
            );
        }
        s.after_edit(Action::EndNow, s.visible.clone());
        assert_eq!(s.primary(), Some(7));
        s.choose(0, true, false);
        for action in SHORTCUTS {
            assert_eq!(s.targets(action, true), [1, 7]);
            s.after_edit(action, s.visible.clone());
            assert_eq!(s.targets(action, false), [1, 7]);
            assert_eq!(s.cursor, 0);
        }
    }

    #[test]
    fn structural_edits_select_copies_then_the_next_visible_survivor() {
        let mut s = Selection::default();
        s.reset(vec![0, 2, 3, 6, 8], Some(2));
        s.choose(2, true, false);
        s.choose(4, true, false);
        s.after_edit(Action::Duplicate, vec![0, 2, 3, 4, 5, 8, 10, 11]);
        assert_eq!(s.targets(Action::Delete, false), [3, 5, 11]);
        assert_eq!(s.primary(), Some(3));
        s.after_edit(Action::Delete, vec![0, 2, 3, 6, 8]);
        assert_eq!(s.targets(Action::Delete, false), [3]);
        s.navigate("end", false, false);
        s.after_edit(Action::Delete, vec![0, 2, 3, 6]);
        assert_eq!(s.primary(), Some(6));
        s.all();
        s.after_edit(Action::Delete, vec![]);
        assert_eq!(s.primary(), None);
    }

    #[test]
    fn batch_respects_single_cue_and_bitmap_limits_and_reset_is_track_wide() {
        let mut s = Selection::default();
        s.reset(vec![2, 5], Some(5));
        assert_eq!(s.targets(Action::Start, true), [5]);
        assert!(s.targets(Action::End, true).is_empty());
        s.all();
        assert_eq!(s.targets(Action::ResetAll, false), [5]);
        for field in [Action::Start, Action::End, Action::Text] {
            assert!(s.targets(field, false).is_empty());
        }
        for field in [
            Action::Duplicate,
            Action::LayerDown,
            Action::LayerUp,
            Action::Style,
            Action::Actor,
            Action::Effect,
            Action::Layer,
        ] {
            assert_eq!(s.targets(field, false), [2, 5]);
            assert!(s.targets(field, true).is_empty());
        }
        assert_eq!(s.targets(Action::Separate, true), [2, 5]);
        assert_eq!(s.targets(Action::Delete, true), [2, 5]);
    }

    fn text_cue() -> Cue {
        Cue {
            start: 0,
            end: 1000,
            preview_start: 0,
            preview_end: 1000,
            flags: 0,
            layer: 1,
            bitmap: false,
            text: String::new(),
            style: "Default".into(),
            font: "Arial".into(),
            charset: 1,
            actor: String::new(),
            effect: String::new(),
        }
    }

    #[test]
    fn choices_include_unused_styles_and_distinct_values_from_hidden_cues() {
        let mut cues = vec![text_cue(); 4];
        cues[0].text = "visible".into();
        cues[0].actor = "Narrator".into();
        cues[1].actor = "Alice".into();
        cues[1].effect = "Scroll up".into();
        cues[2].actor = "Narrator".into();
        cues[2].effect = "Banner".into();
        cues[3].effect = "Scroll up".into();
        assert_eq!(matching(&cues, "visible"), [0]);
        assert_eq!(
            Action::Actor.choices(&cues, || unreachable!()),
            ["Alice", "Narrator"]
        );
        assert_eq!(
            Action::Effect.choices(&cues, || unreachable!()),
            ["Banner", "Scroll up"]
        );
        assert_eq!(
            Action::Style.choices(&cues, || vec!["Unused".into(), "Default".into()]),
            ["Default", "Unused"]
        );
        assert!(Action::Text.choices(&cues, || unreachable!()).is_empty());
        assert_eq!(Action::Style.validated(" New style ").unwrap(), "New style");
        assert_eq!(Action::Actor.validated("").unwrap(), "");
    }

    #[test]
    fn keyboard_choices_support_mixed_values_and_free_entry() {
        let choices = ["Alice".into(), "Brian".into(), "Narrator".into()];
        assert_eq!(adjacent_choice(&[], "", true), None);
        assert_eq!(adjacent_choice(&choices, "", true), Some(0));
        assert_eq!(adjacent_choice(&choices, "Alice", false), Some(0));
        assert_eq!(adjacent_choice(&choices, "Alice", true), Some(1));
        assert_eq!(adjacent_choice(&choices, "David", false), Some(1));
        assert_eq!(adjacent_choice(&choices, "David", true), Some(2));
        assert_eq!(adjacent_choice(&choices, "Narrator", true), Some(2));
    }

    #[test]
    fn filtered_metadata_shows_shared_values_and_distinguishes_mixed_from_empty() {
        let mut cues = vec![text_cue(); 3];
        cues[0].actor = "Narrator".into();
        cues[1].style = "Aside".into();
        cues[2].text = "NARRATOR".into();
        cues[2].layer = 2;
        let mut s = Selection::default();
        s.reset(matching(&cues, "narrator"), None);
        s.all();
        assert_eq!(s.targets(Action::Style, false), [0, 2]);
        assert_eq!(
            s.shared_value(Action::Style, &cues).as_deref(),
            Some("Default")
        );
        assert_eq!(s.shared_value(Action::Effect, &cues).as_deref(), Some(""));
        assert_eq!(s.shared_value(Action::Layer, &cues), None);
        assert_eq!(s.shared_value(Action::Actor, &cues), None);
    }
}
