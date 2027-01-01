//! Bounded local file inspection; interpretation of headers lives in Blood.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

unsafe extern "C" {
    fn redux_probe_inspect(data: *const u8, len: usize, file_size: u64, out: *mut u64, out_len: usize) -> u32;
    fn redux_probe_id3_offset(data: *const u8, len: usize, file_size: u64) -> u64;
}

/// Identify a local media file from at most one MiB of its header. A successful
/// identification is a format hint, not a guarantee that the file is playable.
pub fn inspect(path: &str) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() { return None; }
    let size = meta.len();
    let mut data = Vec::with_capacity((size.min(1_048_576)) as usize);
    (&mut file).take(1_048_576).read_to_end(&mut data).ok()?;
    let mut fields = [0u64; 10];
    let mut kind = unsafe { redux_probe_inspect(data.as_ptr(), data.len(), size, fields.as_mut_ptr(), fields.len()) };
    // ID3 metadata may exceed the bounded prefix. Seek directly to the first
    // following header; reject invalid synchsafe sizes and out-of-file offsets.
    if kind == 0 {
        let offset = unsafe { redux_probe_id3_offset(data.as_ptr(), data.len(), size) };
        if offset >= data.len() as u64 && offset < size && file.seek(SeekFrom::Start(offset)).is_ok() {
            let mut tail = [0u8; 64];
            if let Ok(n) = file.read(&mut tail) {
                kind = unsafe { redux_probe_inspect(tail.as_ptr(), n, size - offset, fields.as_mut_ptr(), fields.len()) };
            }
        }
    }
    let label = match kind {
        1 => "WAVE", 2 => "AVI", 3 => "FLAC", 4 => "ISO BMFF / MP4", 5 => "Matroska / WebM",
        6 => "Ogg", 7 => "AIFF", 8 => "RealMedia", 9 => "WavPack", 10 => "Monkey's Audio",
        11 => "TTA", 12 => "Musepack", 13 => "TAK", 14 => "AMR-NB", 15 => "AMR-WB",
        16 => "MPEG program stream", 17 => "MPEG transport stream", 18 => "AAC ADTS",
        19 => "MPEG audio", 20 => "MPEG video", 21 => "M2TS transport stream",
        22 => "DSF / DSD", 23 => "DSDIFF / DSD", 24 => "DTS-HD", 25 => "FLV",
        26 => "RoQ", 27 => "DVR", 28 => "Bink", 29 => "IVF", 30 => "Dolby AC-3",
        31 => "Dolby E-AC-3", 32 => "DTS core", 33 => "H.264 / AVC elementary stream",
        34 => "H.265 / HEVC elementary stream", 35 => "DirectShow Media", 36 => "Windows Television",
        37 => "Wave64", 38 => "RealAudio", _ => return None,
    };
    let mut result = format!("Format: {label}");
    if (kind == 1 || kind == 37) && fields[4] != 0 {
        let codec = match fields[4] { 1 => "PCM", 3 => "IEEE float", 6 => "A-law", 7 => "mu-law", 0xfffe => "extensible", _ => "other" };
        result.push_str(&format!("\nWAVE codec: {codec} (0x{:04X})", fields[4]));
    }
    if kind == 18 && fields[4] != 0 { result.push_str(&format!("\nAAC object type: {}", fields[4])); }
    if kind == 19 && fields[4] != 0 { result.push_str(&format!("\nMPEG audio layer: {}", fields[4])); }
    if kind == 6 { if let Some(codec) = match fields[4] { 1 => Some("Opus"), 2 => Some("Vorbis"), 3 => Some("FLAC"), _ => None } { result.push_str(&format!("\nCodec: {codec}")); } }
    if kind == 29 { if let Some(codec) = match fields[4] { 1 => Some("VP8"), 2 => Some("VP9"), 3 => Some("AV1"), _ => None } { result.push_str(&format!("\nCodec: {codec}")); } }
    if fields[0] != 0 { result.push_str(&format!("\nSample rate: {} Hz", fields[0])); }
    if fields[1] != 0 { result.push_str(&format!("\nChannels: {}", fields[1])); }
    if fields[2] != 0 { result.push_str(&format!("\nBits per sample: {}", fields[2])); }
    if fields[3] != 0 { result.push_str(&format!("\nHeader duration: {:.3} s", fields[3] as f64 / 1000.0)); }
    if fields[5] != 0 && fields[6] != 0 { result.push_str(&format!("\nFrame size: {} x {}", fields[5], fields[6])); }
    if fields[7] != 0 { result.push_str(&format!("\nFrame bitrate: {} bit/s", fields[7])); }
    if fields[8] != 0 { result.push_str(&format!("\nSamples per audio frame: {}", fields[8])); }
    if fields[9] != 0 { result.push_str(&format!("\nFrame rate: {:.3} fps", fields[9] as f64 / 1000.0)); }
    Some(result)
}
