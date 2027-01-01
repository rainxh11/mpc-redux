//! XSUB bitmap ownership and Blood ABI adapter.
unsafe extern "C" {
    fn redux_xsub_decode(data: *const u8, len: usize, canvas_w: u64, canvas_h: u64, mode: u64, out: *mut u8, cap: usize) -> u64;
    fn redux_xsub_visible(start: i64, end: i64, position: i64) -> i32;
    fn redux_xsub_blend(src: *const u8, len: usize, iw: u64, ih: u64, ix: u64, iy: u64, sw: u64, sh: u64, dst: *mut u8, dst_len: usize, dw: u64, dh: u64, opacity: u64) -> i32;
    fn redux_subtitles_hash(data: *const u8, len: usize, initial: u64) -> u64;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub start_ms: i64,
    pub end_ms: i64,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    /// Straight-alpha BGRA, including unassociated RGB in transparent pixels.
    pub bgra: Vec<u8>,
}

/// Decode a packet when the stream's DXSB/DXSA tag is unavailable.
/// Returns None if both interpretations are valid or the packet is invalid.
pub fn decode(data: &[u8], width: u32, height: u32) -> Option<Image> {
    decode_mode(data, width, height, 2)
}

/// Decode with the stream's codec tag, where `alpha` is true for DXSA.
pub fn decode_with_alpha(data: &[u8], width: u32, height: u32, alpha: bool) -> Option<Image> {
    decode_mode(data, width, height, u64::from(alpha))
}

fn decode_mode(data: &[u8], width: u32, height: u32, mode: u64) -> Option<Image> {
    let needed = unsafe { redux_xsub_decode(data.as_ptr(), data.len(), width.into(), height.into(), mode, std::ptr::null_mut(), 0) };
    let needed = usize::try_from(needed).ok().filter(|n| *n >= 48 && *n <= 48 + 8_294_400 * 4)?;
    let mut result = vec![0u8; needed];
    let got = unsafe { redux_xsub_decode(data.as_ptr(), data.len(), width.into(), height.into(), mode, result.as_mut_ptr(), result.len()) };
    if got != needed as u64 { return None; }
    let number = |offset: usize| u64::from_le_bytes(result[offset..offset + 8].try_into().unwrap());
    let start_ms = i64::try_from(number(0)).ok()?;
    let end_ms = i64::try_from(number(8)).ok()?;
    let x = u32::try_from(number(16)).ok()?;
    let y = u32::try_from(number(24)).ok()?;
    let width = u32::try_from(number(32)).ok()?;
    let height = u32::try_from(number(40)).ok()?;
    if (width as usize).checked_mul(height as usize)?.checked_mul(4)? != needed - 48 { return None; }
    Some(Image { start_ms, end_ms, x, y, width, height, bgra: result.split_off(48) })
}

struct Frame { image: Image, hash: u64 }

#[derive(Default)]
pub struct Stream { frames: Vec<Frame> }
impl Stream {
    pub fn packet(&mut self, data: &[u8], canvas: (u32, u32), tag: u32) -> bool {
        let image = match tag.to_le_bytes() {
            [0,0,0,0] => decode(data, canvas.0, canvas.1),
            [b'D',b'X',b'S',b'B'] => decode_with_alpha(data, canvas.0, canvas.1, false),
            [b'D',b'X',b'S',b'A'] => decode_with_alpha(data, canvas.0, canvas.1, true),
            _ => None,
        };
        let Some(image) = image else { return false };
        let mut hash = unsafe { redux_subtitles_hash(image.bgra.as_ptr(), image.bgra.len(), 14695981039346656037) };
        for value in [image.x,image.y,image.width,image.height] {
            let data = value.to_le_bytes();
            hash = unsafe { redux_subtitles_hash(data.as_ptr(), data.len(), hash) };
        }
        if self.frames.iter().any(|f| f.hash == hash && f.image == image) { return true; }
        self.frames.push(Frame { image, hash });
        self.frames.sort_by_key(|f| f.image.start_ms);
        let mut bytes: usize = self.frames.iter().map(|f| f.image.bgra.len()).sum();
        while self.frames.len() > 64 || bytes > 128 * 1024 * 1024 {
            bytes -= self.frames.remove(0).image.bgra.len();
        }
        true
    }
    fn visible(&self, time: i64) -> impl Iterator<Item = &Frame> {
        self.frames.iter().filter(move |f| unsafe { redux_xsub_visible(f.image.start_ms, f.image.end_ms, time) != 0 })
    }
    pub fn overlay(&self, time: i64, canvas: (u32,u32), width: u32, height: u32, bgra: &mut [u8], opacity: u8) -> Result<(), String> {
        for frame in self.visible(time) {
            let image = &frame.image;
            let ok = unsafe { redux_xsub_blend(image.bgra.as_ptr(), image.bgra.len(), image.width.into(), image.height.into(), image.x.into(), image.y.into(), canvas.0.into(), canvas.1.into(), bgra.as_mut_ptr(), bgra.len(), width.into(), height.into(), opacity.into()) };
            if ok == 0 { return Err("Could not composite XSUB subtitle".into()); }
        }
        Ok(())
    }
    pub fn revision(&self, time: i64) -> u64 {
        self.visible(time).fold(0u64, |hash, frame| {
            let bytes = frame.hash.to_le_bytes();
            unsafe { redux_subtitles_hash(bytes.as_ptr(), bytes.len(), if hash == 0 { 14695981039346656037 } else { hash }) }
        })
    }
    pub fn clear_on_seek(&mut self) { self.frames.clear(); }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(alpha: bool) -> Vec<u8> {
        let mut p = b"[00:00:01.250-00:00:03.500]".to_vec();
        p.extend_from_slice(&[4,0,2,0,1,0,2,0,4,0,3,0,1,0, 0,0,0, 255,0,0, 0,255,0, 0,0,255]);
        if alpha { p.extend_from_slice(&[0,64,128,255]); }
        p.extend_from_slice(&[0x9a,0x10]);
        p
    }

    #[test]
    fn dxsb_and_dxsa_pixels_times_and_validation() {
        for alpha in [false, true] {
            let p = packet(alpha);
            let image = decode(&p, 6, 4).unwrap();
            assert_eq!((image.start_ms,image.end_ms,image.x,image.y,image.width,image.height), (1250,3500,1,2,4,2));
            assert_eq!(&image.bgra[0..4], &[0,0,255,if alpha {64} else {255}]);
            assert_eq!(&image.bgra[8..12], &[0,255,0,if alpha {128} else {255}]);
            assert_eq!(&image.bgra[16..20], &[0,0,0,0]);
            assert_eq!(Some(image), decode_with_alpha(&p, 6, 4, alpha));
            assert!(decode_with_alpha(&p, 6, 4, !alpha).is_none());
            assert!(decode(&p, 4, 4).is_none());
            assert!(decode(&p[..p.len()-1], 0, 0).is_none());
        }
    }
}
