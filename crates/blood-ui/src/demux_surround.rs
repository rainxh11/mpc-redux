//! Strict raw surround audio; unsupported framing falls back to libavformat.
unsafe extern "C" {
    fn redux_demux_surround_frame(data: *const u8, len: usize, ticks: u64, out: *mut u64, out_len: usize) -> u32;
    fn redux_demux_surround_mlp(data: *const u8, len: usize, state: *mut u64, state_len: usize, out: *mut u64, out_len: usize) -> u32;
    fn redux_demux_surround_mlp_direct(data:*const u8,len:usize,out:*mut u64,out_len:usize)->u32;
    fn redux_demux_surround_direct(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u32;
}

/// Opens only streams whose complete packet and decoder metadata are known.
pub fn direct(data: &[u8]) -> Option<crate::splitter_api::Direct> {
    let mut info = [0u64; 8];
    if unsafe { redux_demux_surround_direct(data.as_ptr(), data.len(), info.as_mut_ptr(), info.len()) } != 1
        && unsafe { redux_demux_surround_mlp_direct(data.as_ptr(), data.len(), info.as_mut_ptr(), info.len()) } != 1 { return None; }
    let codec = match info[0] { 1 => "ac3", 2 => "eac3", 3 => "dts", 4 => "truehd", 5 => "mlp", _ => return None };
    let stream = crate::splitter_api::Stream {
        kind: 2,
        codec: codec.to_string(),
        sample_rate: u32::try_from(info[1]).ok()?,
        channels: u32::try_from(info[2]).ok()?,
        channel_mask: info[3],
        bit_rate: info[4],
        ..Default::default()
    };
    Some(crate::splitter_api::Direct::new(parse(data)?, vec![stream]))
}

pub fn parse(data: &[u8]) -> Option<crate::splitter_api::Index> {
    if data.len() > 256 * 1024 * 1024 { return None; }
    let mut mlp_state = [0u64; 5];
    let mut first = [0u64; 6];
    if unsafe { redux_demux_surround_mlp(data.as_ptr(), data.len(), mlp_state.as_mut_ptr(), mlp_state.len(), first.as_mut_ptr(), first.len()) } == 1 {
        let mut index = crate::splitter_api::Index::new(match first[2] { 4 => "truehd", 5 => "mlp", _ => return None });
        let mut pos = 0usize;
        let mut rec = first;
        loop {
            let size = usize::try_from(rec[0]).ok()?;
            let end = pos.checked_add(size)?;
            if size == 0 || end > data.len() || rec[5] > 1 { return None; }
            let pts = i64::try_from(rec[3]).ok()?;
            index.push(0, pos, size, pts, pts, i64::try_from(rec[4]).ok()?, rec[5] == 1)?;
            pos = end;
            if pos == data.len() { break; }
            let rest = data.get(pos..)?;
            if unsafe { redux_demux_surround_mlp(rest.as_ptr(), rest.len(), mlp_state.as_mut_ptr(), mlp_state.len(), rec.as_mut_ptr(), rec.len()) } != 1 { return None; }
        }
        return if index.packets.len() >= 2 { Some(index) } else { None };
    }
    let mut pos = 0usize;
    let mut ticks = 0u64;
    let mut format = 0;
    let mut rate = 0;
    let mut index = crate::splitter_api::Index::new("surround");
    while pos < data.len() {
        let mut rec = [0u64; 6];
        let rest = data.get(pos..)?;
        if unsafe { redux_demux_surround_frame(rest.as_ptr(), rest.len(), ticks, rec.as_mut_ptr(), rec.len()) } != 1 { return None; }
        if format == 0 { format = rec[2]; rate = rec[1]; }
        if rec[2] != format || rec[1] != rate { return None; }
        let size = usize::try_from(rec[0]).ok()?;
        let end = pos.checked_add(size)?;
        if size == 0 || end > data.len() { return None; }
        let pts = i64::try_from(rec[3]).ok()?;
        index.push(0, pos, size, pts, pts, i64::try_from(rec[4]).ok()?, true)?;
        ticks = ticks.checked_add(rec[5])?;
        pos = end;
    }
    if index.packets.len() < 2 { return None; }
    index.format = match format { 1 => "ac3", 2 => "eac3", 3 => "dts", _ => return None };
    Some(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_preserves_metadata_and_rejects_mixed_layout() {
        let mut data = vec![0u8; 256];
        for offset in [0, 128] {
            data[offset] = 11;
            data[offset + 1] = 119;
            data[offset + 5] = 64;
            data[offset + 6] = 68;
        }
        let opened = direct(&data).unwrap();
        assert_eq!(opened.streams.len(), 1);
        assert_eq!((opened.streams[0].codec.as_str(), opened.streams[0].sample_rate, opened.streams[0].channels, opened.streams[0].channel_mask), ("ac3", 48000, 3, 11));
        assert_eq!((opened.index.packets[1].offset, opened.index.packets[1].pts), (128, 32000));
        data[134] = 32;
        assert!(direct(&data).is_none());
    }
}

/// DTS-HD extension coding described by a supported static EXSS asset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DtsHdProfile { CoreOrUnknown, HighResolution, MasterAudio, Express }

/// Bounded header classification only; it does not validate or decode assets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DtsHdExtension {
    pub frame_size: usize,
    pub header_size: usize,
    pub profile: DtsHdProfile,
    pub max_sample_rate: u32,
    pub channels: u32,
    pub bits_per_sample: u32,
    pub samples_per_frame: u32,
    pub extension_mask: u32,
}
unsafe extern "C" {
    fn redux_demux_surround_exss(data:*const u8,len:usize,out:*mut u64,out_len:usize)->u32;
}
/// Inspect an EXSS frame starting with the DTS-HD sync. Unsupported dynamic,
/// multi-asset or remapped descriptions return None. This does not enable the
/// direct decoder or authorize encoded passthrough of the classified payload.
pub fn dts_hd_extension(data:&[u8])->Option<DtsHdExtension> {
    let mut a=[0u64;8];
    if unsafe {redux_demux_surround_exss(data.as_ptr(),data.len(),a.as_mut_ptr(),a.len())}!=1{return None}
    let profile=match a[2] {0=>DtsHdProfile::CoreOrUnknown,1=>DtsHdProfile::HighResolution,2=>DtsHdProfile::MasterAudio,3=>DtsHdProfile::Express,_=>return None};
    Some(DtsHdExtension {frame_size:usize::try_from(a[0]).ok()?,header_size:usize::try_from(a[1]).ok()?,profile,max_sample_rate:u32::try_from(a[3]).ok()?,channels:u32::try_from(a[4]).ok()?,bits_per_sample:u32::try_from(a[5]).ok()?,samples_per_frame:u32::try_from(a[6]).ok()?,extension_mask:u32::try_from(a[7]).ok()?})
}

#[cfg(test)]
mod exss_tests {
    use super::*;
    #[test]
    fn static_header_is_classified_without_enabling_direct_playback() {
        let header=[100,88,32,37,0,3,96,238,240,0,128,129,214,193,96,95,65,96,0,32,0,0,0,0,0,0,37,218];
        let mut data=vec![0u8;1912];data[..header.len()].copy_from_slice(&header);
        let value=dts_hd_extension(&data).unwrap();
        assert_eq!(value.profile,DtsHdProfile::HighResolution);
        assert_eq!((value.frame_size,value.header_size,value.max_sample_rate,value.channels,value.bits_per_sample,value.samples_per_frame,value.extension_mask),(1912,28,96000,6,24,1024,32));
        assert!(direct(&data).is_none());
        data[15]^=1;
        assert!(dts_hd_extension(&data).is_none());
    }
}
