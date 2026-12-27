use super::*;
use gpui::{ObjectFit, PathBuilder, canvas, img, point};
use rail::{clock, fraction};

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
) -> Option<Div> {
    let mut s = shared.borrow_mut();
    let dragging = s.dragging == Some(Track::Time);
    let (target, alpha) = if dragging {
        (s.target, 1.)
    } else if let Some((at, started)) = s.hover {
        let elapsed = now.duration_since(started).as_secs_f32() * 1000. - 110.;
        if elapsed < 0. {
            window.request_animation_frame();
            request(&mut s, None, now, window, dispatch);
            return None;
        }
        let opacity = if m.reduce_motion {
            1.
        } else {
            ease(elapsed / 100., true)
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
    let chip_width = (label.len() as f32 * 8. + 16.).max(56.);
    let accent = rgb(m.accent);
    let width = if frame.is_some() { 160. } else { chip_width };
    let x = l.inset + l.rail_width() * fraction(target, duration) as f32;
    let (left, caret) = anchor(l.width, x, width);
    let chip = div()
        .font(time_font())
        .text_size(px(13.))
        .line_height(px(18.))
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
                .text_size(px(13.))
                .line_height(px(18.))
                .bg(rgb(m.scrim))
                .child(name.replace(['\n', '\r'], " ")),
        );
    }
    if let Some((_, image)) = frame {
        stack = stack.child(
            div()
                .relative()
                .w(px(160.))
                .h(px(90.))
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
    // Keep the elapsed readout visible when previewing the first few seconds.
    let label_right = l.inset + rail::readout(m).len() as f32 * 8.5;
    let gap = if left < label_right { 36. } else { 16. };
    let height = if frame.is_some() { 90. } else { 24. };
    Some(
        stack
            .top(px(l.height - l.track - gap - height))
            .child(pointer),
    )
}
