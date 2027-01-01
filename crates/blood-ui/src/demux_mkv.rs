//! Matroska packet index backed by the bounded Blood parser.
use crate::splitter_api::{Direct, Index, Stream, LIMIT};
#[path = "demux_mkv_cues.rs"]
mod cues;

unsafe extern "C" {
    fn redux_demux_mkv_chapter_tree_extended(data: *const u8, len: usize, origin: i64, out: *mut i64, out_len: usize) -> u64;
    fn redux_demux_mkv_chapter_tree(data: *const u8, len: usize, origin: i64, out: *mut i64, out_len: usize) -> u64;
    fn redux_demux_mkv_fonts(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u64;
    fn redux_demux_mkv_direct(data: *const u8, len: usize, packets: *const i64, packets_len: usize, out: *mut i64, out_len: usize) -> u32;
    fn redux_demux_mkv_parse(data: *const u8, len: usize, out: *mut i64, out_len: usize) -> u64;
}

fn records(data: &[u8]) -> Option<(Vec<i64>, usize)> {
    if u64::try_from(data.len()).ok()? > 1024 * 1024 * 1024 * 1024 { return None; }
    // Every emitted packet contains source payload, so the byte length also
    // bounds the packet count. Grow only when Blood reports an output limit.
    let max_count = data.len().min(LIMIT);
    let mut capacity = max_count.min((data.len() / 128).saturating_add(16).min(4096));
    let (records, count) = loop {
        let words = capacity.checked_mul(9)?;
        let mut records = Vec::new();
        records.try_reserve_exact(words).ok()?;
        records.resize(words, 0i64);
        let result = unsafe { redux_demux_mkv_parse(data.as_ptr(), data.len(), records.as_mut_ptr(), records.len()) };
        if result == u64::MAX {
            if capacity >= max_count { return None; }
            capacity = capacity.saturating_mul(2).max(1).min(max_count);
            continue;
        }
        let count = usize::try_from(result).ok()?;
        if count == 0 || count > capacity { return None; }
        break (records, count);
    };
    Some((records, count))
}

fn make_index(data: &[u8], records: &[i64], count: usize) -> Option<Index> {
    let mut index = Index::new("matroska");
    for r in records[..count * 9].chunks_exact(9) {
        let stream = i32::try_from(r[0]).ok()?;
        let offset = usize::try_from(r[1]).ok()?;
        let size = usize::try_from(r[2]).ok()?;
        data.get(offset..offset.checked_add(size)?)?;
        if !(0..=1).contains(&r[6]) { return None; }
        index.push(stream, offset, size, r[3], r[4], r[5], r[6] == 1)?;
        let packet = index.packets.last_mut()?;
        packet.skip = u32::try_from(r[7]).ok()?;
        packet.discard = u32::try_from(r[8]).ok()?;
    }
    cues::apply(data, &records[..count * 9], &mut index);
    Some(index)
}


pub fn parse(data: &[u8]) -> Option<Index> {
    let (records, count) = records(data)?;
    make_index(data, &records, count)
}

fn bytes(data: &[u8], offset: i64, length: i64) -> Option<&[u8]> {
    let start = usize::try_from(offset).ok()?;
    let length = usize::try_from(length).ok()?;
    data.get(start..start.checked_add(length)?)
}
fn text(data: &[u8], offset: i64, length: i64) -> Option<String> {
    let text = std::str::from_utf8(bytes(data, offset, length)?).ok()?;
    if text.contains('\0') { return None; }
    Some(text.to_owned())
}

/// Fully packetize and describe supported Matroska streams without probing.
/// Files with embedded fonts require `direct_with_fonts` so a caller cannot
/// accidentally discard attachments by using the legacy entry point.
pub fn direct(data: &[u8]) -> Option<Direct> {
    if !font_attachments(data)?.is_empty() { return None; }
    direct_inner(data)
}

/// Opt in to handling fonts: retain the mapped data and register these ranges
/// before rendering subtitles. Non-font attachments still fail closed.
pub fn direct_with_fonts(data: &[u8]) -> Option<(Direct, Vec<FontAttachment>)> {
    let fonts = font_attachments(data)?;
    Some((direct_inner(data)?, fonts))
}

fn direct_inner(data: &[u8]) -> Option<Direct> {
    let (records, count) = records(data)?;
    let mut meta = vec![0i64; 26120];
    if unsafe { redux_demux_mkv_direct(data.as_ptr(), data.len(), records.as_ptr(), count.checked_mul(9)?, meta.as_mut_ptr(), meta.len()) } != 1 { return None; }
    // Validate and preserve nested chapter records through chapter_details().
    chapter_details(data, meta[1])?;
    chapter_details_extended(data, meta[1])?;
    let stream_count = usize::try_from(meta[0]).ok()?;
    let chapter_count = usize::try_from(meta[3]).ok()?;
    if stream_count == 0 || stream_count > 1024 || chapter_count > 512 { return None; }
    let mut streams = Vec::with_capacity(stream_count);
    for r in meta[8..8 + stream_count * 24].chunks_exact(24) {
        let codec = match r[0] {
            1 => "ffv1", 2 => "subrip", 3 => match r[12] { 8 => "pcm_u8", 16 => "pcm_s16le", 24 => "pcm_s24le", 32 => "pcm_s32le", _ => return None },
            4 => "vp9", 5 => "opus", 6 => "ass", 7 => "h264", 8 => "aac", 9 => "hevc", 10 => "hdmv_pgs_subtitle", 11 => "dvd_subtitle", 12 => "vp8", 13 => "ac3", 14 => "eac3", 15 => "dts", 16 => "flac", 17 => "av1", 18 => "mpeg1video", 19 => "mpeg2video", _ => return None,
        };
        let channels = u32::try_from(r[11]).ok()?;
        let stream = Stream {
            kind: i32::try_from(r[1]).ok()?, codec: codec.into(),
            extradata: bytes(data, r[2], r[3])?.to_vec(),
            width: u32::try_from(r[4]).ok()?, height: u32::try_from(r[5]).ok()?,
            frame_rate: (u32::try_from(r[6]).ok()?, u32::try_from(r[7]).ok()?),
            aspect: (u32::try_from(r[8]).ok()?, u32::try_from(r[9]).ok()?),
            sample_rate: u32::try_from(r[10]).ok()?, channels,
            channel_mask: u64::try_from(r[22]).ok()?,
            bits: u32::try_from(r[12]).ok()?, initial_padding: u32::try_from(r[13]).ok()?,
            language: text(data, r[14], r[15])?, title: text(data, r[16], r[17])?,
            default: r[18] == 1, forced: r[19] == 1, id: i32::try_from(r[20]).ok()?,
            bit_rate: u64::try_from(r[21]).ok()?, block_align: 0, ..Stream::default()
        };
        if !matches!(stream.kind, 1..=3) || !(0..=1).contains(&r[18]) || !(0..=1).contains(&r[19]) { return None; }
        streams.push(stream);
    }
    let mut chapters = Vec::with_capacity(chapter_count);
    for r in meta[24584..24584 + chapter_count * 3].chunks_exact(3) {
        chapters.push((r[0], text(data, r[1], r[2])?));
    }
    Some(Direct { index: make_index(data, &records, count)?, streams, origin_us: meta[1], duration_us: meta[2], chapters })
}


/// A font payload range in the caller's immutable mapped Matroska file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontAttachment {
    pub name: String,
    pub mime: String,
    pub offset: usize,
    pub size: usize,
}

/// Enumerate all supported embedded fonts without copying their bytes.
/// The mapped data must remain alive while a consumer uses these ranges.
pub fn font_attachments(data: &[u8]) -> Option<Vec<FontAttachment>> {
    if u64::try_from(data.len()).ok()? > 1024 * 1024 * 1024 * 1024 { return None; }
    let mut raw = vec![0u64; 256 * 6];
    let count = unsafe { redux_demux_mkv_fonts(data.as_ptr(), data.len(), raw.as_mut_ptr(), raw.len()) };
    if count == u64::MAX || count > 256 { return None; }
    let mut fonts = Vec::with_capacity(count as usize);
    for r in raw[..count as usize * 6].chunks_exact(6) {
        let n = i64::try_from(r[0]).ok()?; let nl = i64::try_from(r[1]).ok()?;
        let m = i64::try_from(r[2]).ok()?; let ml = i64::try_from(r[3]).ok()?;
        let offset = usize::try_from(r[4]).ok()?; let size = usize::try_from(r[5]).ok()?;
        data.get(offset..offset.checked_add(size)?)?;
        fonts.push(FontAttachment { name: text(data,n,nl)?, mime: text(data,m,ml)?, offset, size });
    }
    Some(fonts)
}


/// A chapter atom, including its edition and nested depth.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChapterDetail {
    pub start_us: i64,
    pub title: String,
    pub edition: u32,
    pub depth: u32,
    pub default_edition: bool,
}

/// Read every chapter atom, including nested atoms omitted by libavformat's
/// flat chapter list. Times are relative to the supplied direct-open origin.
pub fn chapter_details(data: &[u8], origin_us: i64) -> Option<Vec<ChapterDetail>> {
    let mut raw = vec![0i64; 512 * 6];
    let count = unsafe { redux_demux_mkv_chapter_tree(data.as_ptr(), data.len(), origin_us, raw.as_mut_ptr(), raw.len()) };
    if count == u64::MAX || count > 512 { return None; }
    let mut result = Vec::with_capacity(count as usize);
    for r in raw[..count as usize * 6].chunks_exact(6) {
        if !(0..=1).contains(&r[5]) { return None; }
        result.push(ChapterDetail { start_us: r[0], title: text(data,r[1],r[2])?, edition: u32::try_from(r[3]).ok()?, depth: u32::try_from(r[4]).ok()?, default_edition: r[5] == 1 });
    }
    Some(result)
}

/// Additional timing and language information for each nested chapter atom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChapterExtended {
    pub chapter: ChapterDetail,
    /// Absolute chapter end relative to the direct-open origin, when supplied.
    pub end_us: Option<i64>,
    /// Language of the first display selected for the title, if present.
    pub language: String,
}

pub fn chapter_details_extended(data: &[u8], origin_us: i64) -> Option<Vec<ChapterExtended>> {
    let mut raw = vec![0i64; 512 * 9];
    let count = unsafe { redux_demux_mkv_chapter_tree_extended(data.as_ptr(), data.len(), origin_us, raw.as_mut_ptr(), raw.len()) };
    if count == u64::MAX || count > 512 { return None; }
    let mut result = Vec::with_capacity(count as usize);
    for r in raw[..count as usize * 9].chunks_exact(9) {
        if !(0..=1).contains(&r[5]) { return None; }
        result.push(ChapterExtended {
            chapter: ChapterDetail { start_us: r[0], title: text(data,r[1],r[2])?, edition: u32::try_from(r[3]).ok()?, depth: u32::try_from(r[4]).ok()?, default_edition: r[5] == 1 },
            end_us: (r[6] != i64::MIN).then_some(r[6]),
            language: text(data,r[7],r[8])?,
        });
    }
    Some(result)
}

#[cfg(test)]
#[path = "demux_mkv_roundtrip_tests.rs"]
mod roundtrip_tests;

#[cfg(test)]
#[path = "hevc_inband_tests.rs"]
mod hevc_inband_tests;
