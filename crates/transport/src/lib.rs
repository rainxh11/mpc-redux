//! Canopy's video controls. All playback commands go through the host's dispatcher.
mod controls;
mod preview;
mod rail;
#[cfg(test)]
mod timeline;

use controls::{button, hint, wheel};
use gpui::{
    AnyElement, App, Div, FocusHandle, MouseButton, Window, WindowControlArea, div,
    linear_color_stop, linear_gradient, prelude::*, px, rgb, solid_background,
};
use mpc_typography::{Type, Typeset};
use rail::{Rail, Track};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

type Dispatch = Rc<dyn Fn(Action, &mut Window, &mut App)>;
type Shared = Rc<RefCell<Interaction>>;

#[derive(Clone)]
pub struct TorrentStatus {
    pub download: String,
    pub upload: String,
    pub connections: String,
    pub limit: Option<String>,
}

#[derive(Clone, Default)]
pub struct Model {
    pub title: String,
    pub media_title: String,
    pub transfer: String,
    pub torrent: Option<TorrentStatus>,
    pub quality: String,
    pub generation: u64,
    pub visible: bool,
    pub loaded: bool,
    /// Keep the window buttons live but paint an inert footer while opening.
    pub loading: bool,
    pub fullscreen: bool,
    pub flybar_visible: bool, // host resolves fullscreen/compact eligibility and reveal
    pub flybar_pinned: bool,
    pub maximized: bool,
    pub playing: bool,
    pub gpu_decoding: bool,
    pub ended: bool,
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
    pub repeat_a: Option<u64>, // milliseconds, including zero
    pub repeat_b: Option<u64>, // milliseconds, including the duration
    pub live: bool,
    pub seekable: bool,
    pub volume: u8, // 0..=100
    pub muted: bool,
    pub chapters: Vec<(u64, String)>, // milliseconds
    pub can_previous: bool,
    pub can_next: bool,
    pub availability: Vec<(f64, f64)>, // normalized start and end, 0..=1
    pub archive_buffer: bool,
    pub chapter_markers: bool,
    pub seek_previews: bool,
    pub hide_tooltip: bool,
    pub tooltip_below: bool,
    pub preview_percent: i32,
    pub reduce_motion: bool,
    pub reduce_transparency: bool,
    pub accent: u32, // 0xRRGGBB videoAccent
    pub ink: u32,    // videoInk
    pub scrim: u32,
    pub icon_face: Option<u32>, // 0xRRGGBB for transport glyphs
    pub icon_outline: Option<u32>,
    pub light_title: Option<(u32, u32)>, // background and text, 0xRRGGBB
    pub hide_backdrop: bool,
    pub hide_caption: bool,
    pub hide_seekbar: bool,
    pub hide_transport: bool,
    pub toolbar_size: i32, // native 24..=48 in steps of 4, zero uses 24
    pub hide_status: bool,
    pub zero_hours: bool,
    pub remaining_time: bool,
    pub show_milliseconds: bool,
    pub shortcuts: Vec<(Action, String)>, // optional overrides, empty string hides shortcut
    pub preview: Option<(u64, std::sync::Arc<gpui::RenderImage>)>, // exact target ms, optional
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    TogglePlay,
    Previous,
    Next,
    Back10,
    Forward10,
    Seek(u64),
    SetVolume(u8),
    VolumeWheel(i8), // fallback direction for the host's native wheel handler
    ToggleMute,
    Subtitles,
    ToggleFlybarPin,
    Properties,
    Settings,
    Fullscreen,
    More,
    Minimize,
    Maximize,
    Close,
    TogglePreview,
    Preview(Option<u64>),
    ToggleRemainingTime,
    TimeMenu,
    TorrentLimit,
    Quality,
}

#[derive(Default)]
pub struct Overlay {
    state: Shared,
    focus: Option<FocusHandle>,
    focused: bool,
    flybar_focus: Option<FocusHandle>,
    flybar_focused: bool,
    reveal: Option<Fade>,
    clock: ClockLabel,
}

#[derive(PartialEq, Eq)]
struct ClockKey {
    tick: u64,
    duration: Option<u64>,
    live: bool,
    zero_hours: bool,
    remaining: bool,
    milliseconds: bool,
}

#[derive(Default)]
struct ClockLabel {
    key: Option<ClockKey>,
    text: gpui::SharedString,
    name: gpui::SharedString,
    width: f32,
}
impl ClockLabel {
    fn update(&mut self, model: &Model, window: &Window) {
        // With a fractional duration the countdown changes between elapsed
        // second boundaries. Key the cache by the displayed unit.
        let ms = match model.duration_ms.filter(|d| *d > 0) {
            Some(d) if model.remaining_time => d.saturating_sub(model.position_ms),
            Some(d) => model.position_ms.min(d),
            None if model.live => 0,
            None => model.position_ms,
        };
        let key = ClockKey {
            tick: if model.show_milliseconds {
                ms
            } else {
                ms / 1000
            },
            duration: model.duration_ms,
            live: model.live,
            zero_hours: model.zero_hours,
            remaining: model.remaining_time,
            milliseconds: model.show_milliseconds,
        };
        if self.key.as_ref() != Some(&key) {
            self.key = Some(key);
            let value = rail::readout(model);
            self.text = format!("\u{2066}{value}\u{2069}").into();
            self.name = format!("Playback time {value}").into();
        }
        // The GPUI line cache reuses a single shape across time changes and
        // invalidates it on font changes. Reserve the full zero-filled pair.
        let zeros = self.text.replace(|c: char| c.is_ascii_digit(), "0");
        self.width = Type::ElapsedTotal.width(window, &zeros).ceil();
    }
}

#[derive(Default)]
struct Interaction {
    generation: u64,
    hover: Option<(u64, Instant)>,
    dragging: Option<Track>,
    target: u64,
    pending: Option<(u64, Instant)>,
    flyout: bool,
    volume_hover: bool,
    consumed_buttons: std::collections::HashSet<MouseButton>,
    preview_sent: Option<(u64, Instant)>,
}

impl Interaction {
    fn cancel(&mut self) -> bool {
        // A time preview has no pending user action. Clear it without
        // swallowing the player's fullscreen Escape shortcut.
        let consumed = self.dragging.take().is_some() || self.flyout;
        self.hover = None;
        self.flyout = false;
        self.volume_hover = false;
        consumed
    }

    fn position(&mut self, model: &Model, now: Instant) -> u64 {
        if self.dragging == Some(Track::Time) {
            return self.target;
        }
        if let Some((target, start)) = self.pending {
            if now.duration_since(start) < Duration::from_millis(1500) {
                return target;
            }
            self.pending = None;
        }
        model.position_ms
    }
}

impl Model {
    fn title_colors(&self) -> Option<(u32, u32)> {
        self.light_title.filter(|_| !self.hide_backdrop)
    }

    fn repeat_points(&self) -> [Option<u64>; 2] {
        let duration = self.duration_ms.unwrap_or_default();
        [self.repeat_a, self.repeat_b].map(|point| point.filter(|&t| duration > 0 && t <= duration))
    }

    /// Height of visible controls in logical pixels, including wrapped status text.
    pub fn footer_height(&self, width: f32, height: f32) -> f32 {
        Layout::new(width, height)
            .for_model(self)
            .footer_height(self)
    }

    pub fn quality_anchor(&self, width: f32, height: f32) -> (f32, f32) {
        let l = Layout::new(width, height).for_model(self);
        (l.inset, l.quality_bottom(self) + 32.)
    }
}

#[derive(Clone, Copy)]
struct Layout {
    width: f32,
    height: f32,
    inset: f32,
    gap: f32,
    track: f32,
    repeat_gap: f32,
    controls: f32,
    button: f32,
    full: bool,
    settings: bool,
    compact: bool,
}

impl Layout {
    fn new(width: f32, height: f32) -> Self {
        let compact = height < 320.;
        Self {
            width,
            height,
            compact,
            inset: if width < 800. { 16. } else { 24. },
            gap: if width < 640. { 4. } else { 8. },
            track: if compact { 54. } else { 76. },
            repeat_gap: 0.,
            controls: if compact { 22. } else { 36. },
            button: 36.,
            full: width >= 640.,
            settings: width >= 480.,
        }
    }

    fn for_model(mut self, m: &Model) -> Self {
        if !m.hide_seekbar && m.repeat_points().iter().any(Option::is_some) {
            self.repeat_gap = rail::REPEAT_GAP;
        }
        if m.hide_transport {
            self.track = if self.compact { 14. } else { 20. };
        } else if m.toolbar_size >= 28 {
            let extra = (m.toolbar_size.min(48) / 4 * 4 - 24) as f32;
            self.button += extra;
            // A centered group needs room for the wider side on BOTH ends.
            // Budget five center buttons and two sets of three, plus growing
            // gaps and the wider inset. The middle layout drops two buttons.
            self.full = self.width >= 640. + 14. * extra;
            self.settings = self.width >= 480. + 12. * extra;
            self.gap = if self.full { 8. } else { 4. };
            if self.settings {
                self.gap += extra / 8.;
            }
            // Keep the bottom edge fixed and clear the 28 DIP seek hit area.
            self.controls += extra / 2.;
            self.track = (self.track + extra).max(self.controls + self.play_size() / 2. + 14.);
        }
        self
    }

    fn status_bottom(self, m: &Model) -> f32 {
        if !m.hide_seekbar {
            self.track + self.repeat_gap + 15.
        } else if !m.hide_transport {
            self.controls + self.play_size() / 2. + 2.
        } else {
            8.
        }
    }

    fn torrent_offset(self) -> f32 {
        if self.width < 540. { 50. } else if self.width < 850. { 26. } else { 0. }
    }

    fn quality_bottom(self, m: &Model) -> f32 {
        self.status_bottom(m) + if self.width < 540. { 26. } else { 0. }
    }

    fn footer_height(self, m: &Model) -> f32 {
        if !m.hide_status {
            if m.torrent.is_none() && !m.quality.is_empty() {
                return self.quality_bottom(m) + 26.;
            }
            let transfer = if m.torrent.is_some() {
                self.torrent_offset()
            } else if !m.transfer.is_empty() && self.width < 520. {
                22.
            } else {
                0.
            };
            self.status_bottom(m) + if self.compact { 15. } else { 25. } + transfer
        } else if !m.hide_seekbar {
            self.track + self.repeat_gap + 16.
        } else if !m.hide_transport {
            self.controls + self.play_size() / 2.
        } else {
            0.
        }
    }

    fn rail_width(self) -> f32 {
        (self.width - 2. * self.inset).max(0.)
    }

    fn play_size(self) -> f32 {
        self.button + 8.
    }

    fn group_width(self) -> f32 {
        self.play_size() + (self.button + self.gap) * if self.full { 4. } else { 2. }
    }
}

struct Fade {
    start: Instant,
    from: f32,
    visible: bool,
}

impl Fade {
    fn sample(&self, now: Instant) -> f32 {
        let duration = if self.visible { 140. } else { 180. };
        let time = (now.duration_since(self.start).as_secs_f32() * 1000. / duration).min(1.);
        let target = if self.visible { 1. } else { 0. };
        self.from + (target - self.from) * ease(time, self.visible)
    }
}

// Invert the time coordinate of the specified CSS cubic Bezier.
fn ease(t: f32, enter: bool) -> f32 {
    if t <= 0. || t >= 1. {
        return t.clamp(0., 1.);
    }
    let (x1, x2) = if enter { (0.2, 0.) } else { (0.4, 1.) };
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..12 {
        let u = (lo + hi) * 0.5;
        let x = u * u * u + 3. * u * (1. - u) * ((1. - u) * x1 + u * x2);
        if x < t {
            lo = u;
        } else {
            hi = u;
        }
    }
    hi * hi * (3. - 2. * hi)
}

impl Overlay {
    pub fn cancel(&mut self) -> bool {
        self.state.borrow_mut().cancel()
    }

    pub fn busy(&self) -> bool {
        let state = self.state.borrow();
        self.focused || state.dragging.is_some() || state.flyout
    }

    /// Keep the Flybar available during keyboard navigation without pinning the footer.
    pub fn flybar_focused(&self) -> bool {
        self.flybar_focused
    }

    /// Focus scope for entering the Flybar after its first visible frame.
    pub fn flybar_focus_handle(&self) -> Option<&FocusHandle> {
        self.flybar_focus.as_ref()
    }

    pub fn acknowledge_seek(&mut self) {
        self.state.borrow_mut().pending = None;
    }

    pub fn render(
        &mut self,
        mut model: Model,
        window: &mut Window,
        cx: &mut App,
        dispatch: impl Fn(Action, &mut Window, &mut App) + Clone + 'static,
    ) -> AnyElement {
        model.reduce_motion |= cx.reduce_motion();
        let viewport = window.viewport_size();
        let layout = Layout::new(viewport.width.into(), viewport.height.into()).for_model(&model);
        let now = Instant::now();
        let dispatch: Dispatch = Rc::new(dispatch);
        let mut state = self.state.borrow_mut();
        if state.generation != model.generation || !model.loaded {
            *state = Interaction {
                generation: model.generation,
                consumed_buttons: std::mem::take(&mut state.consumed_buttons),
                ..Default::default()
            };
        }
        if !model.visible || !window.is_window_active() {
            state.cancel();
        }
        if model.hide_seekbar || !model.seekable || model.duration_ms.unwrap_or_default() == 0 {
            state.hover = None;
            state.pending = None;
            if state.dragging == Some(Track::Time) {
                state.dragging = None;
            }
        }
        if model.hide_transport {
            state.volume_hover = false;
            if state.dragging == Some(Track::Volume) {
                state.dragging = None;
            }
        }
        if model.hide_transport || layout.width >= 800. {
            state.flyout = false;
        }
        let scrubbing = state.dragging == Some(Track::Time);
        let position = state.position(&model, now);
        drop(state);

        let end = if model.visible { 1. } else { 0. };
        let fade = self.reveal.get_or_insert(Fade {
            start: now,
            from: end,
            visible: model.visible,
        });
        if model.reduce_motion {
            fade.from = end;
            fade.visible = model.visible;
        } else if fade.visible != model.visible {
            *fade = Fade {
                start: now,
                from: fade.sample(now),
                visible: model.visible,
            };
        }
        let opacity = fade.sample(now);
        if opacity != end {
            window.request_animation_frame();
        }
        let focus = self
            .focus
            .get_or_insert_with(|| cx.focus_handle().tab_stop(false));
        self.focused = model.visible && focus.contains_focused(window, cx);
        if model.hide_status {
            self.clock.width = 0.;
        } else {
            self.clock.update(&model, window);
        }
        let preview = preview::render(
            &model,
            layout,
            &self.state,
            now,
            window,
            &dispatch,
            self.clock.width,
        );
        let show_footer = (model.loaded || model.loading) && layout.footer_height(&model) > 0.;
        // Keep Flybar focus and opacity independent of both fading rows.
        self.flybar_focused = false;
        let flybar = model.flybar_visible.then(|| {
            let focus = self
                .flybar_focus
                .get_or_insert_with(|| cx.focus_handle().tab_stop(false));
            self.flybar_focused = focus.contains_focused(window, cx);
            controls::flybar(&model, layout, focus, &dispatch)
        });
        // The zero-size root receives every outside release in capture, even
        // if the clock or seekbar hides between press and release. A new press clears
        // stale ownership when Windows delivered the last release elsewhere.
        let down = self.state.clone();
        let mut root = div()
            .absolute()
            .top_0()
            .left_0()
            .size(px(0.))
            .on_mouse_down_out(move |event, _, _| {
                down.borrow_mut().consumed_buttons.remove(&event.button);
            });
        for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
            let up = self.state.clone();
            root = root.on_mouse_up_out(button, move |_, _, cx| {
                if up.borrow_mut().consumed_buttons.remove(&button) {
                    cx.stop_propagation();
                }
            });
        }
        if (model.hide_caption && !show_footer) || (opacity == 0. && !model.visible) {
            self.focused = false;
            return root.children(flybar).into_any_element();
        }

        // A zero-size focus scope avoids a focusable hitbox across the movie.
        // The absolute children occupy the viewport without intercepting film clicks.
        let offset = 4. * (1. - opacity);
        let mut overlay = div()
            .absolute()
            .top_0()
            .left_0()
            .size(px(0.))
            .id("transport")
            .tab_group()
            .track_focus(focus)
            .on_key_down(consume_activation)
            .typeset(Type::Label)
            .text_color(rgb(0xffffff))
            .opacity(opacity);
        if !model.hide_caption && !(scrubbing && layout.height < 260. && model.fullscreen) {
            overlay = overlay.child(header(&model, layout, offset, scrubbing, &dispatch));
        }
        if show_footer {
            // The hidden controls path paints the same glyphs and rails without
            // attaching pointer, scroll, focus or keyboard handlers.
            if model.loading {
                model.visible = false;
            }
            overlay = overlay
                .child(footer(
                    &model,
                    layout,
                    offset,
                    position,
                    &self.state,
                    &dispatch,
                    &self.clock,
                ).when(model.loading, |bar| bar.opacity(0.38)))
                .children(preview);
        }
        root.child(overlay).children(flybar).into_any_element()
    }
}

fn consume_activation(event: &gpui::KeyDownEvent, _: &mut Window, cx: &mut App) {
    // GPUI activates the focused button on key-up. Suppress the player shortcut.
    if !event.keystroke.modifiers.modified()
        && matches!(event.keystroke.key.as_str(), "enter" | "space")
    {
        cx.stop_propagation();
    }
}

fn header(m: &Model, l: Layout, offset: f32, scrubbing: bool, dispatch: &Dispatch) -> Div {
    let light = m.title_colors();
    let (background, text) = light.unwrap_or((m.scrim, 0xffffff));
    let tint = rgb(background);
    let background = if m.reduce_transparency {
        solid_background(tint)
    } else {
        // A dark caption needs a light backing across both lines, even
        // over black frames. Start its fade just below the title row.
        let start = if light.is_some() {
            linear_color_stop(tint, 48. / 88.)
        } else {
            linear_color_stop(tint.opacity(0.72), 0.)
        };
        linear_gradient(180., start, linear_color_stop(tint.opacity(0.), 1.))
    };
    let mut row = div()
        .absolute()
        .top(px(-offset))
        .left_0()
        .w(px(l.width))
        .h(px(48.))
        .flex()
        .items_center()
        .when(light.is_some(), |row| row.text_color(rgb(text)))
        .when(!m.hide_backdrop, |row| {
            row.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .h(px(if m.reduce_transparency { 48. } else { 88. }))
                    .bg(background),
            )
        });
    let mut name = div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .items_center()
        .pl(px(24.))
        .pr(px(if m.flybar_visible { 8. } else { 24. }))
        .when(m.visible && !m.fullscreen, |el| {
            el.occlude().window_control_area(WindowControlArea::Drag)
        });
    if !scrubbing || l.height >= 260. {
        let line = |id: &'static str, text: &str, role| {
            let label = text.replace(['\r', '\n'], " ");
            div()
                .id(id)
                .debug_selector(move || id.to_owned())
                .w_full()
                .truncate()
                .text_ellipsis_middle()
                .typeset(role)
                .child(label.clone())
                .when(m.visible, |d| hint(d, label, String::new(), m.scrim))
        };
        name = name.child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .max_w_full()
                .child(line("transport-title", &m.title, Type::WindowTitle))
                .when(!m.media_title.is_empty(), |column| {
                    column.child(
                        line("transport-media-title", &m.media_title, Type::Help)
                            .text_color(rgb(text).opacity(0.74)),
                    )
                }),
        );
    }
    row = row.child(name);
    if m.flybar_visible {
        row = row.child(div().flex_none().w(px(controls::FLYBAR_RIGHT_SPACE)));
    } else if !m.fullscreen {
        for action in [Action::Minimize, Action::Maximize, Action::Close] {
            row = row.child(button(action, m, l, dispatch));
        }
    }
    row
}

fn footer(
    m: &Model,
    l: Layout,
    offset: f32,
    position: u64,
    state: &Shared,
    dispatch: &Dispatch,
    clock: &ClockLabel,
) -> Div {
    let tint = rgb(m.scrim);
    let height = l.footer_height(m);
    let fade = if l.compact { 30. } else { 68. };
    let fill = if m.reduce_transparency {
        solid_background(tint)
    } else {
        linear_gradient(
            180.,
            linear_color_stop(tint.opacity(0.), 0.),
            linear_color_stop(tint.opacity(0.84), fade / (height + fade)),
        )
    };
    let h = if m.reduce_transparency {
        height
    } else {
        height + fade
    };
    let mut footer = div()
        .absolute()
        .left_0()
        .top(px(l.height - h + offset))
        .w(px(l.width))
        .h(px(h))
        .when(!m.hide_backdrop, |bar| bar.bg(fill));
    let duration = m.duration_ms.unwrap_or_default();
    if !m.hide_status {
        let status_bottom = l.status_bottom(m);
        footer = footer.child(controls::time_button(clock, m, l, state, dispatch));
        if let Some(stats) = &m.torrent {
            footer = footer.child(controls::torrent_status(m, stats, l, dispatch));
        } else if !m.quality.is_empty() {
            let width = l.rail_width() - if l.width < 540. { 0. } else { clock.width + 12. };
            footer = footer.child(controls::quality(m, l, width.max(0.), dispatch));
        } else if !m.transfer.is_empty() {
            let narrow = l.width < 520.;
            let width = if narrow {
                l.rail_width()
            } else {
                (l.rail_width() - clock.width - 12.).max(0.)
            };
            footer = footer.child(
                div()
                    .debug_selector(|| "transport-transfer".to_owned())
                    .absolute()
                    .right(px(l.inset))
                    .bottom(px(status_bottom + if narrow { 22. } else { 0. }))
                    .typeset(Type::Speed)
                    .max_w(px(width))
                    .truncate()
                    .whitespace_nowrap()
                    .child(m.transfer.clone()),
            );
        }
    }
    if !m.hide_seekbar {
        let timeline = Rail {
            track: Track::Time,
            width: l.rail_width(),
            value: position.min(duration),
            max: duration,
        };
        footer = footer.child(
            div()
                .absolute()
                .left(px(l.inset))
                .bottom(px(l.track - 14.))
                .when(l.repeat_gap > 0., |bar| {
                    bar.child(rail::repeat_overlay(m, timeline.width))
                })
                .child(timeline.render(m, state, dispatch)),
        );
    }
    if m.hide_transport {
        return footer;
    }
    let row = || {
        div()
            .absolute()
            .bottom(px(l.controls - l.play_size() / 2.))
            .h(px(l.play_size()))
            .flex()
            .items_center()
            .gap(px(l.gap))
    };
    let mut center = row().left(px((l.width - l.group_width()) / 2.));
    for action in [
        Action::Previous,
        Action::Back10,
        Action::TogglePlay,
        Action::Forward10,
        Action::Next,
    ] {
        if l.full || !matches!(action, Action::Previous | Action::Next) {
            center = center.child(button(action, m, l, dispatch));
        }
    }
    let mut right = row().right(px(l.inset));
    if l.width >= 640. && m.gpu_decoding {
        right = right.child(controls::gpu_chip(m));
    }
    let first = if l.full {
        Action::Subtitles
    } else {
        Action::More
    };
    right = right.child(button(first, m, l, dispatch));
    if l.settings {
        right = right
            .child(button(Action::Settings, m, l, dispatch))
            .child(button(Action::Fullscreen, m, l, dispatch));
    }
    let mut left = row().left(px(l.inset)).id("transport-audio");
    let volume = Rail {
        track: Track::Volume,
        width: 104.,
        value: u64::from(m.volume.min(100)),
        max: 100,
    };
    if m.visible {
        left = left.occlude().on_scroll(wheel(dispatch));
    }
    left = left.child(button(Action::ToggleMute, m, l, dispatch));
    if l.width >= 800. {
        left = left.child(volume.render(m, state, dispatch));
    } else if m.visible {
        let audio = state.clone();
        left = left.on_mouse_move(move |_, window, _| {
            let mut s = audio.borrow_mut();
            if !s.flyout && s.dragging.is_none() {
                s.flyout = true;
                window.refresh();
            }
        });
        if state.borrow().flyout {
            // A bridge over the mute target keeps the flyout open during diagonal movement.
            left = left
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .bottom(px(l.play_size() - 4.))
                        .p(px(12.))
                        .py(px(5.))
                        .rounded(px(10.))
                        .bg(tint)
                        .shadow_md()
                        .occlude()
                        .on_scroll(wheel(dispatch))
                        .child(volume.render(m, state, dispatch)),
                )
                .child(controls::flyout_exit(state.clone()));
        }
    }
    footer.child(left).child(center).child(right)
}
