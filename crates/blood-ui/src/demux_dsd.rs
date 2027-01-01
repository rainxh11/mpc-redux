use crate::splitter_api::{Index, LIMIT};
unsafe extern "C" { fn redux_demux_dsd_parse(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u64; }
pub fn parse(data: &[u8]) -> Option<Index> {
    if data.len() > 256 * 1024 * 1024 || data.len() < 6 { return None; }
    let capacity = data.len().min(LIMIT);
    let mut rows = vec![0u64; capacity.checked_mul(4)?];
    let count = usize::try_from(unsafe { redux_demux_dsd_parse(data.as_ptr(), data.len(), rows.as_mut_ptr(), rows.len()) }).ok()?;
    if count == 0 || count > capacity { return None; }
    let format = if data.starts_with(b"DSD ") { "dsf" } else if data.starts_with(b"FRM8") { "iff" } else { "amr" };
    let mut index = Index::new(format);
    for row in rows[..count * 4].chunks_exact(4) {
        let offset = usize::try_from(row[0]).ok()?;
        let size = usize::try_from(row[1]).ok()?;
        if offset.checked_add(size)? > data.len() { return None; }
        let pts = i64::try_from(row[2]).ok()?;
        index.push(0, offset, size, pts, pts, i64::try_from(row[3]).ok()?, true)?;
    }
    Some(index)
}

unsafe extern "C" { fn redux_demux_dsd_direct(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u64; }

/// Direct opening is limited to fully packetized DSF and uncompressed DSDIFF.
pub fn direct(data: &[u8]) -> Option<crate::splitter_api::Direct> {
    let mut info = [0u64; 8];
    if unsafe { redux_demux_dsd_direct(data.as_ptr(), data.len(), info.as_mut_ptr(), info.len()) } != 1 { return None; }
    let codec = match info[0] {
        1 => "dsd_lsbf_planar", 2 => "dsd_msbf_planar", 3 => "dsd_msbf", _ => return None,
    };
    let stream = crate::splitter_api::Stream {
        kind: 2,
        codec: codec.into(),
        sample_rate: u32::try_from(info[1]).ok()?,
        channels: u32::try_from(info[2]).ok()?,
        channel_mask: info[3],
        bits: u32::try_from(info[4]).ok()?,
        bit_rate: info[5],
        codec_tag: u32::try_from(info[6]).ok()?,
        ..Default::default()
    };
    let mut result = crate::splitter_api::Direct::new(parse(data)?, vec![stream]);
    result.duration_us = i64::try_from(info[7]).ok()?;
    Some(result)
}
