//! Adapted from GPUiKit 0.9.0 elements/{button,progress,switch}.rs,
//! © 2024–2026 Nate Butler, MIT. See crates/preferences/src/gpuikit/LICENSE-MIT.
//! The text editor is shared directly with the player. Setup owns all state,
//! uses fixed DIP geometry and reads its Canopy color roles from the app.
use super::*;

pub fn input_field(
    input: &Entity<Input>,
    locked: bool,
    theme: Theme,
    window: &Window,
    cx: &App,
) -> Div {
    let state = input.read(cx);
    let focused = state.focus.is_focused(window);
    div()
        .flex_1()
        .min_w_0()
        .h(px(34.))
        .px(px(10.))
        .py(px(6.))
        .bg(rgb(theme.raised))
        .border_1()
        .rounded(px(8.))
        .border_color(rgb(if focused && !locked {
            theme.accent
        } else {
            theme.edge
        }))
        .when(!locked, |s| s.child(input.clone()))
        .when(locked, |s| {
            s.text_color(rgb(theme.muted))
                .truncate()
                .child(state.content.clone())
        })
}

pub fn button(
    id: &'static str,
    label: &'static str,
    disabled: bool,
    action: impl Fn(&mut Setup, &mut Window, &mut Context<Setup>) + 'static,
    cx: &Context<Setup>,
) -> Stateful<Div> {
    let p = *cx.global::<Theme>();
    let (bg, hover, active, fg, ring) = if matches!(id, "install" | "finish") {
        (p.accent, p.text, p.muted, p.ink, p.text)
    } else {
        (p.base, p.raised, p.edge, p.text, p.accent)
    };
    div()
        .flex()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .h(px(36.))
        .min_w(px(108.))
        .px(px(16.))
        .gap(px(8.))
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .font_weight(FontWeight::MEDIUM)
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .whitespace_nowrap()
        .border_1()
        .border_color(rgb(if bg == p.base { p.edge } else { bg }))
        .when(!disabled, |b| {
            b.tab_index(0)
                .focus_visible(move |s| s.border_2().border_color(rgb(ring)))
                .hover(move |s| s.bg(rgb(hover)))
                .active(move |s| s.bg(rgb(active)))
                .cursor_pointer()
                .on_click(cx.listener(move |s, _, w, cx| {
                    cx.stop_propagation();
                    action(s, w, cx);
                }))
        })
        .when(disabled, |b| b.opacity(0.65).cursor_not_allowed())
        .when(id == "install", |b| b.child(icon("install", fg)))
        .when(id == "browse", |b| b.child(icon("folder", fg)))
        .child(label)
}

pub fn toggle(
    id: &'static str,
    label: &'static str,
    on: bool,
    disabled: bool,
    assign: fn(&mut Setup, bool),
    cx: &Context<Setup>,
) -> Stateful<Div> {
    let theme = *cx.global::<Theme>();
    let track_bg = if on { theme.accent } else { theme.raised };
    let track_border = if on { theme.accent } else { theme.edge };
    let thumb_bg = if on { theme.ink } else { theme.text };
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_between()
        .flex_none()
        .h(px(44.))
        .mx(px(-8.))
        .px(px(8.))
        .rounded(px(8.))
        .border_2()
        .border_color(transparent_black())
        .role(Role::Switch)
        .aria_label(label)
        .aria_toggled(on.into())
        .when(!disabled, |this| {
            this.tab_index(0)
                .cursor_pointer()
                .focus_visible(|style| style.border_color(rgb(theme.accent)))
                .hover(|style| style.bg(rgb(theme.text).opacity(0.09)))
                .on_click(cx.listener(move |s, _, _, cx| {
                    assign(s, !on);
                    cx.notify();
                }))
        })
        .when(disabled, |this| {
            this.cursor_not_allowed().text_color(rgb(theme.muted))
        })
        .child(label)
        .child(
            div()
                .relative()
                .w(px(40.))
                .h(px(22.))
                .bg(rgb(track_bg))
                .border_1()
                .border_color(rgb(track_border))
                .rounded_full()
                .when(disabled, |s| s.opacity(0.45))
                .child(
                    div()
                        .absolute()
                        .top(px(2.))
                        .size(px(16.))
                        .bg(rgb(thumb_bg))
                        .rounded_full()
                        .shadow_sm()
                        .left(px(if on { 20. } else { 2. })),
                ),
        )
}

pub fn progress(value: f32, theme: Theme) -> Div {
    let height = px(3.);
    let radius = height / 2.;
    div()
        .w_full()
        .h(height)
        .bg(rgb(theme.edge))
        .rounded(radius)
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(relative(value.clamp(0., 1.)))
                .bg(rgb(theme.accent))
                .rounded(radius),
        )
}
