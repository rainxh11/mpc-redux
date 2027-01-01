//! AIFF-C ima4 packet index and stream metadata, parsed by Blood.
use crate::splitter_api::{Direct,Index,Stream,LIMIT};
unsafe extern "C" {
    fn redux_adpcm_ima4_aiff(data:*const u8,len:usize,out:*mut u64,out_len:usize)->u32;
    fn redux_adpcm_ima4_sample_time(samples:u64,rate:u32)->i64;
    fn redux_adpcm_ima4_aiff_link(data:*const u8,len:usize,offset:u64)->u64;
    fn redux_adpcm_ima4_aiff_packet(meta:*const u64,len:usize,number:u64,out:*mut u64,out_len:usize)->u32;
}
/// Index compatible concatenated AIFF-C links and mark predictor resets.
pub fn direct(data:&[u8])->Option<Direct> {
    let mut offset=0usize;
    let mut index=Index::new("aiff");
    let mut format:Option<(u32,u32,u32,u64)>=None;
    let mut samples=0u64;
    while offset<data.len() {
        let end=usize::try_from(unsafe{redux_adpcm_ima4_aiff_link(data.as_ptr(),data.len(),offset as u64)}).ok()?;
        if end<=offset || end>data.len(){return None;}
        let link=&data[offset..end];
        let mut m=[0u64;7];
        if unsafe{redux_adpcm_ima4_aiff(link.as_ptr(),link.len(),m.as_mut_ptr(),m.len())}!=1{return None;}
        let rate=u32::try_from(m[0]).ok()?;let channels=u32::try_from(m[1]).ok()?;
        let block=u32::try_from(m[3]).ok()?;
        let this=(rate,channels,block,m[6]);
        if let Some(previous)=format { if previous!=this{return None;} } else {format=Some(this);}
        let count=usize::try_from(m[4]).ok()?;
        if count==0 || count>LIMIT.checked_sub(index.packets.len())? {return None;}
        index.packets.try_reserve(count).ok()?;
        for i in 0..count {
            let mut row=[0u64;4];
            if unsafe{redux_adpcm_ima4_aiff_packet(m.as_ptr(),m.len(),i as u64,row.as_mut_ptr(),row.len())}!=1{return None;}
            let pos=offset.checked_add(usize::try_from(row[0]).ok()?)?;
            let size=usize::try_from(row[1]).ok()?;
            if pos.checked_add(size)?>end{return None;}
            let pts=unsafe{redux_adpcm_ima4_sample_time(samples,rate)}; if pts<0{return None;}
            let next=samples.checked_add(64)?;
            let end_pts=unsafe{redux_adpcm_ima4_sample_time(next,rate)}; if end_pts<0{return None;}
            index.push(0,pos,size,pts,pts,end_pts.checked_sub(pts)?,true)?;
            if offset!=0 && i==0 {index.packets.last_mut()?.restart_audio=true;}
            samples=next;
        }
        offset=end;
    }
    let (rate,channels,block,bit_rate)=format?;
    let duration=unsafe{redux_adpcm_ima4_sample_time(samples,rate)}; if duration<0{return None;}
    let stream=Stream{kind:2,codec:"adpcm_ima_qt".into(),sample_rate:rate,channels,bits:4,
        channel_mask:if channels==1 {4} else {3},block_align:block,
        bit_rate,codec_tag:u32::from_le_bytes(*b"ima4"),time_base:(1,rate),id:0,..Stream::default()};
    Some(Direct{index,streams:vec![stream],origin_us:0,duration_us:duration,chapters:Vec::new()})
}

