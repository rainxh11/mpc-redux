use super::*;
use mpc_preferences::Theme;

fn style(dpi: i32) -> Style {
    Style {
        dpi,
        size: 14,
        transparency: 12,
        shadow: 0,
        aa: 1,
        consolas: 0,
        foreground: 0xe0e0e0,
        start: 0x302820,
        end: 0x302820,
    }
}

struct Surface {
    dc: HDC,
    _bitmap: Object,
}
impl Surface {
    fn new() -> Self {
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let bitmap = Object(CreateBitmap(960, 540, 1, 32, null_mut()));
            assert!(!SelectObject(dc, bitmap.0).is_null());
            Surface {
                dc,
                _bitmap: bitmap,
            }
        }
    }

    fn pixel(&self, x: i32, y: i32) -> u32 {
        unsafe { bgr(GetPixel(self.dc, x, y)) }
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.dc);
        }
    }
}

#[test]
fn bundled_face_is_selected_and_sizing_handles_unicode_and_dpi() {
    let surface = Surface::new();
    let palette = Palette::new(Theme::palette("ember", false), false);
    let mut osd = Osd::default();
    let measure = |text: &str, dpi| {
        let mut message = Osd::default();
        message.show(1, &text.encode_utf16().collect::<Vec<_>>(), 0, false, false);
        Canvas::new(surface.dc, &style(dpi), palette)
            .measure(&message, 960, 540)
            .unwrap()
    };
    let narrow = measure("iii 11:11", 96);
    let wide = measure("WWW 08:08", 96);
    assert_eq!(narrow.right, wide.right);
    let scaled = measure("WWW 08:08", 192);
    let style = style(96);
    let canvas = Canvas::new(surface.dc, &style, palette);
    canvas.with_font(14, || unsafe {
        let mut face = [0; 64];
        let len = GetTextFaceW(surface.dc, face.len() as i32, face.as_mut_ptr());
        let actual = String::from_utf16_lossy(&face[..len as usize]);
        assert_eq!(actual.trim_end_matches('\0'), MONO_LEGACY);
    });
    assert!(scaled.bottom >= wide.bottom * 2 - 2);
    osd.show(
        2,
        &"日本語 & café\r\n00:01 / 02:35"
            .encode_utf16()
            .collect::<Vec<_>>(),
        0,
        false,
        false,
    );
    let measured = canvas.measure(&osd, 960, 540).unwrap();
    assert_eq!(measured.right, 944);
    assert!(measured.bottom > wide.bottom);
    assert!(canvas.measure(&osd, 10, 10).is_none());
    let clipped = canvas.measure(&osd, 140, 120).unwrap();
    assert_eq!(clipped.left, 16);
    assert!(clipped.bottom <= 104);
    canvas.window(
        &osd,
        measured.right - measured.left,
        measured.bottom - measured.top,
    );
    assert_eq!(surface.pixel(0, 0), 0xff00ff);
    assert_eq!(surface.pixel(20, 0), palette.surface);
    assert_eq!(surface.pixel(12, 18), palette.accent);
    assert_eq!(surface.pixel(20, 18), palette.surface);
}

#[test]
fn mixer_has_themed_message_chapters_buttons_and_matching_seek_targets() {
    let surface = Surface::new();
    let style = style(96);
    let palette = Palette::new(Theme::palette("fjord", true), false);
    let canvas = Canvas::new(surface.dc, &style, palette);
    let chapters = [0, 250_000_000];
    let layout = redux_osd_layout(960, 540, 96, 32);
    let controls = Controls {
        bar: layout.bar,
        track: layout.track,
        close: layout.close,
        exit: layout.exit,
        position: 500_000_000,
        duration: 1_000_000_000,
        chapters: chapters.as_ptr(),
        count: chapters.len(),
        seek: 1,
        fly: 1,
        over_close: 1,
        over_exit: 0,
    };
    let mut osd = Osd::default();
    osd.show(
        1,
        &"Paused".encode_utf16().collect::<Vec<_>>(),
        0,
        false,
        false,
    );
    let mut cursor = RECT::default();
    canvas.bitmap(&osd, 960, 540, &controls, &mut cursor);
    assert_eq!(surface.pixel(28, 76), palette.accent);
    assert_eq!(surface.pixel(100, 517), palette.video_accent);
    assert_eq!(surface.pixel(253, 517), palette.video_text);
    assert_eq!(surface.pixel(780, 517), palette.edge);
    assert_eq!(surface.pixel(888, 20), palette.surface);
    assert_eq!(surface.pixel(924, 25), palette.scrim);
    let seek = |x| unsafe { redux_osd_seek(&controls.track, 96, x, controls.duration) };
    assert_eq!(seek((cursor.left + cursor.right) / 2), controls.position);
    assert_eq!(seek(0), 0);
    assert_eq!(seek(960), controls.duration);
}
