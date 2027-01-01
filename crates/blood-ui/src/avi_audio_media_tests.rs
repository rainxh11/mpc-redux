use super::*;
use std::{ffi::OsStr,fs,path::Path,process::Command};

fn scratch()->std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors()
        .find(|p|p.join("blood/package.blood").is_file())
        .expect("workspace root").join(".cache/blood-avi-compressed-actual")
}
fn ffmpeg(args:&[&OsStr]) {
    let binary=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG to pinned FFmpeg");
    let out=Command::new(binary).args(["-hide_banner","-loglevel","error","-nostdin","-y","-filter_threads","1"]).args(args).output().expect("run FFmpeg");
    assert!(out.status.success(),"FFmpeg: {}",String::from_utf8_lossy(&out.stderr));
}
fn fixture(path:&Path,first:&str,second:&str) {
    ffmpeg(&["-f".as_ref(),"lavfi".as_ref(),"-i".as_ref(),"testsrc2=size=64x64:rate=10:duration=1.2".as_ref(),
        "-f".as_ref(),"lavfi".as_ref(),"-i".as_ref(),"anoisesrc=r=48000:d=1.2:seed=21".as_ref(),
        "-f".as_ref(),"lavfi".as_ref(),"-i".as_ref(),"anoisesrc=r=44100:d=1.2:seed=42".as_ref(),
        "-map".as_ref(),"0:v".as_ref(),"-map".as_ref(),"1:a".as_ref(),"-map".as_ref(),"2:a".as_ref(),
        "-c:v".as_ref(),"mpeg4".as_ref(),"-bf".as_ref(),"2".as_ref(),"-threads".as_ref(),"1".as_ref(),
        "-c:a:0".as_ref(),first.as_ref(),"-c:a:1".as_ref(),second.as_ref(),"-shortest".as_ref(),
        "-f".as_ref(),"avi".as_ref(),path.as_os_str()]);
}
fn open(path:&Path,direct:bool)->Decoder {
    let p=path.to_str().unwrap();
    let d=if direct {Decoder::open_media(p,&Cancel::default(),false)} else {Decoder::open_options(p,&Cancel::default(),false)}.unwrap();
    if direct {assert!(d.direct_reader(),"expected direct AVI reader");}
    d
}
fn next(decoder:&mut Decoder)->Option<Frame> {decoder.next_frame().expect("decode frame")}
fn assert_frame(a:Option<Frame>,b:Option<Frame>,context:&str)->bool {
    match (a,b) {
        (None,None)=>false,
        (Some(Frame::Audio{timestamp_ms:t,samples:x}),Some(Frame::Audio{timestamp_ms:u,samples:y}))=>{
            assert_eq!(t,u,"{context} audio timestamp");assert!(x==y,"{context} audio samples");true
        },
        (Some(Frame::Video{timestamp_ms:t,width:w,height:h,bgra:x}),Some(Frame::Video{timestamp_ms:u,width:v,height:k,bgra:y}))=>{
            assert_eq!((t,w,h),(u,v,k),"{context} video timestamp/dimensions");assert!(x==y,"{context} video pixels");true
        },
        _=>panic!("{context}: different frame kinds or end of stream")
    }
}
fn select(d:&mut Decoder,index:i32) {
    d.select_track(TrackKind::Audio,Some(index)).expect("select audio");
    assert_eq!(d.selected_track(TrackKind::Audio),Some(index));
}

#[test]
#[ignore="requires REDUX_TEST_FFMPEG and the MPEG-4/AAC/MP3/AC-3/PCM encoders"]
fn avi_user_selected_tracks_and_midstream_switch() {
    let _thread=crate::BloodThread::enter().expect("Blood thread");
    let root=scratch();fs::create_dir_all(&root).unwrap();
    let dir=tempfile::Builder::new().prefix("selected-").tempdir_in(&root).unwrap();
    for (a,b) in [("aac","libmp3lame"),("ac3","pcm_s16le"),("aac","ac3"),("aac","pcm_s16le")] {
        let file=dir.path().join(format!("{a}-{b}.avi"));fixture(&file,a,b);
        let bytes=fs::read(&file).unwrap();
        let index=crate::demux_avi::direct(&bytes).expect("direct index");
        for (track,codec) in [(1,a),(2,b)] {
            let samples=match codec {"aac"=>Some(1024i64),"libmp3lame"=>Some(1152),"ac3"=>Some(1536),_=>None};
            if let Some(samples)=samples {
                let rate=i64::from(index.streams[track as usize].sample_rate);
                let first=index.index.packets.iter().find(|p|p.stream==track).expect("first audio packet");
                assert_eq!((first.pts,first.dts,first.duration),(0,0,(samples*1_000_000+rate/2)/rate),"{a}/{b} first packet on track {track}");
            }
        }
        for track in [1,2] {
            let mut reference=open(&file,false);let mut direct=open(&file,true);
            select(&mut reference,track);select(&mut direct,track);
            let mut n=0;let mut audio=0;let mut video=0;
            loop {
                let x=next(&mut reference);let y=next(&mut direct);
                if matches!(x,Some(Frame::Audio{..})) {audio+=1}
                if matches!(x,Some(Frame::Video{..})) {video+=1}
                if !assert_frame(x,y,&format!("{a}/{b} track {track}")) {break}
                n+=1;assert!(n<2000);
            }
            assert!(audio>0 && video>2,"fixture must contain audio and B-frame video");
        }
        let mut reference=open(&file,false);let mut direct=open(&file,true);
        select(&mut reference,1);select(&mut direct,1);
        for _ in 0..10 {assert!(assert_frame(next(&mut reference),next(&mut direct),"before switch"));}
        select(&mut reference,2);select(&mut direct,2);
        let mut n=0;let mut audio=0;
        loop {let x=next(&mut reference);let y=next(&mut direct);if matches!(x,Some(Frame::Audio{..})){audio+=1}
            if !assert_frame(x,y,&format!("{a}/{b} after switch")){break} n+=1;assert!(n<2000);}
        assert!(audio>0,"no audio from selected track after switch");
    }
}

#[test]
#[ignore="requires REDUX_TEST_FFMPEG"]
fn avi_audio_switch_preserves_b_frame_video() {
    let _thread=crate::BloodThread::enter().expect("Blood thread");
    let root=scratch();fs::create_dir_all(&root).unwrap();
    let dir=tempfile::Builder::new().prefix("continuity-").tempdir_in(&root).unwrap();
    fn videos(d:&mut Decoder)->Vec<(i64,Vec<u8>)> {
        let mut result=Vec::new();
        while let Some(frame)=next(d) {
            if let Frame::Video{timestamp_ms,bgra,..}=frame {result.push((timestamp_ms,bgra));}
        }
        result
    }
    for (first,second) in [("aac","libmp3lame"),("ac3","pcm_s16le"),("aac","ac3"),("aac","pcm_s16le")] {
        let file=dir.path().join(format!("{first}-{second}.avi"));fixture(&file,first,second);
        for step in [4,10,18,30] {
            let mut baseline=open(&file,true);let mut switched=open(&file,true);
            select(&mut baseline,1);select(&mut switched,1);
            for _ in 0..step {assert!(assert_frame(next(&mut baseline),next(&mut switched),"before switch"));}
            select(&mut switched,2);
            let expected=videos(&mut baseline);let actual=videos(&mut switched);
            assert!(expected==actual,"{first}/{second} at frame {step}: video differs ({} vs {})",expected.len(),actual.len());
        }
    }
}

#[test]
#[ignore="requires REDUX_TEST_FFMPEG with MPEG-4, AC-3 and PCM encoders"]
fn avi_idx1_first_chunk_origin_validates_and_seeks() {
    let _thread=crate::BloodThread::enter().expect("Blood thread");
    let root=scratch();fs::create_dir_all(&root).unwrap();
    let dir=tempfile::Builder::new().prefix("idx1-origin-").tempdir_in(&root).unwrap();
    let original=dir.path().join("original.avi");fixture(&original,"ac3","pcm_s16le");
    let mut bytes=fs::read(&original).unwrap();
    let u32le=|b:&[u8],p:usize|u32::from_le_bytes(b[p..p+4].try_into().unwrap()) as usize;
    let end=8+u32le(&bytes,4);assert!(end<=bytes.len());
    let mut pos=12;let mut idx=None;let mut movi=None;
    while pos<end {
        let size=u32le(&bytes,pos+4);let next=pos+8+size+(size&1);assert!(next<=end);
        if &bytes[pos..pos+4]==b"LIST" && size>=4 && &bytes[pos+8..pos+12]==b"movi" {movi=Some(pos+8)}
        if &bytes[pos..pos+4]==b"idx1" {idx=Some((pos+8,size));}
        pos=next;
    }
    let (index,size)=idx.expect("AVI idx1");let movi=movi.expect("AVI movi");assert_eq!(size%16,0);
    let first_offset=u32le(&bytes,index+8);assert_eq!(first_offset,4,"unexpected original idx1 origin");
    for e in (index..index+size).step_by(16) {
        let off=u32le(&bytes,e+8);let new=u32::try_from(off.checked_sub(4).unwrap()).unwrap();
        bytes[e+8..e+12].copy_from_slice(&new.to_le_bytes());
    }
    assert_eq!(u32le(&bytes,index+8),0);
    assert!(crate::demux_avi::direct(&bytes).is_some(),"first-chunk idx1 origin must open");
    let mut bad=bytes.clone();bad[index+8..index+12].copy_from_slice(&1u32.to_le_bytes());
    assert!(crate::demux_avi::parse(&bad).is_none(),"bad idx1 reference must be rejected");
    assert!(crate::demux_avi::direct(&bad).is_none(),"bad idx1 reference must not direct-open");
    let rebuilt=dir.path().join("first-origin.avi");fs::write(&rebuilt,&bytes).unwrap();
    fn video(d:&mut Decoder)->Vec<(i64,Vec<u8>)> {
        let mut frames=Vec::new();
        while frames.len()<3 {match next(d) {None=>break,Some(Frame::Video{timestamp_ms,bgra,..})=>frames.push((timestamp_ms,bgra)),_=>{}}}
        frames
    }
    for target in [0,350,750] {
        let mut reference=open(&rebuilt,false);let mut direct=open(&rebuilt,true);
        select(&mut reference,1);select(&mut direct,1);
        reference.seek(target).unwrap();direct.seek(target).unwrap();
        let a=video(&mut reference);let b=video(&mut direct);
        assert!(!a.is_empty() && a==b,"seek {target} produced different video frames");
    }
    assert!(movi<index);
}
