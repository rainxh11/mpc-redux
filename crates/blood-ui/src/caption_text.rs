//! Thin UTF-8 adapter for the Blood legacy subtitle converter.
unsafe extern "C" {
    fn redux_caption_text_convert(data: *const u8, len: usize, ext: *const u8, ext_len: usize, fps: f64, out: *mut u8, cap: usize) -> u64;
}

/// Converts a recognized legacy caption file into SubRip. `None` means that
/// the input is unsupported, invalid, too large, or contains no valid cues.
pub fn convert(data: &str, ext: &str, fps: f64) -> Option<String> {
    if data.len() > 16 * 1024 * 1024 || ext.len() > 32 { return None; }
    let needed = unsafe { redux_caption_text_convert(data.as_ptr(), data.len(), ext.as_ptr(), ext.len(), fps, std::ptr::null_mut(), 0) };
    let len = usize::try_from(needed).ok()?;
    if len == 0 || len > 32 * 1024 * 1024 { return None; }
    let mut output = vec![0; len];
    let written = unsafe { redux_caption_text_convert(data.as_ptr(), data.len(), ext.as_ptr(), ext.len(), fps, output.as_mut_ptr(), output.len()) };
    if written != needed { return None; }
    String::from_utf8(output).ok()
}

#[cfg(test)]
mod tests {
    use super::convert;
    #[test]
    fn real_blood_conversion_preserves_unicode_and_timing() {
        let s = convert("[12][35]/مرحبا|/世界", ".sub", 25.0).unwrap();
        assert!(s.contains("00:00:01,200 --> 00:00:03,500"));
        assert!(s.contains("<i>مرحبا</i>\n<i>世界</i>"));
        assert!(convert("{10}{20}missing fps", "sub", f64::NAN).is_none());
        assert!(convert("nonsense", "txt", 25.0).is_none());
    }
}
