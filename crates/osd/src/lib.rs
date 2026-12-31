//! MPC-REDUX playback OSD. The MFC host owns the window, timer and mixer.
//! Drawing and message arbitration are shared by both presentation paths.
#![cfg(windows)]

use mpc_preferences::Theme;
use std::{
    collections::VecDeque,
    sync::{LazyLock, Mutex},
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::HDC,
    UI::WindowsAndMessaging::PostMessageW,
};

mod paint;

#[derive(Clone, Copy, PartialEq)]
struct Palette {
    surface: u32,
    edge: u32,
    text: u32,
    accent: u32,
    scrim: u32,
    video_text: u32,
    video_accent: u32,
    opaque: bool,
}

impl Palette {
    fn new(t: &Theme, opaque: bool) -> Self {
        Self {
            surface: t.raised,
            edge: t.edge,
            text: t.text,
            accent: t.accent,
            scrim: t.scrim,
            video_text: t.video_text,
            video_accent: t.video_accent,
            opaque,
        }
    }
}

#[derive(Default)]
struct Listener {
    window: usize,
    redraw: u32,
}
static THEME: LazyLock<Mutex<(Palette, Listener)>> = LazyLock::new(|| {
    Mutex::new((
        Palette::new(Theme::palette("canopy", false), false),
        Listener::default(),
    ))
});

pub fn set_theme(theme: &Theme, opaque: bool) {
    let palette = Palette::new(theme, opaque);
    let mut shared = THEME.lock().unwrap_or_else(|e| e.into_inner());
    if shared.0 != palette {
        shared.0 = palette;
        let listener = &shared.1;
        if listener.window != 0 {
            unsafe {
                PostMessageW(listener.window as HWND, listener.redraw, 0, 0);
            }
        }
    }
}

#[derive(Default)]
struct Osd {
    message: Vec<u16>,
    right: bool,
    periodic: bool,
    size: i32,
    debug: VecDeque<Vec<u16>>,
}

impl Osd {
    fn show(
        &mut self,
        position: i32,
        text: &[u16],
        size: i32,
        periodic: bool,
        timed: bool,
    ) -> bool {
        if timed && periodic && !self.periodic {
            return false;
        }
        match position {
            3 => {
                if self.debug.len() == 20 {
                    self.debug.pop_front();
                }
                self.debug.push_back(text.to_vec());
            }
            _ => {
                self.right = position == 2;
                self.message.clear();
                if position != 0 {
                    self.message.extend_from_slice(text);
                }
                self.size = size;
            }
        }
        self.periodic = periodic;
        true
    }
}

// Matching declarations in native/osd.inc. The host serializes access with
// COSD::m_Lock and holds all buffers and DCs alive until the call returns.
#[repr(C)]
struct Style {
    dpi: i32,
    size: i32,
    transparency: i32,
    shadow: i32,
    aa: i32,
    consolas: i32,
    foreground: u32,
    start: u32,
    end: u32,
}

#[repr(C)]
struct Controls {
    bar: RECT,
    track: RECT,
    close: RECT,
    exit: RECT,
    position: i64,
    duration: i64,
    chapters: *const i64,
    count: usize,
    seek: i32,
    fly: i32,
    over_close: i32,
    over_exit: i32,
}

#[unsafe(no_mangle)]
extern "C" fn redux_osd_new() -> *mut Osd {
    Box::into_raw(Box::new(Osd::default()))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn redux_osd_free(osd: *mut Osd) {
    unsafe {
        drop(Box::from_raw(osd));
    }
}

#[unsafe(no_mangle)]
extern "C" fn redux_osd_listen(window: HWND, redraw: u32) {
    THEME.lock().unwrap_or_else(|e| e.into_inner()).1 = Listener {
        window: window as usize,
        redraw,
    };
}

#[unsafe(no_mangle)]
unsafe extern "C" fn redux_osd_clear(osd: *mut Osd, reset: i32) {
    let osd = unsafe { &mut *osd };
    if reset != 0 {
        *osd = Osd::default();
    } else {
        osd.message.clear();
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn redux_osd_show(
    osd: *mut Osd,
    position: i32,
    text: *const u16,
    len: usize,
    size: i32,
    periodic: i32,
    timed: i32,
) -> i32 {
    let text = unsafe { std::slice::from_raw_parts(text, len) };
    unsafe { &mut *osd }.show(position, text, size, periodic != 0, timed != 0) as i32
}

#[unsafe(no_mangle)]
unsafe extern "C" fn redux_osd_measure(
    osd: *const Osd,
    dc: HDC,
    style: *const Style,
    width: i32,
    height: i32,
    out: *mut RECT,
) -> i32 {
    let palette = THEME.lock().unwrap_or_else(|e| e.into_inner()).0;
    let canvas = paint::Canvas::new(dc, unsafe { &*style }, palette);
    let Some(rect) = canvas.measure(unsafe { &*osd }, width, height) else {
        return -1;
    };
    unsafe {
        out.write(rect);
    }
    if palette.opaque {
        255
    } else {
        255 - canvas.style.transparency.clamp(0, 255)
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn redux_osd_paint(
    osd: *const Osd,
    dc: HDC,
    style: *const Style,
    width: i32,
    height: i32,
    controls: *const Controls,
    cursor: *mut RECT,
) {
    let palette = THEME.lock().unwrap_or_else(|e| e.into_inner()).0;
    let canvas = paint::Canvas::new(dc, unsafe { &*style }, palette);
    let osd = unsafe { &*osd };
    if let Some(controls) = unsafe { controls.as_ref() } {
        canvas.bitmap(osd, width, height, controls, unsafe { &mut *cursor });
    } else {
        canvas.window(osd, width, height);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clock_cannot_replace_a_timed_user_message() {
        let mut osd = Osd::default();
        assert!(osd.show(1, &[65], 14, false, false));
        assert!(!osd.show(2, &[66], 12, true, true));
        assert_eq!(osd.message, [65]);
        assert!(!osd.right);
        assert!(osd.show(2, &[66], 12, true, false));
        assert!(osd.show(2, &[67], 12, true, true));
        assert!(osd.right);
        for i in 0..25 {
            osd.show(3, &[i], 0, false, false);
        }
        assert_eq!(osd.debug.len(), 20);
        assert_eq!(osd.debug[0], [5]);
        assert_eq!(osd.message, [67]);
    }
}
