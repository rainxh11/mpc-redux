//! Direct, bounded RIFF WAVE ADPCM reader; parsing and timing live in Blood.
use crate::splitter_api::{Direct, Index, Stream, LIMIT};

unsafe extern "C" {
    fn redux_adpcm_wav_inspect(data:*const u8, len:usize, out:*mut u64, out_len:usize)->u32;
    fn redux_adpcm_wav_packet(meta:*const u64, len:usize, packet:u64, out:*mut u64, out_len:usize)->u32;
}

pub fn direct(data: &[u8]) -> Option<Direct> {
    let mut meta = [0u64; 14];
    if unsafe { redux_adpcm_wav_inspect(data.as_ptr(),data.len(),meta.as_mut_ptr(),meta.len()) } != 1 { return None; }
    let codec = match meta[0] { 1 => "adpcm_ima_wav", 2 => "adpcm_ms", _ => return None };
    let rate = u32::try_from(meta[1]).ok()?;
    let channels = u32::try_from(meta[2]).ok()?;
    let block_align = u32::try_from(meta[4]).ok()?;
    let start = usize::try_from(meta[6]).ok()?;
    let end = start.checked_add(usize::try_from(meta[7]).ok()?)?;
    let extra = data.get(start..end)?.to_vec();
    let count = usize::try_from(meta[12]).ok()?;
    if count == 0 || count > LIMIT { return None; }
    let mut index = Index::new("wav");
    index.packets.try_reserve_exact(count).ok()?;
    for n in 0..count {
        let mut row = [0u64;5];
        if unsafe { redux_adpcm_wav_packet(meta.as_ptr(),meta.len(),n as u64,row.as_mut_ptr(),row.len()) } != 1 { return None; }
        let offset = usize::try_from(row[0]).ok()?;
        let size = usize::try_from(row[1]).ok()?;
        if offset.checked_add(size)? > data.len() { return None; }
        let pts = i64::try_from(row[2]).ok()?;
        index.push(0,offset,size,pts,pts,i64::try_from(row[3]).ok()?,true)?;
        let packet = index.packets.last_mut()?;
        packet.discard = u32::try_from(row[4]).ok()?;
        if size < block_align as usize {
            // The decoder validates full blocks. Pad the final partial block;
            // Blood has verified the coded groups, and discard removes padding.
            let mut padded = vec![0u8; block_align as usize];
            padded[..size].copy_from_slice(data.get(offset..offset.checked_add(size)?)?);
            packet.size = block_align as usize;
            packet.payload = Some(padded.into_boxed_slice());
        }
    }
    let stream = Stream { kind:2, codec:codec.into(), extradata:extra, sample_rate:rate,
        channels, bits:u32::try_from(meta[3]).ok()?, block_align, bit_rate:meta[5], codec_tag:if meta[0] == 1 {17} else {2},
        time_base:(1,rate), id:0, ..Stream::default() };
    Some(Direct { index, streams:vec![stream], origin_us:0, duration_us:i64::try_from(meta[13]).ok()?, chapters:Vec::new() })
}

