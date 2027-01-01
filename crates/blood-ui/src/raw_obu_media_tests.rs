//! Generated raw AV1 OBU route, HDR metadata, presentation and seeking.
use crate::{decode::{Cancel, Decoder, Frame}, BloodThread};
use std::{fs, process::Command};

fn inject_hdr_metadata(input: &[u8]) -> Vec<u8> {
    // HDR content light level: MaxCLL 1000, MaxFALL 400; HDR mastering
    // display: fixed synthetic primaries, white point and luminance values.
    const CLL: &[u8] = &[0x2a,6,1,3,232,1,144,128];
    const MDCV: &[u8] = &[0x2a,26,2,0x33,0xc2,0x86,0xc4,0x1d,0x4c,0x0b,0xb8,0x84,0xd0,0x3e,0x80,0x3d,0x13,0x40,0x42,0,0x98,0x96,0x80,0,0,0,50,128];
    let mut out=Vec::new();let mut pos=0;let mut temporal=0;
    while pos<input.len() {
        let start=pos;let header=input[pos];pos+=1;
        assert_eq!(header&0x83,2);if header&4!=0 {pos+=1;}
        let mut size=0usize;let mut shift=0;
        loop {let byte=input[pos];pos+=1;size|=((byte&127) as usize)<<shift;shift+=7;assert!(shift<=28);if byte&128==0 {break}}
        let end=pos.checked_add(size).unwrap();assert!(end<=input.len());out.extend_from_slice(&input[start..end]);
        let typ=(header>>3)&15;
        if typ==2 {temporal+=1;if temporal==3 {out.extend_from_slice(CLL);}}
        if typ==1 && temporal==1 {out.extend_from_slice(MDCV);out.extend_from_slice(CLL);}
        pos=end;
    }
    assert!(temporal>=4);out
}
fn collect(d:&mut Decoder)->Vec<(i64,Vec<u8>)> {
    let mut frames=Vec::new();
    while let Some(f)=d.next_frame().expect("decode AV1") {
        let Frame::Video{timestamp_ms,width,height,bgra}=f else {panic!("unexpected nonvideo frame")};
        assert_eq!((width,height),(96,64));assert!(d.video_timestamp_known());
        frames.push((timestamp_ms,bgra));
    }
    frames
}
#[test]
#[ignore = "requires pinned FFmpeg and libaom AV1 encoder"]
fn av1_obu_with_hdr_metadata_uses_direct_reader_and_seeks() {
    let _runtime=BloodThread::enter().unwrap();
    let media=crate::fixtures::Media::new("metadata.obu",&[
        "-f","lavfi","-i","testsrc2=size=96x64:rate=25:duration=0.24",
        "-c:v","libaom-av1","-cpu-used","8","-row-mt","0","-lag-in-frames","0","-g","3","-f","obu",
    ]);
    let bytes=inject_hdr_metadata(&fs::read(&media.0).unwrap());fs::write(&media.0,&bytes).unwrap();
    let index=crate::demux_rawvideo::direct(&bytes).expect("supported OBU metadata");
    assert_eq!(index.streams[0].extradata,&bytes[2..50]);
    assert_eq!(index.index.packets.len(),6);
    assert_eq!(index.index.packets.iter().map(|p|p.pts).collect::<Vec<_>>(),vec![0,40000,80000,120000,160000,200000]);
    assert_eq!(index.index.packets.iter().filter(|p|p.key).count(),2);
    let reference=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").expect("REDUX_TEST_FFMPEG"))
        .args(["-hide_banner","-loglevel","error","-nostdin","-threads","1","-i"]).arg(&media.0)
        .args(["-map","0:v:0","-fps_mode","passthrough","-sws_flags","bilinear","-pix_fmt","bgra","-f","rawvideo","-threads","1","pipe:1"]).output().unwrap();
    assert!(reference.status.success(),"{}",String::from_utf8_lossy(&reference.stderr));
    let mut decoder=Decoder::open_media(media.0.to_str().unwrap(),&Cancel::default(),false).unwrap();
    assert!(decoder.direct_reader(),"AV1 used the FFmpeg demux fallback");assert_eq!(decoder.splitter(),Some("obu"));
    let baseline=collect(&mut decoder);assert_eq!(baseline.len(),6);assert_eq!(reference.stdout.len(),6*96*64*4);
    for (i,((time,pixels),expected)) in baseline.iter().zip(reference.stdout.chunks_exact(96*64*4)).enumerate() {
        assert_eq!(*time,i as i64*40);assert_eq!(pixels,expected,"frame {i}");
    }
    for target in [0,120,160] {
        decoder.seek(target).unwrap();assert!(decoder.direct_reader());
        let tail=collect(&mut decoder);let wanted=target/40;
        let at=tail.iter().position(|(t,_)|*t==target).expect("seek skipped requested picture");
        assert_eq!(&tail[at..],&baseline[wanted as usize..],"seek {target}");
    }
}
