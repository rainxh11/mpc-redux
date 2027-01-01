//! Audio packet indexes, with direct opening for supported TTA and APE files.
use crate::splitter_api::{Direct, Index, Stream};
unsafe extern "C" {
    fn redux_demux_ape_start(data:*const u8,len:usize,state:*mut u64,state_len:usize)->u32;
    fn redux_demux_ape_next(data:*const u8,len:usize,state:*mut u64,state_len:usize,out:*mut u64,out_len:usize)->u32;
    fn redux_demux_ape_mpc8_start(data:*const u8,len:usize,state:*mut u64,state_len:usize)->u32;
    fn redux_demux_ape_mpc8_next(data:*const u8,len:usize,state:*mut u64,state_len:usize,out:*mut u64,out_len:usize)->u32;
    fn redux_demux_ape_mac_start(data:*const u8,len:usize,state:*mut u64,state_len:usize)->u32;
    fn redux_demux_ape_mac_next(data:*const u8,len:usize,state:*mut u64,state_len:usize,out:*mut u64,out_len:usize)->u32;
    fn redux_demux_ape_mpc7_start(data:*const u8,len:usize,state:*mut u64,state_len:usize)->u32;
    fn redux_demux_ape_mpc7_next(data:*const u8,len:usize,state:*mut u64,state_len:usize,out:*mut u64,out_len:usize)->u32;
    fn redux_demux_ape_tak_start(data:*const u8,len:usize,state:*mut u64,state_len:usize)->u32;
    fn redux_demux_ape_tak_next(data:*const u8,len:usize,state:*mut u64,state_len:usize,out:*mut u64,out_len:usize)->u32;
    fn redux_demux_ape_direct_info(data:*const u8,len:usize,out:*mut u64,out_len:usize)->u32;
}
/// Open the supported TTA and Monkey's Audio subsets without libavformat.
pub fn direct(data:&[u8])->Option<Direct> {
    let mut info=[0u64;9];
    if unsafe { redux_demux_ape_direct_info(data.as_ptr(),data.len(),info.as_mut_ptr(),info.len()) } != 1 { return None; }
    let index=parse(data)?;
    let codec=if info[0]==1 { "tta" } else if info[0]==2 { "ape" } else { return None };
    let mut extra=Vec::new();
    if info[0]==1 { extra.extend_from_slice(data.get(..22)?); }
    else {
        for &v in &info[6..9] { extra.extend_from_slice(&u16::try_from(v).ok()?.to_le_bytes()); }
    }
    let stream=Stream {
        kind:2, codec:codec.to_owned(), extradata:extra,
        sample_rate:u32::try_from(info[1]).ok()?, channels:u32::try_from(info[2]).ok()?,
        bits:u32::try_from(info[3]).ok()?, codec_tag:if info[0]==2 { u32::from_le_bytes(*b"APE ") } else { 0 },
        channel_mask:if info[0]==1 { match info[2] { 3=>0xb,4=>0x33,6=>0x3f,7=>0x13f,8=>0x6cf,_=>0 } } else { 0 },
        ..Stream::default()
    };
    let mut result=Direct::new(index,vec![stream]);
    result.duration_us=i64::try_from(info[5]).ok()?;
    Some(result)
}
/// Narrow APE trial admission. CRC validation is a required decoder preflight.
/// TTA remains on `direct` and does not pass through this gate.
pub fn direct_verified(data:&[u8])->Option<Direct> {
    if !data.starts_with(b"MAC ") { return None; }
    let result=direct(data)?;
    let stream=result.streams.first()?;
    if stream.codec!="ape" || stream.extradata.as_slice()!=[0x82,0x0f,0xd0,0x07,32,0] ||
        stream.bits!=16 || stream.channels!=2 || stream.sample_rate!=48000 ||
        result.index.packets.is_empty() || result.index.packets.len()>4 { return None; }
    let mut total=0u64;
    for p in &result.index.packets {
        let payload=p.payload.as_deref()?;
        let frames=u32::from_le_bytes(payload.get(..4)?.try_into().ok()?) as u64;
        if frames==0 || frames>294912 { return None; }
        total=total.checked_add(frames)?;
    }
    (total<=1_179_648).then_some(result)
}
pub fn parse(data:&[u8])->Option<Index> {
    let mut state=[0u64;8];
    let mpc8=data.starts_with(b"MPCK");
    let mpc7=data.starts_with(b"MP+");
    let tak=data.starts_with(b"tBaK");
    let mac=data.starts_with(b"MAC ");
    let ok=unsafe { if mpc8 { redux_demux_ape_mpc8_start(data.as_ptr(),data.len(),state.as_mut_ptr(),state.len()) } else if mpc7 { redux_demux_ape_mpc7_start(data.as_ptr(),data.len(),state.as_mut_ptr(),state.len()) } else if tak { redux_demux_ape_tak_start(data.as_ptr(),data.len(),state.as_mut_ptr(),state.len()) } else if mac { redux_demux_ape_mac_start(data.as_ptr(),data.len(),state.as_mut_ptr(),state.len()) } else { redux_demux_ape_start(data.as_ptr(),data.len(),state.as_mut_ptr(),state.len()) } };
    if ok != 1 { return None; }
    let mut index=Index::new(if mpc8 { "mpc8" } else if mpc7 { "mpc" } else if tak { "tak" } else if mac { "ape" } else { "tta" });
    loop {
        let mut rec=[0u64;6];
        match unsafe { if mpc8 { redux_demux_ape_mpc8_next(data.as_ptr(),data.len(),state.as_mut_ptr(),state.len(),rec.as_mut_ptr(),rec.len()) } else if mpc7 { redux_demux_ape_mpc7_next(data.as_ptr(),data.len(),state.as_mut_ptr(),state.len(),rec.as_mut_ptr(),rec.len()) } else if tak { redux_demux_ape_tak_next(data.as_ptr(),data.len(),state.as_mut_ptr(),state.len(),rec.as_mut_ptr(),rec.len()) } else if mac { redux_demux_ape_mac_next(data.as_ptr(),data.len(),state.as_mut_ptr(),state.len(),rec.as_mut_ptr(),rec.len()) } else { redux_demux_ape_next(data.as_ptr(),data.len(),state.as_mut_ptr(),state.len(),rec.as_mut_ptr(),rec.len()) } } {
            1 => {
                let offset=usize::try_from(rec[0]).ok()?;
                let size=usize::try_from(rec[1]).ok()?;
                let bytes=data.get(offset..offset.checked_add(size)?)?;
                let pts=i64::try_from(rec[2]).ok()?;
                let duration=i64::try_from(rec[3]).ok()?;
                if mac || mpc7 {
                    let mut payload=Vec::with_capacity(size.checked_add(if mac { 8 } else { 4 })?);
                    if mac {
                        payload.extend_from_slice(&u32::try_from(rec[4]).ok()?.to_le_bytes());
                        payload.extend_from_slice(&u32::try_from(rec[5]).ok()?.to_le_bytes());
                    } else { payload.extend_from_slice(&[u8::try_from(rec[4]).ok()?,0,0,0]); }
                    payload.extend_from_slice(bytes);
                    index.owned(0,payload,pts,pts,duration,true)?;
                } else { index.push(0,offset,size,pts,pts,duration,!tak || rec[4] == 1)?; }
            },
            2 => return Some(index),
            _ => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::direct;

    fn crc32(bytes:&[u8])->u32 {
        let mut crc=!0u32;
        for &byte in bytes {
            crc^=u32::from(byte);
            for _ in 0..8 { crc=(crc>>1) ^ (0xedb88320 & 0u32.wrapping_sub(crc&1)); }
        }
        !crc
    }
    #[test]
    fn tta_direct_exposes_decoder_header_and_rejects_bad_crc() {
        let mut data=Vec::new();
        data.extend_from_slice(b"TTA1");
        data.extend_from_slice(&1u16.to_le_bytes()); data.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(&16u16.to_le_bytes()); data.extend_from_slice(&48000u32.to_le_bytes());
        data.extend_from_slice(&1000u32.to_le_bytes());
        data.extend_from_slice(&crc32(&data).to_le_bytes());
        let table=4u32.to_le_bytes(); data.extend_from_slice(&table);
        data.extend_from_slice(&crc32(&table).to_le_bytes()); data.extend_from_slice(&0u32.to_le_bytes());
        let d=direct(&data).unwrap(); let s=&d.streams[0];
        assert_eq!((s.codec.as_str(),s.sample_rate,s.channels,s.bits),("tta",48000,1,16));
        assert_eq!(s.extradata,data[..22]); assert_eq!(d.duration_us,20833);
        assert_eq!((d.index.packets[0].offset,d.index.packets[0].size),(30,4));
        for (channels,mask) in [(3u16,0xbu64),(4,0x33),(6,0x3f),(7,0x13f),(8,0x6cf)] {
            let mut multi=data.clone(); multi[6..8].copy_from_slice(&channels.to_le_bytes());
            let crc=crc32(&multi[..18]); multi[18..22].copy_from_slice(&crc.to_le_bytes());
            assert_eq!(direct(&multi).unwrap().streams[0].channel_mask,mask);
        }
        let mut tag=[0u8;32]; tag[..8].copy_from_slice(b"APETAGEX");
        tag[8..12].copy_from_slice(&2000u32.to_le_bytes()); tag[12..16].copy_from_slice(&49u32.to_le_bytes());
        tag[16..20].copy_from_slice(&1u32.to_le_bytes());
        let mut chapter=data.clone(); chapter.extend_from_slice(&tag); chapter.extend_from_slice(&1u32.to_le_bytes());
        chapter.extend_from_slice(&0u32.to_le_bytes()); chapter.extend_from_slice(b"chapter\0"); chapter.push(0); chapter.extend_from_slice(&tag);
        assert!(super::parse(&chapter).is_some()); assert!(direct(&chapter).is_none());
        data[18]^=1; assert!(direct(&data).is_none());
    }
    #[test]
    fn ape_direct_copies_parameters_and_decoder_packet_prefix() {
        let mut data=vec![0u8;92];
        data[..4].copy_from_slice(b"MAC ");
        for (at,n) in [(4,3990u16),(52,2000),(54,32),(68,16),(70,2)] { data[at..at+2].copy_from_slice(&n.to_le_bytes()); }
        for (at,n) in [(8,52u32),(12,24),(16,4),(24,12),(56,73728),(60,1000),(64,1),(72,44100),(76,80)] { data[at..at+4].copy_from_slice(&n.to_le_bytes()); }
        let d=direct(&data).unwrap(); let s=&d.streams[0];
        assert_eq!((s.codec.as_str(),s.sample_rate,s.channels,s.bits,s.codec_tag),("ape",44100,2,16,u32::from_le_bytes(*b"APE ")));
        assert_eq!(s.extradata,[0x96,0x0f,0xd0,0x07,0x20,0]);
        assert_eq!(d.duration_us,22676);
        let packet=d.index.packets[0].payload.as_ref().unwrap();
        assert_eq!(&packet[..8],&[0xe8,0x03,0,0,0,0,0,0]); assert_eq!(&packet[8..],&data[80..]);
        data[52..54].copy_from_slice(&2010u16.to_le_bytes()); assert!(direct(&data).is_none());
    }
    #[test]
    fn verified_gate_accepts_only_the_narrow_legacy_shape() {
        let mut data=vec![0u8;76];
        data[..4].copy_from_slice(b"MAC ");
        for (at,n) in [(4,3970u16),(6,2000),(8,32),(10,2)] { data[at..at+2].copy_from_slice(&n.to_le_bytes()); }
        for (at,n) in [(12,48000u32),(24,2),(28,1),(32,40),(36,57)] { data[at..at+4].copy_from_slice(&n.to_le_bytes()); }
        assert!(super::direct_verified(&data).is_some());
        for (at,n) in [(4,3971u16),(6,1000),(8,40),(10,1)] {
            let mut bad=data.clone(); bad[at..at+2].copy_from_slice(&n.to_le_bytes());
            assert!(super::direct_verified(&bad).is_none());
        }
        data[12..16].copy_from_slice(&44100u32.to_le_bytes());
        assert!(super::direct_verified(&data).is_none());
        assert!(super::direct_verified(b"TTA1").is_none());
    }
}
