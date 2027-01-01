//! Windows captures the transparent GPUI window, while the presenter lives in
//! its own HWND. Supply a frame only when DWM asks the window thread for one.
use super::State;
use std::{
    cell::Cell,
    ffi::c_void,
    ptr,
    time::{Duration, Instant},
};
use windows_sys::Win32::Graphics::{
    Dwm::{
        DWMWA_FORCE_ICONIC_REPRESENTATION, DWMWA_HAS_ICONIC_BITMAP, DwmInvalidateIconicBitmaps,
        DwmSetIconicLivePreviewBitmap, DwmSetIconicThumbnail, DwmSetWindowAttribute,
    },
    Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, DeleteObject},
};

thread_local! {
    static REQUESTED: Cell<Option<Instant>> = const { Cell::new(None) };
}

#[derive(Default)]
pub(super) struct Preview {
    media: Option<u32>,
}

impl Preview {
    pub(super) fn sync(&mut self, hwnd: *mut c_void, state: &State) {
        let media = (state.load == 2).then_some(state.playlist_id);
        if self.media.is_some() != media.is_some() {
            let enabled = i32::from(media.is_some());
            for attribute in [DWMWA_HAS_ICONIC_BITMAP, DWMWA_FORCE_ICONIC_REPRESENTATION] {
                // SAFETY: this is the player HWND on its owning thread. DWM
                // reads one BOOL synchronously.
                unsafe {
                    DwmSetWindowAttribute(
                        hwnd,
                        attribute as u32,
                        ptr::from_ref(&enabled).cast(),
                        size_of::<i32>() as u32,
                    );
                }
            }
        }
        // Invalidation causes another request only while the thumbnail is in
        // use. Also refresh paused frames after seeks and subtitle edits.
        if self.media != media
            || REQUESTED
                .get()
                .is_some_and(|t| t.elapsed() >= Duration::from_secs(1))
        {
            self.media = media;
            REQUESTED.set(None);
            unsafe {
                DwmInvalidateIconicBitmaps(hwnd);
            }
        }
    }
}

fn fit(w: usize, h: usize, max_w: usize, max_h: usize) -> (usize, usize) {
    if w * max_h > h * max_w {
        (max_w, (max_w * h / w).max(1))
    } else {
        ((max_h * w / h).max(1), max_h)
    }
}

fn scale(
    src: &[u8],
    width: usize,
    height: usize,
    bottom_up: bool,
    dst: &mut [u8],
    w: usize,
    h: usize,
) {
    for (y, row) in dst.chunks_exact_mut(w * 4).enumerate() {
        let sy = y * height / h;
        let offset = if bottom_up { height - 1 - sy } else { sy } * width * 4;
        for (x, pixel) in row.chunks_exact_mut(4).enumerate() {
            let start = offset + x * width / w * 4;
            pixel[..3].copy_from_slice(&src[start..start + 3]);
            pixel[3] = 255;
        }
    }
}

// SAFETY: CanopyBridge holds the displayed DIB or WIC pixels for this call.
// The dimensions and byte count are checked before constructing either slice.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn canopy_submit_thumbnail(
    hwnd: *mut c_void,
    live: i32,
    max_w: u32,
    max_h: u32,
    pixels: *const u8,
    width: i32,
    signed_height: i32,
    len: usize,
) -> i32 {
    let height = signed_height.unsigned_abs() as usize;
    if pixels.is_null()
        || !(1..=16384).contains(&width)
        || !(1..=16384).contains(&height)
        || !(1..=8192).contains(&max_w)
        || !(1..=8192).contains(&max_h)
        || len < width as usize * height * 4
    {
        return 0;
    }
    let width = width as usize;
    let (w, h) = fit(width, height, max_w as usize, max_h as usize);
    if w * h > 32 * 1024 * 1024 {
        return 0;
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = ptr::null_mut();
    unsafe {
        let bitmap = CreateDIBSection(
            ptr::null_mut(),
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            ptr::null_mut(),
            0,
        );
        if bitmap.is_null() {
            return 0;
        }
        let src = std::slice::from_raw_parts(pixels, width * height * 4);
        let dst = std::slice::from_raw_parts_mut(bits.cast::<u8>(), w * h * 4);
        scale(src, width, height, signed_height > 0, dst, w, h);
        let result = if live != 0 {
            DwmSetIconicLivePreviewBitmap(hwnd, bitmap, ptr::null(), 0)
        } else {
            DwmSetIconicThumbnail(hwnd, bitmap, 0)
        };
        DeleteObject(bitmap);
        REQUESTED.set(Some(Instant::now()));
        i32::from(result >= 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_preserves_aspect_and_never_loses_a_dimension() {
        assert_eq!(fit(1920, 1080, 320, 200), (320, 180));
        assert_eq!(fit(1080, 1920, 320, 160), (90, 160));
        assert_eq!(fit(1, 500, 100, 100), (1, 100));
    }

    #[test]
    fn dib_rows_are_opaque_and_upright() {
        let src = [1, 2, 3, 0, 4, 5, 6, 0, 7, 8, 9, 0, 10, 11, 12, 0];
        let mut dst = [0; 8];
        scale(&src, 2, 2, true, &mut dst, 1, 2);
        assert_eq!(dst, [7, 8, 9, 255, 1, 2, 3, 255]);
        scale(&src, 2, 2, false, &mut dst, 1, 2);
        assert_eq!(dst, [1, 2, 3, 255, 7, 8, 9, 255]);
    }
}
