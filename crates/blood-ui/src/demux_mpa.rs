//! Bounded elementary audio packetization; unsupported layouts fall back to FFmpeg.
use crate::splitter_api::{Index, UNKNOWN};
unsafe extern "C" {
    fn redux_demux_mpa_bounds(data:*const u8,len:usize,out:*mut u64,out_len:usize)->u32;
    fn redux_demux_mpa_frame(data:*const u8,len:usize,pos:u64,end:u64,samples:u64,out:*mut u64,out_len:usize)->u32;
    fn redux_demux_mpa_vbr(data:*const u8,len:usize,pos:u64,frame_size:u64,out:*mut u64,out_len:usize)->u32;
    fn redux_demux_mpa_latm_time(samples:u64,rate:u64,audio_bytes:u64,out:*mut u64,out_len:usize)->u32;
    fn redux_demux_mpa_latm(data:*const u8,len:usize,pos:u64,size:u64,state:*mut u64,state_len:usize)->u32;
    fn redux_demux_mpa_adts_tag_end(data:*const u8,len:usize,start:u64,end:u64)->u64;
    fn redux_demux_mpa_trim(at:u64,count:u64,total:u64,initial:u64,padding:u64,out:*mut u64,out_len:usize)->u32;
}
pub fn parse(data:&[u8])->Option<Index> {
    if data.len()>256*1024*1024 {return None}
    let mut bounds=[0u64;2];
    if unsafe {redux_demux_mpa_bounds(data.as_ptr(),data.len(),bounds.as_mut_ptr(),bounds.len())}==0 {return None}
    let (mut pos,end)=(usize::try_from(bounds[0]).ok()?,usize::try_from(bounds[1]).ok()?);
    if pos>=end || end>data.len() {return None}
    let audio_bytes=(end-pos) as u64;
    let mut result=Index::new("");
    let (mut kind,mut rate,mut config,mut samples)=(0,0,0,0u64);
    let mut vbr=[0u64;4];
    let mut first=true;
    let mut latm=[0u64;3];
    while pos<end {
        if !first && kind==2 && data[pos..end].starts_with(b"ID3") {
            let next=unsafe {redux_demux_mpa_adts_tag_end(data.as_ptr(),data.len(),pos as u64,end as u64)};
            if next==0 {return None}
            pos=usize::try_from(next).ok()?;
        }
        let mut f=[0u64;7];
        if unsafe {redux_demux_mpa_frame(data.as_ptr(),data.len(),pos as u64,end as u64,samples,f.as_mut_ptr(),f.len())}==0 {return None}
        if first {
            first=false;
            kind=f[0]; rate=f[2]; config=f[4]; result.format=match kind {1=>"mp3",2=>"aac",3=>"loas",_=>return None};
            if kind==3 && (bounds[0]!=0 || bounds[1]!=data.len() as u64) {return None}
            if kind==1 {
                if unsafe {redux_demux_mpa_vbr(data.as_ptr(),data.len(),pos as u64,f[1],vbr.as_mut_ptr(),vbr.len())}==0 {return None}
                if vbr[0]!=0 {pos=pos.checked_add(usize::try_from(f[1]).ok()?)?; continue}
            }
        }
        if f[0]!=kind || f[2]!=rate || f[4]!=config {return None}
        let size=usize::try_from(f[1]).ok()?;
        let next=pos.checked_add(size)?;
        if size==0 || next>end {return None}
        if kind==3 && unsafe {redux_demux_mpa_latm(data.as_ptr(),data.len(),pos as u64,f[1],latm.as_mut_ptr(),latm.len())}==0 {return None}
        let (pts,duration)=if kind==3 {
            let mut timing=[0u64;2];
            let status=unsafe {redux_demux_mpa_latm_time(samples,latm[1],audio_bytes,timing.as_mut_ptr(),timing.len())};
            match status {1=>(i64::try_from(timing[0]).ok()?,i64::try_from(timing[1]).ok()?),2=>(UNKNOWN,0),_=>return None}
        } else {(i64::try_from(f[5]).ok()?,i64::try_from(f[6]).ok()?)};
        result.push(0,pos,size,pts,pts,duration,true)?;
        if vbr[2]!=0 {
            let mut trim=[0u64;2];
            let total=vbr[1].checked_mul(f[3])?;
            if unsafe {redux_demux_mpa_trim(samples,f[3],total,vbr[2],vbr[3],trim.as_mut_ptr(),trim.len())}==0 {return None}
            let packet=result.packets.last_mut()?;
            packet.skip=u32::try_from(trim[0]).ok()?;
            packet.discard=u32::try_from(trim[1]).ok()?;
        }
        samples=samples.checked_add(if kind==3 {1024} else {f[3]})?;
        pos=next;
    }
    if result.packets.len()<2 || (vbr[1]!=0 && result.packets.len() as u64!=vbr[1]) {return None}
    Some(result)
}

/// Elementary stream parameters. `frames` counts decoded sample frames per
/// channel, excluding declared encoder delay and padding when available.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Format {
    pub codec: &'static str,
    pub sample_rate: u32,
    pub channels: u32,
    pub frames: u64,
    pub extradata: Vec<u8>,
    pub initial_padding: u32,
}
unsafe extern "C" {
    fn redux_demux_mpa_format(data:*const u8,len:usize,packets:u64,out:*mut u64,out_len:usize)->u32;
}
/// Fully validate the packet index before returning codec parameters.
pub fn format(data:&[u8])->Option<Format> {
    let index=parse(data)?;
    format_from_index(data, &index)
}
pub(super) fn format_from_index(data:&[u8],index:&Index)->Option<Format> {
    let mut out=[0u64;8];
    if unsafe {redux_demux_mpa_format(data.as_ptr(),data.len(),index.packets.len() as u64,out.as_mut_ptr(),out.len())}==0 {return None}
    let codec=match out[0] {1=>"mp1",2=>"mp2",3=>"mp3",4=>"aac",5=>"aac_latm",_=>return None};
    let extradata=match out[5] {0=>Vec::new(),2=>vec![u8::try_from(out[6]).ok()?,u8::try_from(out[7]).ok()?],_=>return None};
    Some(Format {codec,sample_rate:u32::try_from(out[1]).ok()?,channels:u32::try_from(out[2]).ok()?,frames:out[3],initial_padding:u32::try_from(out[4]).ok()?,extradata})
}

#[cfg(test)]
#[path="demux_mpa_tests.rs"]
mod tests;
