use super::*;
use std::{fs,thread,time::{Duration,Instant}};

fn wave() -> std::path::PathBuf {
    let dir=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.cache/blood-playback-queue-blood/fixtures");
    fs::create_dir_all(&dir).unwrap();
    let path=dir.join(format!("reset-{}.wav",std::process::id()));
    let samples=48_000u32*2*2;
    let mut wav=Vec::new();wav.extend_from_slice(b"RIFF");wav.extend_from_slice(&(36+samples).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&48_000u32.to_le_bytes());wav.extend_from_slice(&192_000u32.to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");wav.extend_from_slice(&samples.to_le_bytes());wav.resize(44+samples as usize,0);
    fs::write(&path,wav).unwrap();path
}
#[test]
fn decoder_pipeline_discards_stale_events_after_latest_seek() {
    let _blood=crate::BloodThread::enter().unwrap();
    let path=wave();
    let pipe=Pipeline::open(path.to_string_lossy().into_owned(),7,true,None,false).unwrap();
    let deadline=Instant::now()+Duration::from_secs(15);
    let selection=loop {
        if let Some(event)=pipe.poll() {match event {
            Event::Ready(opened)=>break opened.selection,
            Event::Failed(_,message)=>panic!("startup: {message}"),
            _=>{}
        }}
        assert!(Instant::now()<deadline,"decoder did not become ready");thread::sleep(Duration::from_millis(2));
    };
    assert!(selection.audio.is_some());
    assert!(pipe.reset(41,100,selection));
    assert!(pipe.reset(42,200,selection));
    assert!(pipe.reset(43,300,selection));
    let mut reselected=false;let mut decoded=false;
    while !(reselected && decoded) {
        if let Some(event)=pipe.poll() { match event {
            Event::Reselected(serial,..)=>{assert_eq!(serial,43);reselected=true;},
            Event::Decoded(serial,Frame::Audio{..},_,_)=>{assert_eq!(serial,43);decoded=true;},
            Event::End(serial)=>assert_eq!(serial,43),
            Event::Failed(_,message)=>panic!("decoder: {message}"),
            Event::VideoInfo(serial,..)|Event::Radio(serial,..)=>assert_eq!(serial,43),
            Event::Ready(_)|Event::Decoded(..)=>panic!("unexpected pipeline event"),
        }}
        assert!(Instant::now()<deadline,"latest seek did not produce audio");thread::sleep(Duration::from_millis(2));
    }
    assert!(selection_changed(None,Some(-1)));
    assert!(!selection_changed(Some(2),Some(2)));
    assert_eq!(unsafe{redux_playback_queue_seek_target(1,0,i64::MAX,1)},i64::MAX);
    assert_eq!(unsafe{redux_playback_queue_seek_target(1,1,5,5)},-1);
}

#[test]
#[ignore = "requires pinned FFmpeg with HEVC"]
fn raw_video_follows_frame_across_pipeline_seek() {
    let _blood=crate::BloodThread::enter().unwrap();
    let media=crate::fixtures::Media::new("raw-pipeline.mkv",&["-f","lavfi","-i","testsrc2=size=64x48:rate=4:duration=1,format=yuv420p10le","-c:v","libx265","-preset","ultrafast","-x265-params","log-level=error:pools=none:frame-threads=1:keyint=1:chromaloc=0:colorprim=9:transfer=16:colormatrix=9:range=limited","-color_trc","smpte2084","-color_primaries","bt2020","-colorspace","bt2020nc","-color_range","tv","-chroma_sample_location","left"]);
    let pipe=Pipeline::open(media.0.to_string_lossy().into_owned(),7,false,None,false).unwrap();
    let deadline=Instant::now()+Duration::from_secs(15);
    let selection=loop {
        if let Some(event)=pipe.poll() {match event {Event::Ready(opened)=>break opened.selection,Event::Failed(_,e)=>panic!("open: {e}"),_=>{}}}
        assert!(Instant::now()<deadline);thread::sleep(Duration::from_millis(2));
    };
    assert!(pipe.reset(51,0,selection));
    let deadline=Instant::now()+Duration::from_secs(15);
    loop {
        if let Some(event)=pipe.poll() {match event {
            Event::Decoded(serial,Frame::Video{timestamp_ms,width,height,bgra},_,Some(raw))=>{
                assert_eq!(serial,51);assert_eq!((width,height),(64,48));
                assert!(raw.materialized);assert_eq!(bgra,crate::video::render_raw_hdr(&raw).unwrap());
                crate::video::shutdown_renderer();
                assert_eq!((raw.width,raw.height,raw.timestamp_ms),(width,height,timestamp_ms));
                assert_eq!(raw.pixel_format,"yuv420p10le");assert_eq!(raw.planes.len(),3);break;
            },
            Event::Failed(_,e)=>panic!("decode: {e}"),_=>{}
        }}
        assert!(Instant::now()<deadline,"no raw video after seek");thread::sleep(Duration::from_millis(2));
    }
}

#[test]
#[ignore = "requires pinned FFmpeg with FFV1"]
fn sdr_pipeline_keeps_bgra_without_copying_raw_planes() {
    let _blood=crate::BloodThread::enter().unwrap();
    let media=crate::fixtures::Media::new("raw-sdr-pipeline.mkv",&["-f","lavfi","-i","testsrc2=size=64x48:rate=4:duration=1,format=yuv420p10le","-c:v","ffv1"]);
    let pipe=Pipeline::open(media.0.to_string_lossy().into_owned(),9,false,None,false).unwrap();
    let deadline=Instant::now()+Duration::from_secs(15);
    loop {
        if let Some(event)=pipe.poll() {match event {
            Event::Decoded(serial,Frame::Video{width,height,bgra,..},_,raw)=>{
                assert_eq!(serial,9);assert_eq!((width,height),(64,48));assert_eq!(bgra.len(),64*48*4);assert!(raw.is_none());break;
            },
            Event::Failed(_,e)=>panic!("decode: {e}"),_=>{}
        }}
        assert!(Instant::now()<deadline,"no SDR video");thread::sleep(Duration::from_millis(2));
    }
}
