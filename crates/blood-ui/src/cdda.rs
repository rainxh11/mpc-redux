//! Read-only CDDA track presented as a standard PCM WAVE stream.
//! Blood validates the path, table of contents, read plan and seeks.
use std::{io::{self, Read, Seek, SeekFrom}, sync::{Arc, atomic::{AtomicBool, Ordering}}};

unsafe extern "C" {
    fn redux_cdda_path(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u64;
    fn redux_cdda_toc_info(data: *const u8, len: usize, track: u64, out: *mut u64, out_len: usize) -> u64;
    fn redux_cdda_toc(data: *const u8, len: usize, track: u64, out: *mut u64, out_len: usize) -> u64;
    fn redux_cdda_header(start: u64, end: u64, out: *mut u8, out_len: usize) -> u64;
    fn redux_cdda_plan(start: u64, end: u64, pos: u64, want: u64, out: *mut u64, out_len: usize) -> u64;
    fn redux_cdda_text(data: *const u8, len: usize, track: u64, out: *mut u8, out_len: usize, lengths: *mut u64, lengths_len: usize) -> u64;
    fn redux_cdda_tags(lengths: *const u64, lengths_len: usize, out: *mut u64, out_len: usize) -> u64;
    fn redux_cdda_raw_request(first: u64, count: u64, out: *mut u64, out_len: usize) -> u64;
    fn redux_cdda_text_size(data: *const u8, len: usize) -> u64;
    fn redux_cdda_seek(len: u64, pos: u64, offset: i64, whence: u64) -> i64;
}
fn invalid(message: &'static str) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, message) }
fn interrupted() -> io::Error { io::Error::new(io::ErrorKind::Other, "CDDA read cancelled") }

#[derive(Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);
impl Cancel {
    pub(crate) fn flag(&self) -> Arc<AtomicBool> { self.0.clone() }
    pub fn cancel(&self) { self.0.store(true, Ordering::Release); }
    pub fn is_cancelled(&self) -> bool { self.0.load(Ordering::Acquire) }
}

/// CD-TEXT from one supported language block. Empty strings denote missing fields.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CdText {
    pub disc_title: String,
    pub track_title: String,
    pub disc_performer: String,
    pub track_performer: String,
}
impl CdText {
    /// Ordered tags: artist, title, album, album_artist. Missing fields are omitted.
    pub fn tags(&self) -> Vec<(String, String)> {
        let values = [&self.disc_title, &self.track_title, &self.disc_performer, &self.track_performer];
        let lengths = values.map(|s| s.len() as u64);
        let mut slots = [0u64; 4];
        if unsafe { redux_cdda_tags(lengths.as_ptr(), lengths.len(), slots.as_mut_ptr(), slots.len()) } != 1 { return Vec::new(); }
        let keys = ["artist", "title", "album", "album_artist"];
        let mut tags = Vec::new();
        for (key, slot) in keys.into_iter().zip(slots) {
            if let Some(value) = slot.checked_sub(1).and_then(|n| values.get(n as usize)) {
                tags.push((key.to_owned(), (*value).clone()));
            }
        }
        tags
    }
}
/// Decodes supported CD-TEXT packs; unsupported encodings and malformed packs fail closed.
pub fn parse_cd_text(data: &[u8], track: u8) -> io::Result<CdText> {
    let mut bytes = [0u8; 1024];
    let mut lengths = [0u64; 4];
    if unsafe { redux_cdda_text(data.as_ptr(), data.len(), track.into(), bytes.as_mut_ptr(), bytes.len(), lengths.as_mut_ptr(), lengths.len()) } != 1 { return Err(invalid("invalid or unsupported CD-TEXT")); }
    let field = |index: usize| -> io::Result<String> {
        let n = usize::try_from(lengths[index]).map_err(|_| invalid("invalid CD-TEXT length"))?;
        if n > 255 { return Err(invalid("invalid CD-TEXT length")); }
        String::from_utf8(bytes[index * 256..index * 256 + n].to_vec()).map_err(|_| invalid("invalid CD-TEXT encoding"))
    };
    Ok(CdText { disc_title: field(0)?, track_title: field(1)?, disc_performer: field(2)?, track_performer: field(3)? })
}

/// Track boundary and control bits from an ordinary CDROM_TOC. End is exclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackInfo {
    pub start_sector: u64,
    pub end_sector: u64,
    pub is_audio: bool,
    pub pre_emphasis: bool,
    pub four_channel: bool,
    pub copy_permitted: bool,
    pub next: NextTrack,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NextTrack { Audio, Data, LeadOut }
/// Inspect track numbering and flags even when the track cannot be decoded.
pub fn inspect_toc(toc: &[u8], track: u8) -> io::Result<TrackInfo> {
    let mut info = [0u64; 7];
    if unsafe { redux_cdda_toc_info(toc.as_ptr(), toc.len(), track.into(), info.as_mut_ptr(), info.len()) } != 1 { return Err(invalid("invalid CD audio TOC")); }
    let next = match info[6] { 0 => NextTrack::Audio, 1 => NextTrack::Data, 2 => NextTrack::LeadOut, _ => return Err(invalid("invalid CD track kind")) };
    if info[2..6].iter().any(|v| *v > 1) || info[1] <= info[0] { return Err(invalid("invalid CD track information")); }
    Ok(TrackInfo { start_sector: info[0], end_sector: info[1], is_audio: info[2] != 0, pre_emphasis: info[3] != 0, four_channel: info[4] != 0, copy_permitted: info[5] != 0, next })
}

/// A source must fill all requested raw 2352-byte CDDA sectors or return an error.
pub trait SectorSource {
    fn read_sectors(&mut self, first: u64, count: u32, buffer: &mut [u8]) -> io::Result<()>;
}

pub struct Cdda<S: SectorSource> {
    source: S,
    start: u64,
    end: u64,
    position: u64,
    length: u64,
    header: [u8; 44],
    cache: Vec<u8>,
    cache_start: u64,
    cancel: Cancel,
    cd_text: Option<CdText>,
}
impl<S: SectorSource> Cdda<S> {
    /// Constructs a stream from a real or fixture CDROM_TOC response.
    pub fn from_toc(source: S, toc: &[u8], track: u8, cancel: Cancel) -> io::Result<Self> {
        if cancel.is_cancelled() { return Err(interrupted()); }
        let mut bounds = [0u64; 2];
        if unsafe { redux_cdda_toc(toc.as_ptr(), toc.len(), track.into(), bounds.as_mut_ptr(), bounds.len()) } != 1 { return Err(invalid("invalid or unsupported CD audio TOC")); }
        let mut header = [0u8; 44];
        let length = unsafe { redux_cdda_header(bounds[0], bounds[1], header.as_mut_ptr(), header.len()) };
        if length == 0 { return Err(invalid("invalid CD audio length")); }
        Ok(Self { source, start: bounds[0], end: bounds[1], position: 0, length, header, cache: Vec::new(), cache_start: 0, cancel, cd_text: None })
    }
    /// Builds the same track import using caller-provided CD-TEXT. Bad or absent
    /// metadata is nonfatal and yields an empty tag list.
    pub fn from_toc_with_metadata(source: S, toc: &[u8], track: u8, cancel: Cancel, text: Option<&[u8]>) -> io::Result<(Self, Vec<(String, String)>)> {
        let mut reader = Self::from_toc(source, toc, track, cancel)?;
        reader.cd_text = text.and_then(|bytes| parse_cd_text(bytes, track).ok());
        let tags = reader.metadata();
        Ok((reader, tags))
    }
    pub fn metadata(&self) -> Vec<(String, String)> { self.cd_text.as_ref().map_or_else(Vec::new, CdText::tags) }
    pub fn len(&self) -> u64 { self.length }
    pub fn is_empty(&self) -> bool { self.length == 0 }
    pub fn cancellation(&self) -> Cancel { self.cancel.clone() }
    pub fn cd_text(&self) -> Option<&CdText> { self.cd_text.as_ref() }
}
impl<S: SectorSource> Read for Cdda<S> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() { return Ok(0); }
        let mut done = 0usize;
        while done < buf.len() {
            if self.cancel.is_cancelled() { return if done > 0 { Ok(done) } else { Err(interrupted()) }; }
            let mut p = [0u64; 4];
            let kind = unsafe { redux_cdda_plan(self.start, self.end, self.position, (buf.len() - done) as u64, p.as_mut_ptr(), p.len()) };
            if kind == 0 { break; }
            if kind == 1 {
                let offset = p[0] as usize; let size = p[1] as usize;
                if offset.checked_add(size).is_none_or(|x| x > self.header.len()) || size > buf.len() - done { return Err(invalid("invalid CDDA header plan")); }
                buf[done..done + size].copy_from_slice(&self.header[offset..offset + size]);
                done += size; self.position += size as u64;
            } else if kind == 2 {
                let sector = p[0];
                let cache_sectors = (self.cache.len() / 2352) as u64;
                if self.cache.is_empty() || sector < self.cache_start || sector - self.cache_start >= cache_sectors {
                    let count = u32::try_from(p[1]).map_err(|_| invalid("invalid CDDA sector count"))?;
                    if count == 0 || count > 20 { return Err(invalid("invalid CDDA sector count")); }
                    let mut next = vec![0u8; count as usize * 2352];
                    if let Err(e) = self.source.read_sectors(sector, count, &mut next) { return if done > 0 { Ok(done) } else { Err(e) }; }
                    if self.cancel.is_cancelled() { return if done > 0 { Ok(done) } else { Err(interrupted()) }; }
                    self.cache = next; self.cache_start = sector;
                }
                let offset = usize::try_from((sector - self.cache_start) * 2352 + p[2]).map_err(|_| invalid("invalid CDDA offset"))?;
                if offset >= self.cache.len() { return Err(invalid("invalid CDDA cache offset")); }
                let size = (p[3] as usize).min(self.cache.len() - offset).min(buf.len() - done);
                if size == 0 { return Err(invalid("empty CDDA read plan")); }
                buf[done..done + size].copy_from_slice(&self.cache[offset..offset + size]);
                done += size; self.position += size as u64;
            } else { return Err(invalid("invalid CDDA read plan")); }
        }
        Ok(done)
    }
}
impl<S: SectorSource> Seek for Cdda<S> {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        if self.cancel.is_cancelled() { return Err(interrupted()); }
        let (offset, whence) = match from {
            SeekFrom::Start(n) => (i64::try_from(n).map_err(|_| invalid("invalid CDDA seek"))?, 0),
            SeekFrom::Current(n) => (n, 1), SeekFrom::End(n) => (n, 2),
        };
        let next = unsafe { redux_cdda_seek(self.length, self.position, offset, whence) };
        if next < 0 { return Err(io::Error::new(io::ErrorKind::InvalidInput, "CDDA seek outside stream")); }
        self.position = next as u64;
        Ok(self.position)
    }
}

#[cfg(windows)]
mod device {
    use super::*;
    use std::{ffi::c_void, fs::{File, OpenOptions}, os::windows::{fs::OpenOptionsExt, io::{AsRawHandle, FromRawHandle, OwnedHandle}}, ptr};
    use windows_sys::Win32::System::IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED};
    const IOCTL_CDROM_READ_TOC: u32 = 0x0002_4000;
    const IOCTL_CDROM_RAW_READ: u32 = 0x0002_403e;
    const IOCTL_CDROM_READ_TOC_EX: u32 = 0x0002_4054;
    const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
    const ERROR_IO_PENDING: i32 = 997;
    const WAIT_TIMEOUT: i32 = 258;
    #[repr(C)] struct RawReadInfo { disk_offset: i64, sector_count: u32, track_mode: u32 }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateEventW(attributes: *mut c_void, manual: i32, initial: i32, name: *const u16) -> *mut c_void;
    }
    pub struct Drive { file: File, cancel: Cancel }
    impl Drive {
        // The event, OVERLAPPED, input and output stay alive until Windows has
        // completed or acknowledged cancellation of this exact request.
        fn ioctl(&self, code: u32, input: *const c_void, input_len: u32, output: &mut [u8]) -> io::Result<usize> {
            if self.cancel.is_cancelled() { return Err(interrupted()); }
            let output_len = u32::try_from(output.len()).map_err(|_| invalid("CDDA IOCTL buffer too large"))?;
            let raw_event = unsafe { CreateEventW(ptr::null_mut(), 1, 0, ptr::null()) };
            if raw_event.is_null() { return Err(io::Error::last_os_error()); }
            let event = unsafe { OwnedHandle::from_raw_handle(raw_event) };
            let mut overlapped = OVERLAPPED { hEvent: event.as_raw_handle(), ..Default::default() };
            let mut got = 0u32;
            let handle = self.file.as_raw_handle();
            let ok = unsafe { DeviceIoControl(handle, code, input, input_len, output.as_mut_ptr().cast(), output_len, &mut got, &mut overlapped) };
            if ok != 0 {
                return if self.cancel.is_cancelled() { Err(interrupted()) } else { Ok(got as usize) };
            }
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_IO_PENDING) { return Err(error); }
            let mut cancelled = false;
            loop {
                if !cancelled && self.cancel.is_cancelled() {
                    cancelled = true;
                    unsafe { CancelIoEx(handle, &overlapped); }
                }
                let ok = unsafe { GetOverlappedResultEx(handle, &overlapped, &mut got, 25, 0) };
                if ok != 0 { return if cancelled || self.cancel.is_cancelled() { Err(interrupted()) } else { Ok(got as usize) }; }
                let error = io::Error::last_os_error();
                if error.raw_os_error() == Some(WAIT_TIMEOUT) { continue; }
                // A non-timeout wait error may not prove completion. Cancel and
                // drain before dropping buffers to avoid an outstanding pointer.
                unsafe {
                    CancelIoEx(handle, &overlapped);
                    GetOverlappedResult(handle, &overlapped, &mut got, 1);
                }
                return if cancelled || self.cancel.is_cancelled() { Err(interrupted()) } else { Err(error) };
            }
        }
    }
    impl SectorSource for Drive {
        fn read_sectors(&mut self, first: u64, count: u32, buffer: &mut [u8]) -> io::Result<()> {
            let mut plan = [0u64; 2];
            if unsafe { redux_cdda_raw_request(first, u64::from(count), plan.as_mut_ptr(), plan.len()) } != 1 || plan[1] != buffer.len() as u64 { return Err(invalid("invalid CDDA request")); }
            let raw = RawReadInfo { disk_offset: i64::try_from(plan[0]).map_err(|_| invalid("invalid CDDA sector"))?, sector_count: count, track_mode: 2 };
            let got = self.ioctl(IOCTL_CDROM_RAW_READ, (&raw as *const RawReadInfo).cast(), std::mem::size_of::<RawReadInfo>() as u32, buffer)?;
            if got != buffer.len() { return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "short CDDA sector read")); }
            Ok(())
        }
    }
    fn query_text(drive: &Drive, track: u8) -> io::Result<Vec<u8>> {
        let request = [5u8, track, 0, 0];
        let mut header = [0u8; 4];
        let got = drive.ioctl(IOCTL_CDROM_READ_TOC_EX, request.as_ptr().cast(), 4, &mut header)?;
        if got > header.len() { return Err(invalid("invalid CD-TEXT header length")); }
        let size = unsafe { redux_cdda_text_size(header.as_ptr(), got) };
        if size == 0 { return Err(invalid("invalid CD-TEXT size")); }
        let mut bytes = vec![0u8; size as usize];
        let got = drive.ioctl(IOCTL_CDROM_READ_TOC_EX, request.as_ptr().cast(), 4, &mut bytes)?;
        if got != bytes.len() { return Err(invalid("short CD-TEXT response")); }
        Ok(bytes)
    }
    pub fn open_with_metadata(path: &str) -> io::Result<(Cdda<Drive>, Vec<(String, String)>)> {
        let reader = open(path)?;
        let tags = reader.metadata();
        Ok((reader, tags))
    }
    pub fn open(path: &str) -> io::Result<Cdda<Drive>> { open_with_cancel(path, Cancel::default()) }
    /// Use a shared token to cancel TOC/CD-TEXT reads during opening as well as sectors.
    pub fn open_with_cancel(path: &str, cancel: Cancel) -> io::Result<Cdda<Drive>> {
        let mut parsed = [0u64; 2];
        if unsafe { redux_cdda_path(path.as_ptr(), path.len(), parsed.as_mut_ptr(), parsed.len()) } != 1 { return Err(io::Error::new(io::ErrorKind::InvalidInput, "expected X:\\TrackNN.cda")); }
        if cancel.is_cancelled() { return Err(interrupted()); }
        let name = format!("\\\\.\\{}:", parsed[0] as u8 as char);
        let file = OpenOptions::new().read(true).share_mode(3).custom_flags(FILE_FLAG_OVERLAPPED).open(name)?;
        let drive = Drive { file, cancel: cancel.clone() };
        let mut toc = [0u8; 804];
        let n = drive.ioctl(IOCTL_CDROM_READ_TOC, ptr::null(), 0, &mut toc)?;
        if n > toc.len() { return Err(invalid("invalid CDDA TOC length")); }
        let track = parsed[1] as u8;
        let mut reader = Cdda::from_toc(drive, &toc[..n], track, cancel.clone())?;
        reader.cd_text = query_text(&reader.source, track).ok().and_then(|v| parse_cd_text(&v, track).ok());
        if cancel.is_cancelled() { return Err(interrupted()); }
        Ok(reader)
    }
}
#[cfg(windows)]
pub use device::{Drive, open, open_with_cancel, open_with_metadata};

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Seek, SeekFrom};
    fn toc() -> Vec<u8> {
        // Track numbers start at 3. LBA positions: 150, 193, 200.
        vec![0,26,3,4, 0,16,3,0, 0,0,4,0, 0,16,4,0, 0,0,4,43, 0,16,170,0, 0,0,4,50]
    }
    struct Fake { fail: bool }
    impl SectorSource for Fake {
        fn read_sectors(&mut self, first: u64, count: u32, out: &mut [u8]) -> io::Result<()> {
            if self.fail { return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "short read")); }
            assert_eq!(out.len(), count as usize * 2352);
            for (i,b) in out.iter_mut().enumerate() { *b = ((first * 2352 + i as u64) * 17 % 251) as u8; }
            Ok(())
        }
    }
    #[test]
    fn sectors_unaligned_reads_seek_and_eof() {
        let mut s = Cdda::from_toc(Fake { fail:false }, &toc(), 3, Cancel::default()).unwrap();
        assert_eq!(s.len(), 44 + 43 * 2352);
        let mut all=Vec::new(); s.read_to_end(&mut all).unwrap();
        assert_eq!(&all[..4], b"RIFF"); assert_eq!(&all[8..12], b"WAVE");
        for (i,b) in all[44..].iter().enumerate() { assert_eq!(*b, ((150 * 2352 + i as u64) * 17 % 251) as u8); }
        for p in [0, 43, 44, 45, 44+2351, 44+2352, 44+20*2352-3, all.len()-17, all.len()] {
            s.seek(SeekFrom::Start(p as u64)).unwrap();
            let mut sample=[0u8; 37]; let n=s.read(&mut sample).unwrap();
            assert_eq!(&sample[..n], &all[p..(p+37).min(all.len())]);
        }
        assert!(s.seek(SeekFrom::Current(i64::MIN)).is_err());
        assert!(s.seek(SeekFrom::Start(s.len()+1)).is_err());
        assert_eq!(s.seek(SeekFrom::End(-1)).unwrap(),s.len()-1);
    }
    #[test]
    fn errors_and_cancellation() {
        let cancel=Cancel::default();
        let mut s=Cdda::from_toc(Fake { fail:true }, &toc(), 3, cancel.clone()).unwrap();
        let mut h=[0u8;44]; s.read_exact(&mut h).unwrap();
        assert_eq!(s.read(&mut [0u8;1]).unwrap_err().kind(),io::ErrorKind::UnexpectedEof);
        cancel.cancel();
        assert_eq!(s.read(&mut [0u8;1]).unwrap_err().kind(),io::ErrorKind::Other);
        assert_eq!(s.seek(SeekFrom::Start(0)).unwrap_err().kind(),io::ErrorKind::Other);
        let mut bad=toc(); bad[5]=20;
        assert!(Cdda::from_toc(Fake { fail:false },&bad,3,Cancel::default()).is_err());
    }
}

#[cfg(all(test, windows))]
mod windows_path_tests {
    #[test]
    fn invalid_paths_fail_before_opening_a_device() {
        for path in ["", "C:\\Track00.cda", "C:\\Track100.cda", "C:\\folder\\Track01.cda", "\\\\.\\C:"] {
            assert_eq!(super::open(path).err().unwrap().kind(), std::io::ErrorKind::InvalidInput);
        }
    }
}


#[cfg(test)]
mod text_tests {
    use super::*;
    fn pack(kind:u8, track:u8, seq:u8, pos:u8, payload:[u8;12]) -> [u8;18] {
        let mut p=[0u8;18]; p[..4].copy_from_slice(&[kind,track,seq,pos]); p[4..16].copy_from_slice(&payload);
        let mut crc=0u16;
        for byte in &p[..16] { crc ^= (*byte as u16)<<8; for _ in 0..8 { crc=if crc&0x8000!=0 { crc.wrapping_shl(1)^0x1021 } else { crc.wrapping_shl(1) }; } }
        p[16..].copy_from_slice(&(!crc).to_be_bytes()); p
    }
    fn text() -> Vec<u8> {
        let mut b=vec![0,38,0,0];
        b.extend_from_slice(&pack(0x80,0,0,0,*b"Album\0Song\0\0"));
        b.extend_from_slice(&pack(0x81,0,1,0,*b"Band\0Bob\0\0\0\0"));
        b
    }
    #[test] fn text_crc_track_mapping_and_truncation() {
        let b=text(); let m=parse_cd_text(&b,1).unwrap();
        assert_eq!((m.disc_title.as_str(),m.track_title.as_str(),m.disc_performer.as_str(),m.track_performer.as_str()),("Album","Song","Band","Bob"));
        for n in 0..b.len() { assert!(parse_cd_text(&b[..n],1).is_err()); }
        let mut bad=b.clone(); bad[8]^=1; assert!(parse_cd_text(&bad,1).is_err());
        let mut bad=b.clone(); bad[7]=0x80; assert!(parse_cd_text(&bad,1).is_err());
        assert!(parse_cd_text(&b,0).is_err());
    }
    #[test] fn long_track_text_continues_across_packs() {
        let mut b=vec![0,38,0,0];
        b.extend_from_slice(&pack(0x80,1,0,0,*b"abcdefghijkl"));
        b.extend_from_slice(&pack(0x80,1,1,12,*b"mnopqr\0\0\0\0\0\0"));
        assert_eq!(parse_cd_text(&b,1).unwrap().track_title,"abcdefghijklmnopqr");
        let mut bad=b.clone(); bad[25]=11;
        assert!(parse_cd_text(&bad,1).is_err());
    }
}


#[cfg(test)]
mod boundary_tests {
    use super::*;
    fn toc() -> Vec<u8> { vec![0,26,3,4,0,16,3,0,0,0,4,0,0,16,4,0,0,0,4,43,0,16,170,0,0,0,4,50] }
    struct Guarded;
    impl SectorSource for Guarded {
        fn read_sectors(&mut self, first:u64, count:u32, b:&mut [u8])->io::Result<()> {
            assert!(first>=150 && first+u64::from(count)<=193 && count<=20);
            for (i,v) in b.iter_mut().enumerate() { *v=((first*2352+i as u64)*17%251) as u8; }
            Ok(())
        }
    }
    #[test]
    fn exact_wav_header_and_track_bounds() {
        let toc=toc();
        for n in 0..toc.len() { assert!(Cdda::from_toc(Guarded,&toc[..n],3,Cancel::default()).is_err()); }
        let mut s=Cdda::from_toc(Guarded,&toc,3,Cancel::default()).unwrap();
        let mut bytes=Vec::new(); s.read_to_end(&mut bytes).unwrap();
        let n=43u32*2352;
        let mut expected=b"RIFF".to_vec(); expected.extend_from_slice(&(n+36).to_le_bytes());
        expected.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x02\0\x44\xac\0\0\x10\xb1\x02\0\x04\0\x10\0data");
        expected.extend_from_slice(&n.to_le_bytes()); assert_eq!(&bytes[..44],expected);
        let mut seed=7u64;
        for _ in 0..300 {
            seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let pos=(seed as usize)%bytes.len();
            seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let count=(seed as usize)%6000;
            s.seek(SeekFrom::Start(pos as u64)).unwrap(); let mut out=vec![0u8;count];
            let got=s.read(&mut out).unwrap(); assert_eq!(&out[..got],&bytes[pos..(pos+count).min(bytes.len())]);
        }
    }
}

#[cfg(test)]
mod text_rejection_tests {
    use super::*;
    fn pack(kind:u8, track:u8, seq:u8, flags:u8, payload:[u8;12])->[u8;18] {
        let mut p=[0u8;18]; p[..4].copy_from_slice(&[kind,track,seq,flags]); p[4..16].copy_from_slice(&payload);
        let mut crc=0u16; for x in &p[..16] { crc^=u16::from(*x)<<8; for _ in 0..8 { crc=if crc&0x8000!=0 { (crc<<1)^0x1021 } else { crc<<1 }; } }
        p[16..].copy_from_slice(&(!crc).to_be_bytes()); p
    }
    #[test] fn unsupported_text_encodings_and_incomplete_packs_fail_closed() {
        for flags in [0x80] {
            let mut b=vec![0,20,0,0]; b.extend_from_slice(&pack(0x80,1,0,flags,*b"Song\0\0\0\0\0\0\0\0"));
            assert!(parse_cd_text(&b,1).is_err());
        }
        let mut b=vec![0,20,0,0]; b.extend_from_slice(&pack(0x80,1,0,0,*b"abcdefghijkl"));
        assert!(parse_cd_text(&b,1).is_err());
        let mut b=vec![0,38,0,0]; b.extend_from_slice(&pack(0x80,1,0,0,*b"abcdefghijkl")); b.extend_from_slice(&pack(0x80,1,1,11,*b"mnopqr\0\0\0\0\0\0"));
        assert!(parse_cd_text(&b,1).is_err());
    }
}

#[cfg(test)]
mod pipeline_tests {
    use super::*;
    fn pack(kind:u8, track:u8, seq:u8, flags:u8, payload:[u8;12]) -> [u8;18] {
        let mut p=[0u8;18]; p[..4].copy_from_slice(&[kind,track,seq,flags]); p[4..16].copy_from_slice(&payload);
        let mut crc=0u16; for c in &p[..16] { crc ^= u16::from(*c)<<8; for _ in 0..8 { crc=if crc&0x8000!=0 { (crc<<1)^0x1021 } else { crc<<1 }; } }
        p[16..].copy_from_slice(&(!crc).to_be_bytes()); p
    }
    fn text() -> Vec<u8> {
        let mut b=vec![0,110,0,0];
        b.extend_from_slice(&pack(0x8f,0,0,0,[0x80,0,0,0,0,0,0,0,0,0,0,0]));
        b.extend_from_slice(&pack(0x8f,0,0,0x10,[0,0,0,0,0,0,0,0,0,0,0,0]));
        b.extend_from_slice(&pack(0x80,0,1,0,*b"WRONG\0\0\0\0\0\0\0"));
        b.extend_from_slice(&pack(0x80,0,1,0x10,[65,108,98,117,109,0,0,0,67,97,102,233]));
        b.extend_from_slice(&pack(0x80,3,2,0x14,[0;12]));
        b.extend_from_slice(&pack(0x81,0,3,0x10,*b"Band\0\0\0Art\0\0"));
        b
    }
    fn toc()->Vec<u8> { vec![0,26,3,4,0,16,3,0,0,0,4,0,0,16,4,0,0,0,4,43,0,16,170,0,0,0,4,50] }
    struct Disc;
    impl SectorSource for Disc { fn read_sectors(&mut self,first:u64,count:u32,out:&mut[u8])->io::Result<()> {
        assert!(first>=150 && first+u64::from(count)<=193); for (i,b) in out.iter_mut().enumerate() { *b=((first*2352+i as u64)*17%251) as u8; } Ok(())
    } }
    #[test] fn track_import_selects_one_supported_language_and_latin1() {
        let input=text();
        let (mut stream,tags)=Cdda::from_toc_with_metadata(Disc,&toc(),3,Cancel::default(),Some(&input)).unwrap();
        assert_eq!(tags,vec![("artist".into(),"Art".into()),("title".into(),"Café".into()),("album".into(),"Album".into()),("album_artist".into(),"Band".into())]);
        assert_eq!(stream.metadata(),tags);
        let mut wav=Vec::new(); stream.read_to_end(&mut wav).unwrap();
        assert_eq!(wav.len(),44+43*2352); assert_eq!(&wav[..4],b"RIFF");
        stream.seek(SeekFrom::Start(44+2351)).unwrap(); let mut sample=[0;3]; stream.read_exact(&mut sample).unwrap();
        for (j,c) in sample.into_iter().enumerate() { assert_eq!(c,((150*2352+2351+j as u64)*17%251) as u8); }
    }
    #[test] fn missing_bad_and_untrusted_encoding_is_nonfatal() {
        for text in [None,Some(&[0,20,0,0,128][..])] {
            let (mut stream,tags)=Cdda::from_toc_with_metadata(Disc,&toc(),3,Cancel::default(),text).unwrap();
            assert!(tags.is_empty()); let mut wav=[0;44]; stream.read_exact(&mut wav).unwrap(); assert_eq!(&wav[..4],b"RIFF");
        }
        let mut bytes=vec![0,20,0,0]; bytes.extend_from_slice(&pack(0x80,3,0,0,[67,97,102,233,0,0,0,0,0,0,0,0]));
        assert!(parse_cd_text(&bytes,3).is_err());
        let text=CdText { disc_performer:"Band".into(),track_title:"Song".into(),disc_title:"Album".into(),..Default::default() };
        assert_eq!(text.tags(),vec![("artist".into(),"Band".into()),("title".into(),"Song".into()),("album".into(),"Album".into()),("album_artist".into(),"Band".into())]);
    }
    #[test] fn does_not_mix_fields_between_language_blocks() {
        let mut bytes=vec![0,38,0,0];
        bytes.extend_from_slice(&pack(0x80,0,0,0,*b"Album\0\0\0\0\0\0\0"));
        bytes.extend_from_slice(&pack(0x80,3,0,0x10,*b"Song\0\0\0\0\0\0\0\0"));
        let parsed=parse_cd_text(&bytes,3).unwrap();
        assert_eq!(parsed.disc_title,"Album");
        assert!(parsed.track_title.is_empty());
        assert_eq!(parsed.tags(),vec![("album".into(),"Album".into())]);
    }
    #[cfg(windows)]
    #[test] fn exported_open_signature_is_send_and_does_not_access_device() {
        fn send<T: Read + Seek + Send + 'static>() {}
        send::<Cdda<Drive>>();
        let _: fn(&str)->io::Result<(Cdda<Drive>,Vec<(String,String)>)> = open_with_metadata;
    }
}

#[cfg(test)]
mod mixed_mode_tests {
    use super::*;
    fn toc() -> Vec<u8> {
        // Audio track 1 [150,160), data track 2 [160,170), audio track 3 [170,180), leadout.
        vec![0,34,1,3, 0,16,1,0,0,0,4,0, 0,20,2,0,0,0,4,10, 0,16,3,0,0,0,4,20, 0,16,170,0,0,0,4,30]
    }
    fn pack(kind:u8, seq:u8, payload:[u8;12])->[u8;18] {
        let mut p=[0u8;18]; p[..4].copy_from_slice(&[kind,0,seq,0]); p[4..16].copy_from_slice(&payload);
        let mut crc=0u16; for c in &p[..16] { crc ^= u16::from(*c)<<8; for _ in 0..8 { crc=if crc&0x8000!=0 { (crc<<1)^0x1021 } else { crc<<1 }; } }
        p[16..].copy_from_slice(&(!crc).to_be_bytes()); p
    }
    fn cd_text() -> Vec<u8> {
        let mut b=vec![0,38,0,0];
        b.extend_from_slice(&pack(0x80,0,*b"Disc\0A\0B\0C\0\0"));
        b.extend_from_slice(&pack(0x81,1,*b"Band\0P1\0\t\0\t\0"));
        b
    }
    struct Disc { start:u64,end:u64 }
    impl SectorSource for Disc { fn read_sectors(&mut self,first:u64,count:u32,out:&mut[u8])->io::Result<()> {
        assert!(first>=self.start && first+u64::from(count)<=self.end); assert_eq!(out.len(),count as usize*2352);
        for (i,v) in out.iter_mut().enumerate() { *v=((first*2352+i as u64)*17%251) as u8; } Ok(())
    } }
    #[test] fn mixed_tracks_boundaries_and_flags() {
        let toc=toc();
        let first=inspect_toc(&toc,1).unwrap(); assert_eq!((first.start_sector,first.end_sector,first.is_audio,first.next),(150,160,true,NextTrack::Data));
        let middle=inspect_toc(&toc,2).unwrap(); assert!(!middle.is_audio); assert_eq!(middle.next,NextTrack::Audio);
        let last=inspect_toc(&toc,3).unwrap(); assert_eq!((last.start_sector,last.end_sector,last.next),(170,180,NextTrack::LeadOut));
        assert!(Cdda::from_toc(Disc{start:160,end:170},&toc,2,Cancel::default()).is_err());
        for (track,start,end) in [(1,150,160),(3,170,180)] {
            let mut s=Cdda::from_toc(Disc{start,end},&toc,track,Cancel::default()).unwrap();
            let mut wave=Vec::new(); s.read_to_end(&mut wave).unwrap(); assert_eq!(wave.len(),44+10*2352);
            assert_eq!(&wave[44..],&(0..10*2352).map(|i|((start*2352+i as u64)*17%251) as u8).collect::<Vec<_>>());
            s.seek(SeekFrom::End(-1)).unwrap(); let mut x=[0u8;2]; assert_eq!(s.read(&mut x).unwrap(),1);
        }
        let mut emphasized=toc.clone(); emphasized[21]=0x13; let info=inspect_toc(&emphasized,3).unwrap();
        assert!(info.is_audio && info.pre_emphasis && info.copy_permitted);
        assert!(Cdda::from_toc(Disc{start:170,end:180},&emphasized,3,Cancel::default()).is_err());
        let mut bad=toc.clone(); bad[30]=2; assert!(inspect_toc(&bad,3).is_err());
        for n in 0..toc.len() { assert!(inspect_toc(&toc[..n],1).is_err()); }
    }
    #[test] fn repeat_can_cross_a_pack_boundary() {
        let mut second=pack(0x81,1,[0,9,0,0,0,0,0,0,0,0,0,0]);
        second[1]=2;
        let mut crc=0u16; for c in &second[..16] { crc ^= u16::from(*c)<<8; for _ in 0..8 { crc=if crc&0x8000!=0 { (crc<<1)^0x1021 } else { crc<<1 }; } }
        second[16..].copy_from_slice(&(!crc).to_be_bytes());
        let mut b=vec![0,38,0,0]; b.extend_from_slice(&pack(0x81,0,*b"Band\0Actor\0\t")); b.extend_from_slice(&second);
        assert_eq!(parse_cd_text(&b,3).unwrap().track_performer,"Actor");
    }
    #[test] fn unsupported_predecessor_is_ignored_unless_repeated() {
        let mut independent=vec![0,20,0,0];
        independent.extend_from_slice(&pack(0x80,0,[68,105,115,99,0,233,0,66,0,67,0,0]));
        assert_eq!(parse_cd_text(&independent,3).unwrap().track_title,"C");
        assert!(parse_cd_text(&independent,1).is_err());
        let mut repeated=vec![0,20,0,0];
        repeated.extend_from_slice(&pack(0x80,0,[68,105,115,99,0,233,0,9,0,9,0,0]));
        assert!(parse_cd_text(&repeated,3).is_err());
    }
    #[test] fn repeated_text_resolves_previous_track_not_selected_index() {
        let text=cd_text();
        for (track,title) in [(1,"A"),(2,"B"),(3,"C")] {
            let parsed=parse_cd_text(&text,track).unwrap(); assert_eq!(parsed.disc_title,"Disc"); assert_eq!(parsed.track_title,title); assert_eq!(parsed.disc_performer,"Band"); assert_eq!(parsed.track_performer,"P1");
        }
        let (mut stream,tags)=Cdda::from_toc_with_metadata(Disc{start:170,end:180},&toc(),3,Cancel::default(),Some(&text)).unwrap();
        assert_eq!(tags,vec![("artist".into(),"P1".into()),("title".into(),"C".into()),("album".into(),"Disc".into()),("album_artist".into(),"Band".into())]);
        let mut header=[0u8;44]; stream.read_exact(&mut header).unwrap(); assert_eq!(&header[..4],b"RIFF");
    }
}

#[cfg(test)]
mod cancellation_tests {
    use super::*;
    use std::sync::mpsc;
    struct Pending { started: mpsc::Sender<()>, release: mpsc::Receiver<()> }
    impl SectorSource for Pending {
        fn read_sectors(&mut self, _first:u64, _count:u32, out:&mut[u8]) -> io::Result<()> {
            self.started.send(()).unwrap(); self.release.recv().unwrap(); out.fill(42); Ok(())
        }
    }
    #[test]
    fn cancellation_during_sector_request_discards_result() {
        let toc=[0,18,1,1,0,16,1,0,0,0,2,0,0,16,170,0,0,0,2,1];
        let (started_tx,started_rx)=mpsc::channel(); let (release_tx,release_rx)=mpsc::channel();
        let cancel=Cancel::default(); let token=cancel.clone();
        let mut reader=Cdda::from_toc(Pending{started:started_tx,release:release_rx},&toc,1,token).unwrap();
        reader.seek(SeekFrom::Start(44)).unwrap();
        let worker=std::thread::spawn(move || { let mut out=[0u8;16]; let result=reader.read(&mut out); (result,out) });
        started_rx.recv().unwrap(); cancel.cancel(); release_tx.send(()).unwrap();
        let (result,out)=worker.join().unwrap();
        assert_eq!(result.unwrap_err().kind(),io::ErrorKind::Other); assert_eq!(out,[0u8;16]);
    }
    #[cfg(windows)]
    #[test]
    fn cancelled_open_returns_before_device_access() {
        let cancel=Cancel::default(); cancel.cancel();
        assert_eq!(open_with_cancel("Z:\\Track01.cda",cancel).err().unwrap().kind(),io::ErrorKind::Other);
    }
}
