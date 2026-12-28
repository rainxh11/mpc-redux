//! Adapted from GPUiKit 0.9.0 src/elements/slider.rs (MIT; ../LICENSE-GPUIKIT-MIT).
//! Only the press belongs to the track. Register movement and release while painting
//! every frame, including the frame before the press, so a drag can end off-track.
use super::*;
use gpui::{
    AccessibleAction, Bounds, MouseButton, MouseMoveEvent, MouseUpEvent, Orientation, Pixels, Role,
    Stateful, accesskit, black, canvas, fill, point, size, white,
};
use std::cell::Cell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Track {
    Time,
    Volume,
}

#[derive(Clone, Copy)]
pub(super) struct Rail {
    pub track: Track,
    pub width: f32,
    pub value: u64,
    pub max: u64,
}

pub(super) use mpc_typography::clock;
pub(super) fn readout(m: &Model) -> String {
    mpc_typography::status_time(
        m.position_ms,
        m.duration_ms,
        m.live,
        m.zero_hours,
        m.remaining_time,
    )
}

pub(super) fn fraction(value: u64, max: u64) -> f64 {
    if max == 0 {
        0.
    } else {
        value.min(max) as f64 / max as f64
    }
}

pub(super) fn target(x: f32, left: f32, width: f32, max: u64) -> u64 {
    if width <= 0. || max == 0 {
        return 0;
    }
    let u = ((f64::from(x) - f64::from(left)) / f64::from(width)).clamp(0., 1.);
    (u * max as f64).round() as u64
}

pub(super) fn markers(m: &Model, width: f32) -> Vec<f32> {
    let duration = m.duration_ms.unwrap_or_default();
    if !m.chapter_markers || duration == 0 {
        return vec![];
    }
    let mut starts: Vec<_> = m
        .chapters
        .iter()
        .map(|(t, _)| *t)
        .filter(|t| *t > 0 && *t < duration)
        .collect();
    starts.sort_unstable();
    let mut ticks = vec![];
    for start in starts {
        let x = width * fraction(start, duration) as f32;
        if ticks.last().is_none_or(|last| x - last > 5.) {
            ticks.push(x);
        }
    }
    ticks
}

// Map verified file-relative intervals to track coverage. Keep gaps, combine
// overlapping intervals and bound draw calls for heavily fragmented streams.
pub(super) fn spans(input: &[(f64, f64)], width: f32, archive: bool) -> Vec<(f32, f32)> {
    let mut valid: Vec<_> = input
        .iter()
        .filter_map(|&(a, b)| {
            if !a.is_finite() || !b.is_finite() {
                return None;
            }
            let a = a.clamp(0., 1.);
            let b = b.clamp(0., 1.);
            let start = (a as f32 * width).round();
            let end = (b as f32 * width).round();
            // A small RAM window in a long film can be less than one pixel wide.
            if archive && a < b && start == end && width >= 1. {
                let left = start.min(width - 1.);
                return Some((left, left + 1.));
            }
            (end > start).then_some((start, end))
        })
        .collect();
    valid.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f32, f32)> = Vec::new();
    for (start, end) in valid {
        if let Some(last) = merged.last_mut()
            && start <= last.1
        {
            last.1 = last.1.max(end);
        } else {
            merged.push((start, end));
        }
    }
    merged
}

// The hover thumb extends 8 DIP above center and the tooltip tip stops at 10.
// Keep the full RAM window visible between them, even behind the playhead.
pub(super) fn archive_strip(bounds: Bounds<Pixels>, start: f32, end: f32) -> Bounds<Pixels> {
    Bounds::new(
        point(bounds.origin.x + px(start), bounds.center().y - px(10.)),
        size(px(end - start), px(1.)),
    )
}

// Keep the seek hitbox fixed. The labels occupy 16 DIP above its top edge,
// with clearance for the preview caret and the archive line at center - 10.
pub(super) const REPEAT_GAP: f32 = 24.;
const BADGE: f32 = 16.;

fn badge_centers(points: [Option<f32>; 2], width: f32) -> [Option<f32>; 2] {
    let [Some(a), Some(b)] = points else {
        return points;
    };
    let half = (BADGE + 2.) / 2.;
    if (b - a).abs() >= 2. * half {
        return points;
    }
    // Only the labels spread apart. Allow 4 DIP of the rail's side inset
    // to keep the pointers short when both endpoints land on one edge.
    let limit = (half - 4.).min(width / 2.);
    let mid = ((a + b) / 2.).clamp(limit, width - limit);
    let delta = if a <= b { half } else { -half };
    [Some(mid - delta), Some(mid + delta)]
}

pub(super) fn repeat_overlay(m: &Model, width: f32) -> Div {
    let duration = m.duration_ms.unwrap_or_default();
    let points = m
        .repeat_points()
        .map(|t| t.map(|t| width * fraction(t, duration) as f32));
    let centers = badge_centers(points, width);
    let accent = rgb(m.accent);
    let mut layer = div()
        .absolute()
        .left_0()
        .top(px(-18.))
        .w(px(width))
        .h(px(21.));
    if let [Some(a), Some(b)] = points
        && a < b
    {
        layer = layer.child(
            div()
                .absolute()
                .left(px(a))
                .bottom_0()
                .w(px(b - a))
                .h(px(2.))
                .rounded(px(1.))
                .bg(accent.opacity(0.6)),
        );
    }
    for (i, (label, id)) in [("A", "transport-repeat-a"), ("B", "transport-repeat-b")]
        .into_iter()
        .enumerate()
    {
        let (Some(x), Some(center)) = (points[i], centers[i]) else {
            continue;
        };
        layer = layer
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let mut pointer = gpui::PathBuilder::fill();
                        pointer.move_to(bounds.origin + point(px(center - 4.), px(BADGE - 1.)));
                        pointer.line_to(bounds.origin + point(px(center + 4.), px(BADGE - 1.)));
                        pointer.line_to(point(bounds.left() + px(x), bounds.bottom()));
                        pointer.close();
                        if let Ok(path) = pointer.build() {
                            window.paint_path(path, accent);
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .debug_selector(move || id.to_owned())
                    .left(px(center - BADGE / 2.))
                    .top_0()
                    .size(px(BADGE))
                    .rounded(px(4.))
                    .bg(accent)
                    .text_color(rgb(m.ink))
                    .typeset(Type::Tooltip)
                    .text_center()
                    .child(label),
            );
    }
    layer
}

impl Rail {
    fn action(self, value: u64) -> Action {
        match self.track {
            Track::Time => Action::Seek(value.min(self.max)),
            Track::Volume => Action::SetVolume(value.min(100) as u8),
        }
    }

    fn step(self, increase: bool) -> Action {
        let by = if self.track == Track::Volume {
            5
        } else {
            10_000
        };
        self.action(if increase {
            self.value.saturating_add(by)
        } else {
            self.value.saturating_sub(by)
        })
    }

    pub fn render(self, m: &Model, state: &Shared, dispatch: &Dispatch) -> Stateful<Div> {
        let time = self.track == Track::Time;
        let enabled = m.visible && self.max > 0 && (!time || m.seekable);
        let ticks = if time { markers(m, self.width) } else { vec![] };
        let verified = if time {
            spans(&m.availability, self.width, m.archive_buffer)
        } else {
            vec![]
        };
        let s = state.borrow();
        let hot = enabled
            && (s.dragging == Some(self.track)
                || if time {
                    s.hover.is_some()
                } else {
                    s.volume_hover
                });
        let progress = if !time && s.dragging == Some(self.track) {
            s.target
        } else {
            self.value
        };
        drop(s);
        let accent = rgb(m.accent);
        let archive = time && m.archive_buffer;
        let view = state.clone();
        let callback = dispatch.clone();
        let origin = Rc::new(Cell::new(px(0.)));
        let left = origin.clone();
        let id = if time {
            "transport-seek"
        } else {
            "transport-volume"
        };
        let mut el = div()
            .id(id)
            .debug_selector(|| id.to_owned())
            .relative()
            .w(px(self.width))
            .h(px(28.))
            .flex_none()
            .rounded(px(6.))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        left.set(bounds.origin.x);
                        let center = bounds.center().y;
                        let width = f32::from(bounds.size.width);
                        let x = width * fraction(progress, self.max) as f32;
                        let rect = |x: f32, w: f32, h: f32| {
                            Bounds::new(
                                point(bounds.origin.x + px(x), center - px(h / 2.)),
                                size(px(w), px(h)),
                            )
                        };
                        let height = if hot { 5. } else { 3. };
                        window.paint_quad(
                            fill(rect(0., width, height), white().opacity(0.38))
                                .corner_radii(px(height / 2.)),
                        );
                        for (a, b) in verified {
                            if archive {
                                window.paint_quad(fill(archive_strip(bounds, a, b), accent));
                            }
                            window.paint_quad(
                                fill(rect(a, b - a, height), accent.opacity(0.46))
                                    .corner_radii(px(height / 2.)),
                            );
                        }
                        if x > 0. {
                            window.paint_quad(
                                fill(rect(0., x, height), accent).corner_radii(px(height / 2.)),
                            );
                        }
                        let halo = 1. / window.scale_factor();
                        for x in ticks {
                            window.paint_quad(fill(
                                rect(x - 1. - halo, 2. + 2. * halo, 12. + 2. * halo),
                                black().opacity(0.78),
                            ));
                            window.paint_quad(fill(rect(x - 1., 2., 12.), white()));
                        }
                        if self.max > 0 {
                            let d = if hot { 16. } else { 12. };
                            window.paint_quad(
                                fill(rect(x - d / 2., d, d), accent).corner_radii(px(d / 2.)),
                            );
                        }
                        if enabled {
                            self.drag_handlers(bounds, view, callback, window);
                        }
                    },
                )
                .absolute()
                .size_full(),
            );
        if !m.visible {
            return el;
        }
        el = el
            .occlude()
            .role(Role::Slider)
            .accessibility_id(id)
            .aria_label(if time { "Playback position" } else { "Volume" })
            .aria_orientation(Orientation::Horizontal)
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(self.max as f64)
            .aria_numeric_value(self.value as f64)
            .aria_numeric_value_step(if time { 10000. } else { 5. })
            .aria_value(if time {
                readout(m)
            } else {
                format!("{}%", self.value)
            });
        if time {
            let press = state.clone();
            let left = origin.clone();
            let send = dispatch.clone();
            el = el.on_mouse_down(MouseButton::Middle, move |event, window, cx| {
                cx.stop_propagation();
                window.prevent_default();
                let mut s = press.borrow_mut();
                s.preview_pressed = true;
                if enabled && s.dragging.is_none() {
                    let value = target(
                        event.position.x.into(),
                        left.get().into(),
                        self.width,
                        self.max,
                    );
                    // An explicit preview toggle bypasses the passive hover delay.
                    s.hover = Some((value, Instant::now() - preview::HOVER_DELAY));
                }
                drop(s);
                send(Action::TogglePreview, window, cx);
                window.refresh();
            });
            let stamp = |t| format!("{}.{:03}", clock(t, self.max), t % 1000);
            el = match m.repeat_points() {
                [Some(a), Some(b)] => {
                    el.aria_description(format!("Repeat A at {}, B at {}", stamp(a), stamp(b)))
                }
                [Some(a), None] => el.aria_description(format!("Repeat A at {}", stamp(a))),
                [None, Some(b)] => el.aria_description(format!("Repeat B at {}", stamp(b))),
                _ => el,
            };
        }
        if !enabled {
            return hint(
                el.cursor_not_allowed()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                "Seeking unavailable".into(),
                String::new(),
                m.scrim,
            );
        }
        let press = state.clone();
        let update = dispatch.clone();
        let hover = state.clone();
        let leave = state.clone();
        let start = origin.clone();
        el = el
            .cursor_pointer()
            .tab_index(0)
            .focus_visible(|s| controls::ring(s, m.accent))
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                cx.stop_propagation();
                window.prevent_default();
                let value = target(
                    event.position.x.into(),
                    origin.get().into(),
                    self.width,
                    self.max,
                );
                let mut s = press.borrow_mut();
                s.dragging = Some(self.track);
                s.target = value;
                if time {
                    s.hover = Some((value, Instant::now()));
                }
                drop(s);
                if !time {
                    update(self.action(value), window, cx);
                }
                window.refresh();
            })
            .on_mouse_move(move |event, window, _| {
                let mut s = hover.borrow_mut();
                if s.dragging.is_some() || event.dragging() {
                    return;
                }
                if time {
                    let value = target(
                        event.position.x.into(),
                        start.get().into(),
                        self.width,
                        self.max,
                    );
                    if s.hover.is_some_and(|(at, _)| at == value) {
                        return;
                    }
                    let since = s.hover.map_or_else(Instant::now, |(_, t)| t);
                    s.hover = Some((value, since));
                } else if !s.volume_hover {
                    s.volume_hover = true;
                } else {
                    return;
                }
                window.refresh();
            })
            .on_hover(move |inside, window, _| {
                if !inside {
                    let mut s = leave.borrow_mut();
                    if s.dragging == Some(self.track) {
                        return;
                    }
                    if time {
                        s.hover = None;
                    } else {
                        s.volume_hover = false;
                    }
                    window.refresh();
                }
            });
        if !time {
            let send = dispatch.clone();
            el = el.on_scroll(move |ev, window, cx| wheel(ev, self.value as u8, &send, window, cx));
        }
        let send = dispatch.clone();
        el = el.on_key_down(move |event, window, cx| {
            if event.keystroke.modifiers.modified() {
                return;
            }
            let cmd = match event.keystroke.key.as_str() {
                "left" | "down" => self.step(false),
                "right" | "up" => self.step(true),
                "home" => self.action(0),
                "end" => self.action(self.max),
                "enter" => Action::Fullscreen,
                "space" => Action::TogglePlay,
                _ => return,
            };
            cx.stop_propagation();
            send(cmd, window, cx);
        });
        for (act, up) in [
            (AccessibleAction::Increment, true),
            (AccessibleAction::Decrement, false),
        ] {
            let send = dispatch.clone();
            el = el.on_a11y_action(act, move |_, window, cx| send(self.step(up), window, cx));
        }
        let send = dispatch.clone();
        el.on_a11y_action(AccessibleAction::SetValue, move |data, window, cx| {
            if let Some(accesskit::ActionData::NumericValue(n)) = data
                && n.is_finite()
            {
                send(self.action(n.round() as u64), window, cx);
            }
        })
    }

    fn drag_handlers(
        self,
        bounds: Bounds<Pixels>,
        state: Shared,
        dispatch: Dispatch,
        window: &mut Window,
    ) {
        let at = move |x: Pixels| {
            target(
                x.into(),
                bounds.origin.x.into(),
                bounds.size.width.into(),
                self.max,
            )
        };
        let drag = state.clone();
        let send = dispatch.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if !phase.capture() {
                return;
            }
            let mut s = drag.borrow_mut();
            if s.dragging != Some(self.track) {
                return;
            }
            if !event.dragging() {
                s.cancel();
                window.refresh();
                return;
            }
            let value = at(event.position.x);
            if s.target == value {
                return;
            }
            s.target = value;
            drop(s);
            if self.track == Track::Volume {
                send(self.action(value), window, cx);
            }
            window.refresh();
        });
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if !phase.capture() || event.button != MouseButton::Left {
                return;
            }
            let mut s = state.borrow_mut();
            let value = at(event.position.x);
            let sent = self.track == Track::Volume && s.target == value;
            let now = Instant::now();
            let Some(command) = self.release(&mut s, value, now, bounds.contains(&event.position))
            else {
                return;
            };
            drop(s);
            cx.stop_propagation();
            if self.track == Track::Time {
                let timeout = cx.background_executor().timer(Duration::from_millis(1500));
                window
                    .spawn(cx, async move |cx| {
                        timeout.await;
                        let _ = cx.update(|window, _| window.refresh());
                    })
                    .detach();
            }
            if !sent {
                dispatch(command, window, cx);
            }
            window.refresh();
        });
    }

    pub(super) fn release(
        self,
        s: &mut Interaction,
        value: u64,
        now: Instant,
        inside: bool,
    ) -> Option<Action> {
        if s.dragging != Some(self.track) {
            return None;
        }
        s.dragging = None;
        if self.track == Track::Time {
            s.pending = Some((value, now));
            s.hover = inside.then_some((value, now));
        } else if !inside {
            s.volume_hover = false;
            s.flyout = false;
        }
        Some(self.action(value))
    }
}
