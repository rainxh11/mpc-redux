//! Bounded RealMedia adapter; unsupported files use FFmpeg.
use crate::splitter_api::{Index, LIMIT};

unsafe extern "C" {
    fn redux_demux_rm_parse(data: *const u8, len: usize, rows: *mut u64, rows_len: usize, payload: *mut u8, payload_len: usize) -> u64;
}

pub fn parse(data: &[u8]) -> Option<Index> {
    if data.len() < 18 || data.len() > 256 * 1024 * 1024 { return None; }
    // Packed AAC can contain several short decoder packets per RM record.
    let capacity = (data.len() / 2).min(LIMIT);
    let mut rows = vec![0u64; capacity.checked_mul(6)?];
    let mut payload = vec![0u8; data.len().checked_mul(2)?];
    let count = usize::try_from(unsafe { redux_demux_rm_parse(data.as_ptr(), data.len(), rows.as_mut_ptr(), rows.len(), payload.as_mut_ptr(), payload.len()) }).ok()?;
    if count == 0 || count > capacity { return None; }
    let mut index = Index::new("rm");
    for row in rows[..count * 6].chunks_exact(6) {
        let start = usize::try_from(row[1]).ok()?;
        let end = start.checked_add(usize::try_from(row[2]).ok()?)?;
        let bytes = payload.get(start..end)?.to_vec();
        let pts = i64::try_from(row[3]).ok()?;
        index.owned(i32::try_from(row[0]).ok()?, bytes, pts, pts, i64::try_from(row[4]).ok()?, row[5] != 0)?;
    }
    Some(index)
}

/// Open a supported RM stream without asking libavformat for metadata.
pub fn direct(data: &[u8]) -> Option<crate::splitter_api::Direct> {
    use crate::splitter_api::{Direct, Stream, UNKNOWN};
    unsafe extern "C" {
        fn redux_demux_rm_direct(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u64;
    }
    let index = parse(data)?;
    let mut meta = [0u64; 35];
    let count = usize::try_from(unsafe { redux_demux_rm_direct(data.as_ptr(), data.len(), meta.as_mut_ptr(), meta.len()) }).ok()?;
    if count == 0 || count > 2 || meta[0] != count as u64 { return None; }
    let mut streams = Vec::with_capacity(count);
    for row in meta[3..3 + count * 16].chunks_exact(16) {
        let codec = match row[1] { 1 => "ac3", 2 => "ra_144", 3 => "rv10", 4 => "rv20", 5 => "aac", _ => return None };
        let offset = usize::try_from(row[13]).ok()?;
        let len = usize::try_from(row[14]).ok()?;
        let extradata = data.get(offset..offset.checked_add(len)?)?.to_vec();
        streams.push(Stream {
            kind: i32::try_from(row[0]).ok()?, codec: codec.to_owned(), extradata,
            width: u32::try_from(row[2]).ok()?, height: u32::try_from(row[3]).ok()?,
            frame_rate: (u32::try_from(row[4]).ok()?, u32::try_from(row[5]).ok()?),
            sample_rate: u32::try_from(row[6]).ok()?, channels: u32::try_from(row[7]).ok()?,
            channel_mask: row[8], bits: u32::try_from(row[9]).ok()?,
            block_align: u32::try_from(row[10]).ok()?, bit_rate: row[11],
            codec_tag: u32::try_from(row[12]).ok()?, id: i32::try_from(row[15]).ok()?,
            ..Stream::default()
        });
    }
    if index.packets.iter().any(|packet| usize::try_from(packet.stream).map_or(true, |s| s >= streams.len())) { return None; }
    Some(Direct { index, streams, origin_us: i64::try_from(meta[1]).ok()?, duration_us: if meta[2] == u64::MAX { UNKNOWN } else { i64::try_from(meta[2]).ok()? }, chapters: Vec::new() })
}

#[cfg(test)]
mod tests {
    use super::direct;
    fn be16(b:&mut [u8],at:usize,v:u16) { b[at..at+2].copy_from_slice(&v.to_be_bytes()); }
    fn be32(b:&mut [u8],at:usize,v:u32) { b[at..at+4].copy_from_slice(&v.to_be_bytes()); }
    fn group(ts:u32)->Vec<u8> {
        let payload=[0,0x20,0,3,0,2,1,2,3,4,5];
        let mut p=vec![0u8;12]; be16(&mut p,2,(12+payload.len()) as u16); be32(&mut p,6,ts); p[11]=2; p.extend_from_slice(&payload); p
    }
    #[test]
    fn aac_vbr_groups_are_split_and_bad_lengths_rejected() {
        let mut b=vec![0u8;18]; b[..4].copy_from_slice(b".RMF"); be32(&mut b,4,18);
        let mut prop=vec![0u8;50]; prop[..4].copy_from_slice(b"PROP"); be32(&mut prop,4,50); b.extend_from_slice(&prop);
        let mut md=vec![0u8;46+76]; md[..4].copy_from_slice(b"MDPR"); let mdlen=md.len() as u32; be32(&mut md,4,mdlen); be32(&mut md,42,76);
        let q=46; md[q..q+4].copy_from_slice(b".ra\xfd"); be16(&mut md,q+4,4); be32(&mut md,q+32,720000);
        be16(&mut md,q+48,44100); be16(&mut md,q+54,2); md[q+56]=4; md[q+57..q+61].copy_from_slice(b"vbrs"); md[q+61]=4; md[q+62..q+66].copy_from_slice(b"raac");
        be32(&mut md,q+69,3); md[q+73]=2; md[q+74]=0x12; md[q+75]=0x10; b.extend_from_slice(&md);
        let first=group(1000); let second=group(1046); let mut data=vec![0u8;18]; data[..4].copy_from_slice(b"DATA");
        be32(&mut data,4,(18+first.len()+second.len()) as u32); be32(&mut data,10,2);
        data.extend_from_slice(&first); data.extend_from_slice(&second); let body=b.len()+18+12; b.extend_from_slice(&data);
        let d=direct(&b).unwrap(); assert_eq!(d.streams[0].codec,"aac"); assert_eq!(d.streams[0].extradata,[0x12,0x10]);
        assert_eq!(d.index.packets.len(),4); assert_eq!((d.index.packets[0].pts,d.index.packets[0].duration,d.index.packets[0].key),(1000000,0,true));
        assert_eq!((d.index.packets[1].pts,d.index.packets[1].duration,d.index.packets[1].key),(1000000,23000,false));
        assert_eq!(d.index.packets[2].pts,1046000); assert_eq!(d.index.packets[3].pts,1069000);
        b[body+2]=255; b[body+3]=255; assert!(direct(&b).is_none());
    }
}
