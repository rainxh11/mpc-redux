//! Vendored source excerpts from GPUiKit 0.9.0, © 2024–2026 Nate Butler.
//! MIT, see LICENSE-MIT beside this file.
//! https://github.com/iamnbutler/gpuikit/tree/57551729cde74de87c3c2f4ed5e4cb98e719b099
//! Adaptations of src/elements/{switch,slider}.rs. Use the parent's state,
//! fixed DIP metrics, local color roles and GPUI 0.3 accessibility semantics.
//! No assets, theme globals, or toolkit initialization are required.

use super::{Theme, window::Settings};
use gpui::{prelude::*, *};
use std::{cell::Cell, rc::Rc};

mod input;
pub use input::Input;

/// Caption and track share one focus target, hit area and accessibility node.
pub fn switch_row(
    id: impl Into<ElementId>,
    label: String,
    caption: Div,
    on: bool,
    disabled: bool,
    reduce_motion: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let track_bg = if on { theme.accent } else { theme.raised };
    let track_border = if on { theme.accent } else { theme.edge };
    let thumb_bg = if on { theme.on_accent } else { theme.text };
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(10.))
        .py(px(7.))
        .min_h(px(46.))
        .rounded(px(8.))
        .border_2()
        .border_color(transparent_black())
        .role(Role::Switch)
        .debug_selector(|| label.clone())
        .aria_label(label)
        .aria_toggled(on.into())
        .when(!disabled, |this| {
            this.tab_index(0)
                .cursor_pointer()
                .focus_visible(|style| style.border_color(rgb(theme.accent)))
                .hover(|style| style.bg(rgb(theme.text).opacity(0.09)))
                .active(|style| style.bg(rgb(theme.text).opacity(0.15)))
        })
        .when(disabled, |this| this.cursor_not_allowed())
        .child(caption.flex_1().min_w_0())
        .child(
            div()
                .relative()
                .flex_none()
                .when(disabled, |d| d.opacity(0.45))
                .w(px(40.))
                .h(px(22.))
                .bg(rgb(track_bg))
                .border_1()
                .border_color(rgb(track_border))
                .rounded_full()
                .child(
                    div()
                        .absolute()
                        .top(px(2.))
                        .size(px(16.))
                        .bg(rgb(thumb_bg))
                        .rounded_full()
                        .shadow_sm()
                        .with_spring(
                            "thumb",
                            SpringAnimation::new(SpringConfig::new(4900., 140., 1.))
                                .to(px(if on { 20. } else { 2. }))
                                .with_epsilon(0.05)
                                .playback(if reduce_motion {
                                    SpringPlayback::Completed
                                } else {
                                    SpringPlayback::Running
                                }),
                            |knob, x| knob.left(x),
                        ),
                ),
        )
}

#[derive(Clone)]
pub struct Slider {
    track_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    dragging: Rc<Cell<bool>>,
    pub(crate) focus: FocusHandle,
}

impl Slider {
    const THUMB: f32 = 16.;

    pub fn new(cx: &mut App) -> Self {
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

    pub fn stop(&self) {
        self.dragging.set(false);
    }

    pub(crate) fn render(
        &self,
        label: &str,
        value: i32,
        (min, max): (i32, i32),
        theme: &Theme,
        cx: &Context<Settings>,
    ) -> Stateful<Div> {
        let entity = cx.entity();
        self.control(
            "range-slider",
            label,
            value,
            (min, max),
            theme,
            move |v, _, cx| {
                entity.update(cx, |this, cx| this.set_slider(v, cx));
            },
        )
    }

    pub fn control(
        &self,
        id: &'static str,
        label: &str,
        value: i32,
        (min, max): (i32, i32),
        theme: &Theme,
        change: impl Fn(i32, &mut Window, &mut App) + Clone + 'static,
    ) -> Stateful<Div> {
        let value = value.clamp(min, max);
        let percentage = (value - min) as f32 / (max - min) as f32;
        let radius = px(Self::THUMB / 2.);
        let slider = self.clone();
        let start = self.clone();
        let keyboard = change.clone();
        let press = change.clone();
        div()
            .id(id)
            .debug_selector(|| {
                if label == "Acrylic opacity" {
                    "opacity".into()
                } else {
                    format!("Adjust {label}")
                }
            })
            .track_focus(&self.focus)
            .role(Role::Slider)
            .aria_label(label.to_owned())
            .aria_numeric_value(value as f64)
            .aria_min_numeric_value(min as f64)
            .aria_max_numeric_value(max as f64)
            .aria_value(if label == "Acrylic opacity" {
                format!("{value}%")
            } else {
                value.to_string()
            })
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
            .on_key_down(move |event: &KeyDownEvent, w, cx| {
                let v = match event.keystroke.key.as_str() {
                    "left" | "down" => value - 1,
                    "right" | "up" => value + 1,
                    "pageup" => value + 5,
                    "pagedown" => value - 5,
                    "home" => min,
                    "end" => max,
                    _ => return,
                };
                keyboard(v.clamp(min, max), w, cx);
                cx.stop_propagation();
            })
            .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, w, cx| {
                start.dragging.set(true);
                if let Some(v) = start.value_from_position(e.position, min, max) {
                    press(v, w, cx);
                }
            })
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
                        window.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                            if phase != DispatchPhase::Bubble || !drag.dragging.get() {
                                return;
                            }
                            if !e.dragging() {
                                drag.stop();
                                return;
                            }
                            if let Some(value) = drag.value_from_position(e.position, min, max) {
                                change(value, w, cx);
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
