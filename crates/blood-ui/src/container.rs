//! Local, bounded container metadata adapter. Blood owns format parsing.
use std::{fs::File, io::{Read, Seek, SeekFrom}};

unsafe extern "C" {
    fn redux_container_ebml_header(data: *const u8, len: usize, remaining: u64, out: *mut u64, out_len: usize) -> u32;
    fn redux_container_mp4_header(data: *const u8, len: usize, remaining: u64, out: *mut u64, out_len: usize) -> u32;
    fn redux_container_action(format: u32, id: u64) -> u32;
    fn redux_container_matroska(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u64;
    fn redux_container_mp4(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u64;
    fn redux_container_mp4_chapter_samples(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u64;
    fn redux_container_chapter_text(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u32;
}

#[derive(Clone, Debug)]
pub struct Resource { pub name: String, pub description: String, pub mime: String, pub data: Vec<u8> }
#[derive(Clone, Debug, Default)]
pub struct Details { pub chapters: Vec<crate::decode::Chapter>, pub tags: Vec<(String, String)>, pub resources: Vec<Resource> }

fn text_at(data: &[u8], pos: u64, len: u64) -> Option<String> {
    if len > 65_536 { return None; }
    let start = usize::try_from(pos).ok()?;
    let end = start.checked_add(usize::try_from(len).ok()?)?;
    Some(std::str::from_utf8(data.get(start..end)?).ok()?.trim_end_matches('\0').to_owned())
}
fn bytes_at(data: &[u8], pos: u64, len: u64) -> Option<Vec<u8>> {
    if len == 0 || len > 8 * 1024 * 1024 { return None; }
    let start = usize::try_from(pos).ok()?;
    let end = start.checked_add(usize::try_from(len).ok()?)?;
    Some(data.get(start..end)?.to_vec())
}
fn mp4_name(code: u64) -> Option<&'static str> {
    match code as u32 {
        0xa96e616d => Some("TITLE"), 0xa9415254 => Some("ARTIST"), 0x61415254 => Some("ALBUM_ARTIST"),
        0xa9616c62 => Some("ALBUM"), 0xa9646179 => Some("DATE"), 0xa9636d74 => Some("COMMENT"),
        0xa967656e => Some("GENRE"), 0xa9777274 => Some("COMPOSER"), 0x64657363 => Some("DESCRIPTION"),
        0x63707274 => Some("COPYRIGHT"), 0xa9746f6f => Some("ENCODER"), _ => None,
    }
}
fn collect(data: &[u8], format: u32, details: &mut Details) {
    let mut out = vec![0u64; 512 * 12];
    let count = unsafe { if format == 1 { redux_container_matroska(data.as_ptr(), data.len(), out.as_mut_ptr(), out.len()) } else { redux_container_mp4(data.as_ptr(), data.len(), out.as_mut_ptr(), out.len()) } };
    for r in out.chunks_exact(12).take((count as usize).min(512)) {
        match r[0] {
            1 if r[1] <= i64::MAX as u64 && r[2] <= i64::MAX as u64 => details.chapters.push(crate::decode::Chapter { start_ms:r[1] as i64, end_ms:r[2] as i64, title:text_at(data,r[3],r[4]).filter(|s| !s.is_empty()) }),
            2 => if let (Some(name),Some(value)) = (text_at(data,r[1],r[2]),text_at(data,r[3],r[4])) { details.tags.push((name,value)); },
            3 => if let (Some(name),Some(bytes)) = (text_at(data,r[1],r[2]),bytes_at(data,r[7],r[8])) {
                details.resources.push(Resource { name, description:text_at(data,r[3],r[4]).unwrap_or_default(), mime:text_at(data,r[5],r[6]).unwrap_or_default(), data:bytes });
            },
            4 => if let Some(bytes) = bytes_at(data,r[7],r[8]) {
                let (name,mime) = match r[1] { 14 => ("cover.png","image/png"), 27 => ("cover.bmp","image/bmp"), _ => ("cover.jpg","image/jpeg") };
                details.resources.push(Resource {name:name.into(),description:String::new(),mime:mime.into(),data:bytes});
            },
            5 => if let (Some(name),Some(value)) = (mp4_name(r[1]),text_at(data,r[3],r[4])) { details.tags.push((name.into(),value)); },
            6 => if let Some(value) = text_at(data,r[3],r[4]) { details.tags.push(("TITLE".into(),value)); },
            7 => {
                let name = if r[1] == 1953655662 { "TRACK" } else { "DISC" };
                let value = if r[3] == 0 { r[2].to_string() } else { format!("{}/{}", r[2], r[3]) };
                details.tags.push((name.into(),value));
            },
            _ => {}
        }
    }
}
fn chapter_track(file: &mut File, file_size: u64, moov: &[u8], details: &mut Details) {
    let mut records = vec![0u64; 512 * 4];
    let count = unsafe { redux_container_mp4_chapter_samples(moov.as_ptr(), moov.len(), records.as_mut_ptr(), records.len()) };
    let mut budget = 1024 * 1024u64;
    for r in records.chunks_exact(4).take((count as usize).min(512)) {
        if r[1] < 2 || r[1] > 65536 || r[1] > budget || r[0] > file_size || r[1] > file_size-r[0] || r[2] > i64::MAX as u64 || r[3] > i64::MAX as u64 { break; }
        let mut data = vec![0u8; r[1] as usize];
        if file.seek(SeekFrom::Start(r[0])).is_err() || file.read_exact(&mut data).is_err() { break; }
        budget -= r[1];
        let mut range = [0u64; 2];
        let encoding = unsafe { redux_container_chapter_text(data.as_ptr(), data.len(), range.as_mut_ptr(), range.len()) };
        let start = range[0] as usize;
        let end = start.saturating_add(range[1] as usize);
        let Some(bytes) = data.get(start..end) else { continue; };
        let title = match encoding {
            1 => std::str::from_utf8(bytes).ok().map(str::to_owned),
            2 | 3 => { let units: Vec<u16> = bytes.chunks_exact(2).map(|v| if encoding == 2 {u16::from_be_bytes([v[0],v[1]])} else {u16::from_le_bytes([v[0],v[1]])}).collect(); String::from_utf16(&units).ok() },
            _ => None,
        };
        if encoding != 0 { details.chapters.push(crate::decode::Chapter {start_ms:r[2] as i64, end_ms:r[3] as i64, title}); }
    }
}

/// Read only selected metadata elements; media clusters and mdat are skipped.
/// A bounded metadata budget means unusually large metadata can be omitted.
pub fn inspect(path: &str) -> Option<Details> {
    let mut file = File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() { return None; }
    let size = meta.len();
    let mut signature = [0u8; 12];
    let n = file.read(&mut signature).ok()?;
    let format = if n >= 4 && signature[..4] == [0x1a,0x45,0xdf,0xa3] { 1 }
        else if n >= 8 && &signature[4..8] == b"ftyp" { 2 } else {
            let ext = std::path::Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
            return match ext.as_str() {
                "ts" | "trp" | "tp" | "mts" | "m2t" if signature[0] == 0x47 =>
                    crate::dvb::inspect(path).map(|tags| Details { tags, ..Details::default() }),
                "aac" | "aif" | "aiff" | "ape" | "flac" | "mp2" | "mp3" | "mpc" | "ogg" |
                "opus" | "tak" | "tta" | "wav" | "wv" | "dsf" => crate::audio_tags::inspect(path),
                _ => None,
            };
        };
    let mut result = Details::default();
    let mut position = 0u64;
    let mut limit = size;
    let mut budget = 32u64 * 1024 * 1024;
    for _ in 0..8192 {
        if position >= limit { break; }
        let mut header = [0u8; 16];
        file.seek(SeekFrom::Start(position)).ok()?;
        let amount = usize::try_from((limit-position).min(16)).ok()?;
        file.read_exact(&mut header[..amount]).ok()?;
        let mut h = [0u64; 3];
        let valid = unsafe { if format == 1 { redux_container_ebml_header(header.as_ptr(), amount, limit-position, h.as_mut_ptr(), h.len()) } else { redux_container_mp4_header(header.as_ptr(), amount, limit-position, h.as_mut_ptr(), h.len()) } };
        if valid == 0 { break; }
        let body = position.checked_add(h[1])?;
        let end = body.checked_add(h[2])?;
        let action = unsafe { redux_container_action(format, h[0]) };
        if action == 1 { position = body; limit = end; continue; }
        if action == 2 {
            let (start,length) = if format == 2 { (position,end-position) } else { (body,h[2]) };
            if length <= 16 * 1024 * 1024 && length <= budget {
                let mut data = vec![0u8; length as usize];
                file.seek(SeekFrom::Start(start)).ok()?;
                file.read_exact(&mut data).ok()?;
                budget -= length;
                collect(&data,format,&mut result);
                if format == 2 && result.chapters.is_empty() { chapter_track(&mut file,size,&data,&mut result); }
            }
        }
        position = end;
    }
    Some(result)
}
