//! Per-track subtitle styles. GPUI owns the form, not the rendering settings.
//! The session previews through MPC-BE and rolls back to the last Apply on drop.
use super::{Input, Store, Theme, panels::icon};
use gpui::{prelude::*, *};
use mpc_preferences::{Wheel, switch_row};
use mpc_typography::{Type, Typeset};
use std::{cell::Cell, ffi::c_void, rc::Rc, time::Duration};

#[derive(Clone, Default, PartialEq)]
#[repr(C)]
struct Values {
    size: f64,
    spacing: f64,
    angle: f64,
    scale_x: f64,
    scale_y: f64,
    outline: f64,
    shadow: f64,
    weight: i32,
    charset: i32,
    italic: i32,
    underline: i32,
    strikeout: i32,
    border: i32,
    alignment: i32,
    relative: i32,
    margins: [i32; 4],
    colors: [i32; 4],
    opacity: [i32; 4],
}

unsafe extern "C" {
    fn mpc_track_styles_begin(count: *mut usize) -> *mut c_void;
    fn mpc_track_styles_status(session: *mut c_void) -> i32;
    fn mpc_track_styles_refresh(session: *mut c_void, count: *mut usize) -> i32;
    fn mpc_track_style_reset(session: *mut c_void, index: usize) -> i32;
    fn mpc_track_style_get(
        session: *mut c_void,
        index: usize,
        name: *mut *const u16,
        face: *mut *const u16,
        values: *mut Values,
    ) -> i32;
    fn mpc_track_style_preview(
        session: *mut c_void,
        index: usize,
        values: *const Values,
        face: *const u16,
    ) -> i32;
    fn mpc_track_styles_apply(session: *mut c_void) -> i32;
    fn mpc_track_styles_close(session: *mut c_void);
}
struct Session(*mut c_void);
impl Drop for Session {
    fn drop(&mut self) {
        // The session owns a reference to the stream. Close also restores any
        // outstanding preview after Escape, title-bar close or player shutdown.
        self.close();
    }
}
#[derive(Clone, PartialEq)]
struct Style {
    name: String,
    index: usize,
    face: String,
    v: Values,
    linked: bool,
    dirty: bool,
}

// Native rows are append-only. The sidebar is sorted, so retain the selected
// native index across insertions and leave all existing previews untouched.
fn load_styles(
    styles: &mut Vec<Style>,
    selected: usize,
    count: usize,
    read: impl FnMut(usize) -> Option<Style>,
) -> Option<usize> {
    if count == 0 || count < styles.len() {
        return None;
    }
    if count == styles.len() {
        return Some(selected);
    }
    let current = styles.get(selected).map(|s| s.index);
    let added = (styles.len()..count)
        .map(read)
        .collect::<Option<Vec<_>>>()?;
    styles.extend(added);
    styles.sort_by_cached_key(|s| {
        (
            !s.name.eq_ignore_ascii_case("Default"),
            s.name.to_lowercase(),
        )
    });
    match current {
        Some(index) => styles.iter().position(|s| s.index == index),
        None => Some(0),
    }
}

fn named_style(styles: &[Style], name: &str) -> anyhow::Result<usize> {
    styles
        .iter()
        .position(|s| s.name == name)
        .ok_or_else(|| anyhow::anyhow!("This subtitle track has no style named “{name}”."))
}

impl Session {
    fn close(&mut self) {
        let handle = std::mem::replace(&mut self.0, std::ptr::null_mut());
        if !handle.is_null() {
            unsafe { mpc_track_styles_close(handle) };
        }
    }
    fn begin() -> anyhow::Result<(Self, Vec<Style>)> {
        let mut count = 0;
        let handle = unsafe { mpc_track_styles_begin(&mut count) };
        anyhow::ensure!(
            !handle.is_null(),
            "Select a text subtitle track with the internal subtitle renderer to edit its styles."
        );
        let session = Self(handle);
        let mut styles = Vec::new();
        load_styles(&mut styles, 0, count, |i| session.read(i))
            .ok_or_else(|| anyhow::anyhow!("Could not read the subtitle track’s named styles."))?;
        Ok((session, styles))
    }
    fn read(&self, index: usize) -> Option<Style> {
        let (mut name, mut face) = (std::ptr::null(), std::ptr::null());
        let mut v = Values::default();
        // Both borrowed strings are copied before any further native call.
        unsafe {
            if mpc_track_style_get(self.0, index, &mut name, &mut face, &mut v) == 0 {
                return None;
            }
            Some(Style {
                index,
                name: crate::backend::label(name),
                face: crate::backend::label(face),
                v,
                linked: false,
                dirty: false,
            })
        }
    }
    fn preview(&self, s: &Style) -> bool {
        let face: Vec<_> = s.face.encode_utf16().chain([0]).collect();
        unsafe { mpc_track_style_preview(self.0, s.index, &s.v, face.as_ptr()) != 0 }
    }
    fn restore_defaults(&self, index: usize) -> Option<Style> {
        if unsafe { mpc_track_style_reset(self.0, index) } == 0 {
            return None;
        }
        // Read the native preview, including the new face and unlinked opacities.
        let mut style = self.read(index)?;
        style.dirty = true;
        Some(style)
    }
    fn status(&self) -> i32 {
        if self.0.is_null() {
            return 0;
        }
        unsafe { mpc_track_styles_status(self.0) }
    }
    fn refresh(&self, styles: &mut Vec<Style>, selected: usize) -> Option<(i32, usize)> {
        let mut count = 0;
        let status = unsafe { mpc_track_styles_refresh(self.0, &mut count) };
        if status == 0 {
            return None;
        }
        let selected = load_styles(styles, selected, count, |i| self.read(i))?;
        Some((status, selected))
    }
    fn apply(&self) -> bool {
        unsafe { mpc_track_styles_apply(self.0) != 0 }
    }
}

pub(super) fn open(store: Entity<Store>, player: &Window, cx: &mut App) -> anyhow::Result<()> {
    open_editor(store, player, cx, None)
}

pub(super) fn open_named(
    store: Entity<Store>,
    player: &Window,
    cx: &mut App,
    name: &str,
) -> anyhow::Result<()> {
    open_editor(store, player, cx, Some(name))
}

fn open_editor(
    store: Entity<Store>,
    player: &Window,
    cx: &mut App,
    name: Option<&str>,
) -> anyhow::Result<()> {
    let owner = Store::dialog_owner(player).capture(cx);
    if let Some(window) = cx.windows().iter().find_map(|h| h.downcast::<Editor>())
        && window.update(cx, |existing, w, cx| -> anyhow::Result<bool> {
            if !existing.refresh(cx) {
                w.remove_window();
                return Ok(false);
            }
            let target = name.map(|n| named_style(&existing.styles, n)).transpose()?;
            owner.attach(w, cx);
            w.activate_window();
            if let Some(index) = target {
                existing.select(index, w, cx)?;
            }
            Ok(true)
        })??
    {
        return Ok(());
    }
    let (session, styles) = Session::begin()?;
    let selected = name
        .map(|n| named_style(&styles, n))
        .transpose()?
        .unwrap_or(0);
    let mut initial = size(px(820.), px(598.));
    if let Some(display) = player.display(cx) {
        let area = display.visible_bounds().size;
        initial.width = initial.width.min((area.width - px(32.)).max(px(620.)));
        initial.height = initial.height.min((area.height - px(32.)).max(px(418.)));
    }
    let options = WindowOptions {
        display_id: owner.display_id,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            owner.display_id,
            initial,
            cx,
        ))),
        window_min_size: Some(size(px(620.), px(418.))),
        titlebar: Some(TitlebarOptions {
            title: Some("Subtitle styles".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    mpc_preferences::open_dialog(cx, options, move |w, cx| {
        owner.attach(w, cx);
        cx.new(|cx| Editor::new(session, styles, selected, store, w, cx))
    })
    .detach_and_log_err(cx);
    Ok(())
}

const CHANNELS: [&str; 4] = ["Primary", "Secondary", "Outline", "Shadow"];
pub(super) const CHARSETS: [(i32, &str); 17] = [
    (1, "Default"),
    (0, "ANSI"),
    (2, "Symbol"),
    (128, "Shift JIS"),
    (129, "Hangul"),
    (134, "GB2312"),
    (136, "Big5"),
    (130, "Johab"),
    (177, "Hebrew"),
    (178, "Arabic"),
    (161, "Greek"),
    (162, "Turkish"),
    (163, "Vietnamese"),
    (222, "Thai"),
    (238, "East European"),
    (204, "Russian"),
    (186, "Baltic"),
];
#[derive(Clone, Copy, PartialEq)]
enum Field {
    Face,
    Size,
    Weight,
    Spacing,
    Angle,
    ScaleX,
    ScaleY,
    Outline,
    Shadow,
    Margin(usize),
    Color(usize),
}
use Field::{Angle, Color, Face, Margin, Outline, ScaleX, ScaleY, Shadow, Size, Spacing, Weight};
const FIELDS: [Field; 17] = [
    Face,
    Size,
    Weight,
    Spacing,
    Angle,
    ScaleX,
    ScaleY,
    Outline,
    Shadow,
    Margin(0),
    Margin(1),
    Margin(2),
    Margin(3),
    Color(0),
    Color(1),
    Color(2),
    Color(3),
];
impl Field {
    fn label(self) -> &'static str {
        match self {
            Face => "Font family",
            Size => "Font size",
            Weight => "Weight",
            Spacing => "Spacing",
            Angle => "Rotation (°)",
            ScaleX => "Horizontal scale (%)",
            ScaleY => "Vertical scale (%)",
            Outline => "Outline width",
            Shadow => "Shadow depth",
            Margin(i) => ["Left", "Right", "Top", "Bottom"][i],
            Color(i) => CHANNELS[i],
        }
    }
    fn text(self, s: &Style) -> String {
        let v = &s.v;
        match self {
            Face => s.face.clone(),
            Size => v.size.to_string(),
            Weight => v.weight.to_string(),
            Spacing => v.spacing.to_string(),
            Angle => v.angle.to_string(),
            ScaleX => v.scale_x.to_string(),
            ScaleY => v.scale_y.to_string(),
            Outline => v.outline.to_string(),
            Shadow => v.shadow.to_string(),
            Margin(i) => v.margins[i].to_string(),
            Color(i) => format!("#{:06X}", v.colors[i]),
        }
    }
    fn parse(self, text: &str, s: &mut Style) -> Result<(), &'static str> {
        let text = text.trim();
        let number = |min: f64, max: f64, help| {
            text.parse::<f64>()
                .ok()
                .filter(|v| (min..=max).contains(v))
                .ok_or(help)
        };
        let integer = |min: i32, max: i32, help| {
            text.parse::<i32>()
                .ok()
                .filter(|v| (min..=max).contains(v))
                .ok_or(help)
        };
        let signed = || integer(-10000, 10000, "Enter a whole number from −10000 to 10000.");
        let v = &mut s.v;
        match self {
            Face => {
                if text.is_empty() || text.contains('\0') || text.encode_utf16().count() >= 32 {
                    return Err("Enter a font name up to 31 characters.");
                }
                s.face = text.to_owned();
            }
            Size => v.size = number(0.01, 10000., "Enter a size between 0.01 and 10000.")?,
            Weight => v.weight = integer(0, 1000, "Enter a weight from 0 to 1000.")?,
            Spacing => v.spacing = number(-100., 100., "Enter spacing from −100 to 100.")?,
            Angle => v.angle = integer(0, 359, "Enter a whole angle from 0 to 359.")?.into(),
            ScaleX => v.scale_x = signed()?.into(),
            ScaleY => v.scale_y = signed()?.into(),
            Outline => v.outline = number(0., 100., "Enter an outline width from 0 to 100.")?,
            Shadow => v.shadow = number(0., 100., "Enter a shadow depth from 0 to 100.")?,
            Margin(i) => v.margins[i] = signed()?,
            Color(i) => {
                let hex = text.strip_prefix('#').unwrap_or(text);
                if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err("Use six hex digits, such as #FFCC00.");
                }
                v.colors[i] = i32::from_str_radix(hex, 16).map_err(|_| "Invalid color.")?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Font,
    Colors,
    Position,
}
#[derive(Clone, Copy, PartialEq)]
enum Picker {
    Fonts,
    Charset,
    Swatch(usize),
    Restore,
}
struct Editor {
    session: Session,
    styles: Vec<Style>,
    store: Entity<Store>,
    focus: FocusHandle,
    selected: usize,
    sidebar: ScrollHandle,
    tab: Tab,
    picker: Option<Picker>,
    inputs: Vec<Entity<Input>>,
    invalid: Vec<(Field, &'static str)>,
    fonts: Vec<String>,
    status: i32,
    sliders: [Slider; 7],
    wheel: Wheel,
}
impl Editor {
    fn new(
        session: Session,
        styles: Vec<Style>,
        selected: usize,
        store: Entity<Store>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        let sidebar = ScrollHandle::new();
        sidebar.scroll_to_item(selected);
        let theme = store.read(cx).theme().clone();
        let mut inputs = Vec::new();
        for field in FIELDS {
            let input = cx.new(Input::new);
            input.update(cx, |i, cx| {
                i.set_theme(&theme, cx);
                i.reset(field.text(&styles[selected]), cx);
            });
            cx.observe(&input, move |this, input, cx| {
                let text = input.read(cx).content.clone();
                this.input_changed(field, &text, cx);
            })
            .detach();
            inputs.push(input);
        }
        cx.observe(&store, |this, s, cx| {
            let theme = s.read(cx).theme().clone();
            for input in &this.inputs {
                input.update(cx, |i, cx| i.set_theme(&theme, cx));
            }
            cx.notify();
        })
        .detach();
        cx.spawn_in(w, async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                if !matches!(
                    cx.update(|_, cx| weak.update(cx, Self::refresh)),
                    Ok(Ok(true))
                ) {
                    break;
                }
            }
        })
        .detach();
        Self {
            status: session.status(),
            session,
            styles,
            store,
            focus,
            inputs,
            selected,
            sidebar,
            tab: Tab::Font,
            picker: None,
            invalid: vec![],
            fonts: vec![],
            sliders: std::array::from_fn(|_| Slider::new(cx)),
            wheel: Wheel::default(),
        }
    }
    fn refresh(&mut self, cx: &mut Context<Self>) -> bool {
        let before = self.styles.len();
        if let Some((status, selected)) = self.session.refresh(&mut self.styles, self.selected) {
            self.selected = selected;
            if status != self.status || self.styles.len() != before {
                self.status = status;
                cx.notify();
            }
            return true;
        }
        // Release the old stream immediately, even if the stale editor stays open.
        self.session.close();
        self.invalid.clear();
        self.status = 0;
        cx.notify();
        false
    }
    fn current(&self) -> &Style {
        &self.styles[self.selected]
    }
    fn select(
        &mut self,
        index: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        if self.selected != index {
            anyhow::ensure!(
                self.invalid.is_empty(),
                "Correct the invalid field in Subtitle styles or press Esc there before switching styles."
            );
            self.selected = index;
            self.reset_all(w, cx);
        }
        self.sidebar.scroll_to_item(index);
        cx.notify();
        Ok(())
    }
    fn input(&self, field: Field) -> &Entity<Input> {
        &self.inputs[FIELDS
            .iter()
            .position(|f| *f == field)
            .expect("known field")]
    }
    fn reset(&mut self, field: Field, cx: &mut Context<Self>) {
        let value = field.text(self.current());
        self.invalid.retain(|(k, _)| *k != field);
        self.input(field).update(cx, |i, cx| i.reset(value, cx));
    }
    fn reset_all(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        for field in FIELDS {
            self.reset(field, cx);
        }
        self.dismiss(w, cx);
    }
    fn restore_defaults(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.status == 0 || self.picker != Some(Picker::Restore) {
            return;
        }
        if let Some(style) = self.session.restore_defaults(self.current().index) {
            self.styles[self.selected] = style;
            self.reset_all(w, cx);
        } else {
            self.status = 0;
            cx.notify();
        }
    }
    fn input_changed(&mut self, field: Field, text: &str, cx: &mut Context<Self>) {
        if self.status == 0 {
            return;
        }
        self.invalid.retain(|(key, _)| *key != field);
        if text != field.text(self.current()) {
            let mut draft = self.current().clone();
            match field.parse(text, &mut draft) {
                Ok(()) => self.preview(draft, cx),
                Err(msg) => self.invalid.push((field, msg)),
            }
        }
        cx.notify();
    }
    fn preview(&mut self, mut draft: Style, cx: &mut Context<Self>) {
        if self.status == 0 || *self.current() == draft {
            return;
        }
        if self.session.preview(&draft) {
            draft.dirty = true;
            self.styles[self.selected] = draft;
        } else {
            self.status = 0;
        }
        cx.notify();
    }
    fn modify(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Style)) {
        let mut draft = self.current().clone();
        f(&mut draft);
        self.preview(draft, cx);
    }
    fn can_apply(&self) -> bool {
        self.status != 0 && self.invalid.is_empty() && self.picker != Some(Picker::Restore)
    }
    fn apply(&mut self, close: bool, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_apply() {
            return;
        }
        if self.styles.iter().any(|s| s.dirty) {
            if !self.session.apply() {
                self.status = 0;
                cx.notify();
                return;
            }
            for entry in &mut self.styles {
                if let Some(mut accepted) = self.session.read(entry.index) {
                    accepted.linked = entry.linked;
                    *entry = accepted;
                }
            }
        }
        if close {
            w.remove_window()
        } else {
            self.reset_all(w, cx)
        }
    }
    fn dismiss(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.wheel = Wheel::default();
        self.picker = None;
        w.focus(&self.focus, cx);
        cx.notify();
    }
    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" if !self.invalid.is_empty() => self.reset_all(w, cx),
            "escape" if self.picker.is_some() => self.dismiss(w, cx),
            "escape" => w.remove_window(),
            "tab" if event.keystroke.modifiers.control && self.invalid.is_empty() => {
                let count = self.styles.len();
                let step = if event.keystroke.modifiers.shift {
                    count - 1
                } else {
                    1
                };
                let _ = self.select((self.selected + step) % count, w, cx);
            }
            "tab" if event.keystroke.modifiers.shift => w.focus_prev(cx),
            "tab" => w.focus_next(cx),
            "enter" if event.keystroke.modifiers.control => self.apply(true, w, cx),
            "enter"
                if self.inputs.iter().any(|i| i.read(cx).focus.is_focused(w))
                    && self.invalid.is_empty() =>
            {
                self.dismiss(w, cx)
            }
            _ => return,
        }
        cx.stop_propagation();
        w.prevent_default();
    }
}

// Adapted from our vendored GPUiKit 0.9.0 slider in crates/preferences/src/gpuikit.
// © 2024–2026 Nate Butler, MIT. See crates/preferences/src/gpuikit/LICENSE-MIT.
// Each track style has four independent opacity controls plus RGB in the picker.
#[derive(Clone)]
struct Slider {
    track_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    dragging: Rc<Cell<bool>>,
    focus: FocusHandle,
}

impl Slider {
    const THUMB: f32 = 16.;

    fn new(cx: &mut App) -> Self {
        Self {
            track_bounds: Default::default(),
            dragging: Default::default(),
            focus: cx.focus_handle().tab_stop(true),
        }
    }

    fn value_from_position(&self, position: Point<Pixels>, min: i32, max: i32) -> Option<i32> {
        let bounds = self.track_bounds.get()?;
        let thumb_radius = px(Self::THUMB / 2.);
        let usable_width = bounds.size.width - thumb_radius * 2.;
        if usable_width <= px(0.) {
            return None;
        }
        let relative_x = (position.x - bounds.origin.x - thumb_radius).max(px(0.));
        let percentage = (relative_x / usable_width).clamp(0., 1.);
        Some(min + (percentage * (max - min) as f32).round() as i32)
    }

    fn stop(&self) {
        self.dragging.set(false);
    }

    fn render(
        &self,
        label: &str,
        value: i32,
        (min, max): (i32, i32),
        theme: &Theme,
        channel: usize,
        cx: &Context<Editor>,
    ) -> Stateful<Div> {
        let value = value.clamp(min, max);
        let percentage = (value - min) as f32 / (max - min) as f32;
        let radius = px(Self::THUMB / 2.);
        let slider = self.clone();
        let start = self.clone();
        let entity = cx.entity();
        div()
            .id(("track-channel", channel))
            .track_focus(&self.focus)
            .role(Role::Slider)
            .aria_label(label.to_owned())
            .aria_numeric_value(value as f64)
            .aria_min_numeric_value(min as f64)
            .aria_max_numeric_value(max as f64)
            .aria_value(value.to_string())
            .aria_numeric_value_step(1.)
            .relative()
            .h(px(34.))
            .w_full()
            .flex()
            .items_center()
            .cursor_pointer()
            .border_2()
            .border_color(transparent_black())
            .rounded(px(6.))
            .focus_visible(|style| style.border_color(rgb(theme.accent)))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                let v = match event.keystroke.key.as_str() {
                    "left" | "down" => value - 1,
                    "right" | "up" => value + 1,
                    "pageup" => value + 5,
                    "pagedown" => value - 5,
                    "home" => min,
                    "end" => max,
                    _ => return,
                };
                this.set_slider(channel, v.clamp(min, max), cx);
                cx.stop_propagation();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    start.dragging.set(true);
                    if let Some(v) = start.value_from_position(e.position, min, max) {
                        this.set_slider(channel, v, cx);
                    }
                }),
            )
            .child(
                div()
                    .absolute()
                    .left(radius)
                    .right(radius)
                    .h(px(4.))
                    .bg(rgb(theme.text).opacity(0.28))
                    .rounded_full()
                    .child(
                        div()
                            .h_full()
                            .w(relative(percentage))
                            .bg(rgb(theme.accent))
                            .rounded_full(),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(relative(percentage))
                            .ml(-radius)
                            .top(px(-6.))
                            .size(px(Self::THUMB))
                            .rounded_full()
                            .bg(rgb(theme.accent))
                            .shadow_sm(),
                    ),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        slider.track_bounds.set(Some(bounds));
                        let drag = slider.clone();
                        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                            if phase != DispatchPhase::Bubble || !drag.dragging.get() {
                                return;
                            }
                            if !e.dragging() {
                                drag.stop();
                                return;
                            }
                            if let Some(value) = drag.value_from_position(e.position, min, max) {
                                entity.update(cx, |this, cx| this.set_slider(channel, value, cx));
                            }
                        });
                        window.on_mouse_event(move |e: &MouseUpEvent, phase, _, _| {
                            if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                                slider.stop();
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
    }
}

fn row() -> Div {
    div().flex().items_center().gap(px(10.))
}
fn column() -> Div {
    div().flex().flex_col().min_w_0()
}
fn hint(text: impl Into<SharedString>, t: &Theme) -> Div {
    div()
        .typeset(Type::Help)
        .text_color(rgb(t.muted))
        .child(text.into())
}
fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, t: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .tab_index(0)
        .typeset(Type::Button)
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .h(px(36.))
        .flex_none()
        .gap(px(7.))
        .px(px(10.))
        .rounded(px(8.))
        .bg(rgb(t.raised))
        .border_2()
        .border_color(transparent_black())
        .focus_visible(|s| s.border_color(rgb(t.accent)))
        .hover(|s| s.bg(rgb(t.text).opacity(0.10)))
}
fn selected(row: Stateful<Div>, on: bool, t: &Theme) -> Stateful<Div> {
    row.aria_selected(on).when(on, |el| {
        el.bg(rgb(t.accent).opacity(0.14)).text_color(rgb(t.accent))
    })
}
fn swatch(color: i32, t: &Theme) -> Div {
    div()
        .size(px(23.))
        .rounded(px(5.))
        .bg(rgb(color as u32))
        .border_1()
        .border_color(rgb(t.text).opacity(0.38))
}

impl Editor {
    fn set_slider(&mut self, channel: usize, value: i32, cx: &mut Context<Self>) {
        if channel < 4 {
            self.modify(cx, |s| {
                if s.linked {
                    s.v.opacity.fill(value)
                } else {
                    s.v.opacity[channel] = value
                }
            });
        } else if let Some(Picker::Swatch(i)) = self.picker {
            let shift = (6 - channel) * 8;
            self.modify(cx, |s| {
                s.v.colors[i] = (s.v.colors[i] & !(255 << shift)) | (value << shift)
            });
            self.reset(Color(i), cx);
        }
    }
    fn slider(
        &self,
        channel: usize,
        value: i32,
        label: &str,
        t: &Theme,
        cx: &Context<Self>,
    ) -> Div {
        row()
            .flex_1()
            .min_w_0()
            .child(div().flex_1().min_w_0().child(self.sliders[channel].render(
                label,
                value,
                (0, 255),
                t,
                channel,
                cx,
            )))
            .child(
                div()
                    .typeset(Type::ChapterTime)
                    .text_right()
                    .w(px(30.))
                    .child(value.to_string()),
            )
    }
    fn edit_box(&self, field: Field, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        let input = self.input(field);
        let invalid = self.invalid.iter().any(|(k, _)| *k == field);
        let focused = input.read(cx).focus.is_focused(w);
        row()
            .h(px(36.))
            .px(px(9.))
            .bg(rgb(t.raised))
            .border_1()
            .rounded(px(7.))
            .border_color(rgb(if invalid || focused { t.accent } else { t.edge }))
            .child(div().flex_1().min_w_0().h(px(20.)).child(input.clone()))
    }
    fn control(&self, field: Field, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        column()
            .flex_1()
            .gap(px(5.))
            .child(hint(field.label(), t))
            .child(self.edit_box(field, t, w, cx))
    }
    fn pick(&mut self, picker: Picker, w: &mut Window, cx: &mut Context<Self>) {
        if !self.invalid.is_empty() {
            return;
        }
        self.picker = Some(picker);
        if picker == Picker::Fonts {
            if self.fonts.is_empty() {
                self.fonts = w.text_system().all_font_names();
                self.fonts
                    .retain(|n| !n.starts_with('@') && n.encode_utf16().count() < 32);
                self.fonts.sort_by_cached_key(|n| n.to_lowercase());
                self.fonts.dedup();
            }
            self.reset(Face, cx);
            w.focus(&self.input(Face).read(cx).focus.clone(), cx);
        } else {
            w.focus(&self.focus, cx);
        }
        cx.notify();
    }
    fn font_form(&self, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        let v = &self.current().v;
        let script = CHARSETS
            .iter()
            .find(|(n, _)| *n == v.charset)
            .map(|(_, s)| s.to_string())
            .unwrap_or_else(|| format!("Character set {}", v.charset));
        let flags = [
            ("Bold", v.weight >= 700),
            ("Italic", v.italic != 0),
            ("Underline", v.underline != 0),
            ("Strikeout", v.strikeout != 0),
        ];
        column()
            .gap(px(16.))
            .child(
                row().items_end().child(self.control(Face, t, w, cx)).child(
                    button("fonts", "Choose font", t)
                        .child(icon("chevron-down", t.text, 16.))
                        .on_click(cx.listener(|this, _, w, cx| this.pick(Picker::Fonts, w, cx))),
                ),
            )
            .child(
                row()
                    .child(self.control(Size, t, w, cx))
                    .child(self.control(Weight, t, w, cx))
                    .child(
                        column()
                            .flex_1()
                            .gap(px(5.))
                            .child(hint("Character set", t))
                            .child(
                                button("charset", "Character set", t)
                                    .justify_between()
                                    .child(div().min_w_0().truncate().child(script))
                                    .child(icon("chevron-down", t.text, 15.))
                                    .on_click(cx.listener(|this, _, w, cx| {
                                        this.pick(Picker::Charset, w, cx)
                                    })),
                            ),
                    ),
            )
            .child(
                row()
                    .gap(px(5.))
                    .children(flags.into_iter().enumerate().map(|(i, (label, on))| {
                        selected(
                            button(label, label, t).flex_1().px(px(3.)).child(label),
                            on,
                            t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.modify(cx, |s| match i {
                                0 => s.v.weight = if on { 400 } else { 700 },
                                1 => s.v.italic = i32::from(!on),
                                2 => s.v.underline = i32::from(!on),
                                _ => s.v.strikeout = i32::from(!on),
                            });
                            if i == 0 {
                                this.reset(Weight, cx);
                            }
                        }))
                    })),
            )
            .child(
                div()
                    .mt(px(5.))
                    .typeset(Type::GroupHeading)
                    .child("Transform"),
            )
            .child(
                row()
                    .child(self.control(Spacing, t, w, cx))
                    .child(self.control(Angle, t, w, cx)),
            )
            .child(
                row()
                    .child(self.control(ScaleX, t, w, cx))
                    .child(self.control(ScaleY, t, w, cx)),
            )
    }
    fn colors(&self, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        let style = self.current();
        let v = &style.v;
        let reduce = self.store.read(cx).appearance().reduce_motion;
        let link = switch_row(
            "link",
            "Link opacity".into(),
            div().child("Link opacity"),
            style.linked,
            false,
            reduce,
            t,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.modify(cx, |s| {
                s.linked = !s.linked;
                if s.linked {
                    let mean = s.v.opacity.iter().sum::<i32>() / 4;
                    s.v.opacity.fill(mean);
                }
            })
        }));
        let borders = row().children(["Outline", "Opaque box"].into_iter().enumerate().map(
            |(i, label)| {
                selected(
                    button(("border", i), label, t).flex_1().child(label),
                    v.border == i as i32,
                    t,
                )
                .on_click(
                    cx.listener(move |this, _, _, cx| this.modify(cx, |s| s.v.border = i as i32)),
                )
            },
        ));
        column()
            .gap(px(10.))
            .child(
                row()
                    .child(hint("Color", t).w(px(226.)))
                    .child(hint("Opacity   0 – 255", t)),
            )
            .children(CHANNELS.iter().copied().enumerate().map(|(i, name)| {
                row()
                    .gap(px(8.))
                    .child(div().w(px(75.)).child(name))
                    .child(
                        button(("choose-color", i), format!("Choose {name} color"), t)
                            .w(px(34.))
                            .px(px(0.))
                            .child(swatch(v.colors[i], t))
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.pick(Picker::Swatch(i), w, cx)
                            })),
                    )
                    .child(self.edit_box(Color(i), t, w, cx).w(px(97.)))
                    .child(self.slider(i, v.opacity[i], &format!("{name} opacity"), t, cx))
            }))
            .child(link)
            .child(borders)
            .child(
                row()
                    .child(self.control(Outline, t, w, cx))
                    .child(self.control(Shadow, t, w, cx)),
            )
    }
    fn position(&self, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        let v = &self.current().v;
        let grid =
            column()
                .gap(px(5.))
                .children(["Top", "Middle", "Bottom"].into_iter().enumerate().map(
                    |(y, vertical)| {
                        row().gap(px(5.)).children(
                            ["left", "center", "right"].into_iter().enumerate().map(
                                move |(x, horizontal)| {
                                    let id = (2 - y) * 3 + x + 1;
                                    let label = format!("{vertical} {horizontal}");
                                    selected(
                                        button(("align", id), label.clone(), t)
                                            .flex_1()
                                            .h(px(40.))
                                            .px(px(3.))
                                            .child(label),
                                        v.alignment == id as i32,
                                        t,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.modify(cx, |s| s.v.alignment = id as i32)
                                        },
                                    ))
                                },
                            ),
                        )
                    },
                ));
        column()
            .gap(px(14.))
            .child(div().typeset(Type::GroupHeading).child("Alignment"))
            .child(grid)
            .child(hint("Position relative to", t))
            .child(
                row().children(
                    ["Window", "Video frame", "Automatic"]
                        .into_iter()
                        .enumerate()
                        .map(|(i, label)| {
                            selected(
                                button(("relative", i), label, t)
                                    .flex_1()
                                    .px(px(4.))
                                    .child(label),
                                v.relative == i as i32,
                                t,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| this.modify(cx, |s| s.v.relative = i as i32),
                            ))
                        }),
                ),
            )
            .child(
                div()
                    .mt(px(5.))
                    .typeset(Type::GroupHeading)
                    .child("Margins"),
            )
            .child(row().children((0..4).map(|i| self.control(Margin(i), t, w, cx))))
    }
}

impl Editor {
    fn font_picker(&self, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        let family = &self.input(Face).read(cx).content;
        let filter = family.trim().to_lowercase();
        let exact = self.fonts.iter().any(|s| s == family);
        let items: Vec<_> = self
            .fonts
            .iter()
            .filter(|name| exact || name.to_lowercase().contains(&filter))
            .map(|name| (name.clone(), name == family))
            .collect();
        let mut form = column()
            .gap(px(10.))
            .child(self.edit_box(Face, t, w, cx))
            .child(hint("Type a family name or choose an installed font.", t));
        if items.is_empty() {
            return form.child(hint("No matching installed font.", t));
        }
        let target = cx.weak_entity();
        let t = t.clone();
        let height = px((items.len().min(8) * 38) as f32);
        form = form.child(
            uniform_list("font-families", items.len(), move |range, _, _| {
                range
                    .map(|idx| {
                        let (name, active) = &items[idx];
                        let name = name.clone();
                        let target = target.clone();
                        selected(
                            button(("font", idx), name.clone(), &t)
                                .h(px(38.))
                                .justify_start()
                                .child(name.clone()),
                            *active,
                            &t,
                        )
                        .on_click(move |_, w, cx| {
                            let _ = target.update(cx, |this, cx| {
                                this.modify(cx, |s| s.face = name.clone());
                                this.reset(Face, cx);
                                this.dismiss(w, cx);
                            });
                        })
                    })
                    .collect()
            })
            .h(height),
        );
        form
    }
    fn color_picker(&self, i: usize, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        let rgb_value = self.current().v.colors[i];
        let editor = cx.weak_entity();
        let wheel = self
            .wheel
            .control(Some(rgb_value as u32), t, move |color, _, cx| {
                let _ = editor.update(cx, |this, cx| {
                    this.modify(cx, |s| s.v.colors[i] = color as i32);
                    this.reset(Color(i), cx);
                });
            });
        let channels = column()
            .flex_1()
            .gap(px(8.))
            .child(hint("Hex color", t))
            .child(
                row()
                    .child(swatch(rgb_value, t))
                    .child(self.edit_box(Color(i), t, w, cx).flex_1()),
            )
            .children(
                ["Red", "Green", "Blue"]
                    .into_iter()
                    .enumerate()
                    .map(|(n, label)| {
                        let value = (rgb_value >> ((2 - n) * 8)) & 255;
                        row()
                            .child(div().w(px(60.)).child(label))
                            .child(self.slider(n + 4, value, label, t, cx))
                    }),
            );
        column()
            .gap(px(8.))
            .child(row().gap(px(18.)).child(wheel).child(channels))
            .children(
                [
                    [
                        0xffffff, 0xe5e7eb, 0xb8c2ce, 0x94a3b8, 0x64748b, 0x334155, 0x18181b,
                        0x000000,
                    ],
                    [
                        0xff0000, 0xff8800, 0xffff00, 0x00ff00, 0x00ffff, 0x0088ff, 0x0000ff,
                        0xff00ff,
                    ],
                    [
                        0xffa8a8, 0xffce96, 0xfff1a1, 0x98f7b2, 0x9af5fc, 0xa6cdff, 0xceb4ff,
                        0xffafe5,
                    ],
                ]
                .into_iter()
                .map(|palette| {
                    row().gap(px(5.)).children(palette.into_iter().map(|color| {
                        button(("swatch", color as usize), format!("#{color:06X}"), t)
                            .flex_1()
                            .px(px(0.))
                            .when(rgb_value == color, |s| s.border_color(rgb(t.accent)))
                            .child(swatch(color, t).w_full())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.modify(cx, |s| s.v.colors[i] = color);
                                this.reset(Color(i), cx);
                            }))
                    }))
                }),
            )
    }
    fn form(&self, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        if let Some(picker) = self.picker {
            let (title, body) = match picker {
                Picker::Restore => (
                    "Restore defaults?",
                    column()
                        .gap(px(12.))
                        .child(
                            div()
                                .typeset(Type::GroupHeading)
                                .truncate()
                                .text_ellipsis_middle()
                                .child(self.current().name.clone()),
                        )
                        .child(
                            "This replaces every setting for this style, including unapplied edits. Other styles stay unchanged.",
                        )
                        .child(hint(
                            "Apply keeps the changes. Cancel reverts all previews since the last Apply.",
                            t,
                        ))
                        .child(
                            row().child(
                                button("confirm-restore", "Restore defaults for this style", t)
                                    .child("Restore defaults")
                                    .on_click(cx.listener(|this, _, w, cx| {
                                        this.restore_defaults(w, cx)
                                    })),
                            ),
                        ),
                ),
                Picker::Fonts => ("Font family", self.font_picker(t, w, cx)),
                Picker::Swatch(i) => (CHANNELS[i], self.color_picker(i, t, w, cx)),
                Picker::Charset => (
                    "Character set",
                    column()
                        .gap(px(4.))
                        .children(CHARSETS.into_iter().map(|(value, name)| {
                            selected(
                                button(("script", value as usize), name, t)
                                    .justify_start()
                                    .child(name),
                                self.current().v.charset == value,
                                t,
                            )
                            .on_click(cx.listener(
                                move |this, _, w, cx| {
                                    this.modify(cx, |s| s.v.charset = value);
                                    this.dismiss(w, cx);
                                },
                            ))
                        })),
                ),
            };
            return column()
                .gap(px(12.))
                .child(
                    row()
                        .child(
                            button("back", "Back", t)
                                .child(icon("chevron-left", t.text, 16.))
                                .child("Back")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    if this.invalid.is_empty() {
                                        this.dismiss(w, cx)
                                    }
                                })),
                        )
                        .child(div().typeset(Type::GroupHeading).child(title)),
                )
                .child(body);
        }
        match self.tab {
            Tab::Font => self.font_form(t, w, cx),
            Tab::Colors => self.colors(t, w, cx),
            Tab::Position => self.position(t, w, cx),
        }
    }
    fn sidebar(&self, t: &Theme, cx: &Context<Self>) -> Div {
        let can_restore = self.invalid.is_empty() && self.picker != Some(Picker::Restore);
        column()
            .flex_none()
            .w(relative(0.24))
            .min_w(px(148.))
            .max_w(px(228.))
            .border_r_1()
            .border_color(rgb(t.edge))
            .bg(rgb(t.base))
            .p(px(10.))
            .gap(px(10.))
            .child(
                hint(format!("Track styles  ·  {}", self.styles.len()), t)
                    .pl(px(8.))
                    .pt(px(5.)),
            )
            .child(
                div()
                    .id("style-names")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.sidebar)
                    .children(self.styles.iter().enumerate().map(|(i, s)| {
                        selected(
                            button(("style", s.index), s.name.clone(), t)
                                .justify_start()
                                .w_full()
                                .mt(px(3.))
                                .bg(transparent_black()),
                            self.selected == i,
                            t,
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_ellipsis_middle()
                                .child(s.name.clone()),
                        )
                        .when(s.dirty, |row| {
                            row.child(div().size(px(6.)).rounded_full().bg(rgb(t.accent)))
                        })
                        .on_click(cx.listener(move |this, _, w, cx| {
                            let _ = this.select(i, w, cx);
                        }))
                    })),
            )
            .child(
                button(
                    "restore-defaults",
                    "Restore defaults for the selected style",
                    t,
                )
                .px(px(4.))
                .child("Restore defaults")
                .when(!can_restore, |s| {
                    s.opacity(0.45).cursor_not_allowed().tab_stop(false)
                })
                .when(can_restore, |s| {
                    s.on_click(cx.listener(|this, _, w, cx| this.pick(Picker::Restore, w, cx)))
                }),
            )
    }
    fn body(&self, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        if self.status == 0 {
            return column()
                .justify_center()
                .items_center()
                .gap(px(10.))
                .flex_1()
                .child(
                    div()
                        .typeset(Type::GroupHeading)
                        .child("Subtitle track changed"),
                )
                .child(hint("Reopen Subtitle styles to edit the current track.", t));
        }
        let tabs = row().flex_none().gap(px(6.)).children(
            [
                (Tab::Font, "Font"),
                (Tab::Colors, "Colors & border"),
                (Tab::Position, "Position"),
            ]
            .into_iter()
            .map(|(tab, label)| {
                selected(
                    button(label, label, t).child(label),
                    tab == self.tab && self.picker.is_none(),
                    t,
                )
                .on_click(cx.listener(move |this, _, w, cx| {
                    if this.invalid.is_empty() {
                        this.tab = tab;
                        this.dismiss(w, cx);
                    }
                }))
            }),
        );
        let pane = column()
            .flex_1()
            .min_h_0()
            .p(px(16.))
            .gap(px(15.))
            .child(tabs)
            .child(
                div()
                    .id((
                        "style-form",
                        if self.picker.is_some() {
                            3
                        } else {
                            self.tab as usize
                        },
                    ))
                    .overflow_y_scroll()
                    .flex_1()
                    .min_h_0()
                    .child(self.form(t, w, cx)),
            );
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(self.sidebar(t, cx))
            .child(pane)
    }
    fn footer(&self, t: &Theme, cx: &Context<Self>) -> Div {
        let valid = self.can_apply();
        let dirty = self.styles.iter().any(|s| s.dirty);
        let message = if let Some((field, error)) = self.invalid.first() {
            format!("{} · {error}", field.label())
        } else if self.status == 0 {
            "This edit session has ended.".into()
        } else if self.status == 2 {
            "The default style override is active.".into()
        } else if dirty {
            "Previewing changes on this track.".into()
        } else {
            "Changes affect this track only.".into()
        };
        row()
            .flex_none()
            .p(px(12.))
            .border_t_1()
            .border_color(rgb(t.edge))
            .child(
                hint(message, t)
                    .flex_1()
                    .min_w_0()
                    .when(!self.invalid.is_empty(), |d| d.text_color(rgb(t.accent))),
            )
            .child(
                button("cancel", "Cancel", t)
                    .child(if self.status == 0 { "Close" } else { "Cancel" })
                    .on_click(|_, w, _| w.remove_window()),
            )
            .when(self.status != 0, |s| {
                s.children(
                    [("Apply", false), ("OK", true)]
                        .into_iter()
                        .map(|(label, close)| {
                            let enabled = valid && (close || dirty);
                            button(label, label, t)
                                .min_w(px(72.))
                                .child(label)
                                .when(close, |d| {
                                    d.bg(rgb(t.accent))
                                        .text_color(rgb(t.on_accent))
                                        .hover(|s| s.bg(rgb(t.accent).opacity(0.85)))
                                })
                                .when(!enabled, |s| {
                                    s.opacity(0.45).cursor_not_allowed().tab_stop(false)
                                })
                                .when(enabled, |s| {
                                    s.on_click(
                                        cx.listener(move |this, _, w, cx| this.apply(close, w, cx)),
                                    )
                                })
                        }),
                )
            })
    }
}
impl Render for Editor {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.store.read(cx).theme();
        let header = row()
            .flex_none()
            .h(px(52.))
            .pl(px(16.))
            .pr(px(8.))
            .border_b_1()
            .border_color(rgb(t.edge))
            .child(icon("subtitles", t.accent, 20.))
            .child(div().typeset(Type::WindowTitle).child("Subtitle styles"))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .window_control_area(WindowControlArea::Drag)
                    .child(
                        hint(self.current().name.clone(), t)
                            .truncate()
                            .text_ellipsis_middle(),
                    ),
            )
            .child(
                button("close", "Close subtitle styles", t)
                    .w(px(42.))
                    .hover(|s| s.bg(rgb(0xb42336)))
                    .child(icon("close", t.text, 17.))
                    .on_click(|_, w, _| w.remove_window()),
            );
        column()
            .id("track-styles")
            .on_mouse_up(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, w, cx| {
                    if this.picker.is_some() && this.invalid.is_empty() {
                        cx.stop_propagation();
                        this.dismiss(w, cx);
                    }
                }),
            )
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .size_full()
            .overflow_hidden()
            .bg(rgb(t.panel))
            .text_color(rgb(t.text))
            .typeset(Type::Label)
            .child(header)
            .child(self.body(t, w, cx))
            .child(self.footer(t, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{Style, Values, load_styles, named_style};

    fn style(index: usize, name: &str) -> Style {
        Style {
            index,
            name: name.into(),
            face: "Segoe UI".into(),
            v: Values::default(),
            linked: false,
            dirty: false,
        }
    }

    #[test]
    fn named_style_uses_exact_cue_name_even_when_default_sorts_first() {
        let mut styles = Vec::new();
        let names = ["Aside", "aside", "Default", "تعليق"];
        assert_eq!(
            load_styles(&mut styles, 0, names.len(), |i| Some(style(i, names[i]))),
            Some(0)
        );
        assert_eq!(styles[0].name, "Default");
        for (index, name) in names.iter().enumerate() {
            assert_eq!(styles[named_style(&styles, name).unwrap()].index, index);
        }
        assert!(named_style(&styles, "ASIDE").is_err());
        assert!(named_style(&styles, " Aside").is_err());
        assert!(named_style(&styles, "Missing").is_err());
    }

    #[test]
    fn resync_insert_keeps_selected_preview_and_reads_only_new_native_rows() {
        let mut preview = style(0, "Signs");
        preview.dirty = true;
        preview.linked = true;
        preview.face = "Draft font".into();
        preview.v.opacity.fill(175);
        let mut styles = vec![style(1, "Default"), preview.clone()];
        let selected = load_styles(&mut styles, 1, 3, |i| {
            assert_eq!(i, 2);
            Some(style(i, "Aside"))
        })
        .unwrap();
        assert_eq!(selected, 2);
        assert!(styles[selected] == preview);
        assert_eq!(named_style(&styles, "Aside").unwrap(), 1);
        assert_eq!(styles[1].index, 2);
        assert_eq!(
            load_styles(&mut styles, selected, 3, |_| panic!("unchanged track")),
            Some(selected)
        );
    }

    #[test]
    fn failed_refresh_never_partially_reorders_the_style_list() {
        let mut styles = vec![style(0, "Signs")];
        assert_eq!(
            load_styles(&mut styles, 0, 3, |i| (i == 1).then(|| style(i, "Default"))),
            None
        );
        assert_eq!(styles.len(), 1);
        assert_eq!(styles[0].name, "Signs");
        assert_eq!(load_styles(&mut styles, 0, 0, |_| unreachable!()), None);
    }
}
