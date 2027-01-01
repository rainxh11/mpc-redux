//! Strict native lossless packet indexing; unsupported inputs fall back to FFmpeg.
#[cfg(test)]
#[path = "demux_lossless_wavpack_tests.rs"]
mod wavpack_tests;
#[cfg(test)]
#[path = "demux_lossless_tests.rs"]
mod metadata_tests;

unsafe extern "C" {
    fn redux_demux_lossless_parse(data:*const u8, len:usize, out:*mut u64, out_len:usize)->u64;
    fn redux_demux_lossless_format(data:*const u8, len:usize, out:*mut u64, out_len:usize)->u32;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Format {
    pub sample_rate:u32,
    pub channels:u32,
    pub bits:u32,
    pub codec:&'static str,
    pub frames:u64,
    pub channel_mask:u64,
    pub extradata:Vec<u8>,
}

pub fn format(data:&[u8])->Option<Format> {
    // Require complete packetization so consumers do not accept partial files.
    parse(data)?;
    format_from_index(data)
}
pub(super) fn format_from_index(data:&[u8])->Option<Format> {
    let mut fields=[0u64;8];
    if unsafe { redux_demux_lossless_format(data.as_ptr(),data.len(),fields.as_mut_ptr(),fields.len()) } != 1 { return None; }
    let codec=match fields[0] { 1=>"flac", 2=>"wavpack", _=>return None };
    let start=usize::try_from(fields[6]).ok()?;
    let len=usize::try_from(fields[7]).ok()?;
    Some(Format {
        sample_rate:u32::try_from(fields[1]).ok()?,
        channels:u32::try_from(fields[2]).ok()?,
        bits:u32::try_from(fields[3]).ok()?,
        codec,
        frames:fields[4],
        channel_mask:fields[5],
        extradata:data.get(start..start.checked_add(len)?)?.to_vec(),
    })
}

pub fn parse(data:&[u8])->Option<crate::splitter_api::Index> {
    use crate::splitter_api::{Index,LIMIT};
    if data.len() > 256 * 1024 * 1024 || data.len() < 4 { return None; }
    let mut records = vec![0u64; LIMIT * 4];
    let n = unsafe { redux_demux_lossless_parse(data.as_ptr(),data.len(),records.as_mut_ptr(),records.len()) };
    let n = usize::try_from(n).ok()?;
    if n == 0 || n > LIMIT { return None; }
    let format = if data.starts_with(b"wvpk") { "wv" }
        else if data.starts_with(b"fLaC") { "flac" }
        else if data.starts_with(b"ID3") {
            // Blood has already validated the synchsafe header and footer.
            let size = data[6..10].iter().fold(0usize, |n, &b| (n << 7) | usize::from(b));
            let footer = if data[3] == 4 && data[5] & 16 != 0 { 10 } else { 0 };
            let start = 10usize.checked_add(size)?.checked_add(footer)?;
            if data.get(start..start.checked_add(4)?)? == b"wvpk" { "wv" } else { "flac" }
        } else { return None; };
    let mut result = Index::new(format);
    for row in records[..n*4].chunks_exact(4) {
        let offset = usize::try_from(row[0]).ok()?;
        let size = usize::try_from(row[1]).ok()?;
        if offset.checked_add(size)? > data.len() { return None; }
        let pts = i64::try_from(row[2]).ok()?;
        let duration = i64::try_from(row[3]).ok()?;
        result.push(0,offset,size,pts,pts,duration,true)?;
    }
    Some(result)
}
