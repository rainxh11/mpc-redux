//! AVI packet and direct-open adapters. Format policy and parsing are in Blood.
use crate::splitter_api::{Direct, Index, Stream, LIMIT, UNKNOWN};

unsafe extern "C" {
    fn redux_demux_avi_parse(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u64;
    fn redux_demux_avi_parse_direct(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u64;
    fn redux_demux_avi_direct(data: *const u8, len: usize, packets: *const u64, packets_len: usize, out: *mut u64, out_len: usize) -> u64;
    fn redux_avi_ac3_iec(data:*const u8, len:usize, carrier:u64, start:i64, output:*mut u8, output_len:usize, rows:*mut i64, rows_len:usize)->u64;
    fn redux_avi_ac3_pes(data:*const u8, len:usize, out:*mut u64, out_len:usize)->u32;
    fn redux_avi_ac3_write_pes(data:*const u8, len:usize, kind:u32, pack:u32, out:*mut u8, out_len:usize)->u64;
    fn redux_avi_ac3_probe_stream(data:*const u8, len:usize, packets:*const u64, packets_len:usize, stream:u64, meta:*const u64, meta_len:usize)->u32;
    fn redux_avi_ac3_from_avi(data:*const u8, len:usize, packets:*const u64, packets_len:usize, stream:u64, rate:u64, bytes:*mut u8, bytes_len:usize, records:*mut i64, records_len:usize, meta:*mut u64, meta_len:usize)->u32;
    fn redux_avi_ac3_scan(data:*const u8,len:usize)->u32;
}

/// Allows the caller to prevent fallback to PCM when an IEC carrier was
/// recognized but is malformed or the reconstructed decoder failed to open.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum CarrierStatus { NotCarrier, Valid, Invalid, Unknown }

struct CarrierPlan { stream:usize, bytes:Vec<u8>, records:Vec<i64>, channels:u32, mask:u64, codec:&'static str }

fn carrier_plan(data:&[u8],packets:&[u64],streams:&[Stream],meta:&[u64])->Result<Option<CarrierPlan>,()> {
    let mut plan=None;
    for (stream,desc) in streams.iter().enumerate() {
        match unsafe { redux_avi_ac3_probe_stream(data.as_ptr(),data.len(),packets.as_ptr(),packets.len(),stream as u64,meta.as_ptr(),meta.len()) } {
            0 => continue,
            1 if plan.is_none() => {},
            _ => return Err(())
        }
        let cap=(data.len()/2048).min(LIMIT);
        if cap==0 {return Err(())}
        let mut bytes=vec![0u8;data.len()];
        let mut records=vec![0i64;cap.checked_mul(6).ok_or(())?];
        let mut meta=[0u64;4];
        if unsafe { redux_avi_ac3_from_avi(data.as_ptr(),data.len(),packets.as_ptr(),packets.len(),stream as u64,u64::from(desc.sample_rate),bytes.as_mut_ptr(),bytes.len(),records.as_mut_ptr(),records.len(),meta.as_mut_ptr(),meta.len()) } != 1 { return Err(()) }
        let count=usize::try_from(meta[0]).map_err(|_|())?;
        if count==0 || count>cap {return Err(())}
        records.truncate(count.checked_mul(6).ok_or(())?);
        let codec=match meta[1] {1=>"ac3",2=>"dca",_=>return Err(())};
        plan=Some(CarrierPlan {stream,bytes,records,channels:u32::try_from(meta[2]).map_err(|_|())?,mask:meta[3],codec});
    }
    Ok(plan)
}

fn apply_carrier(mut direct:Direct,plan:CarrierPlan)->Option<Direct> {
    let mut result=Index::new(direct.index.format);
    let mut records=plan.records.chunks_exact(6).peekable();
    for (slot,packet) in direct.index.packets.into_iter().enumerate() {
        if packet.stream!=i32::try_from(plan.stream).ok()? {
            if result.packets.len()>=LIMIT {return None}
            result.packets.push(packet);
        } else {
            while records.peek().is_some_and(|r|usize::try_from(r[5]).ok()==Some(slot)) {
                let r=records.next()?;
                let start=usize::try_from(r[0]).ok()?;
                let end=start.checked_add(usize::try_from(r[1]).ok()?)?;
                result.owned(i32::try_from(plan.stream).ok()?,plan.bytes.get(start..end)?.to_vec(),r[2],r[2],r[3],true)?;
            }
        }
    }
    if records.next().is_some() {return None}
    let stream=direct.streams.get_mut(plan.stream)?;
    stream.codec=plan.codec.into();
    stream.channels=plan.channels;
    stream.channel_mask=plan.mask;
    stream.bits=0;
    stream.block_align=0;
    stream.bit_rate=0;
    stream.codec_tag=0;
    stream.extradata.clear();
    direct.index=result;
    Some(direct)
}

/// A complete, independently validated AC-3 or DTS IEC 61937 carrier stream.
pub struct IecAudio { pub index: Index, pub codec: &'static str, pub sample_rate: u32 }

/// Unwrap a contiguous sequence of stereo 16-bit IEC 61937 carrier bytes.
/// Callers concatenate one AVI audio stream's chunks in file order before
/// invoking this explicit opt-in hook; ordinary PCM is never auto-promoted.
pub fn unwrap_iec61937(data:&[u8], carrier_rate:u32, start_us:i64)->Option<IecAudio> {
    if data.is_empty() || data.len()>256*1024*1024 { return None; }
    let cap=(data.len()/2048).min(LIMIT);
    if cap==0 { return None; }
    let mut bytes=vec![0u8;data.len()];
    let mut fields=vec![0i64;cap.checked_mul(5)?];
    let count=usize::try_from(unsafe { redux_avi_ac3_iec(data.as_ptr(),data.len(),u64::from(carrier_rate),start_us,bytes.as_mut_ptr(),bytes.len(),fields.as_mut_ptr(),fields.len()) }).ok()?;
    if count==0 || count>cap { return None; }
    let codec=match fields[4] {1=>"ac3",2=>"dca",_=>return None};
    let mut index=Index::new("avi-iec61937");
    for r in fields.chunks_exact(5).take(count) {
        if r[4]!=fields[4] { return None; }
        let start=usize::try_from(r[0]).ok()?;
        let end=start.checked_add(usize::try_from(r[1]).ok()?)?;
        index.owned(0,bytes.get(start..end)?.to_vec(),r[2],r[2],r[3],true)?;
    }
    Some(IecAudio {index,codec,sample_rate:carrier_rate})
}

/// Strip one validated MPEG-2 private-stream AC-3 or DTS PES packet.
pub fn unwrap_private_pes(data:&[u8])->Option<(&[u8], &'static str)> {
    let mut info=[0u64;3];
    if unsafe { redux_avi_ac3_pes(data.as_ptr(),data.len(),info.as_mut_ptr(),info.len()) } != 1 { return None; }
    let start=usize::try_from(info[0]).ok()?;
    let end=start.checked_add(usize::try_from(info[1]).ok()?)?;
    let codec=match info[2] {1=>"ac3",2=>"dca",_=>return None};
    Some((data.get(start..end)?,codec))
}

/// Wrap one elementary AC-3 or DTS payload in MPEG-2 private-stream headers.
/// A DVD pack header is added when requested. Input is capped at 65,520 bytes.
pub fn wrap_private_pes(data:&[u8], is_dts:bool, dvd_pack:bool)->Option<Vec<u8>> {
    if data.len()>65_520 { return None; }
    let mut bytes=vec![0u8;data.len().checked_add(if dvd_pack {35} else {21})?];
    let n=usize::try_from(unsafe { redux_avi_ac3_write_pes(data.as_ptr(),data.len(),if is_dts {2} else {1},u32::from(dvd_pack),bytes.as_mut_ptr(),bytes.len()) }).ok()?;
    if n==0 || n!=bytes.len() { return None; }
    Some(bytes)
}

fn rows(data: &[u8], direct:bool) -> Option<Vec<u64>> {
    if data.len() > 256 * 1024 * 1024 || data.len() < 12 { return None; }
    let capacity = (data.len() / 16).min(LIMIT);
    let mut rows = vec![0u64; capacity.checked_mul(7)?];
    let count = usize::try_from(unsafe { if direct { redux_demux_avi_parse_direct(data.as_ptr(), data.len(), rows.as_mut_ptr(), rows.len()) } else { redux_demux_avi_parse(data.as_ptr(), data.len(), rows.as_mut_ptr(), rows.len()) } }).ok()?;
    if count == 0 || count > capacity { return None; }
    rows.truncate(count.checked_mul(7)?);
    Some(rows)
}

fn index(data: &[u8], rows: &[u64]) -> Option<Index> {
    let mut index = Index::new("avi");
    for row in rows.chunks_exact(7) {
        let offset = usize::try_from(row[1]).ok()?;
        let size = usize::try_from(row[2]).ok()?;
        if offset.checked_add(size)? > data.len() { return None; }
        let pts = if row[3] == u64::MAX { UNKNOWN } else { i64::try_from(row[3]).ok()? };
        let dts = i64::try_from(row[4]).ok()?;
        index.push(i32::try_from(row[0]).ok()?, offset, size, pts, dts, i64::try_from(row[5]).ok()?, row[6] != 0)?;
    }
    Some(index)
}

pub fn parse(data: &[u8]) -> Option<Index> { index(data, &rows(data,false)?) }

fn direct_base(data: &[u8]) -> Option<(Direct,Vec<u64>,Vec<u64>)> {
    let packets = rows(data,true)?;
    let mut meta = vec![0u64; 2 + 100 * 18];
    let count = usize::try_from(unsafe { redux_demux_avi_direct(data.as_ptr(), data.len(), packets.as_ptr(), packets.len(), meta.as_mut_ptr(), meta.len()) }).ok()?;
    if count == 0 || count > 100 || meta[0] != count as u64 { return None; }
    let mut streams = Vec::with_capacity(count);
    for (id, row) in meta[2..2 + count * 18].chunks_exact(18).enumerate() {
        let codec = match row[1] { 1 => "mjpeg", 2 => "mpeg4", 11 => "pcm_u8", 12 => "pcm_s16le", 13 => "pcm_s24le", 14 => "pcm_s32le", 15 => "ac3", 16 => "aac", 17 => "mp3", _ => return None };
        let kind = i32::try_from(row[0]).ok()?;
        let extra_offset = usize::try_from(row[13]).ok()?;
        let extra_end = extra_offset.checked_add(usize::try_from(row[14]).ok()?)?;
        let extradata = data.get(extra_offset..extra_end)?.to_vec();
        let title_offset = usize::try_from(row[16]).ok()?;
        let title_end = title_offset.checked_add(usize::try_from(row[17]).ok()?)?;
        let title = std::str::from_utf8(data.get(title_offset..title_end)?).ok()?.to_owned();
        let u = |n: usize| u32::try_from(row[n]).ok();
        let (aspect, sample_rate, channels, channel_mask, time_base) = if kind == 1 {
            ((u(6)?, u(7)?), 0, 0, 0, (0, 0))
        } else if kind == 2 {
            ((0, 0), u(6)?, u(7)?, row[8], (1, u(6)?))
        } else { return None };
        streams.push(Stream {
            kind, codec: codec.into(), extradata, width: u(2)?, height: u(3)?,
            frame_rate: (u(4)?, u(5)?), aspect, sample_rate, channels, channel_mask,
            bits: u(9)?, block_align: u(10)?, bit_rate: row[11], codec_tag: u(12)?,
            time_base, title, id: i32::try_from(id).ok()?, ..Stream::default()
        });
    }
    Some((Direct { index: index(data, &packets)?, streams, origin_us: 0,
        duration_us: i64::try_from(meta[1]).ok()?, chapters: Vec::new() },packets,meta))
}

/// Direct AVI open promotes a complete, valid PCM carrier to compressed audio.
/// Ordinary PCM stays unchanged; recognized invalid carriers fail closed here.
pub fn direct(data:&[u8])->Option<Direct> {
    let (mut base,packets,meta)=direct_base(data)?;
    // The direct packetizer has already validated any AC-3 private PES. The
    // range itself is determined in Blood and still borrows the AVI input.
    for packet in &mut base.index.packets {
        let stream=base.streams.get(usize::try_from(packet.stream).ok()?)?;
        if stream.codec!="ac3" { continue; }
        let raw=data.get(packet.offset..packet.offset.checked_add(packet.size)?)?;
        if let Some((payload,codec))=unwrap_private_pes(raw) {
            if codec!="ac3" {return None}
            let shift=payload.as_ptr() as usize - raw.as_ptr() as usize;
            packet.offset=packet.offset.checked_add(shift)?;
            packet.size=payload.len();
        }
    }
    match carrier_plan(data,&packets,&base.streams,&meta).ok()? {
        None=>Some(base),
        Some(plan)=>apply_carrier(base,plan),
    }
}

/// `Unknown` means the ordinary bounded AVI reader itself could not describe
/// the file; it does not assert that falling back to PCM is safe.
pub fn carrier_status(data:&[u8])->CarrierStatus {
    let Some((base,packets,meta))=direct_base(data) else {
        return if unsafe {redux_avi_ac3_scan(data.as_ptr(),data.len())} != 0 {CarrierStatus::Invalid} else {CarrierStatus::Unknown}
    };
    match carrier_plan(data,&packets,&base.streams,&meta) {
        Ok(None)=>CarrierStatus::NotCarrier,
        Ok(Some(_))=>CarrierStatus::Valid,
        Err(())=>CarrierStatus::Invalid,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_incomplete_and_non_avi_files() {
        let riff = b"RIFF\x04\0\0\0AVI ";
        for n in 0..=riff.len() {
            assert!(parse(&riff[..n]).is_none());
            assert!(direct(&riff[..n]).is_none());
        }
        assert!(direct(b"RIFF\x04\0\0\0WAVE").is_none());
    }

    #[test]
    fn ac3_pes_roundtrip_and_truncation() {
        let frame = [0x0b,0x77,1,2,3,4];
        for pack in [false,true] {
            let pes=wrap_private_pes(&frame,false,pack).unwrap();
            let (payload,codec)=unwrap_private_pes(&pes).unwrap();
            assert_eq!(payload,frame);
            assert_eq!(codec,"ac3");
            assert!(unwrap_private_pes(&pes[..pes.len()-1]).is_none());
        }
        assert!(wrap_private_pes(&frame,true,false).is_none());
        assert!(unwrap_iec61937(&[0;16],48000,0).is_none());
    }

    #[test]
    fn carrier_rebuild_keeps_interleaving_and_unchanged_packets() {
        let mut index=Index::new("avi");
        index.push(0,10,2,0,0,40_000,true).unwrap();
        index.push(1,12,4,0,0,21_333,true).unwrap();
        index.push(0,16,2,40_000,40_000,40_000,false).unwrap();
        index.push(1,18,4,21_333,21_333,21_333,true).unwrap();
        let original_video:Vec<_>=index.packets.iter().filter(|p|p.stream==0).cloned().collect();
        let base=Direct {index,streams:vec![Stream{kind:1,codec:"mpeg4".into(),..Default::default()},Stream{kind:2,codec:"pcm_s16le".into(),sample_rate:48000,channels:2,bits:16,..Default::default()}],origin_us:0,duration_us:80_000,chapters:vec![]};
        let plan=CarrierPlan {stream:1,bytes:vec![1,2,3,4],records:vec![0,2,0,32_000,1,1,2,2,32_000,32_000,1,3],channels:2,mask:3,codec:"ac3"};
        let rebuilt=apply_carrier(base,plan).unwrap();
        assert_eq!(rebuilt.index.packets.iter().map(|p|p.stream).collect::<Vec<_>>(),[0,1,0,1]);
        assert_eq!(rebuilt.index.packets.iter().filter(|p|p.stream==0).cloned().collect::<Vec<_>>(),original_video);
        assert_eq!(rebuilt.index.packets[1].payload.as_deref(),Some(&[1,2][..]));
        assert_eq!(rebuilt.index.packets[3].pts,32_000);
        assert_eq!(rebuilt.streams[1].codec,"ac3");
        assert_eq!(rebuilt.streams[1].bits,0);
    }
}
