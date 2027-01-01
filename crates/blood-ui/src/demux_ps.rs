use crate::splitter_api::{Index, LIMIT, UNKNOWN};
unsafe extern "C" {
    fn redux_demux_ps_segment_size(lengths: *const u64, len: usize) -> u64;
    fn redux_demux_ps_single(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u32;
    fn redux_demux_ps_layout(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u64;
    fn redux_demux_ps_compact_index(data: *const u8, len: usize, bytes: *mut u8, bytes_len: usize, records: *mut u64, records_len: usize, ids: *mut u64, ids_len: usize, layout: *const u64, layout_len: usize, source: *mut u64, source_len: usize, compact: u32) -> u64;
}
pub fn parse(data: &[u8]) -> Option<Index> { parse_mode(data, false, &mut [0u64;42]) }
fn parse_mode(data: &[u8], compact: bool, ids: &mut [u64;42]) -> Option<Index> {
    if data.len() < 16 || data.len() > 256 * 1024 * 1024 { return None; }
    let capacity = (data.len() / 16).min(LIMIT);
    let mut bytes = Vec::new();
    let mut layout = [0u64; 28];
    let bytes_len = usize::try_from(unsafe { redux_demux_ps_layout(data.as_ptr(), data.len(), layout.as_mut_ptr(), layout.len()) }).ok()?;
    if bytes_len == 0 { return None; }
    if bytes_len > 512 * 1024 * 1024 { return None; }
    bytes.try_reserve_exact(bytes_len).ok()?;
    bytes.resize(bytes_len, 0u8);
    let mut records = Vec::new();
    let records_len = capacity.checked_mul(7)?;
    records.try_reserve_exact(records_len).ok()?;
    records.resize(records_len, 0u64);
    let mut source = Vec::new();
    source.try_reserve_exact(capacity).ok()?;
    source.resize(capacity, u64::MAX);
    let count = usize::try_from(unsafe { redux_demux_ps_compact_index(data.as_ptr(), data.len(), bytes.as_mut_ptr(), bytes.len(), records.as_mut_ptr(), records.len(), ids.as_mut_ptr(), ids.len(), layout.as_ptr(), layout.len(), source.as_mut_ptr(), source.len(), compact as u32) }).ok()?;
    if count > 0 && count <= capacity {
        let mut index = Index::new("mpeg");
        for (i, r) in records[..count * 7].chunks_exact(7).enumerate() {
            let start = usize::try_from(r[0]).ok()?;
            let end = start.checked_add(usize::try_from(r[1]).ok()?)?;
            let payload = bytes.get(start..end)?;
            let stream = i32::try_from(r[6]).ok()?;
            let pts = if r[2] == u64::MAX { UNKNOWN } else { r[2] as i64 };
            let dts = if r[3] == u64::MAX { UNKNOWN } else { r[3] as i64 };
            let duration = i64::try_from(r[4]).ok()?;
            if source[i] != u64::MAX {
                let offset = usize::try_from(source[i]).ok()?;
                if data.get(offset..offset.checked_add(payload.len())?)? != payload { return None; }
                index.push(stream, offset, payload.len(), pts, dts, duration, r[5] != 0)?;
            } else {
                let mut copy = Vec::new();
                copy.try_reserve_exact(payload.len()).ok()?;
                copy.extend_from_slice(payload);
                index.owned(stream, copy, pts, dts, duration, r[5] != 0)?;
            }
        }
        return Some(index);
    }
    let mut rec = [0u64; 5];
    if unsafe { redux_demux_ps_single(data.as_ptr(), data.len(), rec.as_mut_ptr(), rec.len()) } != 1 { return None; }
    let offset = usize::try_from(rec[0]).ok()?;
    let size = usize::try_from(rec[1]).ok()?;
    if offset.checked_add(size)? > data.len() { return None; }
    let mut index = Index::new("mpeg");
    index.push(0, offset, size, rec[2] as i64, if rec[4] == 0 { rec[2] as i64 } else { UNKNOWN }, i64::try_from(rec[3]).ok()?, true)?;
    Some(index)
}




unsafe extern "C" {
    fn redux_demux_ps_direct_packet_id(data: *const u8, len: usize, stream: u32, pts: u64, id: u64, state: *mut u64, state_len: usize) -> u32;
    fn redux_demux_ps_direct_container(data: *const u8, len: usize) -> u32;
}
/// Open only a complete, supported MPEG program stream, without libavformat.
pub fn direct(data: &[u8]) -> Option<crate::splitter_api::Direct> {
    if unsafe { redux_demux_ps_direct_container(data.as_ptr(), data.len()) } != 1 { return None; }
    let mut ids = [0u64; 42];
    let index = parse_mode(data, true, &mut ids)?;
    describe_index(data, index, ids)
}

fn describe_index(data: &[u8], index: Index, ids: [u64; 42]) -> Option<crate::splitter_api::Direct> {
    use crate::splitter_api::{Direct, Stream};
    let mut state = [0u64; 673];
    state[672] = u64::MAX;
    for p in &index.packets {
        let bytes = match &p.payload {
            Some(bytes) if bytes.len() == p.size => bytes.as_ref(),
            Some(_) => return None,
            None => data.get(p.offset..p.offset.checked_add(p.size)?)?,
        };
        let pts = if p.pts == UNKNOWN { u64::MAX } else { p.pts as u64 };
        let stream = usize::try_from(p.stream).ok()?;
        let id = *ids.get(stream)?;
        let ok = unsafe { redux_demux_ps_direct_packet_id(bytes.as_ptr(), bytes.len(), u32::try_from(stream).ok()?, pts, id, state.as_mut_ptr(), state.len()) };
        if ok != 1 { return None; }
    }
    if state[0] == 0 || state[672] == u64::MAX { return None; }
    let mut streams = Vec::new();
    for at in (0usize..42).map(|n| n * 16) {
        let m = &state[at..at + 16];
        let (kind, codec) = match m[0] { 0 => break, 1 => (1, "mpeg1video"), 2 => (1, "mpeg2video"), 3 => (2, "mp2"), 4 => (2, "ac3"), 5 => (3, "dvd_subtitle"), 6 => (2, "pcm_dvd"), 7 => (2, "dts"), _ => return None };
        streams.push(Stream {
            kind, codec: codec.to_owned(),
            width: u32::try_from(m[1]).ok()?, height: u32::try_from(m[2]).ok()?,
            frame_rate: (u32::try_from(m[3]).ok()?, u32::try_from(m[4]).ok()?),
            aspect: (u32::try_from(m[5]).ok()?, u32::try_from(m[6]).ok()?),
            id: i32::try_from(if ids[at / 16] != 0 { ids[at / 16] } else { m[7] }).ok()?, sample_rate: u32::try_from(m[8]).ok()?,
            channels: u32::try_from(m[9]).ok()?, channel_mask: m[10], bit_rate: m[11],
            ..Stream::default()
        });
    }
    if streams.is_empty() { return None; }
    Some(Direct { index, streams, origin_us: state[672] as i64, duration_us: UNKNOWN, chapters: Vec::new() })
}

pub(super) fn segmented_size(lengths: &[u64]) -> Option<usize> {
    let bytes = unsafe { redux_demux_ps_segment_size(lengths.as_ptr(), lengths.len()) };
    usize::try_from(bytes).ok().filter(|&size| size != 0)
}

unsafe extern "C" {
    fn redux_demux_ps_unit_size(header: *const u8, len: usize, remaining: u64) -> u64;
    fn redux_demux_ps_single_unit(data: *const u8, len: usize, out: *mut u64, out_len: usize, state: *mut u64, state_len: usize, last: u32) -> u32;
    fn redux_demux_ps_scatter_layout_init(state: *mut u64, len: usize) -> u32;
    fn redux_demux_ps_scatter_layout_step(data: *const u8, len: usize, state: *mut u64, state_len: usize) -> u32;
    fn redux_demux_ps_scatter_layout_finish(state: *mut u64, len: usize, out: *mut u64, out_len: usize) -> u64;
    fn redux_demux_ps_scatter_init(state: *mut u64, len: usize) -> u32;
    fn redux_demux_ps_scatter_step(data: *const u8, len: usize, bytes: *mut u8, bytes_len: usize, records: *mut u64, records_len: usize, ids: *mut u64, ids_len: usize, layout: *const u64, layout_len: usize, state: *mut u64, state_len: usize, last: u32) -> u64;
}

// Reads only within each borrowed mapping. Unit boundaries can fall anywhere,
// including in a PES length field or elementary payload.
#[derive(Clone)]
struct SegmentCursor<'a> { parts: &'a [&'a [u8]], part: usize, offset: usize, remaining: usize }
impl SegmentCursor<'_> {
    fn read(&mut self, mut output: &mut [u8]) -> Option<()> {
        if output.len() > self.remaining { return None; }
        while !output.is_empty() {
            let segment = self.parts.get(self.part)?;
            let available = segment.len().checked_sub(self.offset)?;
            if available == 0 { self.part += 1; self.offset = 0; continue; }
            let count = available.min(output.len());
            output[..count].copy_from_slice(&segment[self.offset..self.offset + count]);
            self.offset += count;
            self.remaining -= count;
            output = &mut output[count..];
        }
        Some(())
    }
    fn unit(&mut self, buffer: &mut Vec<u8>) -> Option<()> {
        let mut header = [0u8; 14];
        let header_len = self.remaining.min(header.len());
        let mut probe = self.clone();
        probe.read(&mut header[..header_len])?;
        let size = usize::try_from(unsafe { redux_demux_ps_unit_size(header.as_ptr(), header_len, self.remaining as u64) }).ok()?;
        if size == 0 || size > 65_541 { return None; }
        buffer.resize(size, 0);
        self.read(buffer)?;
        Some(())
    }
}

fn single_picture_segments(mut scan: SegmentCursor<'_>, unit: &mut Vec<u8>) -> Option<crate::splitter_api::Direct> {
    let mut state = [0u64; 2];
    let mut info = [0u64; 5];
    let mut packet = Vec::new();
    while scan.remaining != 0 {
        scan.unit(unit)?;
        let result = unsafe { redux_demux_ps_single_unit(unit.as_ptr(), unit.len(), info.as_mut_ptr(), info.len(), state.as_mut_ptr(), state.len(), (scan.remaining == 0) as u32) };
        if result == 0 { return None; }
        if result == 2 {
            let offset = usize::try_from(info[0]).ok()?;
            let size = usize::try_from(info[1]).ok()?;
            let data = unit.get(offset..offset.checked_add(size)?)?;
            packet.try_reserve_exact(size).ok()?;
            packet.extend_from_slice(data);
        }
    }
    let mut index = Index::new("mpeg");
    index.owned(0, packet, info[2] as i64, if info[4] == 0 { info[2] as i64 } else { UNKNOWN }, i64::try_from(info[3]).ok()?, true)?;
    let mut ids = [0u64; 42];
    ids[0] = 480;
    describe_index(&[], index, ids)
}

/// Open logical VOB ranges without forming a joined input. Each output packet
/// owns its decoder bytes; no slice crosses a mapping boundary.
pub fn direct_segments(parts: &[&[u8]]) -> Option<crate::splitter_api::Direct> {
    if parts.len() > 1024 { return None; }
    let mut lengths = Vec::new();
    lengths.try_reserve_exact(parts.len()).ok()?;
    for p in parts { lengths.push(u64::try_from(p.len()).ok()?); }
    let total = segmented_size(&lengths)?;
    let cursor = SegmentCursor { parts, part: 0, offset: 0, remaining: total };
    let mut unit = Vec::new();
    unit.try_reserve_exact(65_541).ok()?;
    let mut layout_state = [0u64; 59];
    if unsafe { redux_demux_ps_scatter_layout_init(layout_state.as_mut_ptr(), layout_state.len()) } != 1 { return None; }
    let mut scan = cursor.clone();
    while scan.remaining != 0 {
        scan.unit(&mut unit)?;
        if unsafe { redux_demux_ps_scatter_layout_step(unit.as_ptr(), unit.len(), layout_state.as_mut_ptr(), layout_state.len()) } != 1 { return None; }
    }
    let mut layout = [0u64; 28];
    let bytes_len = usize::try_from(unsafe { redux_demux_ps_scatter_layout_finish(layout_state.as_mut_ptr(), layout_state.len(), layout.as_mut_ptr(), layout.len()) }).ok()?;
    if bytes_len == 0 || bytes_len > 512 * 1024 * 1024 { return None; }
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(bytes_len).ok()?;
    bytes.resize(bytes_len, 0u8);
    let capacity = (total / 16).min(LIMIT);
    let records_len = capacity.checked_mul(7)?;
    let mut records = Vec::new();
    records.try_reserve_exact(records_len).ok()?;
    records.resize(records_len, 0u64);
    let mut ids = [0u64; 42];
    let mut state = [0u64; 521];
    if unsafe { redux_demux_ps_scatter_init(state.as_mut_ptr(), state.len()) } != 1 { return None; }
    let mut scan = cursor.clone();
    let mut count = 0;
    while scan.remaining != 0 {
        scan.unit(&mut unit)?;
        let last = scan.remaining == 0;
        let result = unsafe { redux_demux_ps_scatter_step(unit.as_ptr(), unit.len(), bytes.as_mut_ptr(), bytes.len(), records.as_mut_ptr(), records.len(), ids.as_mut_ptr(), ids.len(), layout.as_ptr(), layout.len(), state.as_mut_ptr(), state.len(), last as u32) };
        if result == 0 { return single_picture_segments(cursor, &mut unit); }
        if last { count = usize::try_from(result - 1).ok()?; }
    }
    if count == 0 || count > capacity { return None; }
    let mut index = Index::new("mpeg");
    for r in records[..count.checked_mul(7)?].chunks_exact(7) {
        let start = usize::try_from(r[0]).ok()?;
        let end = start.checked_add(usize::try_from(r[1]).ok()?)?;
        let payload = bytes.get(start..end)?;
        let mut copy = Vec::new();
        copy.try_reserve_exact(payload.len()).ok()?;
        copy.extend_from_slice(payload);
        index.owned(i32::try_from(r[6]).ok()?, copy, if r[2] == u64::MAX { UNKNOWN } else { r[2] as i64 }, if r[3] == u64::MAX { UNKNOWN } else { r[3] as i64 }, i64::try_from(r[4]).ok()?, r[5] != 0)?;
    }
    describe_index(&[], index, ids)
}

#[cfg(test)]
mod direct_tests {
    use super::*;
    #[test]
    fn segmented_index_owns_its_packet_data() {
        let b: Vec<u8> = vec![0,0,1,186,68,0,4,0,4,1,134,102,207,248, 0,0,1,224,0,28,128,128,5,33,0,3,95,145, 0,0,1,179,2,0,32,19, 0,0,1,0,0,8, 0,0,1,1,55,66];
        let opened = super::direct_segments(&[&b[..5], &b[5..23], &b[23..]]).unwrap();
        assert!(opened.index.packets.iter().all(|p|p.payload.is_some()));
        drop(b);
        assert_eq!(opened.index.packets[0].payload.as_deref().unwrap().len(),20);
        assert!(super::direct_segments(&[]).is_none());
        assert!(super::direct_segments(&[&[]]).is_none());
    }
    #[test]
    fn dvd_lpcm_preserves_format_header_and_metadata() {
        let b: Vec<u8> = vec![0,0,1,186,68,0,4,0,4,1,134,102,207,248,
            0,0,1,189,0,23,128,128,5,33,0,3,95,145,160,1,0,4,
            12,1,128,0,0,0,0,0,0,0,0];
        let d = direct(&b).expect("complete DVD LPCM PES");
        assert_eq!((d.streams[0].kind,d.streams[0].codec.as_str(),d.streams[0].id),(2,"pcm_dvd",160));
        assert_eq!((d.streams[0].sample_rate,d.streams[0].channels,d.streams[0].bit_rate),(48000,2,1536000));
        assert_eq!((d.index.packets[0].pts,d.index.packets[0].duration),(500000,42));
        let packet = &d.index.packets[0];
        assert!(packet.payload.is_none());
        assert_eq!(&b[packet.offset..packet.offset + packet.size], &[12,1,128,0,0,0,0,0,0,0,0]);
        assert!(direct(&b[..b.len()-1]).is_none());
    }
    #[test]
    fn segmented_single_picture_fallback_ignores_large_padding_without_joining() {
        let mut b = vec![0,0,1,186,68,0,4,0,4,1,134,102,207,248, 0,0,1,224,0,28,128,128,5,33,0,3,95,145, 0,0,1,179,2,0,32,19, 0,0,1,0,0,8, 0,0,1,1,55,66];
        b.extend_from_slice(&[0,0,1,190,255,255]);
        b.resize(b.len() + 65_535, 255);
        let original = direct(&b).unwrap();
        let split = direct_segments(&[&b[..2],&b[2..49],&b[49..]]).unwrap();
        assert_eq!(original.streams, split.streams);
        assert_eq!(split.index.packets.len(),1);
        let a = &original.index.packets[0];
        let payload = a.payload.as_deref().unwrap_or(&b[a.offset..a.offset+a.size]);
        assert_eq!(split.index.packets[0].payload.as_deref(), Some(payload));
        assert!(direct_segments(&[&b[..2],&b[2..b.len()-1]]).is_none());
    }
    #[test]
    fn segmented_multistream_packets_match_contiguous_index() {
        let mut b = vec![0,0,1,186,68,0,4,0,4,1,134,102,207,248];
        for id in 32..36u8 {
            b.extend_from_slice(&[0,0,1,189,0,17,128,128,5,33,0,3,95,145,id,0,8,0,4,0,0,0,255]);
        }
        // More than one unit: this must use the scatter reader, not the
        // bounded single-picture fallback.
        b.extend_from_slice(&[0,0,1,190,255,255]);
        b.resize(b.len() + 65_535, 255);
        let reference = direct(&b).unwrap();
        let split = direct_segments(&[&b[..3], &b[3..18], &b[18..29], &b[29..65_562], &b[65_562..]]).unwrap();
        assert_eq!(reference.streams, split.streams);
        assert_eq!(reference.index.packets.len(), 4);
        for (a, r) in split.index.packets.iter().zip(&reference.index.packets) {
            let source = r.payload.as_deref().unwrap_or(&b[r.offset..r.offset + r.size]);
            assert_eq!(a.payload.as_deref(), Some(source));
            assert_eq!((a.stream,a.pts,a.dts,a.duration,a.key),(r.stream,r.pts,r.dts,r.duration,r.key));
        }
        assert!(direct_segments(&[&b[..3], &b[3..b.len()-1]]).is_none());
    }
    fn lpcm_pes(id: u8, format: u8, samples: &[u8], timed: bool) -> Vec<u8> {
        let mut body = if timed { vec![128,128,5,33,0,3,95,145] } else { vec![128,0,0] };
        body.extend_from_slice(&[id,1,0,4,12,format,128]);
        body.extend_from_slice(samples);
        let mut out=vec![0,0,1,189,(body.len() >> 8) as u8,body.len() as u8];
        out.extend_from_slice(&body);
        out
    }
    #[test]
    fn one_sample_mono_is_preserved_and_clocked() {
        let mut b=vec![0,0,1,186,68,0,4,0,4,1,134,102,207,248];
        b.extend(lpcm_pes(160,0,&[0x12,0x34],true));
        b.extend(lpcm_pes(160,0,&[1,2,3,4,5,6],false));
        let d=direct(&b).unwrap();
        let split=direct_segments(&[&b[..3],&b[3..29],&b[29..]]).unwrap();
        assert_eq!((d.streams[0].codec.as_str(),d.streams[0].channels,d.streams[0].channel_mask),("pcm_dvd",1,4));
        assert_eq!(d.index.packets.len(),2);
        assert_eq!((d.index.packets[0].pts,d.index.packets[0].duration),(500000,21));
        assert_eq!((d.index.packets[1].pts,d.index.packets[1].duration),(500022,63));
        for (a,c) in d.index.packets.iter().zip(&split.index.packets) {
            let payload=a.payload.as_deref().unwrap_or(&b[a.offset..a.offset+a.size]);
            assert_eq!(Some(payload),c.payload.as_deref());
            assert_eq!((a.pts,a.duration),(c.pts,c.duration));
        }
        assert!(direct(&b[..b.len()-1]).is_none());
    }
    #[test]
    fn packed_lpcm_half_group_requires_a_completing_packet() {
        let mut b=vec![0,0,1,186,68,0,4,0,4,1,134,102,207,248];
        b.extend(lpcm_pes(160,65,&[1;15],true));
        assert!(direct(&b).is_none());
        assert!(direct_segments(&[&b[..8],&b[8..]]).is_none());
        b.extend(lpcm_pes(160,65,&[2;5],false));
        let d=direct(&b).unwrap();
        let split=direct_segments(&[&b[..1],&b[1..27],&b[27..41],&b[41..]]).unwrap();
        assert_eq!(d.index.packets.len(),2);
        assert_eq!((d.index.packets[0].duration,d.index.packets[1].duration),(42,42));
        assert_eq!((d.streams[0].channels,d.streams[0].channel_mask,d.streams[0].bit_rate),(2,3,1_920_000));
        for (a,c) in d.index.packets.iter().zip(&split.index.packets) {
            let payload=a.payload.as_deref().unwrap_or(&b[a.offset..a.offset+a.size]);
            assert_eq!(Some(payload),c.payload.as_deref());
            assert_eq!((a.pts,a.duration),(c.pts,c.duration));
        }
    }
    #[test]
    fn incomplete_packed_lpcm_on_third_track_fails_until_completed() {
        let mut b=vec![0,0,1,186,68,0,4,0,4,1,134,102,207,248];
        b.extend(lpcm_pes(160,0,&[0;4],true));
        b.extend(lpcm_pes(161,1,&[0;8],true));
        b.extend(lpcm_pes(162,65,&[1;15],true));
        assert!(direct(&b).is_none());
        assert!(direct_segments(&[&b[..11],&b[11..]]).is_none());
        b.extend(lpcm_pes(162,65,&[2;5],false));
        let d=direct_segments(&[&b[..4],&b[4..57],&b[57..]]).unwrap();
        assert_eq!(d.streams.iter().map(|x|x.id).collect::<Vec<_>>(),vec![160,161,162]);
        assert_eq!(d.index.packets.len(),4);
        assert_eq!(d.index.packets[3].duration,42);
    }
    #[test]
    fn lpcm_that_resembles_subpicture_uses_private_stream_id() {
        let b: Vec<u8> = vec![0,0,1,186,68,0,4,0,4,1,134,102,207,248,
            0,0,1,189,0,31,128,128,5,33,0,3,95,145,160,1,0,4,
            0,19,0,4,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0];
        let d = direct(&b).expect("LPCM header resembling a subpicture");
        assert_eq!((d.streams[0].codec.as_str(),d.streams[0].id,d.streams[0].sample_rate,d.streams[0].channels), ("pcm_dvd",160,96000,4));
        let split = direct_segments(&[&b[..7], &b[7..32], &b[32..]]).unwrap();
        assert_eq!(d.streams, split.streams);
        assert_eq!(split.index.packets[0].payload.as_deref(), Some(&b[32..]));
    }
    #[test]
    fn fragmented_dvd_subpicture_is_reassembled() {
        let b: Vec<u8> = vec![0,0,1,186,68,0,4,0,4,1,134,102,207,248,0,0,1,189,0,13,128,128,5,33,0,3,95,145,32,0,8,0,4,0,0,1,189,0,8,128,0,0,32,0,0,0,255];
        let d = direct(&b).expect("complete fragmented subpicture");
        assert_eq!((d.streams[0].kind,d.streams[0].codec.as_str(),d.streams[0].id),(3,"dvd_subtitle",32));
        assert_eq!((d.index.packets[0].pts,d.index.packets[0].duration),(500000,0));
        assert_eq!(d.index.packets[0].payload.as_deref(),Some(&[0,8,0,4,0,0,0,255][..]));
        assert!(direct(&b[..b.len()-1]).is_none());
    }
    #[test]
    fn opens_single_mpeg1_picture_and_rejects_nav_or_truncation() {
        let b: Vec<u8> = vec![0,0,1,186,68,0,4,0,4,1,134,102,207,248, 0,0,1,224,0,28,128,128,5,33,0,3,95,145, 0,0,1,179,2,0,32,19, 0,0,1,0,0,8, 0,0,1,1,55,66];
        let d = direct(&b).expect("complete supported program stream");
        assert_eq!(d.origin_us,500000);
        assert_eq!(d.streams.len(),1);
        assert_eq!((d.streams[0].codec.as_str(), d.streams[0].width,d.streams[0].height), ("mpeg1video",32,32));
        assert!(direct(&b[..b.len()-1]).is_none());
        let mut nav = b.clone();
        nav.extend_from_slice(&[0,0,1,191,0,1,0]);
        assert!(direct(&nav).is_none());
    }
}
