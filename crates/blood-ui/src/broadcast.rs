//! Ownership and timing adapter for Blood's DVB and teletext decoders.
use std::hash::{Hash, Hasher};

unsafe extern "C" {
    fn redux_broadcast_dvb(data: *const u8, len: usize, out: *mut u8, cap: usize) -> u64;
    fn redux_broadcast_teletext(data: *const u8, len: usize, out: *mut u8, cap: usize) -> u64;
    fn redux_broadcast_blend(src: *const u8, len: usize, sw: u64, sh: u64, dst: *mut u8, dst_len: usize, dw: u64, dh: u64) -> i32;
    fn redux_broadcast_deadline(start: i64, duration: i64, timeout: u64) -> i64;
    fn redux_broadcast_compact(data: *const u8, len: usize, out: *mut u8, cap: usize) -> u64;
}

const MAX_HISTORY: usize = 16 * 1024 * 1024;
const MAX_CANVAS: usize = 8_294_400;

#[derive(Clone)]
struct Frame { start: i64, end: Option<i64>, width: u64, height: u64, pixels: Vec<u8>, text: String, hash: u64 }

#[derive(Default)]
pub struct Broadcast { codec: String, history: Vec<u8>, checkpoint: usize, pending: Option<(i64, Option<i64>)>, frames: Vec<Frame>, generation: u64 }

impl Broadcast {
    pub fn packet(&mut self, codec: &str, start_ms: i64, duration_ms: i64, bytes: &[u8]) -> bool {
        if !matches!(codec, "dvb_subtitle" | "dvb_teletext") || start_ms < 0 || duration_ms < 0 || bytes.is_empty() || self.frames.last().is_some_and(|f| start_ms < f.start) || self.pending.is_some_and(|(start, _)| start_ms < start) { return false }
        if self.codec != codec {
            self.clear_on_seek();
            self.codec = codec.to_owned();
        }
        let add = if codec == "dvb_teletext" && !self.history.is_empty() {
            if !(0x10..=0x1f).contains(&bytes[0]) { return false }
            &bytes[1..]
        } else { bytes };
        if self.history.len().checked_add(add.len()).is_none_or(|n| n > MAX_HISTORY) { return false }
        self.history.extend_from_slice(add);
        let packet_end = if duration_ms > 0 { match start_ms.checked_add(duration_ms) { Some(n) => Some(n), None => { self.history.truncate(self.checkpoint); self.pending = None; return false } } } else { None };
        let (frame_start, end) = self.pending.unwrap_or((start_ms, packet_end));
        let frame = if codec == "dvb_subtitle" {
            let mut header = [0u8; 32];
            let n = unsafe { redux_broadcast_dvb(self.history.as_ptr(), self.history.len(), header.as_mut_ptr(), header.len()) };
            if n == 0 { if self.pending.is_none() { self.pending = Some((start_ms, packet_end)); } return true }
            if n == u64::MAX { self.history.truncate(self.checkpoint); self.pending = None; return false }
            let field = |at: usize| u64::from_le_bytes(header[at..at + 8].try_into().unwrap());
            let (width, height, timeout, size) = (field(0), field(8), field(16), field(24));
            let Some(pixel_count) = width.checked_mul(height).and_then(|n| usize::try_from(n).ok()) else { self.history.truncate(self.checkpoint); self.pending = None; return false };
            let Some(size_usize) = usize::try_from(size).ok() else { self.history.truncate(self.checkpoint); self.pending = None; return false };
            if width == 0 || height == 0 || width > 8192 || height > 8192 || pixel_count > MAX_CANVAS || (size_usize != 0 && size_usize != pixel_count * 4) || n != 32 + size { self.history.truncate(self.checkpoint); self.pending = None; return false }
            let mut packed = vec![0; 32 + size_usize];
            if unsafe { redux_broadcast_dvb(self.history.as_ptr(), self.history.len(), packed.as_mut_ptr(), packed.len()) } != n { self.history.truncate(self.checkpoint); self.pending = None; return false }
            let duration = end.map_or(0, |value| value - frame_start);
            let deadline = unsafe { redux_broadcast_deadline(frame_start, duration, timeout) };
            if deadline < -1 { self.history.truncate(self.checkpoint); self.pending = None; return false }
            let end = (deadline >= 0).then_some(deadline);
            Frame { start: frame_start, end, width, height, pixels: packed.split_off(32), text: String::new(), hash: 0 }
        } else {
            let mut text = vec![0; 24 * 40 * 3];
            let n = unsafe { redux_broadcast_teletext(self.history.as_ptr(), self.history.len(), text.as_mut_ptr(), text.len()) };
            let Ok(n) = usize::try_from(n) else { self.history.truncate(self.checkpoint); self.pending = None; return false };
            if n > text.len() { self.history.truncate(self.checkpoint); self.pending = None; return false }
            text.truncate(n);
            let Ok(text) = String::from_utf8(text) else { self.history.truncate(self.checkpoint); self.pending = None; return false };
            Frame { start: start_ms, end, width: 0, height: 0, pixels: Vec::new(), text, hash: 0 }
        };
        if codec == "dvb_subtitle" {
            let size = unsafe { redux_broadcast_compact(self.history.as_ptr(), self.history.len(), std::ptr::null_mut(), 0) };
            if let Ok(size) = usize::try_from(size) {
                if size > 0 && size < self.history.len() {
                    let mut compact = vec![0; size];
                    if unsafe { redux_broadcast_compact(self.history.as_ptr(), self.history.len(), compact.as_mut_ptr(), compact.len()) } == size as u64 { self.history = compact; }
                }
            }
        }
        self.checkpoint = self.history.len();
        self.pending = None;
        let mut frame = frame;
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        frame.width.hash(&mut hash); frame.height.hash(&mut hash); frame.pixels.hash(&mut hash); frame.text.hash(&mut hash);
        frame.hash = hash.finish();
        if self.frames.last().is_some_and(|f| f.start == frame.start) { self.frames.pop(); }
        self.frames.push(frame);
        while self.frames.len() > 1 && (self.frames.len() > 512 || self.frames.iter().map(|f| f.pixels.len() + f.text.len()).sum::<usize>() > 128 * 1024 * 1024) { self.frames.remove(0); }
        true
    }

    fn visible(&self, pos_ms: i64) -> Option<&Frame> {
        self.frames.iter().rev().find(|f| f.start <= pos_ms).filter(|f| f.end.is_none_or(|end| pos_ms < end))
    }
    pub fn overlay(&self, pos_ms: i64, w: u32, h: u32, bgra: &mut [u8]) -> Result<(), String> {
        if w == 0 || h == 0 || w > 8192 || h > 8192 || usize::try_from(u64::from(w) * u64::from(h) * 4).ok() != Some(bgra.len()) { return Err("Invalid broadcast subtitle canvas".into()) }
        if let Some(frame) = self.visible(pos_ms).filter(|f| !f.pixels.is_empty()) {
            if unsafe { redux_broadcast_blend(frame.pixels.as_ptr(), frame.pixels.len(), frame.width, frame.height, bgra.as_mut_ptr(), bgra.len(), w.into(), h.into()) } == 0 { return Err("Could not composite DVB subtitle".into()) }
        }
        Ok(())
    }
    pub fn text(&self, pos_ms: i64) -> String { self.visible(pos_ms).map_or_else(String::new, |f| f.text.clone()) }
    pub fn revision(&self, pos_ms: i64) -> u64 { self.generation.wrapping_mul(0x9e3779b97f4a7c15) ^ self.visible(pos_ms).map_or(0, |f| f.hash) }
    pub fn clear_on_seek(&mut self) { self.codec.clear(); self.history.clear(); self.checkpoint = 0; self.pending = None; self.frames.clear(); self.generation = self.generation.wrapping_add(1); }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn dvb() -> Vec<u8> {
        vec![32,0,
            15,20,0,1,0,5, 0,0,3,0,2,
            15,16,0,1,0,8, 5,4,1,0,0,1,0,1,
            15,17,0,1,0,16, 1,0,0,2,0,1,12,0,0,0,0,2,0,0,0,0,
            15,18,0,1,0,8, 0,0,1,33,81,240,90,0,
            15,19,0,1,0,12, 0,2,0,0,5,0,0,18,1,1,0,0,
            15,128,0,1,0,0,255]
    }
    fn teletext() -> Vec<u8> {
        const H: [u8; 16] = [0x15,0x02,0x49,0x5e,0x64,0x73,0x38,0x2f,0xd0,0xc7,0x8c,0x9b,0xa1,0xb6,0xfd,0xea];
        let mut packet = vec![16, 3, 44];
        let mut header = [H[0]; 44];
        header[1] = 0xe4; header[2] = H[1]; header[3] = H[0]; header[9] = H[8];
        packet.extend(header.into_iter().map(u8::reverse_bits));
        packet.extend([3, 44]);
        let mut row = [0x20u8; 44];
        row[1] = 0xe4; row[2] = H[9]; row[3] = H[0]; row[4..8].copy_from_slice(&[0x0b, 0xc8, 0x49, 0x8a]);
        packet.extend(row.into_iter().map(u8::reverse_bits));
        packet
    }
    #[test]
    fn bitmap_packet_draws_and_expires_and_rejects_malformed() {
        let mut b = Broadcast::default();
        assert!(b.packet("dvb_subtitle", 100, 2000, &dvb()));
        let mut target = vec![0; 4 * 3 * 4];
        b.overlay(100, 4, 3, &mut target).unwrap();
        assert!(target[22] > 248 && target[23] == 255 && target[26] > 248 && target[27] == 255);
        let visible_revision = b.revision(100);
        assert_ne!(visible_revision, b.revision(2100));
        target.fill(0); b.overlay(2100, 4, 3, &mut target).unwrap();
        assert!(target.iter().all(|&x| x == 0));
        assert!(!b.packet("dvb_subtitle", 200, 0, &[15,17,0,1,0,1,1]));
        assert_eq!(b.revision(100), visible_revision);
        assert!(b.overlay(100, 4, 3, &mut [0; 4]).is_err());
        b.clear_on_seek(); assert_ne!(b.revision(100), visible_revision);
    }
    #[test]
    fn teletext_units_create_timed_cue_and_validate_errors() {
        let mut b = Broadcast::default();
        assert!(b.packet("dvb_teletext", 100, 300, &teletext()));
        assert_eq!(b.text(100), "HI"); assert_eq!(b.text(400), "");
        assert!(!b.packet("dvb_teletext", 200, 0, &[16, 3, 44, 0]));
        assert_eq!(b.text(100), "HI");
        assert!(!b.packet("unknown", 0, 0, b"x"));
        b.clear_on_seek(); assert!(b.text(100).is_empty());
    }
    #[test]
    fn teletext_corrects_one_bit_address_and_blanks_bad_parity() {
        let mut bytes = teletext();
        bytes[5] ^= 1;
        let mut b = Broadcast::default();
        assert!(b.packet("dvb_teletext", 0, 1000, &bytes));
        assert_eq!(b.text(0), "HI");
        bytes[3 + 44 + 2 + 5] ^= 1;
        let mut bad_parity = Broadcast::default();
        assert!(bad_parity.packet("dvb_teletext", 0, 1000, &bytes));
        assert_eq!(bad_parity.text(0), " I");
    }
    #[test]
    fn fragmented_dvb_uses_the_first_packet_timestamp() {
        let mut b = Broadcast::default();
        let data = dvb();
        assert!(b.packet("dvb_subtitle", 100, 1000, &data[..25]));
        assert!(b.packet("dvb_subtitle", 200, 1000, &data[25..]));
        let mut target = [0; 48];
        b.overlay(150, 4, 3, &mut target).unwrap();
        assert_eq!(target[23], 255);
        target.fill(0); b.overlay(1100, 4, 3, &mut target).unwrap();
        assert!(target.iter().all(|&x| x == 0));
    }
    #[test]
    fn dvb_window_offsets_clips_and_reduced_clut_decodes() {
        let mut data = dvb();
        data[7] = 13;
        data[8] = 8;
        data.splice(13..13, [0,1,0,3,0,0,0,2]);
        let clut = data.windows(2).position(|w| w == [15,18]).unwrap();
        data[clut + 5] = 6;
        data[clut + 9] = 32;
        data.splice(clut + 10..clut + 14, [83,212]);
        let mut b = Broadcast::default();
        assert!(b.packet("dvb_subtitle", 0, 500, &data));
        let mut target = [0; 48];
        b.overlay(0, 4, 3, &mut target).unwrap();
        assert_eq!(target[23], 0);
        assert!(target[26] > 235 && target[27] == 255 && target[30] > 235 && target[31] == 255);
    }
    #[test]
    fn non_modifying_color_preserves_region_fill() {
        let mut data = dvb();
        let region = data.windows(2).position(|w| w == [15,17]).unwrap();
        let object = data.windows(2).position(|w| w == [15,19]).unwrap();
        data[region + 7] = 8;
        data[region + 14] = 2;
        data[object + 8] = 2;
        let mut b = Broadcast::default();
        assert!(b.packet("dvb_subtitle", 0, 500, &data));
        let mut target = [0; 48];
        b.overlay(0, 4, 3, &mut target).unwrap();
        assert_eq!(&target[20..24], &[0, 63, 0, 63]);
    }
    #[test]
    fn page_timeout_caps_packet_duration_and_handles_fragments() {
        let mut data = dvb();
        let page = data.windows(2).position(|w| w == [15,16]).unwrap();
        data[page + 6] = 2;
        let mut b = Broadcast::default();
        assert!(b.packet("dvb_subtitle", 100, 9000, &data[..25]));
        assert!(b.packet("dvb_subtitle", 200, 9000, &data[25..]));
        let mut pixels = [0;48]; b.overlay(2099,4,3,&mut pixels).unwrap(); assert_eq!(pixels[23],255);
        pixels.fill(0); b.overlay(2100,4,3,&mut pixels).unwrap(); assert_eq!(pixels,[0;48]);
        let mut shorter = Broadcast::default(); assert!(shorter.packet("dvb_subtitle",100,500,&data));
        pixels.fill(0); shorter.overlay(599,4,3,&mut pixels).unwrap(); assert_eq!(pixels[23],255);
        pixels.fill(0); shorter.overlay(600,4,3,&mut pixels).unwrap(); assert_eq!(pixels,[0;48]);
        let before=shorter.revision(200);
        assert!(!shorter.packet("dvb_subtitle",i64::MAX-10,0,&data));
        assert_eq!(shorter.revision(200),before);
    }
    #[test]
    fn acquisition_compacts_prior_state_and_keeps_display_definition() {
        let mut b=Broadcast::default(); let first=dvb();
        assert!(b.packet("dvb_subtitle",100,10000,&first));
        let page = first.windows(2).position(|w| w == [15,16]).unwrap();
        let mut normal=first[page..page+14].to_vec(); normal[7]=0; normal.extend_from_slice(&[15,128,0,1,0,0]);
        assert!(b.packet("dvb_subtitle",200,10000,&normal));
        let mut pixels=[0;48]; b.overlay(200,4,3,&mut pixels).unwrap(); assert_eq!(pixels[23],255);
        let previous=b.revision(200);
        let mut broken=normal.clone(); broken[7]=4;
        assert!(!b.packet("dvb_subtitle",300,10000,&broken));
        assert_eq!(b.revision(200),previous);
        let mut reserved=normal.clone(); reserved[7]=12;
        assert!(!b.packet("dvb_subtitle",300,10000,&reserved));
        assert_eq!(b.revision(200),previous);
        assert!(b.packet("dvb_subtitle",400,10000,&vec![255;1024*1024]));
        assert!(b.history.len() >= 1024*1024);
        let new_page=&first[page..];
        assert!(b.packet("dvb_subtitle",500,10000,&new_page[..16]));
        assert!(b.history.len() >= 1024*1024);
        assert!(b.packet("dvb_subtitle",600,10000,&new_page[16..]));
        assert!(b.history.len() < 200);
        pixels.fill(0); b.overlay(500,4,3,&mut pixels).unwrap(); assert_eq!(pixels[23],255);
        for n in 0..25 { assert!(b.packet("dvb_subtitle",1000+n,10000,new_page)); assert!(b.history.len() < 200); }
    }
    #[test]
    fn multiple_regions_share_clut_and_preserve_distinct_positions() {
        let data = [32,0,
            15,20,0,1,0,5, 0,0,3,0,2,
            15,16,0,1,0,14, 5,4, 1,0,0,1,0,1, 2,0,0,0,0,0,
            15,17,0,1,0,16, 1,0,0,2,0,1,12,0,0,0, 0,2,0,0,0,0,
            15,17,0,1,0,16, 2,0,0,1,0,1,12,0,0,0, 0,3,0,0,0,0,
            15,18,0,1,0,8, 0,0, 1,33,81,240,90,0,
            15,19,0,1,0,12, 0,2,0,0,5,0,0, 18,1,1,0,0,
            15,19,0,1,0,11, 0,3,0,0,4,0,0, 18,1,0,0,
            15,128,0,1,0,0,255];
        let mut b=Broadcast::default(); assert!(b.packet("dvb_subtitle",0,1000,&data));
        let mut pixels=[0u8;48]; b.overlay(0,4,3,&mut pixels).unwrap();
        assert!(pixels[2]>248 && pixels[3]==255);
        assert!(pixels[22]>248 && pixels[23]==255 && pixels[26]>248 && pixels[27]==255);
        assert_eq!(&pixels[4..8],&[0,0,0,0]);
    }
}

