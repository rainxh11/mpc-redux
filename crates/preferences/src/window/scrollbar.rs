use super::*;
use std::{cell::Cell, rc::Rc};

/// GPUI handles wheel and keyboard scrolling. Offer a proportional thumb
/// alongside the same viewport for long format, codec and command lists.
#[derive(Clone, Default)]
pub(super) struct Scrollbar {
    grab: Rc<Cell<Option<Pixels>>>,
}

struct Thumb {
    offset: Pixels,
    height: Pixels,
    travel: Pixels,
    max: Pixels,
}

impl Thumb {
    fn for_scroll(scroll: &ScrollHandle) -> Option<Self> {
        let viewport = scroll.bounds().size.height;
        let max = scroll.max_offset().y;
        if max <= px(0.) || viewport <= px(32.) {
            return None;
        }
        let height = (viewport * (viewport / (viewport + max))).max(px(30.));
        let travel = viewport - height;
        let offset = travel * (-scroll.offset().y / max).clamp(0., 1.);
        Some(Self {
            offset,
            height,
            travel,
            max,
        })
    }

    fn set(&self, scroll: &ScrollHandle, top: Pixels) {
        let fraction = (top / self.travel).clamp(0., 1.);
        scroll.set_offset(point(px(0.), -self.max * fraction));
    }
}

impl Scrollbar {
    pub(super) fn stop(&self) {
        self.grab.set(None);
    }

    pub(super) fn render(&self, scroll: &ScrollHandle, t: &Theme) -> Stateful<Div> {
        let start = self.clone();
        let handle = scroll.clone();
        let drag = self.clone();
        let scroll = scroll.clone();
        let ink = rgb(t.text);
        div()
            .id("scrollbar")
            .debug_selector(|| "Scroll settings".into())
            .absolute()
            .right(px(-19.))
            .top_0()
            .bottom_0()
            .w(px(14.))
            .on_mouse_down(MouseButton::Left, move |event, w, cx| {
                let Some(thumb) = Thumb::for_scroll(&handle) else {
                    return;
                };
                let y = event.position.y - handle.bounds().top();
                let inside = y >= thumb.offset && y <= thumb.offset + thumb.height;
                let grab = if inside {
                    y - thumb.offset
                } else {
                    thumb.height / 2.
                };
                start.grab.set(Some(grab));
                if !inside {
                    thumb.set(&handle, y - grab);
                }
                w.refresh();
                cx.stop_propagation();
            })
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, _| {
                        let Some(thumb) = Thumb::for_scroll(&scroll) else {
                            drag.stop();
                            return;
                        };
                        let active =
                            drag.grab.get().is_some() || bounds.contains(&w.mouse_position());
                        let width = if active { px(7.) } else { px(4.) };
                        let rect = Bounds::new(
                            point(bounds.center().x - width / 2., bounds.top() + thumb.offset),
                            size(width, thumb.height),
                        );
                        w.paint_quad(
                            fill(rect, ink.opacity(if active { 0.60 } else { 0.33 }))
                                .corner_radii(width / 2.),
                        );
                        let dragging = drag.clone();
                        let scroll = scroll.clone();
                        w.on_mouse_event(move |event: &MouseMoveEvent, phase, w, cx| {
                            if phase != DispatchPhase::Capture {
                                return;
                            }
                            let Some(grab) = dragging.grab.get() else {
                                return;
                            };
                            if !event.dragging() {
                                dragging.stop();
                                return;
                            }
                            thumb.set(&scroll, event.position.y - bounds.top() - grab);
                            w.refresh();
                            cx.stop_propagation();
                        });
                        let release = drag.clone();
                        w.on_mouse_event(move |event: &MouseUpEvent, phase, w, _| {
                            if phase == DispatchPhase::Capture
                                && event.button == MouseButton::Left
                                && release.grab.take().is_some()
                            {
                                w.refresh();
                            }
                        });
                    },
                )
                .size_full(),
            )
    }
}
