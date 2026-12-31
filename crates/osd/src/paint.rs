use super::{Controls, Osd, Palette, Style};
use mpc_typography::fonts::{JETBRAINS, MONO_LEGACY};
use std::{ptr::null_mut, sync::LazyLock};
use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::*};

#[cfg(test)]
mod tests;

// GPUI registers fonts with DirectWrite. GDI needs its own process-private
// registration, which Windows releases with the player process.
static BUNDLED: LazyLock<bool> = LazyLock::new(|| unsafe {
    let mut count = 0;
    !AddFontMemResourceEx(
        JETBRAINS.as_ptr().cast(),
        JETBRAINS.len() as u32,
        null_mut(),
        &raw mut count,
    )
    .is_null()
        && count > 0
});

fn scale(dip: i32, dpi: i32) -> i32 {
    (dip * dpi.clamp(72, 768) + 48) / 96
}

// The same rectangles are used by the host for hit testing and by the
// bitmap painter. Keep the toolbar clear of the title and message area.
#[repr(C)]
struct Layout {
    bar: RECT,
    track: RECT,
    fly: RECT,
    close: RECT,
    exit: RECT,
}

#[unsafe(no_mangle)]
extern "C" fn redux_osd_layout(width: i32, height: i32, dpi: i32, toolbar: i32) -> Layout {
    let px = |v| scale(v, dpi);
    let bar = rect(px(8), height - px(60), width - px(8), height);
    let track = rect(px(20), height - px(28), width - px(20), height - px(18));
    let size = px(toolbar.clamp(24, 48));
    let right = width - px(10);
    let top = px(10);
    let button = |x| rect(x - size, top, x, top + size);
    Layout {
        bar,
        track,
        fly: rect(0, 0, width, px(100)),
        close: button(right - size - px(4)),
        exit: button(right),
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn redux_osd_seek(track: *const RECT, dpi: i32, x: i32, duration: i64) -> i64 {
    let t = unsafe { &*track };
    let r = scale(6, dpi);
    let span = (t.right - t.left - 2 * r).max(1);
    let offset = (x - t.left - r).clamp(0, span);
    (i128::from(offset) * i128::from(duration.max(0)) / i128::from(span)) as i64
}

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT {
        left,
        top,
        right,
        bottom,
    }
}

fn inset(r: RECT, x: i32, y: i32) -> RECT {
    rect(r.left + x, r.top + y, r.right - x, r.bottom - y)
}

fn bgr(rgb: u32) -> u32 {
    (rgb & 0xff) << 16 | (rgb & 0xff00) | (rgb >> 16 & 0xff)
}

struct Object(HGDIOBJ);
impl Drop for Object {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.0);
        }
    }
}

struct Saved(HDC, i32);
impl Drop for Saved {
    fn drop(&mut self) {
        unsafe {
            RestoreDC(self.0, self.1);
        }
    }
}

pub(super) struct Canvas<'a> {
    dc: HDC,
    pub style: &'a Style,
    palette: Palette,
    _saved: Saved,
}

impl<'a> Canvas<'a> {
    pub fn new(dc: HDC, style: &'a Style, palette: Palette) -> Self {
        unsafe {
            let saved = Saved(dc, SaveDC(dc));
            SetBkMode(dc, TRANSPARENT as i32);
            SelectObject(dc, GetStockObject(NULL_PEN));
            SelectObject(dc, GetStockObject(DC_BRUSH));
            Self {
                dc,
                style,
                palette,
                _saved: saved,
            }
        }
    }

    fn px(&self, dip: i32) -> i32 {
        scale(dip, self.style.dpi)
    }

    fn font(&self, size: i32) -> Object {
        let family = if self.style.consolas != 0 || !*BUNDLED {
            "Consolas"
        } else {
            MONO_LEGACY
        };
        let name: Vec<_> = family.encode_utf16().chain([0]).collect();
        let quality = if self.style.aa != 0 {
            ANTIALIASED_QUALITY
        } else {
            NONANTIALIASED_QUALITY
        };
        unsafe {
            Object(CreateFontW(
                -self.px(size),
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                DEFAULT_CHARSET.into(),
                0,
                0,
                quality.into(),
                (FIXED_PITCH | FF_MODERN).into(),
                name.as_ptr(),
            ))
        }
    }

    fn with_font<T>(&self, size: i32, draw: impl FnOnce() -> T) -> T {
        let font = self.font(size);
        let _saved = Saved(self.dc, unsafe { SaveDC(self.dc) });
        unsafe {
            SelectObject(self.dc, font.0);
        }
        draw()
    }

    fn round(&self, r: RECT, radius: i32, rgb: u32) {
        if r.right <= r.left || r.bottom <= r.top {
            return;
        }
        unsafe {
            // Black is the mixer's color key.
            SetDCBrushColor(self.dc, bgr(rgb).max(1));
            if r.right - r.left <= 2 || r.bottom - r.top <= 2 {
                FillRect(self.dc, &r, GetStockObject(DC_BRUSH));
            } else {
                RoundRect(
                    self.dc,
                    r.left,
                    r.top,
                    r.right,
                    r.bottom,
                    radius * 2,
                    radius * 2,
                );
            }
        }
    }

    fn panel(&self, inside: RECT) {
        let radius = self.px(10);
        // Legacy defaults follow the player palette. Explicit user colors
        // in the native profile are COLORREFs and override individual stops.
        let color = |v| {
            if v == 0x302820 {
                self.palette.surface
            } else {
                bgr(v)
            }
        };
        let start = color(self.style.start);
        let end = color(self.style.end);
        self.round(inside, radius, start);
        if start != end && inside.right > inside.left && inside.bottom > inside.top {
            unsafe {
                let _saved = Saved(self.dc, SaveDC(self.dc));
                let d = radius * 2;
                let clip = Object(CreateRoundRectRgn(
                    inside.left,
                    inside.top,
                    inside.right + 1,
                    inside.bottom + 1,
                    d,
                    d,
                ));
                ExtSelectClipRgn(self.dc, clip.0, RGN_AND);
                let vertex = |x, y, c: u32| TRIVERTEX {
                    x,
                    y,
                    Red: ((c >> 16) as u16) << 8,
                    Green: ((c >> 8) as u16) << 8,
                    Blue: (c as u16) << 8,
                    Alpha: 0xffff,
                };
                let vertices = [
                    vertex(inside.left, inside.top, start.max(1)),
                    vertex(inside.right, inside.bottom, end.max(1)),
                ];
                let mesh = GRADIENT_RECT {
                    UpperLeft: 0,
                    LowerRight: 1,
                };
                GradientFill(
                    self.dc,
                    vertices.as_ptr(),
                    2,
                    (&raw const mesh).cast(),
                    1,
                    GRADIENT_FILL_RECT_V,
                );
            }
        }
    }

    fn text(&self, text: &[u16], mut r: RECT, flags: u32, color: u32) -> i32 {
        unsafe {
            SetTextColor(self.dc, bgr(color).max(1));
            DrawTextW(
                self.dc,
                text.as_ptr(),
                text.len() as i32,
                &mut r,
                flags | DT_NOPREFIX,
            )
        }
    }

    fn size(&self, osd: &Osd) -> i32 {
        if osd.size > 0 {
            osd.size
        } else {
            self.style.size
        }
        .clamp(8, 40)
    }

    fn bounds(
        &self,
        text: &[u16],
        width: i32,
        height: i32,
        right: bool,
        center: bool,
    ) -> Option<RECT> {
        let margin = self.px(16);
        let top = if center { margin } else { self.px(58) };
        if text.is_empty() || width <= margin * 2 || height <= top + margin {
            return None;
        }
        let mut measured = RECT::default();
        unsafe {
            DrawTextW(
                self.dc,
                text.as_ptr(),
                text.len() as i32,
                &mut measured,
                DT_CALCRECT | DT_NOPREFIX,
            );
        }
        let w = (measured.right + self.px(40)).min(width - 2 * margin);
        let h = (measured.bottom + self.px(20)).min(height - top - margin);
        let x = if center {
            (width - w) / 2
        } else if right {
            width - margin - w
        } else {
            margin
        };
        let y = if center { (height - h) / 2 } else { top };
        Some(rect(x, y, x + w, y + h))
    }

    pub fn measure(&self, osd: &Osd, width: i32, height: i32) -> Option<RECT> {
        self.with_font(self.size(osd), || {
            self.bounds(&osd.message, width, height, osd.right, false)
        })
    }

    fn message(&self, text: &[u16], r: RECT) {
        self.panel(r);
        let mut content = inset(r, self.px(16), self.px(10));
        if content.right <= content.left || content.bottom <= content.top {
            return;
        }
        self.round(
            rect(
                r.left + self.px(11),
                content.top,
                r.left + self.px(14),
                content.bottom,
            ),
            self.px(2),
            self.palette.accent,
        );
        content.left += self.px(8);
        let flags = DT_END_ELLIPSIS | DT_LEFT;
        if self.style.shadow != 0 {
            let mut shadow = content;
            shadow.left += self.px(1);
            shadow.top += self.px(1);
            shadow.bottom += self.px(1);
            self.text(text, shadow, flags, self.palette.scrim);
        }
        let color = if self.style.foreground == 0xe0e0e0 {
            self.palette.text
        } else {
            bgr(self.style.foreground)
        };
        self.text(text, content, flags, color);
    }

    pub fn window(&self, osd: &Osd, width: i32, height: i32) {
        let r = rect(0, 0, width, height);
        unsafe {
            SetDCBrushColor(self.dc, 0xff00ff);
            FillRect(self.dc, &r, GetStockObject(DC_BRUSH));
        }
        self.with_font(self.size(osd), || self.message(&osd.message, r));
    }

    pub fn bitmap(
        &self,
        osd: &Osd,
        width: i32,
        height: i32,
        controls: &Controls,
        cursor: &mut RECT,
    ) {
        if controls.seek != 0 {
            self.seekbar(controls, cursor);
        }
        if controls.fly != 0 {
            self.button(controls.close, controls.over_close != 0, false);
            self.button(controls.exit, controls.over_exit != 0, true);
        }
        self.with_font(self.size(osd), || {
            if let Some(r) = self.bounds(&osd.message, width, height, osd.right, false) {
                self.message(&osd.message, r);
            }
            if !osd.debug.is_empty() {
                let debug = osd
                    .debug
                    .iter()
                    .map(Vec::as_slice)
                    .collect::<Vec<_>>()
                    .join(&[13u16, 10][..]);
                if let Some(r) = self.bounds(&debug, width, height, false, true) {
                    self.message(&debug, r);
                }
            }
        });
    }

    fn seekbar(&self, c: &Controls, cursor: &mut RECT) {
        let p = self.palette;
        self.round(c.bar, self.px(10), p.scrim);
        let t = c.track;
        let y = (t.top + t.bottom) / 2;
        let radius = self.px(6);
        let span = (t.right - t.left - radius * 2).max(0);
        let x = |time: i64| {
            t.left
                + radius
                + (time.clamp(0, c.duration.max(0)) as i128 * span as i128
                    / c.duration.max(1) as i128) as i32
        };
        let left = x(c.position);
        let h = self.px(2);
        self.round(rect(t.left, y - h, t.right, y + h), h, p.edge);
        self.round(rect(t.left, y - h, left, y + h), h, p.video_accent);
        if c.count > 0 && c.duration > 0 {
            for &time in unsafe { std::slice::from_raw_parts(c.chapters, c.count) } {
                if (0..=c.duration).contains(&time) {
                    let mark = x(time);
                    self.round(
                        rect(mark - self.px(1), y - h * 2, mark + self.px(1), y + h * 2),
                        h,
                        p.video_text,
                    );
                }
            }
        }
        *cursor = rect(left - radius, y - radius, left + radius, y + radius);
        self.round(*cursor, radius, p.video_accent);
        let ms = |time: i64| time.max(0) as u64 / 10_000;
        let label = if c.duration > 0 {
            mpc_typography::pair(ms(c.position), Some(ms(c.duration)), false)
        } else {
            mpc_typography::clock(ms(c.position), 0)
        };
        self.with_font(14, || {
            self.text(
                &label.encode_utf16().collect::<Vec<_>>(),
                rect(t.left, c.bar.top, t.right, t.top),
                DT_SINGLELINE | DT_VCENTER | DT_RIGHT,
                p.video_text,
            )
        });
    }

    fn button(&self, r: RECT, hovered: bool, exit: bool) {
        let p = self.palette;
        self.round(r, self.px(8), if hovered { p.surface } else { p.scrim });
        let color = if hovered { p.accent } else { p.video_text };
        let x = (r.left + r.right) / 2;
        let y = (r.top + r.bottom) / 2;
        let d = (r.right - r.left) / 5;
        unsafe {
            let pen = Object(CreatePen(PS_SOLID, self.px(2), bgr(color)));
            let _saved = Saved(self.dc, SaveDC(self.dc));
            SelectObject(self.dc, pen.0);
            let line = |a, b, c, d| {
                MoveToEx(self.dc, a, b, null_mut());
                LineTo(self.dc, c, d);
            };
            if exit {
                line(x - d, y - d, x + d, y + d);
                line(x + d, y - d, x - d, y + d);
            } else {
                // Close media (eject), distinct from quitting the player.
                line(x - d, y + d, x + d, y + d);
                line(x - d, y + d / 3, x, y - d);
                line(x, y - d, x + d, y + d / 3);
                line(x + d, y + d / 3, x - d, y + d / 3);
            }
        }
    }
}
