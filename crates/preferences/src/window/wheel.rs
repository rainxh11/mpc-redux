use super::Theme;
use gpui::{prelude::*, *};
use std::{
    cell::Cell,
    f32::consts::TAU,
    rc::Rc,
    sync::{Arc, OnceLock},
};

const RADIUS: f32 = 102.;
const INNER: f32 = 82.;
const TRACK: f32 = (RADIUS + INNER) / 2.;
const HALF: f32 = 52.;
const HANDLE: f32 = 7.;

#[derive(Clone, Copy, Default)]
struct Hsv {
    hue: f32, // Turns clockwise from red, at 12 o'clock.
    saturation: f32,
    value: f32,
}

impl Hsv {
    fn with_rgb(self, color: u32) -> Self {
        // Keep the exact pointer position when our own 8-bit draft is echoed back.
        if self.rgb() == color {
            return self;
        }
        let c = rgb(color);
        let value = c.r.max(c.g).max(c.b);
        let range = value - c.r.min(c.g).min(c.b);
        // Hue is undefined for gray and saturation for black. Preserve those
        // coordinates so dragging through either edge doesn't move the other handle.
        Self {
            hue: if range == 0. {
                self.hue
            } else {
                Hsla::from(c).h
            },
            saturation: if value == 0. {
                self.saturation
            } else {
                range / value
            },
            value,
        }
    }

    fn rgb(self) -> u32 {
        let hue = hsla(self.hue, 1., 0.5, 1.).to_rgb();
        let channel = |component: f32| {
            ((1. - self.saturation * (1. - component)) * self.value * 255.).round() as u32
        };
        (channel(hue.r) << 16) | (channel(hue.g) << 8) | channel(hue.b)
    }

    fn at(mut self, drag: Drag, x: f32, y: f32) -> Self {
        match drag {
            Drag::Hue if x != 0. || y != 0. => self.hue = angle(x, y),
            Drag::Hue => (),
            Drag::Square => {
                self.saturation = (0.5 + x / (2. * HALF)).clamp(0., 1.);
                self.value = (0.5 - y / (2. * HALF)).clamp(0., 1.);
            }
        }
        self
    }
}

fn angle(x: f32, y: f32) -> f32 {
    (x.atan2(-y) / TAU).rem_euclid(1.)
}

// The annulus never changes. Rasterize once at 3× for fractional display
// scaling and keep the interactive square and both handles as GPUI elements.
fn spectrum() -> Arc<RenderImage> {
    static RING: OnceLock<Arc<RenderImage>> = OnceLock::new();
    RING.get_or_init(|| {
        const SCALE: f32 = 3.;
        let size = (RADIUS * 2. * SCALE) as u32;
        let pixels = image::RgbaImage::from_fn(size, size, |x, y| {
            let offset = |i| (i as f32 + 0.5) / SCALE - RADIUS;
            let (x, y) = (offset(x), offset(y));
            let r = x.hypot(y);
            let coverage = ((r - INNER).min(RADIUS - r) * SCALE + 0.5).clamp(0., 1.);
            if coverage == 0. {
                return image::Rgba([0; 4]);
            }
            let c = hsla(angle(x, y), 1., 0.5, coverage).to_rgb();
            // RenderImage stores BGRA pixels.
            image::Rgba([c.b, c.g, c.r, c.a].map(|v| (v * 255.).round() as u8))
        });
        Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]))
    })
    .clone()
}

fn marker(x: f32, y: f32, color: impl Into<Hsla>) -> Div {
    div()
        .absolute()
        .left(px(RADIUS + x - HANDLE))
        .top(px(RADIUS + y - HANDLE))
        .size(px(HANDLE * 2.))
        .rounded_full()
        .bg(color.into())
        .border_2()
        .border_color(white())
        .shadow_sm()
        .child(
            div()
                .size_full()
                .rounded_full()
                .border_1()
                .border_color(black().opacity(0.6)),
        )
}

#[derive(Clone, Copy)]
enum Drag {
    Hue,
    Square,
}

impl Drag {
    fn hit(x: f32, y: f32) -> Option<Self> {
        if x.abs().max(y.abs()) <= HALF + HANDLE {
            Some(Self::Square)
        } else if (INNER - 3. ..=RADIUS).contains(&x.hypot(y)) {
            Some(Self::Hue)
        } else {
            None
        }
    }
}

/// Shared editor for the default subtitle style, interface colors and track styles.
#[derive(Clone, Default)]
pub struct Wheel {
    hsv: Rc<Cell<Hsv>>,
    drag: Rc<Cell<Option<Drag>>>,
    center: Rc<Cell<Point<Pixels>>>,
}

impl Wheel {
    pub fn stop(&self) {
        self.drag.set(None);
    }

    fn pointer(&self, point: Point<Pixels>, start: bool) -> Option<u32> {
        let offset = point - self.center.get();
        let (x, y) = (f32::from(offset.x), f32::from(offset.y));
        if start {
            self.drag.set(Drag::hit(x, y));
        }
        let next = self.hsv.get().at(self.drag.get()?, x, y);
        self.hsv.set(next);
        Some(next.rgb())
    }

    pub fn control(
        &self,
        selected: Option<u32>,
        theme: &Theme,
        change: impl Fn(u32, &mut Window, &mut App) + Clone + 'static,
    ) -> Stateful<Div> {
        if let Some(color) = selected {
            self.hsv.set(self.hsv.get().with_rgb(color));
        }
        let hsv = self.hsv.get();
        let hue = hsla(hsv.hue, 1., 0.5, 1.);
        let (sin, cos) = (hsv.hue * TAU).sin_cos();
        let press = self.clone();
        let wheel = self.clone();
        let keyboard = self.clone();
        let down = change.clone();
        let key = change.clone();
        let saturation = linear_gradient(
            90.,
            linear_color_stop(white(), 0.),
            linear_color_stop(hue, 1.),
        );
        let brightness = linear_gradient(
            180.,
            linear_color_stop(transparent_black(), 0.),
            linear_color_stop(black(), 1.),
        );
        let field = div()
            .absolute()
            .top(px(RADIUS - HALF))
            .left(px(RADIUS - HALF))
            .size(px(HALF * 2.))
            .bg(saturation)
            .child(div().size_full().bg(brightness));
        let listeners = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                wheel.center.set(bounds.center());
                let moving = wheel.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                    if phase != DispatchPhase::Capture || moving.drag.get().is_none() {
                        return;
                    }
                    if !e.dragging() {
                        moving.stop();
                    } else if let Some(color) = moving.pointer(e.position, false) {
                        change(color, w, cx);
                    }
                });
                window.on_mouse_event(move |e: &MouseUpEvent, phase, _, _| {
                    if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                        wheel.stop();
                    }
                });
            },
        );
        div()
            .id("color-wheel")
            .debug_selector(|| "Color wheel".into())
            .role(Role::ColorWell)
            .aria_label("Color wheel")
            .aria_value(format!("#{:06X}", hsv.rgb()))
            .aria_description(
                "Shift+Left and Shift+Right change hue. Left and Right change saturation. Up and Down change brightness.",
            )
            .tab_index(0)
            .relative()
            .flex_none()
            .size(px(RADIUS * 2.))
            .rounded_full()
            .focus_visible(|s| s.bg(rgb(theme.accent).opacity(0.2)))
            .cursor_crosshair()
            .on_key_down(move |e: &KeyDownEvent, w, cx| {
                let mut next = keyboard.hsv.get();
                let step = if e.keystroke.modifiers.control { 0.1 } else { 0.01 };
                match e.keystroke.key.as_str() {
                    "right" if e.keystroke.modifiers.shift => next.hue = (next.hue + step).rem_euclid(1.),
                    "left" if e.keystroke.modifiers.shift => next.hue = (next.hue - step).rem_euclid(1.),
                    "left" => next.saturation = (next.saturation - step).max(0.),
                    "right" => next.saturation = (next.saturation + step).min(1.),
                    "up" => next.value = (next.value + step).min(1.),
                    "down" => next.value = (next.value - step).max(0.),
                    _ => return,
                }
                keyboard.hsv.set(next);
                key(next.rgb(), w, cx);
                cx.stop_propagation();
            })
            .on_mouse_down(MouseButton::Left, move |e, w, cx| {
                if let Some(color) = press.pointer(e.position, true) {
                    down(color, w, cx);
                    cx.stop_propagation();
                }
            })
            .child(img(spectrum()).absolute().size_full())
            .child(field)
            .child(marker(sin * TRACK, -cos * TRACK, hue))
            .child(marker(
                (2. * hsv.saturation - 1.) * HALF,
                (1. - 2. * hsv.value) * HALF,
                rgb(hsv.rgb()),
            ))
            .child(listeners.absolute().size_full())
    }
}

#[cfg(test)]
mod tests {
    use super::{Arc, HALF, Hsv, TRACK, Wheel, point, px, spectrum};

    #[test]
    fn arbitrary_hex_values_round_trip_through_the_picker() {
        for r in (0..=255).step_by(15) {
            for g in (0..=255).step_by(15) {
                for b in (0..=255).step_by(15) {
                    let color = (r << 16) | (g << 8) | b;
                    assert_eq!(Hsv::default().with_rgb(color).rgb(), color);
                }
            }
        }
    }

    #[test]
    fn dragging_stays_in_the_original_region_and_retains_hue_at_gray() {
        let wheel = Wheel::default();
        let at = |x, y| point(px(x), px(y));
        wheel.hsv.set(Hsv::default().with_rgb(0xffffff));
        assert_eq!(wheel.pointer(at(0., TRACK), true), Some(0xffffff));
        assert_eq!(wheel.hsv.get().with_rgb(0xffffff).hue, 0.5);
        assert_eq!(wheel.pointer(at(HALF, -HALF), true), Some(0x00ffff));
        assert_eq!(wheel.pointer(at(150., 150.), false), Some(0));
        assert_eq!(wheel.pointer(at(150., -150.), false), Some(0x00ffff));
        wheel.stop();
        assert!(wheel.pointer(at(0., 0.), false).is_none());
        assert!(wheel.pointer(at(0., -65.), true).is_none());
        assert_eq!(wheel.pointer(at(0., -TRACK), true), Some(0xff0000));
        assert_eq!(wheel.pointer(at(0., 1.), false), Some(0x00ffff));
    }

    #[test]
    fn ring_uses_bgra_and_has_transparent_interior_and_exterior() {
        let image = spectrum();
        let bytes = image.as_bytes(0).unwrap();
        let stride = image.size(0).width.0 as usize;
        let pixel = |x: usize, y: usize| {
            let start = 4 * (y * stride + x);
            &bytes[start..start + 4]
        };
        assert_eq!(pixel(0, 0), [0; 4]);
        assert_eq!(pixel(stride / 2, stride / 2), [0; 4]);
        let top = pixel(stride / 2, 24);
        assert!(top[0] <= 1 && top[1] <= 1 && top[2] == 255 && top[3] == 255);
        assert!(Arc::ptr_eq(&image, &spectrum()));
    }
}
