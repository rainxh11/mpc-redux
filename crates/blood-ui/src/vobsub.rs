//! Ownership and file I/O for the Blood DVD subpicture decoder.
use std::path::Path;

unsafe extern "C" {
    fn redux_vobsub_decode(data: *const u8, len: usize, out: *mut u8, cap: usize) -> u64;
    fn redux_vobsub_decode_timed(data: *const u8, len: usize, out: *mut u8, cap: usize) -> u64;
    fn redux_vobsub_idx(data: *const u8, len: usize, out: *mut u8, cap: usize) -> u64;
    fn redux_vobsub_extract(data: *const u8, len: usize, wanted: u64, out: *mut u8, cap: usize) -> u64;
    fn redux_vobsub_blend(frame: *const u8, frame_len: usize, palette: *const u8, palette_len: usize, sw: u64, sh: u64, ox: u64, oy: u64, zx: u64, zy: u64, dst: *mut u8, dst_len: usize, dw: u64, dh: u64) -> i32;
    fn redux_vobsub_export_idx(data: *const u8, len: usize, selected: i32, out: *mut u8, cap: usize) -> u64;
    fn redux_vobsub_export_default(data: *const u8, len: usize) -> i32;
}

#[derive(Clone)]
struct Frame { start: i64, end: i64, bytes: Vec<u8>, palette: [u8; 64], width: u64, height: u64, transform: [u64; 4], external: bool, track: u64, forced: bool, hash: u64 }

pub struct VobSub { frames: Vec<Frame>, palette: [u8; 64], width: u64, height: u64, transform: [u64; 4], track: u64, forced_only: bool, forced_override: Option<bool>, export: Option<(Vec<u8>, Vec<u8>)> }

pub fn default_track(idx: &[u8]) -> Option<u32> {
    u32::try_from(unsafe { redux_vobsub_export_default(idx.as_ptr(), idx.len()) }).ok()
}

fn number(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

fn transform(input: &[u8], f: unsafe extern "C" fn(*const u8, usize, *mut u8, usize) -> u64, limit: usize) -> Option<Vec<u8>> {
    let len = unsafe { f(input.as_ptr(), input.len(), std::ptr::null_mut(), 0) };
    let len = usize::try_from(len).ok().filter(|&n| n <= limit)?;
    let mut out = vec![0; len];
    if unsafe { f(input.as_ptr(), input.len(), out.as_mut_ptr(), out.len()) } != len as u64 { return None; }
    Some(out)
}

fn extract(input: &[u8], track: u64) -> Option<Vec<u8>> {
    let len = unsafe { redux_vobsub_extract(input.as_ptr(), input.len(), track, std::ptr::null_mut(), 0) };
    let len = usize::try_from(len).ok().filter(|&n| n <= 65535)?;
    let mut out = vec![0; len];
    if unsafe { redux_vobsub_extract(input.as_ptr(), input.len(), track, out.as_mut_ptr(), out.len()) } != len as u64 { return None; }
    Some(out)
}

impl Default for VobSub {
    fn default() -> Self {
        let mut palette = [0; 64];
        for i in 0..16 { palette[i * 4..i * 4 + 3].fill((i * 17) as u8); }
        Self { frames: Vec::new(), palette, width: 720, height: 480, transform: [4096, 4096, 100, 100], track: 0, forced_only: false, forced_override: None, export: None }
    }
}

impl VobSub {
    pub fn index_snapshot(&self) -> Option<&[u8]> { self.export.as_ref().map(|(idx, _)| idx.as_slice()) }
    pub fn exportable(&self, track: u32) -> bool {
        self.export.is_some() && self.frames.iter().any(|f| f.external && f.track == u64::from(track))
    }
    pub fn export_pair(&self, track: u32) -> Option<(Vec<u8>, Vec<u8>)> {
        if !self.exportable(track) { return None }
        let (idx, sub) = self.export.as_ref()?;
        let n = usize::try_from(unsafe { redux_vobsub_export_idx(idx.as_ptr(), idx.len(), track as i32, std::ptr::null_mut(), 0) }).ok()?;
        if n > 16 * 1024 * 1024 { return None }
        let mut output = vec![0; n];
        if unsafe { redux_vobsub_export_idx(idx.as_ptr(), idx.len(), track as i32, output.as_mut_ptr(), output.len()) } != n as u64 { return None }
        Some((output, sub.clone()))
    }
    pub fn set_forced_only(&mut self, enabled: bool) { self.forced_override = Some(enabled); }
    pub fn set_track(&mut self, index: u32) -> bool {
        let index = u64::from(index);
        if !self.frames.iter().any(|f| f.external && f.track == index) { return false; }
        self.track = index;
        true
    }
    pub fn set_extradata(&mut self, bytes: &[u8]) -> bool {
        let bytes = bytes.strip_suffix(&[0]).unwrap_or(bytes);
        let Some(parsed) = transform(bytes, redux_vobsub_idx, 16 * 1024 * 1024) else { return false; };
        if parsed.len() < 184 || number(&parsed, 16) & 1 == 0 { return false; }
        if number(&parsed, 16) & 4 != 0 { self.forced_only = number(&parsed, 16) & 2 != 0; }
        self.width = number(&parsed, 0);
        self.height = number(&parsed, 8);
        self.transform = [number(&parsed, 152), number(&parsed, 160), number(&parsed, 168), number(&parsed, 176)];
        for i in 0..16 {
            let rgb = number(&parsed, 24 + i * 8);
            self.palette[i * 4] = rgb as u8;
            self.palette[i * 4 + 1] = (rgb >> 8) as u8;
            self.palette[i * 4 + 2] = (rgb >> 16) as u8;
        }
        true
    }

    fn add_packet(&mut self, start_ms: i64, duration_ms: i64, bytes: &[u8], external: bool, track: u64, end_limit: Option<i64>) -> bool {
        let Some(packed) = transform(bytes, redux_vobsub_decode_timed, 16 * 1024 * 1024) else { return false; };
        if packed.len() < 8 { return false; }
        let count = number(&packed, 0);
        if !(1..=64).contains(&count) { return false; }
        let mut at = 8usize;
        let mut staged = Vec::new();
        let mut clipped = 0u64;
        for _ in 0..count {
            if at.checked_add(8).is_none_or(|n| n > packed.len()) { return false; }
            let Ok(n) = usize::try_from(number(&packed, at)) else { return false; };
            at += 8;
            let Some(end_at) = at.checked_add(n).filter(|&n| n <= packed.len()) else { return false; };
            if n < 72 || n > 72 + 4_194_304 { return false; }
            let decoded = packed[at..end_at].to_vec();
            at = end_at;
            let Ok(offset) = i64::try_from(number(&decoded, 32)) else { return false; };
            let Some(start) = start_ms.checked_add(offset) else { return false; };
            let stop = number(&decoded, 40);
            let end = if stop == u64::MAX {
                start_ms.saturating_add(if duration_ms > 0 { duration_ms } else { 5000 })
            } else {
                let Ok(stop) = i64::try_from(stop) else { return false; };
                start_ms.saturating_add(stop)
            };
            let unclipped_end = end;
            let end = end_limit.map_or(end, |limit| end.min(limit));
            if end <= start {
                if end_limit.is_some_and(|limit| limit <= start && unclipped_end > start) { clipped += 1; }
                continue;
            }
            let mut hash = 14695981039346656037u64;
            for b in decoded.iter().chain(self.palette.iter()) { hash = (hash ^ u64::from(*b)).wrapping_mul(1099511628211); }
            for value in [self.width, self.height].into_iter().chain(self.transform) {
                for b in value.to_le_bytes() { hash = (hash ^ u64::from(b)).wrapping_mul(1099511628211); }
            }
            hash ^= (start as u64).rotate_left(17) ^ (end as u64).rotate_left(37);
            let forced = number(&decoded, 64) != 0;
            staged.push(Frame { start, end, bytes: decoded, palette: self.palette, width: self.width, height: self.height, transform: self.transform, external, track, forced, hash });
        }
        if at != packed.len() { return false; }
        if staged.is_empty() { return external && clipped == count; }
        for frame in staged {
            if !self.frames.iter().any(|f| f.hash == frame.hash && f.start == frame.start && f.end == frame.end && f.external == frame.external && f.track == frame.track && f.bytes == frame.bytes) { self.frames.push(frame); }
        }
        if !external {
            let mut count = self.frames.iter().filter(|f| !f.external).count();
            let mut size = self.frames.iter().filter(|f| !f.external).map(|f| f.bytes.len()).sum::<usize>();
            while count > 512 || size > 128 * 1024 * 1024 {
                let Some(index) = self.frames.iter().position(|f| !f.external) else { break; };
                size -= self.frames.remove(index).bytes.len(); count -= 1;
            }
        }
        true
    }

    pub fn packet(&mut self, start_ms: i64, duration_ms: i64, bytes: &[u8]) -> bool {
        self.add_packet(start_ms, duration_ms, bytes, false, 0, None)
    }

    pub fn load(&mut self, path: &str) -> Result<(), String> {
        let given = Path::new(path);
        let idx = if given.extension().is_some_and(|s| s.eq_ignore_ascii_case("sub")) { given.with_extension("idx") } else { given.to_path_buf() };
        let sub = idx.with_extension("sub");
        let data = std::fs::read(&idx).map_err(|e| format!("{}: {e}", idx.display()))?;
        let parsed = transform(&data, redux_vobsub_idx, 16 * 1024 * 1024).ok_or("invalid VobSub IDX")?;
        if parsed.len() <= 184 || (parsed.len() - 184) % 24 != 0 { return Err("IDX contains no subtitle entries".into()); }
        let content = match crate::sub_archive::read_vobsub(&idx)? {
            Some(data) => data,
            None => std::fs::read(&sub).map_err(|e| format!("{}: {e}", sub.display()))?,
        };
        let mut next = VobSub::default();
        if number(&parsed, 16) & 1 != 0 { next.set_extradata(&data); } else { next.width = number(&parsed, 0); next.height = number(&parsed, 8); next.transform = [number(&parsed, 152), number(&parsed, 160), number(&parsed, 168), number(&parsed, 176)]; next.forced_only = number(&parsed, 16) & 2 != 0; }
        next.forced_override = self.forced_override;
        let count = (parsed.len() - 184) / 24;
        next.track = number(&parsed, 200);
        for i in 0..count {
            let at = 184 + i * 24;
            let start = number(&parsed, at) as i64;
            let offset = usize::try_from(number(&parsed, at + 8)).map_err(|_| "invalid file position")?;
            let track = number(&parsed, at + 16);
            if offset >= content.len() { return Err("invalid subtitle file position".into()); }
            let packet = extract(&content[offset..], track).ok_or("invalid MPEG subtitle packet")?;
            // VobSub's next indexed entry bounds this entry even when its SPU stop is later.
            let next_start = ((i + 1)..count).find_map(|j| {
                let pos = 184 + j * 24;
                (number(&parsed, pos + 16) == track).then(|| number(&parsed, pos) as i64)
            });
            let duration = next_start.map_or(3000, |end| end.saturating_sub(start));
            if !next.add_packet(start, duration, &packet, true, track, next_start) { return Err("invalid DVD subpicture".into()); }
        }
        next.export = Some((data, content));
        *self = next;
        Ok(())
    }

    pub fn overlay(&self, position_ms: i64, w: u32, h: u32, bgra: &mut [u8]) -> Result<(), String> {
        if w == 0 || h == 0 || (w as usize).checked_mul(h as usize).and_then(|x| x.checked_mul(4)) != Some(bgra.len()) { return Err("invalid output dimensions".into()); }
        for frame in self.frames.iter().filter(|f| f.start <= position_ms && position_ms < f.end && (!f.external || f.track == self.track) && (!self.forced_override.unwrap_or(self.forced_only) || f.forced)) {
            let ok = unsafe { redux_vobsub_blend(frame.bytes.as_ptr(), frame.bytes.len(), frame.palette.as_ptr(), frame.palette.len(), frame.width, frame.height, frame.transform[0], frame.transform[1], frame.transform[2], frame.transform[3], bgra.as_mut_ptr(), bgra.len(), w.into(), h.into()) };
            if ok == 0 { return Err("invalid subpicture geometry".into()); }
        }
        Ok(())
    }

    pub fn revision(&self, position_ms: i64) -> u64 {
        self.frames.iter().filter(|f| f.start <= position_ms && position_ms < f.end && (!f.external || f.track == self.track) && (!self.forced_override.unwrap_or(self.forced_only) || f.forced)).fold(0u64, |h, f| h.rotate_left(7) ^ f.hash)
    }

    pub fn clear_on_seek(&mut self) { self.frames.retain(|f| f.external); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    struct TempDir(std::path::PathBuf);
    impl TempDir {
        fn new() -> Self {
            loop {
                let n = NEXT.fetch_add(1, Ordering::Relaxed);
                let path = std::env::temp_dir().join(format!("blood-vobsub-{}-{n}", std::process::id()));
                match std::fs::create_dir(&path) {
                    Ok(()) => return Self(path),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => panic!("create test directory: {e}"),
                }
            }
        }
    }
    impl Drop for TempDir { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    const SPU: &[u8] = &[0,36,0,6, 0x90,0xa0, 0,0,0,30, 0,3,0x32,0x10,4,0xff,0xff,5,0,0,1,0,0,1,6,0,4,0,5,255, 0,90,0,30,2,255];
    const IDX: &str = "# VobSub index file, v7\nsize: 2x2\npalette: 000000, ff0000, 00ff00, 0000ff, 444444, 555555, 666666, 777777, 888888, 999999, aaaaaa, bbbbbb, cccccc, dddddd, eeeeee, ffffff\nid: en, index: 0\ntimestamp: 00:00:01:250, filepos: 000000000\n";
    const ANIM: &[u8] = &[0,48,0,6,0x90,0xa0,
        0,0,0,30,1,3,0x32,0x10,4,0xff,0xff,5,0,0,1,0,0,1,6,0,4,0,5,255,
        0,45,0,42,0,3,0x32,0x20,4,0xff,0x8f,255,
        0,90,0,42,2,255];

    #[test]
    fn animated_packet_uses_timed_palette_alpha_forced_and_stop() {
        let mut a=VobSub::default(); assert!(a.set_extradata(IDX.as_bytes()));
        assert!(a.packet(1000, 8000, ANIM));
        assert_eq!(a.revision(999),0);
        let first=a.revision(1000); assert_ne!(first,0); assert_eq!(a.revision(1511),first);
        let next=a.revision(1512); assert_ne!(next,0); assert_ne!(next,first); assert_eq!(a.revision(2024),0);
        let mut pixels=[0u8;16]; a.overlay(1000,2,2,&mut pixels).unwrap(); assert_eq!(&pixels[..4],&[0,0,255,255]);
        pixels.fill(0); a.overlay(1512,2,2,&mut pixels).unwrap(); assert_eq!(&pixels[..4],&[0,136,0,136]);
        a.set_forced_only(true); assert_eq!(a.revision(1000),0); assert_ne!(a.revision(1512),0);
        pixels.fill(0); a.overlay(1000,2,2,&mut pixels).unwrap(); assert_eq!(pixels,[0;16]);
        pixels.fill(0); a.overlay(1512,2,2,&mut pixels).unwrap(); assert_eq!(&pixels[..4],&[0,136,0,136]);
        let mut bad=ANIM.to_vec(); bad[34]=7;
        let saved=a.revision(1512); assert!(!a.packet(3000,8000,&bad)); assert_eq!(a.revision(1512),saved);
        a.clear_on_seek(); assert_eq!(a.revision(1512),0);
    }

    #[test]
    fn embedded_instances_keep_palette_and_timing_independent() {
        let mut a=VobSub::default(); let mut b=VobSub::default();
        assert!(a.set_extradata(IDX.as_bytes()));
        let blue=IDX.replace("ff0000", "0000ff"); assert!(b.set_extradata(blue.as_bytes()));
        assert!(a.packet(0,2000,ANIM)); assert!(b.packet(0,2000,ANIM));
        let mut p=[0u8;16]; let mut q=[0u8;16];
        a.overlay(100,2,2,&mut p).unwrap(); b.overlay(100,2,2,&mut q).unwrap();
        assert_eq!(&p[..4],&[0,0,255,255]); assert_eq!(&q[..4],&[255,0,0,255]);
        b.clear_on_seek(); assert_eq!(b.revision(100),0); assert_ne!(a.revision(100),0);
    }

    #[test]
    fn timed_geometry_restart_noop_and_history_bound() {
        fn chain(seqs: &[(u16, &[u8])]) -> Vec<u8> {
            let mut bytes=vec![0,0,0,6,0x90,0xa0];
            for (i,(time,ops)) in seqs.iter().enumerate() {
                let at=bytes.len(); let next=if i+1==seqs.len() {at} else {at+4+ops.len()+1};
                bytes.extend_from_slice(&time.to_be_bytes()); bytes.extend_from_slice(&(next as u16).to_be_bytes()); bytes.extend_from_slice(ops); bytes.push(255);
            }
            let size=bytes.len() as u16; bytes[..2].copy_from_slice(&size.to_be_bytes()); bytes
        }
        let base=&[1,3,0x32,0x10,4,0xff,0xff,5,0,0,1,0,0,1,6,0,4,0,5][..];
        let same=&[3,0x32,0x10][..];
        let moving=&[0,5,0,0x10,2,0,0,1][..];
        let stop=&[2][..]; let start=&[1][..];
        let data=chain(&[(0,base),(20,same),(45,moving),(90,stop),(135,start),(180,stop)]);
        let mut v=VobSub::default(); let header=IDX.replace("size: 2x2", "size: 4x2"); assert!(v.set_extradata(header.as_bytes()));
        assert!(v.packet(0,5000,&data));
        assert_eq!(v.revision(100),v.revision(400));
        let mut before=[0u8;32]; v.overlay(100,4,2,&mut before).unwrap(); assert_eq!(&before[..4],&[0,0,255,255]);
        let mut after=[0u8;32]; v.overlay(512,4,2,&mut after).unwrap(); assert_eq!(&after[..4],&[0,0,0,0]); assert_eq!(&after[4..8],&[0,0,255,255]);
        assert_eq!(v.revision(1024),0); assert_ne!(v.revision(1536),0); assert_eq!(v.revision(2048),0);
        v.set_forced_only(true); assert_eq!(v.revision(100),0); assert_ne!(v.revision(512),0); assert_eq!(v.revision(1536),0);
        v.clear_on_seek();
        for i in 0..260 { assert!(v.packet(i*2000,2000,ANIM)); }
        assert!(v.frames.iter().filter(|f| !f.external).count() <= 512);
        assert_eq!(v.revision(512),0); assert_ne!(v.revision(259*2000+512),0);
        v.clear_on_seek(); assert_eq!(v.revision(259*2000+512),0);
    }

    #[test]
    fn embedded_palette_timing_and_seek() {
        let mut v = VobSub::default();
        assert!(v.set_extradata(IDX.as_bytes()));
        let mut terminated = IDX.as_bytes().to_vec();
        terminated.push(0);
        assert!(v.set_extradata(&terminated));
        assert!(!v.set_extradata(b"palette: bad"));
        assert!(v.packet(1000, 2000, SPU));
        assert!(!v.packet(1000, 2000, &SPU[..10]));
        assert_eq!(v.revision(999), 0);
        assert_ne!(v.revision(1000), 0);
        assert_eq!(v.revision(2024), 0);
        let mut pixels = [0u8; 16];
        v.overlay(1000, 2, 2, &mut pixels).unwrap();
        assert_eq!(&pixels[..4], &[0, 0, 255, 255]);
        assert_eq!(&pixels[8..12], &[0, 255, 0, 255]);
        assert!(v.overlay(1000, 2, 2, &mut pixels[..15]).is_err());
        let mut ordinary = SPU.to_vec();
        ordinary[10] = 1;
        assert!(v.packet(3000, 2000, &ordinary));
        assert_ne!(v.revision(3000), 0);
        v.set_forced_only(true);
        assert_ne!(v.revision(1000), 0);
        assert_eq!(v.revision(3000), 0);
        let mut blank = [0u8; 16];
        v.overlay(3000, 2, 2, &mut blank).unwrap();
        assert_eq!(blank, [0; 16]);
        v.set_forced_only(false);
        assert_ne!(v.revision(3000), 0);
        v.clear_on_seek();
        assert_eq!(v.revision(1000), 0);
    }

    #[test]
    fn idx_sub_load_is_atomic_and_survives_seek() {
        let dir = TempDir::new();
        let idx = dir.0.join("fixture.idx");
        let sub = dir.0.join("fixture.sub");
        let indexed = format!("{}forced subs: ON\ntimestamp: 00:00:03:000, filepos: 00000002e\n", IDX);
        std::fs::write(&idx, indexed).unwrap();
        let mut pes = vec![0,0,1,189,0,40,128,0,0,32];
        pes.extend_from_slice(SPU);
        let mut ordinary = SPU.to_vec();
        ordinary[10] = 1;
        pes.extend_from_slice(&[0,0,1,189,0,40,128,0,0,32]);
        pes.extend_from_slice(&ordinary);
        std::fs::write(&sub, &pes).unwrap();
        let mut v = VobSub::default();
        v.load(idx.to_str().unwrap()).unwrap();
        let revision = v.revision(1250);
        assert_ne!(revision, 0);
        let mut pixels = [0u8; 16];
        v.overlay(1250, 2, 2, &mut pixels).unwrap();
        assert_eq!(&pixels[..4], &[0,0,255,255]);
        v.clear_on_seek();
        assert_eq!(v.revision(1250), revision);
        assert_eq!(v.revision(3000), 0);
        let mut hidden = [0u8; 16];
        v.overlay(3000, 2, 2, &mut hidden).unwrap();
        assert_eq!(hidden, [0; 16]);
        v.set_forced_only(false);
        assert_ne!(v.revision(3000), 0);
        v.overlay(3000, 2, 2, &mut hidden).unwrap();
        assert_eq!(&hidden[..4], &[0,0,255,255]);
        v.set_forced_only(true);
        assert_eq!(v.revision(3000), 0);
        std::fs::write(&sub, [0,1,2]).unwrap();
        assert!(v.load(idx.to_str().unwrap()).is_err());
        assert_eq!(v.revision(1250), revision);
    }

    #[test]
    fn nonzero_dates_simultaneous_update_restart_and_forced_pixels() {
        let packet = [0,56,0,6,144,160,0,1,0,30,0,3,50,16,4,255,255,5,0,0,1,0,0,1,6,0,4,0,5,255,0,2,0,36,2,255,0,3,0,42,1,255,0,3,0,50,3,50,32,255,0,4,0,50,2,255];
        let mut v = VobSub::default(); assert!(v.set_extradata(IDX.as_bytes()));
        assert!(v.packet(1000, 1000, &packet));
        let mut pixels = [0u8; 16];
        assert_eq!(v.revision(1010), 0);
        v.overlay(1011, 2, 2, &mut pixels).unwrap(); assert_eq!(&pixels[..4], &[0,0,255,255]);
        assert_ne!(v.revision(1021), 0); assert_eq!(v.revision(1022), 0);
        pixels.fill(0); v.overlay(1034, 2, 2, &mut pixels).unwrap(); assert_eq!(&pixels[..4], &[0,255,0,255]);
        assert_ne!(v.revision(1044), 0); assert_eq!(v.revision(1045), 0);
        v.set_forced_only(true); assert_ne!(v.revision(1011), 0); assert_eq!(v.revision(1034), 0);
    }

    #[test]
    fn idx_next_entry_clips_stop_and_last_open_packet_uses_three_seconds() {
        let dir = TempDir::new();
        let idx = dir.0.join("timing.idx");
        let sub = dir.0.join("timing.sub");
        let text = format!("{}timestamp: 00:00:01:750, filepos: 00000002e\n", IDX);
        std::fs::write(&idx, text).unwrap();
        let mut pes = vec![0,0,1,189,0,40,128,0,0,32];
        pes.extend_from_slice(SPU); // forced; explicit stop 1024ms after 1250
        let mut open = SPU[..30].to_vec();
        open[1] = 30; open[8] = 0; open[9] = 6; open[10] = 1;
        pes.extend_from_slice(&[0,0,1,189,0,34,128,0,0,32]);
        pes.extend_from_slice(&open);
        std::fs::write(sub, pes).unwrap();
        let mut v = VobSub::default(); v.load(idx.to_str().unwrap()).unwrap();
        assert_ne!(v.revision(1749), 0); assert_ne!(v.revision(1750), 0);
        let mut pixel = [0u8; 16]; v.overlay(1750, 2, 2, &mut pixel).unwrap();
        assert_eq!(&pixel[..4], &[0,0,255,255]); // exactly one source-over blend
        assert_ne!(v.revision(4749), 0); assert_eq!(v.revision(4750), 0);
        v.set_forced_only(true); assert_ne!(v.revision(1749),0); assert_eq!(v.revision(1750),0);
    }

    #[test]
    fn idx_negative_delay_repairs_order_and_displays_correct_packet() {
        let dir = TempDir::new();
        let idx = dir.0.join("delay.idx"); let sub = dir.0.join("delay.sub");
        let text = "size: 2x2\npalette: 000000, ff0000, 00ff00, 0000ff, 444444, 555555, 666666, 777777, 888888, 999999, aaaaaa, bbbbbb, cccccc, dddddd, eeeeee, ffffff\nid: en, index: 0\ntimestamp: 00:00:01:000, filepos: 000000000\ndelay: -00:00:01:000\ntimestamp: 00:00:01:200, filepos: 00000002e\ntimestamp: 00:00:02:200, filepos: 00000005c\n";
        std::fs::write(&idx, text).unwrap();
        let mut pes = Vec::new();
        for n in 0..3 {
            pes.extend_from_slice(&[0,0,1,189,0,40,128,0,0,32]);
            let mut packet = SPU.to_vec();
            if n == 1 { packet[10] = 1; packet[13] = 0x20; }
            pes.extend_from_slice(&packet);
        }
        std::fs::write(sub, pes).unwrap();
        let mut v = VobSub::default(); v.load(idx.to_str().unwrap()).unwrap();
        assert_eq!(v.revision(999), 0);
        let mut pix = [0u8;16]; v.overlay(1000,2,2,&mut pix).unwrap(); assert_eq!(&pix[..4], &[0,255,0,255]);
        pix.fill(0); v.overlay(2000,2,2,&mut pix).unwrap(); assert_eq!(&pix[..4], &[0,0,255,255]);
        v.set_forced_only(true); assert_eq!(v.revision(1000),0); assert_ne!(v.revision(2000),0);
    }

    #[test]
    fn idx_track_delay_origin_and_scale() {
        let dir = TempDir::new();
        let idx = dir.0.join("tracks.idx");
        let sub = dir.0.join("tracks.sub");
        let text = "size: 4x4\norg: 1, 0\nscale: 200%, 200%\npalette: 000000, ff0000, 00ff00, 0000ff, 444444, 555555, 666666, 777777, 888888, 999999, aaaaaa, bbbbbb, cccccc, dddddd, eeeeee, ffffff\nid: en, index: 0\ndelay: -00:00:00:500\ntimestamp: 00:00:01:250, filepos: 000000000\nid: fr, index: 1\ndelay: +00:00:01:000\ntimestamp: 00:00:01:250, filepos: 00000002e\n";
        std::fs::write(&idx, text).unwrap();
        let mut ps = vec![0,0,1,189,0,40,128,0,0,32];
        ps.extend_from_slice(SPU);
        ps.extend_from_slice(&[0,0,1,189,0,40,128,0,0,33]);
        ps.extend_from_slice(SPU);
        std::fs::write(sub, ps).unwrap();
        let mut v = VobSub::default();
        v.load(idx.to_str().unwrap()).unwrap();
        assert_eq!(v.revision(749), 0);
        assert_ne!(v.revision(750), 0);
        let mut pixels = [0u8; 64];
        v.overlay(750, 4, 4, &mut pixels).unwrap();
        assert_eq!(&pixels[0..4], &[0,0,0,0]);
        assert_eq!(&pixels[4..8], &[0,0,255,255]);
        assert_eq!(&pixels[52..56], &[0,255,0,255]);
        assert!(!v.set_track(2));
        assert!(v.set_track(1));
        assert_eq!(v.revision(750), 0);
        assert_ne!(v.revision(2250), 0);
        assert!(v.set_track(0));
        assert_eq!(v.revision(2250), 0);
    }
}
