//! Raw-video elementary stream packetization, implemented in Blood.
use crate::splitter_api::{Direct, Index, Stream, LIMIT, UNKNOWN};
unsafe extern "C" {
    fn redux_demux_rawvideo_obu(data:*const u8, len:usize, out:*mut u64, out_len:usize, meta:*mut u64, meta_len:usize)->u64;
    fn redux_demux_rawvideo_mpeg_metadata(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u32;
    fn redux_demux_rawvideo_annex_metadata(data: *const u8, len: usize, hevc: u32, out: *mut u64, out_len: usize) -> u32;
    fn redux_demux_rawvideo_ivf_metadata(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u32;
    fn redux_demux_rawvideo_mjpeg(data: *const u8, len: usize, out: *mut u64, out_len: usize, meta: *mut u64, meta_len: usize) -> u64;
    fn redux_demux_rawvideo_hevc(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u64;
    fn redux_demux_rawvideo_avc(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u64;
    fn redux_demux_rawvideo_mpeg(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u64;
    fn redux_demux_rawvideo_ivf(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u64;
}
pub fn parse(data: &[u8]) -> Option<Index> {
    if data.len() > 256 * 1024 * 1024 { return None; }
    if data.starts_with(&[0x12, 0x00]) { return read_obu(data).map(|(index,_)|index); }
    if data.len() < 32 { return None; }
    if data.starts_with(&[0, 0, 1, 0xb3]) { return parse_mpeg(data); }
    if data.starts_with(&[0, 0, 1]) || data.starts_with(&[0, 0, 0, 1]) { return parse_annexb(data, false).or_else(|| parse_annexb(data, true)); }
    let capacity = ((data.len() - 32) / 15).min(LIMIT);
    let mut records = vec![0u64; capacity.checked_mul(5)?];
    let count = unsafe { redux_demux_rawvideo_ivf(data.as_ptr(), data.len(), records.as_mut_ptr(), records.len()) };
    let count = usize::try_from(count).ok()?;
    if count == 0 || count > capacity { return None; }
    let mut index = Index::new("ivf");
    for record in records.chunks_exact(5).take(count) {
        let offset = usize::try_from(record[0]).ok()?;
        let size = usize::try_from(record[1]).ok()?;
        if offset.checked_add(size)? > data.len() || record[4] > 1 { return None; }
        let pts = i64::try_from(record[2]).ok()?;
        let duration = i64::try_from(record[3]).ok()?;
        index.push(0, offset, size, pts, pts, duration, record[4] == 1)?;
    }
    Some(index)
}

fn read_obu(data: &[u8]) -> Option<(Index, [u64; 4])> {
    let capacity = (data.len() / 4).min(LIMIT);
    let mut rows = vec![0u64; capacity.checked_mul(5)?];
    let mut meta = [0u64; 4];
    let count = usize::try_from(unsafe {
        redux_demux_rawvideo_obu(data.as_ptr(), data.len(), rows.as_mut_ptr(), rows.len(), meta.as_mut_ptr(), meta.len())
    }).ok()?;
    if count == 0 || count > capacity { return None; }
    let mut index = Index::new("obu");
    for row in rows.chunks_exact(5).take(count) {
        let offset = usize::try_from(row[0]).ok()?;
        let size = usize::try_from(row[1]).ok()?;
        if offset.checked_add(size)? > data.len() || row[4] > 1 { return None; }
        let pts = i64::try_from(row[2]).ok()?;
        index.push(0, offset, size, pts, pts, i64::try_from(row[3]).ok()?, row[4] == 1)?;
    }
    Some((index, meta))
}

fn direct_obu(data: &[u8]) -> Option<Direct> {
    let (index, meta) = read_obu(data)?;
    let start = usize::try_from(meta[2]).ok()?;
    let end = start.checked_add(usize::try_from(meta[3]).ok()?)?;
    let stream = Stream {
        kind: 1, codec: "av1".into(), extradata: data.get(start..end)?.to_vec(),
        width: u32::try_from(meta[0]).ok()?, height: u32::try_from(meta[1]).ok()?,
        frame_rate: (25, 1), time_base: (1, 1_200_000), ..Stream::default()
    };
    Some(Direct::new(index, vec![stream]))
}

fn mpeg_metadata(data: &[u8]) -> Option<[u64; 9]> {
    let mut meta = [0u64; 9];
    if unsafe { redux_demux_rawvideo_mpeg_metadata(data.as_ptr(), data.len(), meta.as_mut_ptr(), meta.len()) } != 1 { return None; }
    Some(meta)
}

fn parse_mpeg(data: &[u8]) -> Option<Index> {
    let meta = mpeg_metadata(data)?;
    let index = packetize_mpeg(data)?;
    if index.packets.len() != usize::try_from(meta[8]).ok()? { return None; }
    Some(index)
}

fn packetize_mpeg(data: &[u8]) -> Option<Index> {
    let capacity = (data.len() / 6).min(LIMIT);
    let mut records = vec![0u64; capacity.checked_mul(6)?];
    let count = usize::try_from(unsafe { redux_demux_rawvideo_mpeg(data.as_ptr(), data.len(), records.as_mut_ptr(), records.len()) }).ok()?;
    if count == 0 || count > capacity { return None; }
    let mut index = Index::new("mpegvideo");
    for r in records.chunks_exact(6).take(count) {
        let offset = usize::try_from(r[0]).ok()?;
        let size = usize::try_from(r[1]).ok()?;
        if offset.checked_add(size)? > data.len() || r[5] > 1 { return None; }
        let pts = if r[2] == u64::MAX { crate::splitter_api::UNKNOWN } else { i64::try_from(r[2]).ok()? };
        index.push(0, offset, size, pts, i64::try_from(r[3]).ok()?, i64::try_from(r[4]).ok()?, r[5] == 1)?;
    }
    Some(index)
}

fn parse_annexb(data: &[u8], hevc: bool) -> Option<Index> {
    let mut meta = [0u64; 12];
    if unsafe { redux_demux_rawvideo_annex_metadata(data.as_ptr(), data.len(), u32::from(hevc), meta.as_mut_ptr(), meta.len()) } != 1 { return None; }
    packetize_annexb(data, hevc)
}

fn packetize_annexb(data: &[u8], hevc: bool) -> Option<Index> {
    let capacity = (data.len() / 5).min(LIMIT);
    let mut records = vec![0u64; capacity.checked_mul(4)?];
    let count = usize::try_from(unsafe { if hevc { redux_demux_rawvideo_hevc(data.as_ptr(), data.len(), records.as_mut_ptr(), records.len()) } else { redux_demux_rawvideo_avc(data.as_ptr(), data.len(), records.as_mut_ptr(), records.len()) } }).ok()?;
    if count == 0 || count > capacity { return None; }
    let mut index = Index::new(if hevc { "hevc" } else { "h264" });
    for r in records.chunks_exact(4).take(count) {
        let offset = usize::try_from(r[0]).ok()?;
        let size = usize::try_from(r[1]).ok()?;
        if offset.checked_add(size)? > data.len() || r[3] > 1 { return None; }
        index.push(0, offset, size, crate::splitter_api::UNKNOWN, crate::splitter_api::UNKNOWN, i64::try_from(r[2]).ok()?, r[3] == 1)?;
    }
    Some(index)
}

fn direct_mpeg(data: &[u8]) -> Option<Direct> {
    let meta = mpeg_metadata(data)?;
    let index = packetize_mpeg(data)?;
    if index.packets.len() != usize::try_from(meta[8]).ok()? { return None; }
    let codec = match meta[0] { 1 => "mpeg1video", 2 => "mpeg2video", _ => return None };
    let extra_len = usize::try_from(meta[7]).ok()?;
    let stream = Stream {
        kind: 1, codec: codec.into(), extradata: data.get(..extra_len)?.to_vec(),
        width: u32::try_from(meta[1]).ok()?, height: u32::try_from(meta[2]).ok()?,
        frame_rate: (u32::try_from(meta[3]).ok()?, u32::try_from(meta[4]).ok()?),
        aspect: (u32::try_from(meta[5]).ok()?, u32::try_from(meta[6]).ok()?),
        time_base: (1, 1_200_000), ..Stream::default()
    };
    Some(Direct::new(index, vec![stream]))
}

fn direct_annexb(data: &[u8], hevc: bool) -> Option<Direct> {
    let mut meta = [0u64; 12];
    if unsafe { redux_demux_rawvideo_annex_metadata(data.as_ptr(), data.len(), u32::from(hevc), meta.as_mut_ptr(), meta.len()) } != 1 { return None; }
    let mut extradata = Vec::new();
    for part in meta[6..].chunks_exact(2) {
        let offset = usize::try_from(part[0]).ok()?;
        let size = usize::try_from(part[1]).ok()?;
        let end = offset.checked_add(size)?;
        extradata.extend_from_slice(data.get(offset..end)?);
    }
    let stream = Stream {
        kind: 1, codec: if hevc { "hevc" } else { "h264" }.into(), extradata,
        width: u32::try_from(meta[0]).ok()?, height: u32::try_from(meta[1]).ok()?,
        frame_rate: (u32::try_from(meta[2]).ok()?, u32::try_from(meta[3]).ok()?),
        aspect: (u32::try_from(meta[4]).ok()?, u32::try_from(meta[5]).ok()?),
        time_base: (1, 1_200_000), ..Stream::default()
    };
    Some(Direct::new(packetize_annexb(data, hevc)?, vec![stream]))
}

/// Open supported IVF, AV1 OBU, MJPEG, MPEG-1/2, AVC and HEVC without libavformat.
pub fn direct(data: &[u8]) -> Option<Direct> {
    if data.len() < 16 || data.len() > 256 * 1024 * 1024 { return None; }
    if data.starts_with(&[0x12, 0x00]) { return direct_obu(data); }
    if data.starts_with(&[0, 0, 1, 0xb3]) { return direct_mpeg(data); }
    if data.starts_with(&[0, 0, 1]) || data.starts_with(&[0, 0, 0, 1]) {
        return direct_annexb(data, false).or_else(|| direct_annexb(data, true));
    }
    if data.starts_with(b"DKIF") {
        let mut m = [0u64; 10];
        if unsafe { redux_demux_rawvideo_ivf_metadata(data.as_ptr(), data.len(), m.as_mut_ptr(), m.len()) } != 1 { return None; }
        let codec = match m[0] { 1 => "vp8", 2 => "vp9", 3 => "av1", _ => return None };
        let extra_start = usize::try_from(m[6]).ok()?;
        let extra_end = extra_start.checked_add(usize::try_from(m[7]).ok()?)?;
        let extradata = data.get(extra_start..extra_end)?.to_vec();
        let rate = u32::try_from(m[3]).ok()?;
        let scale = u32::try_from(m[4]).ok()?;
        let stream = Stream {
            kind: 1, codec: codec.into(), extradata,
            width: u32::try_from(m[1]).ok()?, height: u32::try_from(m[2]).ok()?,
            frame_rate: (rate, scale), time_base: (scale, rate),
            codec_tag: u32::try_from(m[5]).ok()?, ..Stream::default()
        };
        let index = parse(data)?;
        return Some(Direct { index, streams: vec![stream], origin_us: i64::try_from(m[8]).ok()?, duration_us: if m[9] == u64::MAX { UNKNOWN } else { i64::try_from(m[9]).ok()? }, chapters: Vec::new() });
    }
    if data.starts_with(&[0xff, 0xd8]) {
        let cap = (data.len() / 16).min(LIMIT);
        let mut records = vec![0u64; cap.checked_mul(4)?];
        let mut meta = [0u64; 2];
        let count = usize::try_from(unsafe { redux_demux_rawvideo_mjpeg(data.as_ptr(), data.len(), records.as_mut_ptr(), records.len(), meta.as_mut_ptr(), meta.len()) }).ok()?;
        if count == 0 || count > cap { return None; }
        let mut index = Index::new("mjpeg");
        for r in records.chunks_exact(4).take(count) {
            let offset = usize::try_from(r[0]).ok()?;
            let size = usize::try_from(r[1]).ok()?;
            if offset.checked_add(size)? > data.len() { return None; }
            let ts = i64::try_from(r[2]).ok()?;
            index.push(0, offset, size, ts, ts, i64::try_from(r[3]).ok()?, true)?;
        }
        let stream = Stream { kind: 1, codec: "mjpeg".into(), width: u32::try_from(meta[0]).ok()?, height: u32::try_from(meta[1]).ok()?, frame_rate: (25, 1), time_base: (1, 1_200_000), ..Stream::default() };
        return Some(Direct::new(index, vec![stream]));
    }
    None
}
#[cfg(test)]
mod direct_tests {
    use super::direct;
    #[test]
    fn mpeg1_header_and_missing_slice() {
        // Marker-level syntax. Real decoder inputs are exercised separately.
        let b = [0,0,1,179,6,0,64,19,255,255,224,24,0,0,1,184,0,8,0,64,0,0,1,0,0,15,255,248,0,0,1,1,8,170];
        let d = direct(&b).expect("complete MPEG-1 headers");
        assert_eq!((d.streams[0].codec.as_str(),d.streams[0].width,d.streams[0].height,d.streams[0].frame_rate), ("mpeg1video",96,64,(25,1)));
        assert_eq!((d.index.packets.len(),d.index.packets[0].pts,d.index.packets[0].duration,d.index.packets[0].key),(1,0,40000,true));
        assert!(direct(&b[..28]).is_none());
    }
    #[test]
    fn annexb_rejects_incomplete_parameter_sets() {
        let avc = [0,0,0,1,0x67,0x4d,0x40,0x0a];
        let hevc = [0,0,0,1,0x40,0x01,0x0c,0x01];
        for bytes in [&avc[..], &hevc[..]] {
            assert!(direct(bytes).is_none());
            assert!(super::parse(bytes).is_none());
        }
    }
    #[test]
    fn ivf_rejects_wrong_dimensions_and_time_base() {
        // Minimal marker-level VP8 keyframe for exercising direct metadata.
        let mut b = vec![68,75,73,70,0,0,32,0,86,80,56,48,16,0,16,0,5,0,0,0,1,0,0,0,1,0,0,0,0,0,0,0,10,0,0,0,0,0,0,0,0,0,0,0,0,0,0,157,1,42,16,0,16,0];
        let d = direct(&b).expect("matching IVF dimensions");
        assert_eq!((&*d.streams[0].codec,d.streams[0].width,d.streams[0].height,d.streams[0].frame_rate), ("vp8",16,16,(5,1)));
        assert_eq!(d.index.packets[0].offset,44);
        b[12] = 17;
        assert!(direct(&b).is_none());
        b[12] = 16;
        b[16] = 0;
        assert!(direct(&b).is_none());
    }
    #[test]
    fn mjpeg_marker_framing_rejects_truncation() {
        // Marker-level image; decoder validity is tested separately with real fixtures.
        let b = [255,216,255,192,0,11,8,0,16,0,24,1,1,17,0,255,218,0,8,1,1,0,0,63,0,42,255,0,11,255,217];
        let d = direct(&b).expect("complete marker framing");
        assert_eq!((d.streams[0].width,d.streams[0].height,d.index.packets.len()),(24,16,1));
        assert!(direct(&b[..b.len()-1]).is_none());
    }
}
