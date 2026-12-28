use super::*;
use gpui::{ObjectFit, PathBuilder, canvas, img, point};
use rail::{clock, fraction};

pub(super) const HOVER_DELAY: Duration = Duration::from_millis(110);

pub(super) fn chapter(m: &Model, target: u64, width: f32) -> Option<&str> {
    let duration = m.duration_ms?;
    m.chapters
        .iter()
        .filter(|(t, name)| {
            *t > 0
                && *t < duration
                && !name.is_empty()
                && fraction(t.abs_diff(target), duration) * f64::from(width) <= 5.
        })
        .min_by_key(|(t, _)| t.abs_diff(target))
        .map(|(_, name)| name.as_str())
}

pub(super) fn anchor(viewport: f32, x: f32, width: f32) -> (f32, f32) {
    let left = (x - width / 2.).clamp(12., (viewport - width - 12.).max(12.));
    (left, (x - left).clamp(5., width - 5.))
}

fn request(
    state: &mut Interaction,
    at: Option<u64>,
    now: Instant,
    window: &Window,
    dispatch: &Dispatch,
) {
    if state.preview_sent.map(|(t, _)| t) == at {
        return;
    }
    if at.is_some()
        && state
            .preview_sent
            .is_some_and(|(_, sent)| now.duration_since(sent) < Duration::from_secs_f64(1. / 15.))
    {
        window.request_animation_frame();
        return;
    }
    state.preview_sent = at.map(|ms| (ms, now));
    let dispatch = dispatch.clone();
    // The host is rendering. Dispatch on the next frame to avoid reentering its view.
    window.on_next_frame(move |window, cx| dispatch(Action::Preview(at), window, cx));
}

pub(super) fn render(
    m: &Model,
    l: Layout,
    shared: &Shared,
    now: Instant,
    window: &Window,
    dispatch: &Dispatch,
    readout_width: f32,
) -> Option<Div> {
    let mut s = shared.borrow_mut();
    let dragging = s.dragging == Some(Track::Time);
    if m.hide_tooltip && !dragging && !m.seek_previews {
        request(&mut s, None, now, window, dispatch);
        return None;
    }
    let (target, alpha) = if dragging {
        (s.target, 1.)
    } else if let Some((at, started)) = s.hover {
        let Some(elapsed) = now.duration_since(started).checked_sub(HOVER_DELAY) else {
            window.request_animation_frame();
            request(&mut s, None, now, window, dispatch);
            return None;
        };
        let opacity = if m.reduce_motion {
            1.
        } else {
            ease(elapsed.as_secs_f32() / 0.1, true)
        };
        if opacity < 1. {
            window.request_animation_frame();
        }
        (at, opacity)
    } else {
        request(&mut s, None, now, window, dispatch);
        return None;
    };
    let duration = m.duration_ms.unwrap_or_default();
    let want_image = m.seek_previews && !l.compact;
    request(&mut s, want_image.then_some(target), now, window, dispatch);
    let frame = m
        .preview
        .as_ref()
        .filter(|(ms, _)| want_image && *ms == target);
    let title = if l.compact {
        None
    } else {
        chapter(m, target, l.rail_width())
    };
    let label = clock(target, duration);
    let chip_width = (Type::PreviewTime.width(window, &label).ceil() + 16.).max(56.);
    let accent = rgb(m.accent);
    if m.hide_tooltip && !dragging && frame.is_none() {
        return None;
    }
    let width = if frame.is_none() {
        chip_width
    } else if m.preview_percent == 0 {
        160.
    } else {
        (l.width * m.preview_percent as f32 / 100.).clamp(100., (l.height * 0.65).clamp(100., 320.))
    };
    let x = l.inset + l.rail_width() * fraction(target, duration) as f32;
    let (left, caret) = anchor(l.width, x, width);
    let chip = div()
        .typeset(Type::PreviewTime)
        .whitespace_nowrap()
        .px(px(8.))
        .py(px(3.))
        .rounded(px(9.))
        .bg(accent)
        .text_color(rgb(m.ink))
        .child(label);
    let mut stack = div()
        .absolute()
        .left(px(left))
        .w(px(width))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(4.))
        .opacity(alpha);
    if let Some(name) = title {
        // The title can be wider than the fallback time chip. Clamp the two
        // independently so the caret always meets the bottom of its chip.
        let (title_left, _) = anchor(l.width, x, 160.);
        stack = stack.child(
            div()
                .absolute()
                .top(px(-28.))
                .left(px(title_left - left))
                .w(px(160.))
                .truncate()
                .text_center()
                .px(px(7.))
                .py(px(3.))
                .rounded(px(6.))
                .typeset(Type::Help)
                .bg(rgb(m.scrim))
                .child(name.replace(['\n', '\r'], " ")),
        );
    }
    if let Some((_, image)) = frame {
        stack = stack.child(
            div()
                .relative()
                .w(px(width))
                .h(px(width * 9. / 16.))
                .rounded(px(12.))
                .bg(rgb(m.scrim))
                .overflow_hidden()
                .shadow_md()
                .child(
                    img(image.clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(12.))
                        .border(px(1.5))
                        .border_color(accent),
                )
                // The native preview includes its time even when the separate
                // time-only tooltip is disabled.
                .child(
                    div()
                        .absolute()
                        .bottom(px(5.))
                        .left_0()
                        .w_full()
                        .flex()
                        .justify_center()
                        .child(chip),
                ),
        );
    } else {
        stack = stack.child(chip);
    }
    let pointer = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let tip = bounds.bottom_center();
            let mut path = PathBuilder::fill();
            path.move_to(tip);
            path.line_to(tip - point(px(5.), px(6.)));
            path.line_to(tip + point(px(5.), px(-6.)));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, accent);
            }
        },
    )
    .absolute()
    .left(px(caret - 5.))
    .bottom(px(-6.))
    .w(px(10.))
    .h(px(6.));
    let transfer_width = if m.hide_status || m.transfer.is_empty() {
        0.
    } else {
        Type::Speed.width(window, &m.transfer)
    };
    let gap =
        readout_gap(l.width, l.inset, left, width, readout_width, transfer_width) + l.repeat_gap;
    if m.tooltip_below && frame.is_none() && l.track > 36. && title.is_none() {
        return Some(stack.top(px(l.height - l.track + 8.)));
    }
    let height = if frame.is_some() {
        width * 9. / 16.
    } else {
        24.
    };
    Some(
        stack
            .top(px(l.height - l.track - gap - height))
            .child(pointer),
    )
}

/// Leave the pointer six DIP of clearance from both readouts. On compact
/// windows the transfer label is one line above the playback clock.
pub(super) fn readout_gap(
    viewport: f32,
    inset: f32,
    left: f32,
    width: f32,
    clock: f32,
    transfer: f32,
) -> f32 {
    if transfer > 0. && left + width > viewport - inset - transfer - 6. {
        if viewport < 520. { 64. } else { 42. }
    } else if clock > 0. && left < inset + clock + 6. {
        42.
    } else {
        16.
    }
}
