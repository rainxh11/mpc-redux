//! Bounded ASF adapter. Blood validates the container, payloads and timestamps.
use crate::splitter_api::{Direct, Index, Stream, LIMIT};

unsafe extern "C" {
    fn redux_demux_asf_direct(data:*const u8, len:usize, info:*mut u64, info_len:usize, fragments:*mut u64, fragments_len:usize, meta:*mut u64, meta_len:usize)->u64;
    fn redux_demux_asf_name(id:u64, out:*mut u8, len:usize)->u64;
    fn redux_demux_asf_parse(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u64;
}

struct Pending { data: Vec<u8>, total: usize, pts: i64, duration: i64, key: bool }

pub fn parse(data: &[u8]) -> Option<Index> {
    if !(80..=256 * 1024 * 1024).contains(&data.len()) { return None; }
    let capacity = data.len().min(LIMIT);
    let mut rows = vec![0u64; capacity.checked_mul(10)?];
    let count = usize::try_from(unsafe { redux_demux_asf_parse(data.as_ptr(), data.len(), rows.as_mut_ptr(), rows.len()) }).ok()?;
    if count == 0 || count > capacity { return None; }
    let mut pending: Vec<Option<Pending>> = (0..128).map(|_| None).collect();
    let mut index = Index::new("asf");
    for row in rows[..count.checked_mul(10)?].chunks_exact(10) {
        let stream = usize::try_from(row[0]).ok()?;
        if stream >= pending.len() || row[5] > 1 || row[7] > 1 || row[8] > 1 || row[9] > 1 { return None; }
        let offset = usize::try_from(row[1]).ok()?;
        let len = usize::try_from(row[2]).ok()?;
        let chunk = data.get(offset..offset.checked_add(len)?)?;
        let total = usize::try_from(row[6]).ok()?;
        if total == 0 || total > 64 * 1024 * 1024 || total > data.len() { return None; }
        let magnitude = i64::try_from(row[3]).ok()?;
        let pts = if row[9] == 1 { magnitude.checked_neg()? } else { magnitude };
        let duration = i64::try_from(row[4]).ok()?;
        let key = row[5] == 1;
        if row[7] == 1 {
            if pending[stream].is_some() { return None; }
            if row[8] == 1 {
                if len != total { return None; }
                index.push(stream as i32, offset, len, pts, pts, duration, key)?;
                continue;
            }
            pending[stream] = Some(Pending { data: Vec::new(), total, pts, duration, key });
        }
        let packet = pending[stream].as_mut()?;
        if packet.total != total || packet.pts != pts || packet.duration != duration || packet.key != key || packet.data.len().checked_add(len)? > total { return None; }
        packet.data.extend_from_slice(chunk);
        if row[8] == 1 {
            let packet = pending[stream].take()?;
            if packet.data.len() != total { return None; }
            index.owned(stream as i32, packet.data, pts, pts, duration, key)?;
        }
    }
    if pending.iter().any(Option::is_some) || index.packets.is_empty() { return None; }
    Some(index)
}

/// ASF global text properties. Direct has no container-tag field, so callers
/// can retrieve these separately while chapters are included in Direct.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Metadata { pub tags: Vec<(String, String)> }
fn asf_name(id:u64)->Option<String> {
    let mut bytes=[0u8;32];
    let n=usize::try_from(unsafe {redux_demux_asf_name(id,bytes.as_mut_ptr(),bytes.len())}).ok()?;
    if n==0 || n>bytes.len() {return None;}
    Some(std::str::from_utf8(&bytes[..n]).ok()?.to_owned())
}
fn asf_utf16(data:&[u8],offset:u64,len:u64)->Option<String> {
    let off=usize::try_from(offset).ok()?; let n=usize::try_from(len).ok()?;
    if n%2!=0 {return None;}
    let bytes=data.get(off..off.checked_add(n)?)?;
    let mut units:Vec<u16>=bytes.chunks_exact(2).map(|x|u16::from_le_bytes([x[0],x[1]])).collect();
    while units.last()==Some(&0) {units.pop();}
    if units.contains(&0) {return None;}
    String::from_utf16(&units).ok()
}
fn asf_signed(sign:u64,mag:u64)->Option<i64> {
    let m=i64::try_from(mag).ok()?;
    match sign {0=>Some(m),1=>m.checked_neg(),_=>None}
}
fn direct_with_metadata(data:&[u8])->Option<(Direct,Metadata)> {
    let index=parse(data)?;
    let capacity=data.len().min(LIMIT);
    let meta_capacity=(data.len()/6).min(65536);
    let mut fragments=vec![0u64;capacity.checked_mul(10)?];
    let mut records=vec![0u64;meta_capacity.checked_mul(6)?];
    let mut info=[0u64;37];
    let n=usize::try_from(unsafe {redux_demux_asf_direct(data.as_ptr(),data.len(),info.as_mut_ptr(),info.len(),fragments.as_mut_ptr(),fragments.len(),records.as_mut_ptr(),records.len())}).ok()?;
    if n==0 || n>capacity || usize::try_from(info[12]).ok()?>meta_capacity {return None;}
    let count=usize::try_from(info[36]).ok()?;
    if !(1..=2).contains(&count) {return None;}
    let mut streams=Vec::with_capacity(count);
    for i in 0..count {
        let row=&info[i*18..i*18+18];
        let offset=usize::try_from(row[6]).ok()?;
        let size=usize::try_from(row[7]).ok()?;
        let extra=data.get(offset..offset.checked_add(size)?)?.to_vec();
        let raw_language=asf_utf16(data,row[14],row[15])?;
        let video=row[0]==0x31564d57 || row[0]==0x32564d57;
        let mut stream=Stream {kind:if video {1} else {2},codec:asf_name(row[0])?,extradata:extra,codec_tag:u32::try_from(row[0]).ok()?,time_base:(0,0),id:i32::try_from(row[8]).ok()?,language:if row[13]!=0 {asf_name(row[13])?} else {raw_language},title:asf_utf16(data,row[16],row[17])?,..Stream::default()};
        if video {stream.width=u32::try_from(row[1]).ok()?; stream.height=u32::try_from(row[2]).ok()?; stream.aspect=(u32::try_from(row[4]).ok()?,u32::try_from(row[5]).ok()?);}
        else {stream.sample_rate=u32::try_from(row[1]).ok()?; stream.channels=u32::try_from(row[2]).ok()?; stream.bits=u32::try_from(row[3]).ok()?; stream.block_align=u32::try_from(row[4]).ok()?; stream.bit_rate=row[5];}
        streams.push(stream);
    }
    let mut out=Direct::new(index,streams);
    out.duration_us=i64::try_from(info[9]).ok()?;
    out.origin_us=asf_signed(info[11],info[10])?;
    let mut tags=Vec::new();
    for row in records[..usize::try_from(info[12]).ok()?.checked_mul(6)?].chunks_exact(6) {
        match row[0] {
            1=>{let key=if row[1]==0 {asf_utf16(data,row[2],row[3])?} else {asf_name(row[1])?}; let value=asf_utf16(data,row[4],row[5])?; tags.push((key,value));},
            2=>{out.chapters.push((asf_signed(row[1],row[2])?,asf_utf16(data,row[3],row[4])?));},
            _=>return None,
        }
    }
    Some((out,Metadata {tags}))
}
/// Builds a direct decoder description for supported, unprotected WMA or WMV streams.
pub fn direct(data:&[u8])->Option<Direct> {Some(direct_with_metadata(data)?.0)}
/// Global ASF tags, which the shared Direct structure does not yet carry.
pub fn metadata(data:&[u8])->Option<Metadata> {Some(direct_with_metadata(data)?.1)}
