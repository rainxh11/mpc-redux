//! Bounded transport stream splitter. Blood performs parsing and packetization.
use crate::splitter_api::{Direct, Index, Stream, LIMIT, UNKNOWN};

unsafe extern "C" {
    fn redux_demux_ts_index(data:*const u8, len:usize, bytes:*mut u8, bytes_len:usize,
        records:*mut u64, records_len:usize) -> u64;
    fn redux_demux_ts_direct(data:*const u8, len:usize, bytes:*const u8, bytes_len:usize,
        records:*const u64, records_len:usize, out:*mut u64, out_len:usize,
        extra:*mut u8, extra_len:usize) -> u32;
    fn redux_demux_ts_catalog(data:*const u8, len:usize, out:*mut u64, out_len:usize) -> u32;
    fn redux_demux_ts_all_index(data:*const u8, len:usize, catalog:*const u64, catalog_len:usize,
        bytes:*mut u8, bytes_len:usize, records:*mut u64, records_len:usize) -> u64;
    fn redux_demux_ts_all_metadata(catalog:*const u64, catalog_len:usize, bytes:*const u8, bytes_len:usize,
        records:*const u64, records_len:usize, out:*mut u64, out_len:usize,
        extra:*mut u8, extra_len:usize) -> u32;
    fn redux_demux_ts_select(routes:*const u64, routes_len:usize, packets:*const u64, packets_len:usize,
        program:u64, out:*mut u64, out_len:usize) -> u32;
}

fn read(data:&[u8]) -> Option<(Vec<u8>, Vec<u64>)> {
    if data.len() < 564 || data.len() > 256 * 1024 * 1024 { return None; }
    if !((data.len() % 188 == 0 && data[0] == 0x47) ||
         (data.len() % 192 == 0 && data[4] == 0x47)) { return None; }
    let capacity = (data.len() / 7).min(LIMIT);
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(data.len()).ok()?;
    bytes.resize(data.len(), 0u8);
    let records_len = capacity.checked_mul(8)?;
    let mut records = Vec::new();
    records.try_reserve_exact(records_len).ok()?;
    records.resize(records_len, 0u64);
    let count = usize::try_from(unsafe { redux_demux_ts_index(data.as_ptr(),data.len(),
        bytes.as_mut_ptr(),bytes.len(),records.as_mut_ptr(),records.len()) }).ok()?;
    if count == 0 || count > capacity { return None; }
    records.truncate(count.checked_mul(8)?);
    Some((bytes,records))
}

// ISO 639 audio_type is carried above the 24-bit language code by Blood.
fn audio_title(packed:u64) -> Option<&'static str> {
    match packed >> 24 { 0 => Some(""), 1 => Some("Clean effects"),
        2 => Some("Hearing impaired"), 3 => Some("Visually impaired"), _ => None }
}

fn into_index(bytes:&[u8], records:&[u64]) -> Option<Index> {
    let mut index = Index::new("mpegts");
    index.packets.try_reserve_exact(records.len() / 8).ok()?;
    for r in records.chunks_exact(8) {
        let start = usize::try_from(r[0]).ok()?;
        let end = start.checked_add(usize::try_from(r[1]).ok()?)?;
        let source = bytes.get(start..end)?;
        let mut payload = Vec::new();
        payload.try_reserve_exact(source.len()).ok()?;
        payload.extend_from_slice(source);
        index.owned(i32::try_from(r[7]).ok()?,payload,r[2] as i64,r[3] as i64,
            i64::try_from(r[4]).ok()?,r[5] != 0)?;
    }
    Some(index)
}

pub fn parse(data:&[u8]) -> Option<Index> {
    let (bytes, records) = read(data)?;
    into_index(&bytes, &records)
}

pub fn direct(data:&[u8]) -> Option<Direct> {
    direct_program(data).map(|(direct,_)|direct).or_else(||direct_with_programs(data).map(|(direct,_)|direct))
}
pub(super) fn direct_program(data:&[u8]) -> Option<(Direct,u16)> {
    let (bytes, records) = read(data)?;
    let mut info = [0u64;36];
    let mut extra = [0u8;4096];
    if unsafe { redux_demux_ts_direct(data.as_ptr(),data.len(),bytes.as_ptr(),bytes.len(),
        records.as_ptr(),records.len(),info.as_mut_ptr(),info.len(),extra.as_mut_ptr(),extra.len()) } != 1 { return None; }
    let count = usize::try_from(info[0]).ok()?;
    if !(1..=2).contains(&count) { return None; }
    let mut streams = Vec::new();
    streams.try_reserve_exact(count).ok()?;
    for r in info[4..4 + count * 16].chunks_exact(16) {
        let (kind, codec) = match r[0] { 2 => (1,"mpeg2video"), 27 => (1,"h264"),
            15 => (2,"aac"), 3 | 4 => (2,"mp2"), _ => return None };
        let offset = usize::try_from(r[14]).ok()?;
        let size = usize::try_from(r[15]).ok()?;
        let extradata = extra.get(offset..offset.checked_add(size)?)?.to_vec();
        let language = if r[13] == 0 { String::new() } else {
            String::from_utf8(vec![(r[13] >> 16) as u8, (r[13] >> 8) as u8, r[13] as u8]).ok()?
        };
        streams.push(Stream { kind, codec: codec.into(), extradata,
            width:u32::try_from(r[3]).ok()?, height:u32::try_from(r[4]).ok()?,
            frame_rate:(u32::try_from(r[5]).ok()?,u32::try_from(r[6]).ok()?),
            aspect:(u32::try_from(r[7]).ok()?,u32::try_from(r[8]).ok()?),
            sample_rate:u32::try_from(r[9]).ok()?, channels:u32::try_from(r[10]).ok()?,
            channel_mask:r[11], bit_rate:r[12], codec_tag:u32::try_from(r[2]).ok()?,
            language,title:audio_title(r[13])?.into(), id:i32::try_from(r[1]).ok()?, ..Stream::default() });
    }
    Some((Direct { index:into_index(&bytes,&records)?, streams, origin_us:info[1] as i64,
        duration_us:UNKNOWN, chapters:Vec::new() },u16::try_from(info[2]).ok()?))
}

/// Program IDs and PMT PIDs, plus routes compatible with program selection.
pub struct ProgramCatalog {
    pub programs: Vec<(u16,u16)>,
    pub routes: Vec<[i32;4]>,
}

/// Each route is [program number, stream ordinal, elementary PID, kind].
pub fn direct_with_programs(data:&[u8]) -> Option<(Direct, ProgramCatalog)> {
    if data.len() < 564 || data.len() > 1024 * 1024 * 1024 { return None; }
    if !((data.len() % 188 == 0 && data[0] == 0x47) ||
         (data.len() % 192 == 0 && data[4] == 0x47)) { return None; }
    let mut catalog = [0u64;2306];
    if unsafe { redux_demux_ts_catalog(data.as_ptr(),data.len(),catalog.as_mut_ptr(),catalog.len()) } != 1 { return None; }
    let programs = usize::try_from(catalog[0]).ok()?;
    let stream_count = usize::try_from(catalog[1]).ok()?;
    if !(1..=64).contains(&programs) || !(1..=128).contains(&stream_count) { return None; }
    let capacity = (data.len() / 7).min(LIMIT);
    let mut bytes = Vec::new();
    let byte_budget = data.len().min(512 * 1024 * 1024);
    bytes.try_reserve_exact(byte_budget).ok()?;
    bytes.resize(byte_budget,0u8);
    let mut records = Vec::new();
    records.try_reserve_exact(capacity.checked_mul(8)?).ok()?;
    records.resize(capacity * 8,0u64);
    let count = usize::try_from(unsafe { redux_demux_ts_all_index(data.as_ptr(),data.len(),catalog.as_ptr(),catalog.len(),
        bytes.as_mut_ptr(),bytes.len(),records.as_mut_ptr(),records.len()) }).ok()?;
    if count == 0 || count > capacity { return None; }
    records.truncate(count.checked_mul(8)?);
    let mut info = [0u64;2307];
    let mut extra = Vec::new();
    extra.try_reserve_exact(524288).ok()?;
    extra.resize(524288,0u8);
    if unsafe { redux_demux_ts_all_metadata(catalog.as_ptr(),catalog.len(),bytes.as_ptr(),bytes.len(),
        records.as_ptr(),records.len(),info.as_mut_ptr(),info.len(),extra.as_mut_ptr(),extra.len()) } != 1 { return None; }
    let mut streams = Vec::new();
    streams.try_reserve_exact(stream_count).ok()?;
    for r in info[258..258 + stream_count * 16].chunks_exact(16) {
        let (kind,codec) = match r[0] { 2 => (1,"mpeg2video"), 27 => (1,"h264"), 36 => (1,"hevc"), 15 => (2,"aac"),
            3 | 4 => (2,"mp2"), 128 => (2,"pcm_bluray"), 129 => (2,"ac3"), 144 => (3,"hdmv_pgs_subtitle"), 256 => (3,"dvb_subtitle"), 257 => (3,"dvb_teletext"), _ => return None };
        let offset = usize::try_from(r[14]).ok()?;
        let size = usize::try_from(r[15]).ok()?;
        let extradata = extra.get(offset..offset.checked_add(size)?)?.to_vec();
        let language = if r[13] == 0 { String::new() } else {
            String::from_utf8(vec![(r[13] >> 16) as u8,(r[13] >> 8) as u8,r[13] as u8]).ok()?
        };
        streams.push(Stream { kind,codec:codec.into(),extradata,
            width:u32::try_from(r[3]).ok()?,height:u32::try_from(r[4]).ok()?,
            frame_rate:(u32::try_from(r[5]).ok()?,u32::try_from(r[6]).ok()?),
            aspect:(u32::try_from(r[7]).ok()?,u32::try_from(r[8]).ok()?),
            sample_rate:u32::try_from(r[9]).ok()?,channels:u32::try_from(r[10]).ok()?,
            channel_mask:r[11],bit_rate:r[12],codec_tag:u32::try_from(r[2]).ok()?,
            language,title:audio_title(r[13])?.into(),id:i32::try_from(r[1]).ok()?,..Stream::default() });
    }
    let mut map = Vec::new();
    map.try_reserve_exact(stream_count).ok()?;
    let mut program_maps = Vec::new();
    program_maps.try_reserve_exact(programs).ok()?;
    for p in info[2..2 + programs * 4].chunks_exact(4) {
        let number = i32::try_from(p[0]).ok()?;
        program_maps.push((u16::try_from(p[0]).ok()?,u16::try_from(p[1]).ok()?));
        let first = usize::try_from(p[2]).ok()?;
        let end = first.checked_add(usize::try_from(p[3]).ok()?)?;
        if number <= 0 || end > streams.len() { return None; }
        for index in first..end {
            let stream = &streams[index];
            map.push([number,i32::try_from(index).ok()?,stream.id,stream.kind]);
        }
    }
    if map.len() != stream_count { return None; }
    Some((Direct { index:into_index(&bytes,&records)?,streams,origin_us:info[2306] as i64,
        duration_us:UNKNOWN,chapters:Vec::new() },ProgramCatalog { programs:program_maps,routes:map }))
}

/// Return only the requested service, with stream ordinals local to that service.
pub fn direct_for_program(data:&[u8], program:u16) -> Option<Direct> {
    let (mut direct, catalog) = direct_with_programs(data)?;
    let mut routes = Vec::new();
    routes.try_reserve_exact(catalog.routes.len().checked_mul(4)?).ok()?;
    for route in &catalog.routes { for item in route { routes.push(u64::try_from(*item).ok()?); } }
    let mut packets = Vec::new();
    packets.try_reserve_exact(direct.index.packets.len().checked_mul(2)?).ok()?;
    for p in &direct.index.packets { packets.push(u64::try_from(p.stream).ok()?); packets.push(p.pts as u64); }
    let mut selection = [0u64;130];
    if unsafe { redux_demux_ts_select(routes.as_ptr(),routes.len(),packets.as_ptr(),packets.len(),
        u64::from(program),selection.as_mut_ptr(),selection.len()) } != 1 { return None; }
    let expected = usize::try_from(selection[0]).ok()?;
    let old = std::mem::take(&mut direct.streams);
    let mut streams = Vec::new();
    streams.try_reserve_exact(expected).ok()?;
    for (index,stream) in old.into_iter().enumerate() {
        let mapped = *selection.get(2 + index)?;
        if mapped != 0 {
            if usize::try_from(mapped).ok()? != streams.len() + 1 { return None; }
            streams.push(stream);
        }
    }
    if streams.len() != expected { return None; }
    direct.index.packets.retain_mut(|packet| {
        let Some(mapped) = usize::try_from(packet.stream).ok().and_then(|i| selection.get(2 + i)).copied() else { return false; };
        if mapped == 0 { return false; }
        packet.stream = (mapped - 1) as i32;
        true
    });
    if direct.index.packets.is_empty() { return None; }
    direct.streams = streams;
    direct.origin_us = selection[1] as i64;
    Some(direct)
}

/// Select a PAT service number, retaining only its streams and packet timestamps.
pub fn direct_for_service(data:&[u8], id:u16) -> Option<Direct> {
    direct_for_program(data, id)
}
#[cfg(test)]
#[path = "ts_controls_tests.rs"]
mod ts_controls_tests;
