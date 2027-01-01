//! Fail-closed adapter for the Blood ISO BMFF sample-table parser.
use crate::splitter_api::{Direct, Index, Stream, LIMIT, UNKNOWN};

#[cfg(test)]
#[path="mp4_seek_tests.rs"]
mod mp4_seek_tests;
#[cfg(test)]
#[path="mp4_cancel_tests.rs"]
mod mp4_cancel_tests;

unsafe extern "C" {
    fn redux_demux_mp4_parse(data:*const u8,len:usize,out:*mut i64,out_len:usize)->u64;
    fn redux_demux_mp4_count(data:*const u8,len:usize)->u64;
    fn redux_demux_mp4_direct(data:*const u8,len:usize,packets:*const i64,packets_len:usize,out:*mut i64,out_len:usize)->u32;
    fn redux_demux_mp4_chapters(data:*const u8,len:usize,out:*mut i64,out_len:usize)->u64;
    fn redux_demux_mp4_rotation(data:*const u8,len:usize,stream:u64)->u32;
    fn redux_demux_mp4_compact(data:*const u8,len:usize,records:*mut i64,records_len:usize)->u32;
    fn redux_demux_mp4_timebase_required(data:*const u8,len:usize,packets:*const i64,packets_len:usize,meta:*const i64,meta_len:usize)->u32;
}

fn index_and_records(data:&[u8])->Option<(Index,Vec<i64>)> {
    if data.len()>1024usize*1024*1024*1024 { return None; }
    let declared=usize::try_from(unsafe { redux_demux_mp4_count(data.as_ptr(),data.len()) }).ok()?;
    if declared==0 || declared>LIMIT { return None; }
    let mut records=vec![0i64; declared.checked_mul(9)?];
    let count=usize::try_from(unsafe { redux_demux_mp4_parse(data.as_ptr(),data.len(),records.as_mut_ptr(),records.len()) }).ok()?;
    if count==0 || count>declared { return None; }
    records.truncate(count.checked_mul(9)?);
    let mut index=Index::new("mp4");
    for row in records.chunks_exact(9) {
        let stream=i32::try_from(row[0]).ok()?;
        let offset=usize::try_from(row[1]).ok()?;
        let size=usize::try_from(row[2]).ok()?;
        if offset.checked_add(size)?>data.len() || !(0..=1).contains(&row[6]) { return None; }
        index.push(stream,offset,size,row[3],row[4],row[5],row[6]!=0)?;
        let packet=index.packets.last_mut()?;
        packet.skip=u32::try_from(row[7]).ok()?;
        packet.discard=u32::try_from(row[8]).ok()?;
    }
    Some((index,records))
}

pub fn parse(data:&[u8])->Option<Index> { Some(index_and_records(data)?.0) }

/// Safe without decoder packet-timebase integration; partial AAC skips fall back.
pub fn direct(data:&[u8])->Option<Direct> { direct_impl(data,false) }

/// Requires every decoder context to set pkt_timebase to its AVStream time base.
pub fn direct_timed(data:&[u8])->Option<Direct> { direct_impl(data,true) }

fn direct_impl(data:&[u8], timed:bool)->Option<Direct> {
    let (mut index,mut records)=index_and_records(data)?;
    if unsafe {redux_demux_mp4_compact(data.as_ptr(),data.len(),records.as_mut_ptr(),records.len())}!=1 {return None;}
    for (packet,row) in index.packets.iter_mut().zip(records.chunks_exact(9)) {
        packet.stream=i32::try_from(row[0]).ok()?;
    }
    let mut meta=[0i64;4+32*20];
    if unsafe { redux_demux_mp4_direct(data.as_ptr(),data.len(),records.as_ptr(),records.len(),meta.as_mut_ptr(),meta.len()) }!=1 { return None; }
    let timing=unsafe {redux_demux_mp4_timebase_required(data.as_ptr(),data.len(),records.as_ptr(),records.len(),meta.as_ptr(),meta.len())};
    if timing==0 || (timing==2 && !timed) {return None;}
    let count=usize::try_from(meta[0]).ok()?;
    if count==0 || count>32 { return None; }
    let mut streams=Vec::with_capacity(count);
    for row in meta[4..4+count*20].chunks_exact(20) {
        let codec=match row[1] {1=>"h264",2=>"hevc",3=>"aac",4=>"mov_text",5=>"alac",6=>"av1",_=>return None};
        let offset=usize::try_from(row[2]).ok()?;
        let size=usize::try_from(row[3]).ok()?;
        let extradata=data.get(offset..offset.checked_add(size)?)?.to_vec();
        let language=u32::try_from(row[14]).ok()?;
        let language=if language==0 {String::new()} else {String::from_utf8(vec![(language>>16) as u8,(language>>8) as u8,language as u8]).ok()?};
        let title_offset=usize::try_from(row[17]).ok()?;
        let title_size=usize::try_from(row[18]).ok()?;
        let title=std::str::from_utf8(data.get(title_offset..title_offset.checked_add(title_size)?)?).ok()?.to_owned();
        let sample_rate=u32::try_from(row[10]).ok()?;
        streams.push(Stream {
            kind:i32::try_from(row[0]).ok()?,codec:codec.to_owned(),extradata,
            width:u32::try_from(row[4]).ok()?,height:u32::try_from(row[5]).ok()?,
            frame_rate:(u32::try_from(row[6]).ok()?,u32::try_from(row[7]).ok()?),
            aspect:(u32::try_from(row[8]).ok()?,u32::try_from(row[9]).ok()?),
            sample_rate,channels:u32::try_from(row[11]).ok()?,channel_mask:u64::try_from(row[12]).ok()?,
            codec_tag:u32::try_from(row[13]).ok()?,language,title,default:row[15]==1,
            id:i32::try_from(row[16]).ok()?,time_base:if sample_rate>0 {(1,sample_rate)} else {(0,0)},
            ..Stream::default()
        });
    }
    if index.packets.iter().any(|packet|usize::try_from(packet.stream).map_or(true,|n|n>=count)) { return None; }
    let mut chapter_rows=[0i64;255*3];
    let chapter_count=usize::try_from(unsafe {redux_demux_mp4_chapters(data.as_ptr(),data.len(),chapter_rows.as_mut_ptr(),chapter_rows.len())}).ok()?.checked_sub(1)?;
    if chapter_count>255 { return None; }
    let mut chapters=Vec::with_capacity(chapter_count);
    for row in chapter_rows[..chapter_count*3].chunks_exact(3) {
        let offset=usize::try_from(row[1]).ok()?;
        let len=usize::try_from(row[2]).ok()?;
        let title=std::str::from_utf8(data.get(offset..offset.checked_add(len)?)?).ok()?.to_owned();
        chapters.push((row[0].checked_sub(meta[1])?,title));
    }
    Some(Direct {index,streams,origin_us:meta[1],duration_us:if meta[2]==0 {UNKNOWN} else {meta[2]},chapters})
}

/// Clockwise orientation of a canonical video track matrix, or None if unknown.
pub fn rotation(data:&[u8],stream:i32)->Option<i32> {
    if data.len()>1024usize*1024*1024*1024 {return None;}
    let stream=u64::try_from(stream).ok()?;
    let value=unsafe {redux_demux_mp4_rotation(data.as_ptr(),data.len(),stream)};
    match value {1=>Some(0),91=>Some(90),181=>Some(180),271=>Some(270),_=>None}
}

#[cfg(test)]
mod high_rate_tests {
    use super::*;
    use std::process::Command;
    #[test]
    #[ignore="requires REDUX_TEST_FFMPEG"]
    fn mp4_audio_rate_fields_match_codec_and_media_timescale() {
        let _blood=crate::BloodThread::enter().unwrap();
        let ff=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
        let dir=tempfile::tempdir().unwrap();
        for codec in ["aac","alac"] { for rate in [8000u32,32000,44100,48000,64000,88200,96000] {
            let path=dir.path().join(format!("{codec}-{rate}.m4a"));
            let source=format!("anoisesrc=sample_rate={rate}:duration=0.3:seed=43");
            let output=Command::new(&ff).args(["-v","error","-nostdin","-y","-f","lavfi","-i",&source,"-ac","2","-c:a",codec]).arg(&path).output().unwrap();
            assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
            let bytes=std::fs::read(&path).unwrap();
            let direct=direct_timed(&bytes).unwrap_or_else(||panic!("{codec} {rate} direct demux failed"));
            assert_eq!(direct.streams.len(),1);assert_eq!(direct.streams[0].codec,codec);assert_eq!(direct.streams[0].sample_rate,rate);
            assert!(!direct.index.packets.is_empty());
            let marker=if codec=="aac" {b"mp4a"} else {b"alac"};
            let stsd=bytes.windows(4).position(|x|x==b"stsd").unwrap();
            let relative=bytes[stsd+4..].windows(4).position(|x|x==marker).unwrap();
            let entry=stsd+4+relative;
            let field=u32::from_be_bytes(bytes[entry+28..entry+32].try_into().unwrap())>>16;
            assert_eq!(field,if rate>65535 {rate/2} else {rate});
            let mut bad=bytes.clone();bad[entry+28..entry+32].copy_from_slice(&(12345u32<<16).to_be_bytes());
            assert!(parse(&bad).is_none(),"{codec} {rate} mismatched sample-entry rate accepted");
            assert!(direct_timed(&bad).is_none());
            let mut bad=bytes.clone();let extra=&direct.streams[0].extradata;
            let find=bytes[entry..].windows(extra.len()).position(|x|x==extra).unwrap()+entry;
            if codec=="aac" {bad[find]^=1;} else {bad[find+35]^=1;}
            assert!(parse(&bad).is_none(),"{codec} {rate} mismatched codec rate accepted");
            assert!(direct_timed(&bad).is_none());
            let mut bad=bytes.clone();
            let mdhd=bytes.windows(4).position(|x|x==b"mdhd").unwrap();
            let scale=mdhd+if bytes[mdhd+4]==0 {16} else {24};
            bad[scale..scale+4].copy_from_slice(&(rate+1).to_be_bytes());
            assert!(parse(&bad).is_none(),"{codec} {rate} mismatched media timescale accepted");
            assert!(direct_timed(&bad).is_none());
            if codec=="alac" {
                let mut bad=bytes.clone();bad[find+12..find+16].fill(0);
                assert!(parse(&bad).is_none(),"zero ALAC frame length accepted");
            }
        }}
    }
}
