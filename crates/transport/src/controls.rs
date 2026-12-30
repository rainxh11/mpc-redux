//! Adapted from GPUiKit 0.9.0 src/elements/icon_button.rs under MIT.
//! See ../LICENSE-GPUIKIT-MIT. The host owns selection and action state.
use super::*;
use gpui::{
    Bounds, BoxShadow, Hsla, MouseButton, MouseExitEvent, MouseMoveEvent, Role, ScrollEvent,
    SharedString, Stateful, StyleRefinement, black, canvas, point, size, svg, white,
};

struct Hint {
    label: String,
    key: String,
    scrim: u32,
}

// A fill layer lets the glyph and the focus ring stay sharp during a transition.
#[derive(IntoElement)]
struct ButtonFill {
    close: bool,
    hover_ink: Hsla,
    radius: f32,
    instant: bool,
}

struct Tint {
    from: f32,
    to: f32,
    start: Instant,
    duration: f32,
}

impl Tint {
    fn sample(&self) -> f32 {
        let t = self.start.elapsed().as_secs_f32() * 1000. / self.duration;
        if t >= 1. {
            return self.to;
        }
        self.from + (self.to - self.from) * ease(t, self.to > self.from)
    }
}

impl RenderOnce for ButtonFill {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let hover = if self.close { 1. } else { 0.09 };
        let press = if self.close { 0.88 } else { 0.15 };
        let color = if self.close {
            rgb(0xb42336).into()
        } else {
            self.hover_ink
        };
        let layer = div()
            .absolute()
            .inset_0()
            .rounded(px(self.radius))
            .id("fill");
        if self.instant {
            return layer
                .hover(|el| el.bg(color.opacity(hover)))
                .active(|el| el.bg(color.opacity(press)));
        }
        let state = window.use_state(cx, |_, _| Tint {
            from: 0.,
            to: 0.,
            start: Instant::now(),
            duration: 90.,
        });
        let tint = state.read(cx);
        let alpha = tint.sample();
        if alpha != tint.to {
            window.request_animation_frame();
        }
        let animate = |target: f32, duration: f32| {
            let state = state.clone();
            move |cx: &mut App| {
                state.update(cx, |t, cx| {
                    if t.to != target {
                        *t = Tint {
                            from: t.sample(),
                            to: target,
                            start: Instant::now(),
                            duration,
                        };
                        cx.notify();
                    }
                })
            }
        };
        let enter = animate(hover, 90.);
        let leave = animate(0., 90.);
        let down = animate(press, 60.);
        let up = animate(hover, 60.);
        let outside = animate(0., 60.);
        layer
            .bg(color.opacity(alpha))
            .on_hover(move |inside, _, cx| if *inside { enter(cx) } else { leave(cx) })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| down(cx))
            .on_mouse_up(MouseButton::Left, move |_, _, cx| up(cx))
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| outside(cx))
    }
}

impl Render for Hint {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(7.))
            .px(px(10.))
            .py(px(5.))
            .bg(rgb(self.scrim))
            .border_1()
            .border_color(white().opacity(0.14))
            .max_w((window.viewport_size().width - px(24.)).max(px(36.)))
            .shadow_md()
            .typeset(Type::Tooltip)
            .text_color(white())
            .child(self.label.clone())
            .when(!self.key.is_empty(), |el| {
                el.child(
                    div()
                        .typeset(Type::Tooltip)
                        .text_color(white().opacity(0.78))
                        .child(self.key.clone()),
                )
            })
    }
}

pub(super) fn hint(el: Stateful<Div>, label: String, key: String, scrim: u32) -> Stateful<Div> {
    el.tooltip_show_delay(Duration::from_millis(450))
        .tooltip(move |_, cx| {
            cx.new(|_| Hint {
                label: label.clone(),
                key: key.clone(),
                scrim,
            })
            .into()
        })
}

pub(super) fn ring(s: StyleRefinement, accent: u32) -> StyleRefinement {
    let shadow = |radius, color| BoxShadow::new(px(0.), px(0.), color).spread_radius(px(radius));
    s.shadow(vec![
        shadow(5., black().opacity(0.8)),
        shadow(4., rgb(accent).into()),
        shadow(2., black().opacity(0.85)),
    ])
}

pub(super) fn time_button(
    clock: &ClockLabel,
    m: &Model,
    layout: Layout,
    state: &Shared,
    dispatch: &Dispatch,
) -> Stateful<Div> {
    let id = "transport-time";
    let label = div()
        .id(id)
        .debug_selector(|| id.to_owned())
        .absolute()
        .left(px(layout.inset))
        .bottom(px(layout.status_bottom(m)))
        .typeset(Type::ElapsedTotal)
        .w(px(clock.width.min(layout.rail_width())))
        .truncate()
        .child(clock.text.clone());
    if !m.visible {
        return label;
    }
    let press = state.clone();
    let mouse = dispatch.clone();
    let toggle = dispatch.clone();
    let invoke = dispatch.clone();
    let menu = dispatch.clone();
    label
        .occlude()
        .role(Role::Button)
        .accessibility_id(id)
        .aria_label(clock.name.clone())
        .aria_description("Toggle elapsed or remaining time. Right-click for time options.")
        .cursor_pointer()
        .tab_index(0)
        .focus_visible(|s| ring(s, m.accent))
        .capture_any_mouse_down(move |event, window, cx| {
            let action = match event.button {
                MouseButton::Left => Action::ToggleRemainingTime,
                MouseButton::Right => Action::TimeMenu,
                _ => return,
            };
            window.prevent_default();
            cx.stop_propagation();
            press.borrow_mut().consumed_buttons.insert(event.button);
            mouse(action, window, cx);
        })
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            if !matches!(event, gpui::ClickEvent::Mouse(_)) {
                toggle(Action::ToggleRemainingTime, window, cx);
            }
        })
        .on_a11y_action(gpui::AccessibleAction::Click, move |_, window, cx| {
            invoke(Action::ToggleRemainingTime, window, cx)
        })
        .on_a11y_action(
            gpui::AccessibleAction::ShowContextMenu,
            move |_, window, cx| menu(Action::TimeMenu, window, cx),
        )
}

pub(super) fn quality(m: &Model, l: Layout, width: f32, dispatch: &Dispatch) -> Stateful<Div> {
    let accent = rgb(m.accent);
    let mut button = div()
        .id("quality-button")
        .debug_selector(|| "quality-button".into())
        .absolute().right(px(l.inset)).bottom(px(l.quality_bottom(m)))
        .h(px(26.)).max_w(px(width)).flex().items_center().gap(px(5.))
        .px(px(8.)).rounded(px(6.)).typeset(Type::Speed).text_color(accent)
        .child(div().min_w_0().truncate().child(m.quality.clone()))
        .child(svg().path("icons/chevron-up.svg").size(px(14.)).flex_none().text_color(accent));
    if m.visible {
        let click = dispatch.clone();
        let invoke = dispatch.clone();
        button = button.occlude().cursor_pointer().role(Role::Button)
            .aria_label(format!("Video quality: {}", m.quality))
            .accessibility_id("quality-button").tab_index(0)
            .hover(move |d| d.bg(accent.opacity(0.23)))
            .focus_visible(|s| ring(s, m.accent))
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                click(Action::Quality, window, cx);
            })
            .on_a11y_action(gpui::AccessibleAction::Click, move |_, window, cx| {
                invoke(Action::Quality, window, cx)
            });
    }
    button
}

pub(super) fn torrent_status(
    m: &Model,
    stats: &TorrentStatus,
    layout: Layout,
    dispatch: &Dispatch,
) -> Div {
    let narrow = layout.width < 540.;
    let stacked = layout.torrent_offset() > 0.;
    let accent = rgb(m.accent);
    let glyph = |name: &'static str, size: f32| {
        svg()
            .path(name)
            .size(px(size))
            .flex_none()
            .text_color(accent)
    };
    let rate = |icon, speed: &String| {
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(glyph(icon, 16.))
            .child(speed.clone())
    };
    let limited = stats.limit.is_some();
    let label = format!(
        "Download limit: {}",
        stats.limit.as_deref().unwrap_or("Unlimited")
    );
    let mut limit = div()
        .id("torrent-limit-button")
        .debug_selector(|| "torrent-limit-button".into())
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(5.))
        .px(px(if narrow { 4. } else { 8. }))
        .h(px(26.))
        .rounded(px(6.))
        .text_color(accent)
        .when(limited, |d| d.bg(accent.opacity(0.13)))
        .child(glyph(
            if limited {
                "icons/speed-limited.svg"
            } else {
                "icons/speed-unlimited.svg"
            },
            19.,
        ))
        .when_some(stats.limit.clone(), |d, text| d.child(text));
    if m.visible {
        let click = dispatch.clone();
        let invoke = dispatch.clone();
        limit = limit
            .occlude()
            .cursor_pointer()
            .role(Role::Button)
            .aria_label(label)
            .accessibility_id("torrent-limit-button")
            .tab_index(0)
            .hover(move |d| d.bg(accent.opacity(0.23)))
            .focus_visible(|s| ring(s, m.accent))
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                click(Action::TorrentLimit, window, cx);
            })
            .on_a11y_action(gpui::AccessibleAction::Click, move |_, window, cx| {
                invoke(Action::TorrentLimit, window, cx)
            });
        if !m.hide_tooltip {
            limit = hint(
                limit,
                "Set download speed limit".into(),
                String::new(),
                m.scrim,
            );
        }
    }
    let row = |offset: f32| {
        div()
            .absolute()
            .right(px(layout.inset))
            .bottom(px(layout.status_bottom(m) + offset))
            .flex()
            .items_center()
            .h(px(26.))
            .gap(px(if narrow { 8. } else { 16. }))
            .whitespace_nowrap()
    };
    let peers = div().child(stats.connections.clone());
    let size = div()
        .text_color(white().opacity(0.85))
        .child(m.transfer.clone());
    let mut status = div().absolute().inset_0().typeset(Type::Speed);
    let mut rates = row(layout.torrent_offset()).debug_selector(|| "transport-transfer".to_owned());
    if stacked {
        status = status.child(
            row(if narrow { 24. } else { 0. })
                .child(size)
                .when(narrow, |d| d.child(stats.connections.clone())),
        );
    } else {
        rates = rates.child(size);
    }
    rates = rates
        .when(!narrow, |d| d.child(peers))
        .child(rate("icons/arrow-down.svg", &stats.download))
        .child(rate("icons/arrow-up.svg", &stats.upload))
        .child(limit);
    status.child(rates)
}

pub(super) fn gpu_chip(m: &Model) -> impl IntoElement {
    div()
        .id("transport-gpu")
        .debug_selector(|| "transport-gpu".to_owned())
        .flex_none()
        .typeset(Type::Tooltip)
        .whitespace_nowrap()
        .px(px(8.))
        .py(px(3.))
        .rounded_full()
        .bg(rgb(m.accent))
        .text_color(rgb(m.ink))
        .when(m.visible, |el| {
            el.role(Role::Status)
                .accessibility_id("transport-gpu")
                .aria_label("GPU video decoding active")
        })
        .child("GPU")
}

const FLYBAR_TARGET: f32 = 36.;
const FLYBAR_GAP: f32 = 8.;
const FLYBAR_PAD: f32 = 4.;
const FLYBAR_WIDTH: f32 = 7. * FLYBAR_TARGET + 2. * (FLYBAR_GAP + FLYBAR_PAD);
pub(super) const FLYBAR_RIGHT_SPACE: f32 = FLYBAR_WIDTH + 12.;

pub(super) fn flybar(
    m: &Model,
    layout: Layout,
    focus: &FocusHandle,
    dispatch: &Dispatch,
) -> Stateful<Div> {
    use super::Action::*;
    let opacity = if m.reduce_transparency { 1. } else { 0.9 };
    let mut row = div()
        .id("flybar")
        .debug_selector(|| "flybar".to_owned())
        .role(Role::Toolbar)
        .accessibility_id("flybar")
        .aria_label("Flybar")
        .tab_group()
        .track_focus(focus)
        .on_key_down(consume_activation)
        .absolute()
        .left(px(layout.width - FLYBAR_RIGHT_SPACE))
        .top(px(4.))
        .w(px(FLYBAR_WIDTH))
        .h(px(FLYBAR_TARGET + 2. * FLYBAR_PAD))
        .flex()
        .items_center()
        .p(px(FLYBAR_PAD - 1.))
        .rounded(px(12.))
        .border_1()
        .border_color(white().opacity(0.14))
        .bg(rgb(m.scrim).opacity(opacity))
        .occlude()
        .on_any_mouse_down(|_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        });
    for action in [
        ToggleFlybarPin,
        Settings,
        Properties,
        Fullscreen,
        Minimize,
        Maximize,
        Close,
    ] {
        if matches!(action, Settings | Fullscreen) {
            row = row.child(
                div()
                    .flex_none()
                    .w(px(FLYBAR_GAP))
                    .flex()
                    .justify_center()
                    .child(div().w(px(1.)).h(px(18.)).bg(white().opacity(0.14))),
            );
        }
        row = row.child(icon_button(action, m, layout, dispatch, true));
    }
    row
}

pub(super) fn button(
    action: Action,
    m: &Model,
    layout: Layout,
    dispatch: &Dispatch,
) -> Stateful<Div> {
    icon_button(action, m, layout, dispatch, false)
}

pub(super) fn icon_colors(
    m: &Model,
    action: Action,
    flybar: bool,
    disabled: bool,
) -> (Hsla, Option<Hsla>) {
    use super::Action::*;
    let (face, outline) = if flybar {
        let pinned = action == ToggleFlybarPin && m.flybar_pinned;
        (
            if pinned {
                rgb(m.accent).into()
            } else {
                white()
            },
            None,
        )
    } else if matches!(action, Minimize | Maximize | Close) {
        (
            m.title_colors()
                .map_or_else(white, |(_, text)| rgb(text).into()),
            None,
        )
    } else {
        let face = m.icon_face.map_or_else(white, |face| rgb(face).into());
        (face, m.icon_outline.map(|outline| Hsla::from(rgb(outline))))
    };
    if disabled {
        // Four overlapping outline samples must also read as disabled.
        (face.opacity(0.45), outline.map(|color| color.opacity(0.12)))
    } else {
        (face, outline)
    }
}

fn icon_outline(path: SharedString, ink: f32, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            // Sample the same cached monochrome mask one physical pixel
            // in each direction. The centered face paints over the interior.
            let step = px(1. / window.scale_factor());
            for offset in [
                point(-step, px(0.)),
                point(step, px(0.)),
                point(px(0.), -step),
                point(px(0.), step),
            ] {
                let glyph = Bounds::centered_at(bounds.center() + offset, size(px(ink), px(ink)));
                if window
                    .paint_svg(glyph, path.clone(), None, Default::default(), color, cx)
                    .is_err()
                {
                    break;
                }
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

fn icon_button(
    action: Action,
    m: &Model,
    layout: Layout,
    dispatch: &Dispatch,
    flybar: bool,
) -> Stateful<Div> {
    use super::Action::*;
    let playlist = m.chapters.is_empty();
    let seek = m.seekable && m.duration_ms.unwrap_or_default() > 0;
    let (id, label, key, disabled) = match action {
        TogglePlay if m.ended => ("replay", "Replay", "Space", false),
        TogglePlay if m.playing => ("pause", "Pause", "Space", false),
        TogglePlay => ("play", "Play", "Space", false),
        Back10 => (
            "back-10",
            "Back 10 seconds",
            "←",
            !seek || m.position_ms == 0,
        ),
        Forward10 => (
            "forward-10",
            "Forward 10 seconds",
            "→",
            !seek || m.duration_ms.is_some_and(|ms| ms <= m.position_ms),
        ),
        Previous => (
            "previous",
            if playlist {
                "Previous playlist item"
            } else {
                "Previous chapter"
            },
            "",
            !m.can_previous,
        ),
        Next => (
            "next",
            if playlist {
                "Next playlist item"
            } else {
                "Next chapter"
            },
            "",
            !m.can_next,
        ),
        ToggleMute if m.muted => ("mute", "Unmute", "M", false),
        ToggleMute => ("volume", "Mute", "M", false),
        Fullscreen if m.fullscreen => ("exit-fullscreen", "Exit fullscreen", "Enter", false),
        Fullscreen => ("fullscreen", "Fullscreen", "Enter", false),
        Subtitles => ("subtitles", "Subtitles", "", false),
        ToggleFlybarPin if m.flybar_pinned => ("lock", "Unlock Flybar", "", false),
        ToggleFlybarPin => ("unlock", "Lock Flybar", "", false),
        Properties => ("properties", "Properties", "", !m.loaded),
        Settings => ("settings", "Settings", "Ctrl+,", false),
        More => ("more", "More controls", "", false),
        Maximize if m.maximized => ("restore", "Restore", "", false),
        Maximize => ("maximize", "Maximize", "", false),
        Minimize => ("minimize", "Minimize", "", false),
        Close => ("close", "Close", "Alt+F4", false),
        _ => unreachable!("non-button command"),
    };
    let key = m
        .shortcuts
        .iter()
        .find(|(a, _)| *a == action)
        .map(|(_, key)| key.clone())
        .unwrap_or_else(|| key.to_owned());
    // The Flybar must dispatch even window commands through the player.
    // Native caption hit tests can redirect these clicks to Windows instead.
    let caption = match action {
        _ if flybar => None,
        Minimize => Some(WindowControlArea::Min),
        Maximize => Some(WindowControlArea::Max),
        Close => Some(WindowControlArea::Close),
        _ => None,
    };
    let (width, height, ink) = if flybar {
        let ink = if matches!(action, Minimize | Maximize | Close) {
            16.
        } else {
            20.
        };
        (FLYBAR_TARGET, FLYBAR_TARGET, ink)
    } else if caption.is_some() {
        (46., 48., 16.)
    } else {
        let target = if action == TogglePlay {
            layout.play_size()
        } else {
            layout.button
        };
        (target, target, target - 16.)
    };
    let path: SharedString = format!("icons/{id}.svg").into();
    let radius = if caption.is_some() { 0. } else { 8. };
    let stable_id = match action {
        TogglePlay => "play",
        ToggleFlybarPin => "lock",
        Maximize => "maximize",
        Fullscreen => "fullscreen",
        ToggleMute => "mute",
        _ => id,
    };
    let scope = if flybar { "flybar" } else { "transport" };
    let active = flybar || m.visible;
    let (color, outline) = icon_colors(m, action, flybar, disabled);
    let light_close = active && action == Close && !flybar && m.title_colors().is_some();
    let mut el = div()
        .id(stable_id)
        .debug_selector(|| format!("{scope}-{stable_id}"))
        .w(px(width))
        .h(px(height))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(radius))
        .when(light_close, |el| el.group("caption-close"))
        .when(active && !disabled, |el| {
            el.child(ButtonFill {
                close: action == Close,
                hover_ink: if caption.is_some() { color } else { white() },
                radius,
                instant: m.reduce_motion,
            })
        })
        .when_some(outline, |el, color| {
            el.child(icon_outline(path.clone(), ink, color))
        })
        .child(
            svg()
                .path(path)
                .size(px(ink))
                .text_color(color)
                .when(light_close, |icon| {
                    icon.group_hover("caption-close", |s| s.text_color(white()))
                }),
        );
    if !active {
        return el;
    }
    let name = if disabled {
        format!("{label} unavailable")
    } else if action == ToggleMute {
        format!("{label} · {}%", m.volume.min(100))
    } else {
        label.to_owned()
    };
    let press = (action == TogglePlay && !disabled).then(|| dispatch.clone());
    el = hint(el, name.clone(), key.clone(), m.scrim)
        .role(Role::Button)
        .accessibility_id(format!("{scope}-{}", if flybar { stable_id } else { id }))
        .aria_label(name)
        .when(action == ToggleFlybarPin, |el| {
            el.aria_label("Lock Flybar")
                .aria_toggled(m.flybar_pinned.into())
        })
        .when(!key.is_empty(), |el| el.aria_keyshortcuts(key))
        .when(action != ToggleMute, |el| el.occlude())
        .when_some(caption, |el, area| el.window_control_area(area))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
            if let Some(dispatch) = &press {
                dispatch(TogglePlay, window, cx);
            }
        });
    if disabled {
        return el.cursor_not_allowed();
    }
    let dispatch = dispatch.clone();
    el.tab_index(0)
        .focus_visible(|s| ring(s, m.accent))
        .cursor_pointer()
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            // Keyboard and accessibility activations have no mouse-down.
            if action != TogglePlay || !matches!(event, gpui::ClickEvent::Mouse(_)) {
                dispatch(action, window, cx);
            }
        })
}

pub(super) fn wheel(dispatch: &Dispatch) -> impl Fn(&ScrollEvent, &mut Window, &mut App) + 'static {
    let dispatch = dispatch.clone();
    move |event, window, cx| {
        cx.stop_propagation();
        // GPUI for Windows maps Shift+wheel to horizontal line deltas.
        // The host can disambiguate a physical horizontal wheel and recover
        // the raw sign when system scroll settings scale the delta to zero.
        let dy = match event.delta {
            gpui::ScrollDelta::Lines(d) if event.modifiers.shift && d.y == 0. => d.x,
            gpui::ScrollDelta::Lines(d) => d.y,
            gpui::ScrollDelta::Pixels(d) => f32::from(d.y),
        };
        let direction = if dy > 0. {
            1
        } else if dy < 0. {
            -1
        } else {
            0
        };
        dispatch(Action::VolumeWheel(direction), window, cx);
    }
}

pub(super) fn flyout_exit(state: Shared) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let area = Bounds::new(
                bounds.origin - point(px(0.), px(34.)),
                size(px(128.), bounds.size.height + px(34.)),
            );
            let on_move = state.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, _| {
                if phase.capture() && !area.contains(&event.position) {
                    close_flyout(&on_move, window);
                }
            });
            window.on_mouse_event(move |_: &MouseExitEvent, phase, window, _| {
                if phase.capture() {
                    close_flyout(&state, window);
                }
            });
        },
    )
    .absolute()
    .left_0()
    .top_0()
    .size_full()
}

fn close_flyout(state: &Shared, window: &mut Window) {
    let mut s = state.borrow_mut();
    if s.flyout && s.dragging != Some(Track::Volume) {
        s.flyout = false;
        s.volume_hover = false;
        window.refresh();
    }
}
