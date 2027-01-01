//! Local bounded reads; Blood parses metadata records, Rust owns their data.
use std::{fs::File, io::{Read, Seek, SeekFrom}};
use crate::container::{Details, Resource};

unsafe extern "C" {
    fn redux_audio_tags_parse(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u64;
    fn redux_audio_tags_replay_gain(data: *const u8, len: usize, mode: i32, preamp_cdb: i32) -> f32;
    fn redux_audio_tags_chapters(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u64;
    fn redux_audio_tags_picture_comment(data: *const u8, len: usize, decoded: *mut u8, decoded_len: usize, out: *mut u64, out_len: usize) -> u64;
    fn redux_audio_tags_ogg_packet(data: *const u8, len: usize, packet: *mut u8, packet_len: usize) -> u64;
    fn redux_audio_tags_ogg_comments(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u64;
    fn redux_audio_tags_cue_text(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u64;
}

fn serialize_tags(tags: &[(String, String)]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for (key, value) in tags.iter().take(512) {
        if key.len() > 256 || value.len() > 256 || key.contains('\0') || value.contains('\0') { continue; }
        bytes.extend_from_slice(key.as_bytes()); bytes.push(0);
        bytes.extend_from_slice(value.as_bytes()); bytes.push(0);
    }
    bytes
}
/// Gain in dB: mode 0 is off, 1 selects track, 2 selects album.
pub fn replay_gain(tags: &[(String, String)], mode: i32, preamp_cdb: i32) -> f32 {
    let bytes = serialize_tags(tags);
    unsafe { redux_audio_tags_replay_gain(bytes.as_ptr(), bytes.len(), mode, preamp_cdb) }
}

fn decode(bytes: &[u8], encoding: u64) -> Option<String> {
    decode_hint(bytes, encoding, false)
}
fn decode_hint(bytes: &[u8], encoding: u64, little: bool) -> Option<String> {
    let s = match encoding {
        0 => bytes.iter().map(|&c| char::from(c)).collect(),
        1 | 2 => {
            let (be, bytes) = if bytes.starts_with(&[0xff, 0xfe]) { (false, &bytes[2..]) }
                else if bytes.starts_with(&[0xfe, 0xff]) { (true, &bytes[2..]) }
                else { (!little, bytes) };
            if bytes.len() % 2 != 0 { return None; }
            let words: Vec<_> = bytes.chunks_exact(2).map(|p| if be { u16::from_be_bytes([p[0],p[1]]) } else { u16::from_le_bytes([p[0],p[1]]) }).collect();
            String::from_utf16(&words).ok()?
        }
        3 => std::str::from_utf8(bytes).ok()?.to_owned(),
        _ => return None,
    };
    Some(s.trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_owned())
}
fn id3_name(id: u64) -> Option<&'static str> {
    Some(match id as u32 {
        0x54495432 => "TITLE", 0x54504531 => "ARTIST", 0x54414c42 => "ALBUM", 0x54504532 => "ALBUM_ARTIST",
        0x5452434b => "TRACK", 0x54504f53 => "DISC", 0x54434f4e => "GENRE", 0x54445243 | 0x54594552 => "DATE",
        0x54434f4d => "COMPOSER", 0x54434f50 => "COPYRIGHT", 0x54535345 => "ENCODER", _ => return None,
    })
}
fn riff_name(id: u64) -> Option<&'static str> {
    Some(match id as u32 { 0x494e414d => "TITLE", 0x49415254 => "ARTIST", 0x49505244 => "ALBUM", 0x49434d54 => "COMMENT", 0x49435244 => "DATE", 0x49474e52 => "GENRE", 0x49434f50 => "COPYRIGHT", _ => return None })
}
fn range(data: &[u8], off: u64, len: u64, max: usize) -> Option<&[u8]> {
    let p = usize::try_from(off).ok()?;
    let n = usize::try_from(len).ok()?;
    if n > max { return None; }
    data.get(p..p.checked_add(n)?)
}
fn picture(data: &[u8], r: &[u64], result: &mut Details) {
    if let Some(v) = range(data,r[2],r[3],8*1024*1024).filter(|v| !v.is_empty()) {
        let mime = range(data,r[5],r[6],128).and_then(|v| std::str::from_utf8(v).ok()).unwrap_or("");
        if mime == "-->" { return; }
        let mime = if mime.starts_with("image/") && mime.bytes().all(|b| (0x21..=0x7e).contains(&b)) { mime } else if v.starts_with(b"\x89PNG\r\n\x1a\n") { "image/png" } else if v.starts_with(&[0xff,0xd8,0xff]) { "image/jpeg" } else { "application/octet-stream" };
        let description = range(data,r[7],r[8],65536).and_then(|v| std::str::from_utf8(v).ok()).map(clean_text).unwrap_or_default();
        let role = match r[1] { 3 => "Front cover", 4 => "Back cover", _ => "" };
        let description = if role.is_empty() { description } else if description.is_empty() { role.to_owned() } else { format!("{role}: {description}") };
        result.resources.push(Resource { name: "cover".into(), description, mime: mime.into(), data: v.to_vec() });
    }
}
fn clean_text(s: &str) -> String {
    s.chars().filter(|c| !c.is_control() || *c == '\n' || *c == '\r' || *c == '\t').collect::<String>().trim().to_owned()
}
fn collect_records(data: &[u8], records: &[u64], n: usize, result: &mut Details, cues: &mut Vec<crate::decode::Chapter>) {
    for r in records.chunks_exact(9).take(n.min(512)) {
        match r[0] {
            1 | 2 | 5 | 6 => {
                let name = match r[0] {
                    1 => ["TITLE", "ARTIST", "ALBUM", "DATE", "COMMENT"].get(r[1].saturating_sub(1) as usize).map(|s| s.to_string()),
                    2 => id3_name(r[1]).map(str::to_owned),
                    5 => range(data,r[5],r[6],256).and_then(|v| decode_hint(v,r[4],r[1] == 1)).map(|s| s.to_ascii_uppercase()),
                    _ => riff_name(r[1]).map(str::to_owned),
                };
                let name = name.filter(|s| !s.is_empty() && s.bytes().all(|b| (0x20..=0x7d).contains(&b) && b != b'='));
                if let (Some(name), Some(value)) = (name, range(data,r[2],r[3],65536).and_then(|v| decode_hint(v,r[4],r[1] == 1 && r[0] == 5)).map(|s| clean_text(&s))) {
                    if !value.is_empty() { result.tags.push((name,value)); }
                }
            }
            3 => picture(data,r,result),
            7 => if let Some(src) = range(data,r[2],r[3],12*1024*1024) {
                let mut decoded = vec![0u8; (src.len()/4)*3];
                let mut record = [0u64;9];
                if unsafe { redux_audio_tags_picture_comment(src.as_ptr(),src.len(),decoded.as_mut_ptr(),decoded.len(),record.as_mut_ptr(),record.len()) } == 1 { picture(&decoded,&record,result); }
            },
            8 => if let Some(src) = range(data,r[2],r[3],1024*1024) {
                if let Some(value) = decode(src,r[4]) { result.tags.push(("CUESHEET".into(),value)); }
                if cues.is_empty() {
                    let mut cue = vec![0u64;256*4];
                    let count = unsafe { redux_audio_tags_cue_text(src.as_ptr(),src.len(),cue.as_mut_ptr(),cue.len()) } as usize;
                    for c in cue.chunks_exact(4).take(count.min(256)) {
                        cues.push(crate::decode::Chapter { start_ms:c[0] as i64, end_ms:c[1] as i64, title:range(src,c[2],c[3],65536).and_then(|v| decode(v,r[4])).filter(|s| !s.is_empty()) });
                    }
                }
            },
            4 => result.chapters.push(crate::decode::Chapter { start_ms: r[7] as i64, end_ms: if r[8] == u32::MAX as u64 { 0 } else { r[8] as i64 }, title: range(data,r[2],r[3],65536).and_then(|v| decode(v,r[4])).filter(|s| !s.is_empty()).or_else(|| if r[1] == 0 { None } else if r[6] == 0 { Some(format!("Track {:02}",r[1])) } else { Some(format!("+ INDEX {:02}",r[6]-1)) }) }),
            _ => {}
        }
    }
}
fn collect(data: &[u8], result: &mut Details, cues: &mut Vec<crate::decode::Chapter>) {
    let mut records = vec![0u64; 512 * 9];
    let n = unsafe { redux_audio_tags_parse(data.as_ptr(), data.len(), records.as_mut_ptr(), records.len()) } as usize;
    collect_records(data,&records,n,result,cues);
    if data.starts_with(b"OggS") {
        let mut packet = vec![0u8; data.len().min(12*1024*1024)];
        let n = unsafe { redux_audio_tags_ogg_packet(data.as_ptr(),data.len(),packet.as_mut_ptr(),packet.len()) } as usize;
        if n > 0 && n <= packet.len() {
            packet.truncate(n);
            records.fill(0);
            let n = unsafe { redux_audio_tags_ogg_comments(packet.as_ptr(),packet.len(),records.as_mut_ptr(),records.len()) } as usize;
            collect_records(&packet,&records,n,result,cues);
        }
    }
}

/// Inspect at most 16 MiB at the start and 16 MiB at the end of a local file.
pub fn inspect(path: &str) -> Option<Details> {
    const LIMIT: u64 = 16 * 1024 * 1024;
    let mut file = File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() { return None; }
    let size = meta.len();
    let mut head = vec![0; size.min(LIMIT) as usize];
    file.read_exact(&mut head).ok()?;
    let mut result = Details::default();
    let mut cues = Vec::new();
    collect(&head, &mut result, &mut cues);
    if size > LIMIT {
        let len = size.min(LIMIT);
        file.seek(SeekFrom::Start(size-len)).ok()?;
        let mut tail = vec![0; len as usize];
        file.read_exact(&mut tail).ok()?;
        collect(&tail, &mut result, &mut cues);
    }
    if result.chapters.is_empty() {
        let bytes = serialize_tags(&result.tags);
        let mut records = vec![0u64; 256 * 4];
        let n = unsafe { redux_audio_tags_chapters(bytes.as_ptr(), bytes.len(), records.as_mut_ptr(), records.len()) } as usize;
        for r in records.chunks_exact(4).take(n.min(256)) {
            result.chapters.push(crate::decode::Chapter { start_ms:r[0] as i64, end_ms:r[1] as i64, title:range(&bytes,r[2],r[3],256).and_then(|v| std::str::from_utf8(v).ok()).filter(|s| !s.is_empty()).map(str::to_owned) });
        }
    }
    if result.chapters.is_empty() { result.chapters = cues; }
    Some(result)
}
