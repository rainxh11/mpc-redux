use crate::splitter_api::{Direct, Index, Stream};
unsafe extern "C" {
    fn redux_demux_flv_start(data:*const u8,len:usize,state:*mut i64,state_len:usize)->u32;
    fn redux_demux_flv_next(data:*const u8,len:usize,state:*mut i64,state_len:usize,out:*mut i64,out_len:usize)->u32;
    fn redux_demux_flv_direct(data:*const u8,len:usize,out:*mut i64,out_len:usize)->u32;
}
/// Create codec parameters without consulting libavformat. Unsupported files
/// return None so the caller can use its existing demuxer.
pub fn direct(data:&[u8])->Option<Direct> {
    let index=parse(data)?;
    let mut fields=[0i64;34];
    if unsafe { redux_demux_flv_direct(data.as_ptr(),data.len(),fields.as_mut_ptr(),fields.len()) } != 1 { return None; }
    let count=usize::try_from(fields[0]).ok()?;
    if !(1..=2).contains(&count) { return None; }
    let mut streams=Vec::with_capacity(count);
    for i in 0..count {
        let r=&fields[2+i*16..2+(i+1)*16];
        let codec=match r[1] {1=>"h264",2=>"aac",3=>"mp3",_=>return None};
        let off=usize::try_from(r[2]).ok()?;
        let len=usize::try_from(r[3]).ok()?;
        let extra=data.get(off..off.checked_add(len)?)?.to_vec();
        streams.push(Stream {
            kind:i32::try_from(r[0]).ok()?, codec:codec.into(), extradata:extra,
            width:u32::try_from(r[4]).ok()?, height:u32::try_from(r[5]).ok()?,
            frame_rate:(u32::try_from(r[6]).ok()?,u32::try_from(r[7]).ok()?),
            aspect:(u32::try_from(r[8]).ok()?,u32::try_from(r[9]).ok()?),
            sample_rate:u32::try_from(r[10]).ok()?, channels:u32::try_from(r[11]).ok()?,
            channel_mask:u64::try_from(r[12]).ok()?, ..Default::default()
        });
    }
    let mut result=Direct::new(index,streams);
    result.origin_us=fields[1];
    Some(result)
}
pub fn parse(data:&[u8])->Option<Index> {
    let mut state=[0i64;14];
    if unsafe { redux_demux_flv_start(data.as_ptr(),data.len(),state.as_mut_ptr(),state.len()) } != 1 { return None; }
    let mut index=Index::new("flv");
    loop {
        let mut rec=[0i64;8];
        match unsafe { redux_demux_flv_next(data.as_ptr(),data.len(),state.as_mut_ptr(),state.len(),rec.as_mut_ptr(),rec.len()) } {
            1 => {},
            2 => {
                let offset=usize::try_from(rec[0]).ok()?;
                let size=usize::try_from(rec[1]).ok()?;
                data.get(offset..offset.checked_add(size)?)?;
                index.push(i32::try_from(rec[2]).ok()?,offset,size,rec[3],rec[4],rec[5],rec[6]==1)?;
            },
            3 => return Some(index),
            _ => return None,
        }
    }
}


