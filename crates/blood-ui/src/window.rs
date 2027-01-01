//! Windows-only window geometry. All dimensions passed to Blood are physical pixels.
#[path = "display.rs"]
mod display;
pub(crate) use display::shutdown as shutdown_display;
use std::{cell::Cell, ffi::c_void, ptr};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
        MonitorFromPoint, MonitorFromWindow,
    },
    UI::{
        HiDpi::GetDpiForWindow,
        WindowsAndMessaging::{
            GetClientRect, GetCursorPos, GetForegroundWindow, GetWindowRect, HWND_TOPMOST,
            IsIconic, IsWindow, IsWindowVisible, IsZoomed, MONITORINFOF_PRIMARY, SW_MINIMIZE,
            SW_RESTORE, SW_SHOW, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER,
            SetForegroundWindow, SetWindowPos, ShowWindow, ShowWindowAsync,
        },
    },
};
unsafe extern "C" {
    fn redux_window_place(
        l: i32,
        t: i32,
        r: i32,
        b: i32,
        cx: i32,
        cy: i32,
        w: i32,
        h: i32,
        out: *mut i32,
        len: usize,
    ) -> u32;
    fn redux_window_tray(
        l: i32,
        t: i32,
        r: i32,
        b: i32,
        x: i32,
        y: i32,
        rows: i32,
        dpi: u32,
        out: *mut i32,
        len: usize,
    ) -> u32;
    fn redux_window_scale(
        w: u32,
        h: u32,
        aw: u32,
        ah: u32,
        id: i32,
        factor: i32,
        no_upscale: i32,
    ) -> f64;
    fn redux_window_audio(
        requested: i32,
        normal: i32,
        old_dpi: u32,
        dpi: u32,
        border: i32,
        top: i32,
        bottom: i32,
        current_top: i32,
        out: *mut i32,
        len: usize,
    ) -> u32;
}
#[derive(Clone, Copy, Default)]
struct AudioWindow {
    requested: i32,
    normal: i32,
    dpi: u32,
}
thread_local! {static AUDIO:Cell<AudioWindow>=Cell::new(AudioWindow{requested:0,normal:0,dpi:0});}
fn secondary() -> bool {
    std::env::var_os("MPC_TEST_SECONDARY").is_some_and(|v| v == "1")
}
unsafe fn monitor_for(hwnd: HWND) -> Option<MONITORINFO> {
    let m = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..unsafe { std::mem::zeroed() }
    };
    if m.is_null() || unsafe { GetMonitorInfoW(m, &mut info) } == 0 {
        return None;
    }
    if secondary() && info.dwFlags & MONITORINFOF_PRIMARY != 0 {
        return None;
    }
    Some(info)
}
fn valid(r: RECT) -> bool {
    r.right > r.left && r.bottom > r.top
}
fn dims(r: RECT) -> (i32, i32) {
    (
        (r.right as i64 - r.left as i64).clamp(0, i32::MAX as i64) as i32,
        (r.bottom as i64 - r.top as i64).clamp(0, i32::MAX as i64) as i32,
    )
}
fn center(a: i32, b: i32) -> i32 {
    ((a as i64 + b as i64) / 2) as i32
}
fn placed(area: RECT, cx: i32, cy: i32, w: i32, h: i32) -> Option<[i32; 4]> {
    let mut out = [0; 4];
    let ok = unsafe {
        redux_window_place(
            area.left,
            area.top,
            area.right,
            area.bottom,
            cx,
            cy,
            w,
            h,
            out.as_mut_ptr(),
            out.len(),
        )
    };
    (ok != 0).then_some(out)
}
fn tray(area: RECT, point: POINT, rows: i32, dpi: u32) -> Option<[i32; 4]> {
    let mut out = [0; 4];
    let ok = unsafe {
        redux_window_tray(
            area.left,
            area.top,
            area.right,
            area.bottom,
            point.x,
            point.y,
            rows,
            dpi,
            out.as_mut_ptr(),
            out.len(),
        )
    };
    (ok != 0).then_some(out)
}
fn rects(hwnd: HWND) -> Option<(RECT, RECT)> {
    unsafe {
        let mut o = std::mem::zeroed();
        let mut c = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut o) == 0
            || GetClientRect(hwnd, &mut c) == 0
            || !valid(o)
            || !valid(c)
        {
            None
        } else {
            Some((o, c))
        }
    }
}
fn movie_size() -> Option<(u32, u32)> {
    crate::with_player(|p| {
        let m = p.metadata.as_ref()?;
        if m.width == 0 || m.height == 0 {
            return None;
        }
        let sar = m
            .sample_aspect_ratio
            .filter(|(a, b)| *a > 0 && *b > 0)
            .map_or(1.0, |(a, b)| a as f64 / b as f64);
        let aspect = match p.aspect {
            851 => Some(4.0 / 3.0),
            852 => Some(5.0 / 4.0),
            853 => Some(16.0 / 9.0),
            854 => Some(2.35),
            855 => Some(1.85),
            _ => None,
        };
        let w = aspect.map_or(m.width as f64 * sar, |v| m.height as f64 * v);
        if !w.is_finite() || !(1.0..=1_000_000.0).contains(&w) || m.height > 1_000_000 {
            return None;
        }
        let wh = (w.round() as u32, m.height);
        Some(if p.video.rotation == 90 || p.video.rotation == 270 {
            (wh.1, wh.0)
        } else {
            wh
        })
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_prepare_fullscreen(match_rate: i32) {
    display::prepare(match_rate != 0);
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_audio_height(client_dip: i32) -> i32 {
    let requested = if crate::settings::get("nAudioWindowMode", 0) == 2 {
        client_dip.clamp(0, 10000)
    } else {
        0
    };
    AUDIO.with(|s| {
        let mut a = s.get();
        a.requested = requested;
        s.set(a)
    });
    requested
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_align(ui: *mut c_void, _visible: i32, fullscreen: i32) {
    let hwnd = ui as HWND;
    display::sync(hwnd, fullscreen != 0);
    if unsafe { IsWindow(hwnd) } == 0
        || unsafe { IsWindowVisible(hwnd) } == 0
        || unsafe { IsIconic(hwnd) } != 0
        || fullscreen != 0
        || unsafe { IsZoomed(hwnd) } != 0
    {
        return;
    }
    let Some(info) = (unsafe { monitor_for(hwnd) }) else {
        return;
    };
    let a = AUDIO.with(Cell::get);
    if a.requested == 0 && a.normal == 0 {
        return;
    }
    let Some((outer, client)) = rects(hwnd) else {
        return;
    };
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 {
        return;
    }
    let (ow, oh) = dims(outer);
    let (_, ch) = dims(client);
    if ch <= 0 {
        return;
    }
    let mut next = a;
    if next.normal == 0 {
        next.normal = ch;
        next.dpi = dpi
    }
    let mut geometry = [0; 2];
    if unsafe {
        redux_window_audio(
            next.requested,
            next.normal,
            next.dpi,
            dpi,
            oh - ch,
            info.rcWork.top,
            info.rcWork.bottom,
            outer.top,
            geometry.as_mut_ptr(),
            geometry.len(),
        )
    } == 0
    {
        return;
    }
    let [top, height] = geometry;
    // Store only after calculating; SetWindowPos may synchronously reenter application code.
    if next.requested == 0 {
        next.normal = 0;
        next.dpi = 0
    }
    AUDIO.with(|s| s.set(next));
    if oh != height || top != outer.top {
        unsafe {
            SetWindowPos(
                hwnd,
                ptr::null_mut(),
                outer.left,
                top,
                ow,
                height,
                SWP_NOACTIVATE | SWP_NOZORDER,
            )
        };
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_minimize_window(ui: *mut c_void) {
    let h = ui as HWND;
    if unsafe { IsWindow(h) } != 0 && unsafe { monitor_for(h) }.is_some() {
        unsafe { ShowWindowAsync(h, SW_MINIMIZE) };
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_restore_player(ui: *mut c_void) {
    let h = ui as HWND;
    if unsafe { IsWindow(h) } == 0 || unsafe { monitor_for(h) }.is_none() {
        return;
    }
    unsafe {
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        } else if IsWindowVisible(h) == 0 {
            ShowWindow(h, SW_SHOW);
        }
        SetForegroundWindow(h);
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_zoom_window(ui: *mut c_void, id: i32) {
    let h = ui as HWND;
    if unsafe { IsWindow(h) } == 0 || unsafe { IsIconic(h) } != 0 {
        return;
    }
    if id == 1038 && secondary() {
        return;
    }
    if !matches!(id, 832 | 833 | 834 | 968 | 1038) {
        return;
    }
    if unsafe { monitor_for(h) }.is_none() {
        return;
    }
    let size = if id == 1038 {
        None
    } else {
        let Some(m) = movie_size() else { return };
        Some(m)
    };
    if unsafe { IsZoomed(h) } != 0 {
        unsafe { ShowWindow(h, SW_RESTORE) };
    }
    let Some((outer, client)) = rects(h) else {
        return;
    };
    let info = if id == 1038 {
        let mon = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
        let mut i = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..unsafe { std::mem::zeroed() }
        };
        if mon.is_null() || unsafe { GetMonitorInfoW(mon, &mut i) } == 0 {
            return;
        }
        i
    } else {
        let Some(i) = (unsafe { monitor_for(h) }) else {
            return;
        };
        i
    };
    let area = info.rcWork;
    if !valid(area) {
        return;
    }
    let (ow, oh) = dims(outer);
    let (cw, ch) = dims(client);
    let (aw, ah) = dims(area);
    let (w, ht) = if let Some((mw, mh)) = size {
        let scale = unsafe {
            redux_window_scale(
                mw,
                mh,
                aw as u32,
                ah as u32,
                id,
                crate::settings::get("nAutoFitFactor", 50),
                (crate::settings::get("nPlaybackWindowMode", 0) == 3) as i32,
            )
        };
        if scale <= 0.0 || !scale.is_finite() {
            return;
        }
        (
            ((mw as f64 * scale) as i64 + (ow - cw) as i64).clamp(1, i32::MAX as i64) as i32,
            ((mh as f64 * scale) as i64 + (oh - ch) as i64).clamp(1, i32::MAX as i64) as i32,
        )
    } else {
        (ow, oh)
    };
    let (cx, cy) = if id == 1038 {
        (center(area.left, area.right), center(area.top, area.bottom))
    } else {
        (
            center(outer.left, outer.right),
            center(outer.top, outer.bottom),
        )
    };
    let Some([x, y, w, ht]) = placed(area, cx, cy, w, ht) else {
        return;
    };
    unsafe {
        SetWindowPos(
            h,
            ptr::null_mut(),
            x,
            y,
            w,
            ht,
            SWP_NOACTIVATE | SWP_NOZORDER,
        )
    };
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_present_tray(popup: *mut c_void, rows: i32) -> i32 {
    let h = popup as HWND;
    let owner = crate::host::mpc_frame_hwnd();
    if unsafe { IsWindow(h) } == 0 || unsafe { IsWindow(owner) } == 0 || h == owner {
        return 0;
    }
    let mut anchor = POINT { x: 0, y: 0 };
    if unsafe { GetCursorPos(&mut anchor) } == 0 {
        return 0;
    }
    let monitor = if secondary() {
        unsafe { MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST) }
    } else {
        unsafe { MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST) }
    };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..unsafe { std::mem::zeroed() }
    };
    if monitor.is_null()
        || unsafe { GetMonitorInfoW(monitor, &mut info) } == 0
        || !valid(info.rcWork)
        || secondary() && info.dwFlags & MONITORINFOF_PRIMARY != 0
    {
        return 0;
    }
    let area = info.rcWork;
    if secondary() {
        anchor = POINT {
            x: area.right,
            y: area.bottom,
        }
    }
    if unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) } != monitor
        && unsafe {
            SetWindowPos(
                h,
                ptr::null_mut(),
                area.left,
                area.top,
                160,
                160,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        } == 0
    {
        return 0;
    }
    let dpi = unsafe { GetDpiForWindow(h) };
    let Some([x, y, w, ht]) = tray(area, anchor, rows, dpi) else {
        return 0;
    };
    if unsafe {
        SetWindowPos(
            h,
            HWND_TOPMOST,
            x,
            y,
            w,
            ht,
            SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        )
    } == 0
    {
        return 0;
    }
    unsafe {
        ShowWindow(h, SW_SHOW);
        SetForegroundWindow(h);
        (GetForegroundWindow() == h) as i32
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn placement_and_tray_respect_negative_monitors() {
        let a = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1040,
        };
        assert_eq!(placed(a, -10, 20, 800, 600), Some([-800, 0, 800, 600]));
        assert_eq!(
            tray(a, POINT { x: 0, y: 1040 }, 3, 96),
            Some([-344, 916, 336, 116])
        );
    }
    #[test]
    fn audio_dpi_and_autofit_cross_blood_abi() {
        let mut out = [0; 2];
        assert_eq!(
            unsafe {
                redux_window_audio(
                    216,
                    600,
                    96,
                    144,
                    16,
                    0,
                    1040,
                    900,
                    out.as_mut_ptr(),
                    out.len(),
                )
            },
            1
        );
        assert_eq!(out, [700, 340]);
        assert_eq!(
            unsafe {
                redux_window_audio(
                    0,
                    600,
                    96,
                    144,
                    16,
                    0,
                    1040,
                    900,
                    out.as_mut_ptr(),
                    out.len(),
                )
            },
            1
        );
        assert_eq!(out, [124, 916]);
        assert_eq!(
            unsafe { redux_window_scale(640, 480, 1920, 1080, 968, 100, 0) },
            2.25
        );
        assert_eq!(
            unsafe { redux_window_scale(640, 480, 1920, 1080, 968, 100, 1) },
            1.0
        );
    }
    #[test]
    fn invalid_geometry_is_rejected() {
        let a = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 1,
        };
        assert_eq!(placed(a, 0, 0, 3, 3), None);
        assert_eq!(tray(a, POINT { x: 0, y: 0 }, 1, 96), None);
    }
}

