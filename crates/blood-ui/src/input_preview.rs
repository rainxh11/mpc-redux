//! Owned BGRA snapshot for DWM requests. Publishing must happen outside a
//! Player borrow because thumbnail callbacks can be sent synchronously.
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    sync::Arc,
};
use windows_sys::Win32::Foundation::HWND;
#[derive(Clone)]
struct Snapshot {
    width: i32,
    height: i32,
    pixels: Arc<[u8]>,
}
thread_local! { static SNAPSHOT:RefCell<Option<Snapshot>>=const {RefCell::new(None)}; }
/// The host owns this function for as long as it remains registered.
pub type ThumbnailCallback = unsafe extern "C" fn(
    hwnd: *mut c_void,
    live: i32,
    max_w: u32,
    max_h: u32,
    pixels: *const u8,
    width: i32,
    height: i32,
    len: usize,
) -> i32;
thread_local! { static CALLBACK: Cell<Option<ThumbnailCallback>> = const { Cell::new(None) }; }
/// Register or clear the optional GPUI DWM submission function on the UI thread.
pub fn set_callback(callback: Option<ThumbnailCallback>) {
    CALLBACK.set(callback);
}
/// Supply upright, tightly packed BGRA pixels. Passing None clears the frame.
pub fn set_frame(frame: Option<(u32, u32, &[u8])>) -> bool {
    let next = match frame {
        None => None,
        Some((w, h, bytes)) => {
            if w == 0 || h == 0 || w > 16384 || h > 16384 {
                return false;
            }
            let Some(len) = (w as usize)
                .checked_mul(h as usize)
                .and_then(|n| n.checked_mul(4))
            else {
                return false;
            };
            if len > 128 * 1024 * 1024 || bytes.len() != len {
                return false;
            }
            Some(Snapshot {
                width: w as i32,
                height: h as i32,
                pixels: Arc::from(bytes),
            })
        }
    };
    SNAPSHOT.with_borrow_mut(|s| *s = next);
    true
}
pub fn submit(hwnd: HWND, live: bool, width: u32, height: u32) -> bool {
    let Some(frame) = SNAPSHOT.with_borrow(|s| s.clone()) else {
        return false;
    };
    if width == 0 || height == 0 {
        return false;
    }
    let Some(callback) = CALLBACK.get() else {
        return false;
    };
    unsafe {
        callback(
            hwnd,
            live as i32,
            width,
            height,
            frame.pixels.as_ptr(),
            frame.width,
            frame.height,
            frame.pixels.len(),
        ) != 0
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn optional_callback_receives_owned_snapshot() {
        thread_local! { static RESULT: Cell<(i32,u32,u32,i32,i32,usize,u8)> = const {Cell::new((0,0,0,0,0,0,0))}; }
        unsafe extern "C" fn inspect(
            _: *mut c_void,
            live: i32,
            max_w: u32,
            max_h: u32,
            pixels: *const u8,
            width: i32,
            height: i32,
            len: usize,
        ) -> i32 {
            let first = unsafe { *pixels };
            RESULT.set((live, max_w, max_h, width, height, len, first));
            1
        }
        assert!(set_frame(Some((1, 1, &[7, 8, 9, 10]))));
        set_callback(None);
        assert!(!submit(std::ptr::null_mut(), true, 8, 9));
        set_callback(Some(inspect));
        assert!(submit(std::ptr::null_mut(), true, 8, 9));
        assert_eq!(RESULT.get(), (1, 8, 9, 1, 1, 4, 7));
        set_callback(None);
        set_frame(None);
    }
    #[test]
    fn frame_validation_rejects_truncated_and_oversized_data() {
        assert!(!set_frame(Some((2, 2, &[0; 15]))));
        assert!(!set_frame(Some((16385, 1, &[]))));
        assert!(set_frame(Some((1, 1, &[1, 2, 3, 4]))));
        assert!(set_frame(None));
    }
}
