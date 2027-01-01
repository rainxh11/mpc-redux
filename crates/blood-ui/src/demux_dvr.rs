//! Strict DHAV recording reader. All parsing and timing are performed in Blood.
use crate::splitter_api::{Direct, Index, Stream};
unsafe extern "C" {
    fn redux_demux_dvr_start(data:*const u8,len:usize,state:*mut u64,state_len:usize,meta:*mut u64,meta_len:usize)->u32;
    fn redux_demux_dvr_next(data:*const u8,len:usize,state:*mut u64,state_len:usize,out:*mut u64,out_len:usize)->u32;
    fn redux_demux_dvr_cctv_start(data:*const u8,len:usize,state:*mut u64,state_len:usize,meta:*mut u64,meta_len:usize)->u32;
    fn redux_demux_dvr_cctv_next(data:*const u8,len:usize,state:*mut u64,state_len:usize,out:*mut u64,out_len:usize)->u32;
    fn redux_demux_dvr_hxvs_start(data:*const u8,len:usize,state:*mut u64,state_len:usize,meta:*mut u64,meta_len:usize)->u32;
    fn redux_demux_dvr_hxvs_next(data:*const u8,len:usize,state:*mut u64,state_len:usize,out:*mut u64,out_len:usize)->u32;
}
pub fn direct(data:&[u8])->Option<Direct> {
    if data.starts_with(b"luo ") { return direct_cctv(data); }
    if data.starts_with(b"HXVS") { return direct_hxvs(data); }
    let mut state=[0u64;12]; let mut meta=[0u64;8];
    if unsafe { redux_demux_dvr_start(data.as_ptr(),data.len(),state.as_mut_ptr(),state.len(),meta.as_mut_ptr(),meta.len()) } != 1 { return None; }
    let video_codec=match state[10] { 2|4|8=>"h264",12=>"hevc",_=>return None };
    let mut streams=vec![Stream { kind:1,codec:video_codec.into(),width:u32::try_from(meta[0]).ok()?,height:u32::try_from(meta[1]).ok()?,frame_rate:(u32::try_from(meta[2]).ok()?,1),..Stream::default() }];
    if meta[3] == 1 {
        let codec=match meta[6] { 10|22=>"pcm_mulaw",14=>"pcm_alaw",_=>return None };
        streams.push(Stream { kind:2,codec:codec.into(),sample_rate:u32::try_from(meta[5]).ok()?,channels:u32::try_from(meta[4]).ok()?,bits:8,block_align:u32::try_from(meta[4]).ok()?,..Stream::default() });
    } else if meta[3] != 0 { return None; }
    let mut index=Index::new("dhav");
    loop {
        let mut record=[0u64;6];
        match unsafe { redux_demux_dvr_next(data.as_ptr(),data.len(),state.as_mut_ptr(),state.len(),record.as_mut_ptr(),record.len()) } {
            1 => {
                let stream=i32::try_from(record[0]).ok()?;
                if usize::try_from(stream).ok()? >= streams.len() || record[5]>1 { return None; }
                let offset=usize::try_from(record[1]).ok()?; let size=usize::try_from(record[2]).ok()?;
                data.get(offset..offset.checked_add(size)?)?;
                let pts=i64::try_from(record[3]).ok()?;
                index.push(stream,offset,size,pts,pts,i64::try_from(record[4]).ok()?,record[5]==1)?;
            },
            2 => break,
            _ => return None,
        }
    }
    let mut d=Direct::new(index,streams);
    d.duration_us=i64::try_from(meta[7]).ok()?;
    Some(d)
}
fn direct_hxvs(data:&[u8])->Option<Direct> {
    let mut state=[0u64;12]; let mut meta=[0u64;8];
    if unsafe { redux_demux_dvr_hxvs_start(data.as_ptr(),data.len(),state.as_mut_ptr(),state.len(),meta.as_mut_ptr(),meta.len()) } != 1 { return None; }
    let mut streams=vec![Stream { kind:1,codec:"h264".into(),frame_rate:(1000,u32::try_from(meta[0]).ok()?),..Stream::default() }];
    if meta[1]==1 { streams.push(Stream { kind:2,codec:"pcm_alaw".into(),sample_rate:8000,channels:1,bits:8,block_align:1,..Stream::default() }); }
    else if meta[1]!=0 { return None; }
    let mut index=Index::new("hxvs");
    let mut pending:Option<(usize,usize,i64,i64,bool,Vec<u8>)>=None;
    loop {
        let mut r=[0u64;7];
        match unsafe { redux_demux_dvr_hxvs_next(data.as_ptr(),data.len(),state.as_mut_ptr(),state.len(),r.as_mut_ptr(),r.len()) } {
            1 => {
                let stream=usize::try_from(r[0]).ok()?; if stream>=streams.len() || r[5]>1 || r[6]>1 { return None; }
                let off=usize::try_from(r[1]).ok()?; let size=usize::try_from(r[2]).ok()?;
                let bytes=data.get(off..off.checked_add(size)?)?;
                let pts=i64::try_from(r[3]).ok()?; let duration=i64::try_from(r[4]).ok()?; let key=r[5]==1;
                if stream==1 {
                    if r[6]!=1 { return None; }
                    index.push(1,off,size,pts,pts,duration,key)?;
                } else {
                    if let Some((first,first_size,p,d,k,buf))=pending.as_mut() {
                        if (*p,*d,*k)!=(pts,duration,key) { return None; }
                        if buf.is_empty() { buf.extend_from_slice(data.get(*first..first.checked_add(*first_size)?)?); }
                        if buf.len().checked_add(size)?>64*1024*1024 { return None; }
                        buf.extend_from_slice(bytes);
                    } else { pending=Some((off,size,pts,duration,key,Vec::new())); }
                    if r[6]==1 {
                        let (first,first_size,p,d,k,buf)=pending.take()?;
                        if buf.is_empty() { index.push(0,first,first_size,p,p,d,k)?; }
                        else { index.owned(0,buf,p,p,d,k)?; }
                    }
                }
            },
            2 => { if pending.is_some() { return None; } break; },
            _=>return None,
        }
    }
    let mut d=Direct::new(index,streams); d.duration_us=i64::try_from(meta[2]).ok()?; Some(d)
}
fn direct_cctv(data:&[u8])->Option<Direct> {
    let mut state=[0u64;12]; let mut meta=[0u64;8];
    if unsafe { redux_demux_dvr_cctv_start(data.as_ptr(),data.len(),state.as_mut_ptr(),state.len(),meta.as_mut_ptr(),meta.len()) } != 1 { return None; }
    let stream=Stream { kind:1,codec:"h264".into(),width:u32::try_from(meta[0]).ok()?,height:u32::try_from(meta[1]).ok()?,frame_rate:(u32::try_from(meta[2]).ok()?,1),..Stream::default() };
    let mut index=Index::new("cctv");
    loop {
        let mut rec=[0u64;6];
        match unsafe { redux_demux_dvr_cctv_next(data.as_ptr(),data.len(),state.as_mut_ptr(),state.len(),rec.as_mut_ptr(),rec.len()) } {
            1 => {
                if rec[0]!=0 || rec[5]>1 { return None; }
                let offset=usize::try_from(rec[1]).ok()?; let size=usize::try_from(rec[2]).ok()?;
                data.get(offset..offset.checked_add(size)?)?;
                let pts=i64::try_from(rec[3]).ok()?;
                index.push(0,offset,size,pts,pts,i64::try_from(rec[4]).ok()?,rec[5]==1)?;
            },
            2 => break,
            _=>return None,
        }
    }
    let mut d=Direct::new(index,vec![stream]); d.duration_us=i64::try_from(meta[3]).ok()?; Some(d)
}

#[cfg(test)]
mod tests {
    use super::direct;
    fn record(typ:u8,pts:u16,ext:&[u8],data:&[u8])->Vec<u8> {
        let size=(32+ext.len()+data.len()) as u32;
        let mut p=vec![0u8;24]; p[..4].copy_from_slice(b"DHAV"); p[4]=typ;
        p[12..16].copy_from_slice(&size.to_le_bytes()); p[20..22].copy_from_slice(&pts.to_le_bytes()); p[22]=ext.len() as u8;
        p.extend_from_slice(ext); p.extend_from_slice(data); p.extend_from_slice(b"dhav"); p.extend_from_slice(&size.to_le_bytes()); p
    }
    #[test]
    fn dhav_indexes_audio_video_and_rejects_bad_footer() {
        let mut b=record(0xfd,1000,&[0x80,0,8,6,0x81,0,2,5],&[0,0,1,0x67,0,0,1,0x68,0,0,1,0x65,0xc0]);
        b.extend(record(0xf0,1100,&[0x83,1,0x0e,0],&[0xd5;1600]));
        let d=direct(&b).unwrap();
        assert_eq!(d.index.packets.len(),2); assert_eq!(d.streams.len(),2); assert_eq!(d.duration_us,200000);
        assert_eq!((d.streams[0].codec.as_str(),d.streams[0].width,d.streams[0].height),("h264",64,48));
        assert_eq!((d.streams[1].codec.as_str(),d.streams[1].sample_rate,d.streams[1].channels),("pcm_alaw",8000,1));
        assert_eq!((d.index.packets[0].pts,d.index.packets[1].pts),(0,0));
        let second=d.index.packets[1].offset-28;
        b[second+16]=1; assert!(direct(&b).is_some());
        let n=b.len(); b[n-8]=0; assert!(direct(&b).is_none());
    }
    #[test]
    fn dhav_hevc_idr_and_cctv_index() {
        let hevc=[0,0,1,64,1,0,0,1,66,1,0,0,1,68,1,0,0,1,40,1,128];
        let mut b=record(0xfd,1000,&[0x80,0,8,6,0x81,0,12,5],&hevc);
        let d=direct(&b).unwrap(); assert_eq!(d.streams[0].codec,"hevc"); assert_eq!(d.index.packets.len(),1);
        b[32+18]=2; assert!(direct(&b).is_none());
        let mut c=vec![0u8;8192]; c[..4].copy_from_slice(b"luo "); c[8188..8192].copy_from_slice(b" oul");
        let frame=[0,0,1,0x67,0,0,1,0x68,0,0,1,0x65,0xc0];
        let mut h=[0u8;128]; h[..4].copy_from_slice(b"liu ");
        for (at,value) in [(4,7u32),(8,64),(12,48),(16,5),(36,1),(52,9),(60,frame.len() as u32)] { h[at..at+4].copy_from_slice(&value.to_le_bytes()); }
        h[124..128].copy_from_slice(b" uil"); c.extend_from_slice(&h); c.extend_from_slice(&frame);
        let d=direct(&c).unwrap(); assert_eq!(d.index.format,"cctv"); assert_eq!(d.streams[0].codec,"h264");
        assert_eq!((d.index.packets[0].offset,d.index.packets[0].pts,d.duration_us),(8320,0,200000));
        c[8192+124]=0; assert!(direct(&c).is_none());
    }
    #[test]
    fn hxvs_combines_fragments_and_unwraps_timestamps() {
        fn rec(typ:&[u8;4], pts:u32, key:u32, body:&[u8])->Vec<u8> {
            let mut b=Vec::from(&typ[..]); b.extend_from_slice(&(body.len() as u32).to_le_bytes());
            b.extend_from_slice(&pts.to_le_bytes()); b.extend_from_slice(&key.to_le_bytes()); b.extend_from_slice(body); b
        }
        let first=[0,0,1,0x67,0,0,1,0x68,0,0,1,0x65,0xc0];
        let next=[0,0,1,0x41,0xc0];
        let mut b=Vec::from(&b"HXVS\0\0\0\0\0\0\0\0\0\0\0\0"[..]);
        b.extend(rec(b"HXVF",0xfffffff0,1,&first[..5])); b.extend(rec(b"HXVF",0xfffffff0,1,&first[5..]));
        b.extend(rec(b"HXAF",0xfffffff8,0,&[0,0,0,0,0xd5,0xd5]));
        b.extend(rec(b"HXVF",0x18,0,&next)); b.extend(rec(b"HXAF",0x20,0,&[0,0,0,0,0xd5,0xd5]));
        let d=direct(&b).unwrap(); assert_eq!(d.index.format,"hxvs");
        assert_eq!((d.streams[0].frame_rate,d.streams[1].codec.as_str()),((1000,40),"pcm_alaw"));
        assert_eq!((d.index.packets.len(),d.duration_us),(4,80000));
        assert_eq!(d.index.packets[0].payload.as_deref(),Some(&first[..]));
        assert_eq!((d.index.packets[2].pts,d.index.packets[3].pts),(40000,40000));
        b[20..24].copy_from_slice(&u32::MAX.to_le_bytes()); assert!(direct(&b).is_none());
    }
    #[test]
    fn hxvs_interleaves_audio_with_split_video() {
        fn rec(typ:&[u8;4],pts:u32,key:u32,body:&[u8])->Vec<u8> {
            let mut b=Vec::from(&typ[..]); b.extend_from_slice(&(body.len() as u32).to_le_bytes());
            b.extend_from_slice(&pts.to_le_bytes()); b.extend_from_slice(&key.to_le_bytes()); b.extend_from_slice(body); b
        }
        let first=[0,0,1,0x67,0,0,1,0x68,0,0,1,0x65,0xc0];
        let mut b=Vec::from(&b"HXVS\0\0\0\0\0\0\0\0\0\0\0\0"[..]);
        b.extend(rec(b"HXVF",1000,1,&first[..5]));
        b.extend(rec(b"HXAF",1100,0,&[0,0,0,0,0xd5,0xd5]));
        let second=b.len(); b.extend(rec(b"HXVF",1000,1,&first[5..]));
        b.extend(rec(b"HXVF",1040,0,&[0,0,1,0x41,0xc0]));
        let d=direct(&b).unwrap(); assert_eq!(d.index.packets.len(),3);
        assert_eq!(d.index.packets[0].stream,1);
        assert_eq!(d.index.packets[1].payload.as_deref(),Some(&first[..]));
        assert_eq!((d.index.packets[1].pts,d.index.packets[1].key,d.index.packets[2].pts),(0,true,40000));
        b[second+12]=0; assert!(direct(&b).is_none());
    }
}
