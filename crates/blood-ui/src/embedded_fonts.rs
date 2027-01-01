//! Process-private memory fonts. Own on the rendering thread until subtitles stop.
use std::{ffi::c_void, marker::PhantomData, rc::Rc};
use crate::demux_mkv::FontAttachment;
#[path = "embedded_fonts_copy.rs"]
mod copy;
pub(crate) use copy::{validate_for_copy, validate_bytes_for_copy};

const MAX_FONTS: usize = 16;
const MAX_FONT_BYTES: usize = 4 * 1024 * 1024;
const MAX_TOTAL_BYTES: usize = 16 * 1024 * 1024;

unsafe extern "C" {
    fn redux_embedded_font_validate(data: *const u8, data_len: usize, name: *const u8, name_len: usize, mime: *const u8, mime_len: usize) -> u32;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn AddFontMemResourceEx(data: *const c_void, size: u32, reserved: *mut c_void, count: *mut u32) -> *mut c_void;
    fn RemoveFontMemResourceEx(handle: *mut c_void) -> i32;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontError { TooMany, InvalidRange, TooLarge, InvalidFont, Allocation, RegisterFailed, UnregisterFailed }

/// GDI memory resources are process-private and non-enumerable. This guard is
/// deliberately !Send and !Sync; retain and destroy it on the renderer thread.
pub struct EmbeddedFonts {
    handles: Vec<*mut c_void>,
    _thread: PhantomData<Rc<()>>,
}

/// Only bounded, validated copies may leave the decoder thread. The mapping
/// itself belongs to the packet reader and may disappear before delivery.
pub struct FontBatch(Vec<Vec<u8>>);

impl FontBatch {
    pub fn read(data: &[u8], fonts: &[FontAttachment]) -> Result<Self, FontError> {
        if fonts.len() > MAX_FONTS { return Err(FontError::TooMany); }
        let mut copies = Vec::<Vec<u8>>::new();
        copies.try_reserve_exact(fonts.len()).map_err(|_| FontError::Allocation)?;
        let mut total = 0usize;
        for font in fonts {
            if font.size == 0 || font.size > MAX_FONT_BYTES { return Err(FontError::TooLarge); }
            total = total.checked_add(font.size).ok_or(FontError::TooLarge)?;
            if total > MAX_TOTAL_BYTES { return Err(FontError::TooLarge); }
            let end = font.offset.checked_add(font.size).ok_or(FontError::InvalidRange)?;
            let bytes = data.get(font.offset..end).ok_or(FontError::InvalidRange)?;
            let mut copy = Vec::new();
            copy.try_reserve_exact(bytes.len()).map_err(|_| FontError::Allocation)?;
            copy.extend_from_slice(bytes);
            let name = font.name.as_bytes();
            let mime = font.mime.as_bytes();
            // SAFETY: all slices remain alive and immutable for the duration of the call.
            let valid = unsafe { redux_embedded_font_validate(copy.as_ptr(), copy.len(), name.as_ptr(), name.len(), mime.as_ptr(), mime.len()) };
            if valid == 0 { return Err(FontError::InvalidFont); }
            copies.push(copy);
        }
        Ok(Self(copies))
    }
}

impl EmbeddedFonts {
    #[cfg(test)]
    pub fn register(data: &[u8], fonts: &[FontAttachment]) -> Result<Self, FontError> {
        Self::install(FontBatch::read(data, fonts)?)
    }
    pub fn install(batch: FontBatch) -> Result<Self, FontError> {
        let mut guard = Self { handles: Vec::new(), _thread: PhantomData };
        guard.handles.try_reserve_exact(batch.0.len()).map_err(|_| FontError::Allocation)?;
        for bytes in &batch.0 {
            let mut count = 0;
            // SAFETY: the validated owned bytes remain alive throughout the call;
            // GDI documents that it makes its own copy of the resource.
            let handle = unsafe { AddFontMemResourceEx(bytes.as_ptr().cast(), bytes.len() as u32, std::ptr::null_mut(), &mut count) };
            if handle.is_null() { return Err(FontError::RegisterFailed); }
            guard.handles.push(handle);
            if count != 1 { return Err(FontError::RegisterFailed); }
        }
        Ok(guard)
    }
    #[cfg(test)]
    pub fn len(&self) -> usize { self.handles.len() }
    #[cfg(test)]
    pub fn is_empty(&self) -> bool { self.handles.is_empty() }
    /// Attempt to remove every resource; failed handles remain available to retry.
    pub fn unload(&mut self) -> Result<(), FontError> {
        let mut failed = false;
        let mut i = self.handles.len();
        while i > 0 {
            i -= 1;
            // SAFETY: each handle was returned by AddFontMemResourceEx and has
            // not been successfully removed yet.
            if unsafe { RemoveFontMemResourceEx(self.handles[i]) } != 0 { self.handles.remove(i); }
            else { failed = true; }
        }
        if failed { Err(FontError::UnregisterFailed) } else { Ok(()) }
    }
}
impl Drop for EmbeddedFonts { fn drop(&mut self) { let _ = self.unload(); } }

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub(crate) const TTF: &[u8] = &[0,1,0,0,0,10,0,128,0,3,0,32,79,83,47,50,69,33,68,53,0,0,1,40,0,0,0,96,99,109,97,112,0,12,0,148,0,0,1,144,0,0,0,52,103,108,121,102,24,222,251,121,0,0,1,204,0,0,0,24,104,101,97,100,48,30,4,222,0,0,0,172,0,0,0,54,104,104,101,97,4,178,2,90,0,0,0,228,0,0,0,36,104,109,116,120,2,88,0,0,0,0,1,136,0,0,0,6,108,111,99,97,0,12,0,0,0,0,1,196,0,0,0,6,109,97,120,112,0,4,0,5,0,0,1,8,0,0,0,32,110,97,109,101,10,52,53,76,0,0,1,228,0,0,1,140,112,111,115,116,0,3,0,0,0,0,3,112,0,0,0,32,0,1,0,0,0,1,0,0,102,161,160,251,95,15,60,245,0,1,3,232,0,0,0,0,231,88,224,161,0,0,0,0,231,88,224,161,0,100,0,0,1,244,2,188,0,0,0,3,0,2,0,0,0,0,0,0,0,1,0,0,3,32,255,56,0,0,2,88,0,0,0,200,1,144,0,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1,0,1,0,0,0,2,0,3,0,1,0,0,0,0,0,2,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,3,2,88,1,144,0,5,0,4,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1,0,0,0,0,0,0,0,0,0,0,0,0,63,63,63,63,0,0,0,65,0,65,3,32,255,56,0,0,3,32,0,200,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,32,0,0,2,88,0,0,0,0,0,0,0,0,0,2,0,0,0,3,0,0,0,20,0,3,0,1,0,0,0,20,0,4,0,32,0,0,0,4,0,4,0,1,0,0,0,65,255,255,0,0,0,65,255,255,255,192,0,1,0,0,0,0,0,0,0,0,0,12,0,0,0,1,0,100,0,0,1,244,2,188,0,2,0,0,51,19,19,100,200,200,2,188,253,68,0,0,0,12,0,150,0,1,0,0,0,0,0,1,0,22,0,0,0,1,0,0,0,0,0,2,0,7,0,22,0,1,0,0,0,0,0,3,0,22,0,29,0,1,0,0,0,0,0,4,0,22,0,0,0,1,0,0,0,0,0,5,0,11,0,51,0,1,0,0,0,0,0,6,0,20,0,62,0,3,0,1,4,9,0,1,0,44,0,82,0,3,0,1,4,9,0,2,0,14,0,126,0,3,0,1,4,9,0,3,0,44,0,140,0,3,0,1,4,9,0,4,0,44,0,82,0,3,0,1,4,9,0,5,0,22,0,184,0,3,0,1,4,9,0,6,0,40,0,206,83,121,110,116,104,101,116,105,99,32,69,109,98,101,100,100,101,100,32,84,84,70,82,101,103,117,108,97,114,83,121,110,116,104,101,116,105,99,69,109,98,101,100,100,101,100,84,84,70,45,49,86,101,114,115,105,111,110,32,49,46,48,83,121,110,116,104,101,116,105,99,69,109,98,101,100,100,101,100,84,84,70,0,83,0,121,0,110,0,116,0,104,0,101,0,116,0,105,0,99,0,32,0,69,0,109,0,98,0,101,0,100,0,100,0,101,0,100,0,32,0,84,0,84,0,70,0,82,0,101,0,103,0,117,0,108,0,97,0,114,0,83,0,121,0,110,0,116,0,104,0,101,0,116,0,105,0,99,0,69,0,109,0,98,0,101,0,100,0,100,0,101,0,100,0,84,0,84,0,70,0,45,0,49,0,86,0,101,0,114,0,115,0,105,0,111,0,110,0,32,0,49,0,46,0,48,0,83,0,121,0,110,0,116,0,104,0,101,0,116,0,105,0,99,0,69,0,109,0,98,0,101,0,100,0,100,0,101,0,100,0,84,0,84,0,70,0,3,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0];
    const OTF: &[u8] = &[79,84,84,79,0,9,0,128,0,3,0,16,67,70,70,32,9,189,71,106,0,0,3,64,0,0,0,113,79,83,47,50,69,33,68,53,0,0,1,0,0,0,0,96,99,109,97,112,0,12,0,148,0,0,2,236,0,0,0,52,104,101,97,100,48,32,4,222,0,0,0,156,0,0,0,54,104,104,101,97,4,178,2,90,0,0,0,212,0,0,0,36,104,109,116,120,2,88,0,0,0,0,3,180,0,0,0,6,109,97,120,112,0,2,80,0,0,0,0,248,0,0,0,6,110,97,109,101,5,37,53,66,0,0,1,96,0,0,1,140,112,111,115,116,0,3,0,0,0,0,3,32,0,0,0,32,0,1,0,0,0,1,0,0,208,93,169,90,95,15,60,245,0,3,3,232,0,0,0,0,231,88,224,161,0,0,0,0,231,88,224,161,0,100,0,0,1,244,2,188,0,0,0,3,0,2,0,0,0,0,0,0,0,1,0,0,3,32,255,56,0,0,2,88,0,0,0,200,1,144,0,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1,0,0,80,0,0,2,0,0,0,3,2,88,1,144,0,5,0,4,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1,0,0,0,0,0,0,0,0,0,0,0,0,63,63,63,63,0,0,0,65,0,65,3,32,255,56,0,0,3,32,0,200,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,32,0,0,0,0,0,12,0,150,0,1,0,0,0,0,0,1,0,22,0,0,0,1,0,0,0,0,0,2,0,7,0,22,0,1,0,0,0,0,0,3,0,22,0,29,0,1,0,0,0,0,0,4,0,22,0,0,0,1,0,0,0,0,0,5,0,11,0,51,0,1,0,0,0,0,0,6,0,20,0,62,0,3,0,1,4,9,0,1,0,44,0,82,0,3,0,1,4,9,0,2,0,14,0,126,0,3,0,1,4,9,0,3,0,44,0,140,0,3,0,1,4,9,0,4,0,44,0,82,0,3,0,1,4,9,0,5,0,22,0,184,0,3,0,1,4,9,0,6,0,40,0,206,83,121,110,116,104,101,116,105,99,32,69,109,98,101,100,100,101,100,32,79,84,70,82,101,103,117,108,97,114,83,121,110,116,104,101,116,105,99,69,109,98,101,100,100,101,100,79,84,70,45,49,86,101,114,115,105,111,110,32,49,46,48,83,121,110,116,104,101,116,105,99,69,109,98,101,100,100,101,100,79,84,70,0,83,0,121,0,110,0,116,0,104,0,101,0,116,0,105,0,99,0,32,0,69,0,109,0,98,0,101,0,100,0,100,0,101,0,100,0,32,0,79,0,84,0,70,0,82,0,101,0,103,0,117,0,108,0,97,0,114,0,83,0,121,0,110,0,116,0,104,0,101,0,116,0,105,0,99,0,69,0,109,0,98,0,101,0,100,0,100,0,101,0,100,0,79,0,84,0,70,0,45,0,49,0,86,0,101,0,114,0,115,0,105,0,111,0,110,0,32,0,49,0,46,0,48,0,83,0,121,0,110,0,116,0,104,0,101,0,116,0,105,0,99,0,69,0,109,0,98,0,101,0,100,0,100,0,101,0,100,0,79,0,84,0,70,0,0,0,2,0,0,0,3,0,0,0,20,0,3,0,1,0,0,0,20,0,4,0,32,0,0,0,4,0,4,0,1,0,0,0,65,255,255,0,0,0,65,255,255,255,192,0,1,0,0,0,0,0,3,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1,0,4,1,0,1,1,1,21,83,121,110,116,104,101,116,105,99,69,109,98,101,100,100,101,100,79,84,70,0,1,1,1,25,248,27,2,248,27,3,248,24,4,239,139,248,136,249,80,5,226,15,139,247,5,18,229,17,0,1,1,1,23,83,121,110,116,104,101,116,105,99,32,69,109,98,101,100,100,101,100,32,79,84,70,0,0,0,0,34,0,2,1,1,4,18,248,236,14,248,236,239,22,247,92,249,80,247,92,253,80,5,14,0,0,0,2,88,0,0,0,0,0,0];
    fn entry(name: &str, mime: &str, size: usize) -> FontAttachment {
        FontAttachment { name: name.into(), mime: mime.into(), offset: 0, size }
    }
    #[test]
    fn synthetic_fonts_register_and_unload() {
        for (bytes, name, mime) in [(TTF,"synthetic.ttf","font/ttf"),(OTF,"synthetic.otf","font/otf")] {
            let mut fonts = EmbeddedFonts::register(bytes, &[entry(name,mime,bytes.len())]).unwrap();
            assert_eq!(fonts.len(), 1);
            assert_eq!(fonts.unload(), Ok(()));
            assert!(fonts.is_empty());
            assert_eq!(fonts.unload(), Ok(()));
        }
    }
    #[test]
    fn batch_rejects_invalid_metadata_and_ranges() {
        let valid = entry("synthetic.ttf", "font/ttf", TTF.len());
        let mut invalid = entry("../bad.ttf", "font/ttf", TTF.len());
        assert!(matches!(EmbeddedFonts::register(TTF, &[valid.clone(),invalid.clone()]), Err(FontError::InvalidFont)));
        invalid.name = "bad.ttf".into(); invalid.offset = usize::MAX;
        assert!(matches!(EmbeddedFonts::register(TTF, &[invalid]), Err(FontError::InvalidRange)));
        let mut bytes = TTF.to_vec(); bytes[0] ^= 1;
        assert!(matches!(EmbeddedFonts::register(&bytes, &[valid.clone()]), Err(FontError::InvalidFont)));
        assert!(matches!(EmbeddedFonts::register(TTF, &vec![valid;17]), Err(FontError::TooMany)));
    }
}
