//! PCM-family packet boundaries and timestamps are computed by Blood.
use crate::splitter_api::{Index, LIMIT};

unsafe extern "C" {
    fn redux_demux_pcm_inspect(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u32;
    fn redux_demux_pcm_packet(info: *const u64, len: usize, cursor: u64, out: *mut u64, out_len: usize) -> u32;
}

pub fn parse(data: &[u8]) -> Option<Index> {
    let mut info = [0u64; 6];
    if unsafe { redux_demux_pcm_inspect(data.as_ptr(), data.len(), info.as_mut_ptr(), info.len()) } != 1 { return None; }
    let format = match info[0] { 1 => "wav", 2 => "aiff", 3 => "w64", 4 => "au", _ => return None };
    let mut index = Index::new(format);
    let mut cursor = 0u64;
    while cursor < info[2] {
        if index.packets.len() >= LIMIT { return None; }
        let mut rec = [0u64; 4];
        if unsafe { redux_demux_pcm_packet(info.as_ptr(), info.len(), cursor, rec.as_mut_ptr(), rec.len()) } != 1 { return None; }
        let offset = usize::try_from(rec[0]).ok()?;
        let size = usize::try_from(rec[1]).ok()?;
        if size == 0 || offset.checked_add(size)? > data.len() { return None; }
        let pts = i64::try_from(rec[2]).ok()?;
        let duration = i64::try_from(rec[3]).ok()?;
        index.push(0, offset, size, pts, pts, duration, true)?;
        cursor = cursor.checked_add(rec[1])?;
    }
    if cursor != info[2] || index.packets.is_empty() { return None; }
    Some(index)
}

/// PCM stream parameters. A zero channel mask means the container did not provide one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Format {
    pub sample_rate: u32,
    pub channels: u32,
    pub bits: u32,
    pub codec: &'static str,
    pub frames: u64,
    pub channel_mask: u64,
}

/// Inspect the complete bounded file. Unknown or unsupported encodings return None.
pub fn format(data: &[u8]) -> Option<Format> {
    let mut info = [0u64; 11];
    if unsafe { redux_demux_pcm_inspect(data.as_ptr(), data.len(), info.as_mut_ptr(), info.len()) } != 1 { return None; }
    let codec = match info[8] {
        1 => "pcm_u8", 2 => "pcm_s8", 3 => "pcm_s16le", 4 => "pcm_s16be",
        5 => "pcm_s24le", 6 => "pcm_s24be", 7 => "pcm_s32le", 8 => "pcm_s32be",
        9 => "pcm_s64le", 10 => "pcm_s64be", 11 => "pcm_f32le", 12 => "pcm_f32be",
        13 => "pcm_f64le", 14 => "pcm_f64be", 15 => "pcm_alaw", 16 => "pcm_mulaw",
        _ => return None,
    };
    Some(Format { sample_rate: u32::try_from(info[3]).ok()?, channels: u32::try_from(info[6]).ok()?, bits: u32::try_from(info[7]).ok()?, codec, frames: info[9], channel_mask: info[10] })
}
