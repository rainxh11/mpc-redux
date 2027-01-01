use super::*;
use std::{ffi::OsStr,fs,path::Path,process::Command};

fn scratch()->std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors()
        .find(|p|p.join("blood/package.blood").is_file())
        .expect("workspace root with blood/package.blood")
        .join(".cache/blood-avi-guard-tests")
}

fn ffmpeg(args:&[&OsStr])->std::process::Output {
    let binary=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG to the pinned FFmpeg executable");
    let out=Command::new(binary).args(["-hide_banner","-loglevel","error","-nostdin","-y","-filter_threads","1"]).args(args).output().expect("run FFmpeg");
    assert!(out.status.success(),"FFmpeg failed: {}",String::from_utf8_lossy(&out.stderr));
    out
}
fn make_carrier(dir:&Path)->(std::path::PathBuf,std::path::PathBuf) {
    let burst=dir.join("tone.spdif");
    let avi=dir.join("carrier.avi");
    ffmpeg(&["-f".as_ref(),"lavfi".as_ref(),"-i".as_ref(),
        "aevalsrc=0.15*sin(2*PI*440*t)|0.1*sin(2*PI*660*t):s=48000:c=stereo".as_ref(),
        "-t".as_ref(),"0.64".as_ref(),"-c:a".as_ref(),"ac3".as_ref(),"-b:a".as_ref(),"192k".as_ref(),
        "-threads".as_ref(),"1".as_ref(),"-f".as_ref(),"spdif".as_ref(),burst.as_os_str()]);
    mux_carrier(&burst,&avi);
    (burst,avi)
}
fn mux_carrier(burst:&Path,avi:&Path) {
    ffmpeg(&["-f".as_ref(),"lavfi".as_ref(),"-i".as_ref(),"testsrc2=size=64x64:rate=5:duration=1".as_ref(),
        "-f".as_ref(),"s16le".as_ref(),"-ar".as_ref(),"48000".as_ref(),"-ac".as_ref(),"2".as_ref(),"-i".as_ref(),burst.as_os_str(),
        "-c:v".as_ref(),"mpeg4".as_ref(),"-bf".as_ref(),"2".as_ref(),"-threads".as_ref(),"1".as_ref(),
        "-c:a".as_ref(),"pcm_s16le".as_ref(),"-shortest".as_ref(),"-f".as_ref(),"avi".as_ref(),avi.as_os_str()]);
}
fn collect_audio(decoder:&mut Decoder)->Vec<f32> {
    let mut pcm=Vec::new();
    while let Some(frame)=decoder.next_frame().expect("decode frame") {
        if let Frame::Audio{samples,..}=frame {pcm.extend(samples);}
        assert!(pcm.len()<1_000_000,"unexpected unbounded output");
    }
    pcm
}
fn decode_reference(path:&Path)->Vec<f32> {
    let out=ffmpeg(&["-i".as_ref(),path.as_os_str(),"-map".as_ref(),"0:a:0".as_ref(),
        "-ac".as_ref(),"2".as_ref(),"-ar".as_ref(),"48000".as_ref(),"-c:a".as_ref(),"pcm_f32le".as_ref(),
        "-f".as_ref(),"f32le".as_ref(),"pipe:1".as_ref()]);
    assert_eq!(out.stdout.len()%4,0);
    out.stdout.chunks_exact(4).map(|x|f32::from_le_bytes(x.try_into().unwrap())).collect()
}
fn assert_pcm_matches(actual:&[f32],expected:&[f32]) {
    assert!(actual.iter().chain(expected).all(|x|x.is_finite()),"non-finite decoded sample");
    assert!(!expected.is_empty() && expected.iter().any(|x|x.abs()>0.001),"fixture must carry a real signal");
    assert_eq!(actual.len(),expected.len(),"decoded sample count");
    let delta=actual.iter().zip(expected).map(|(a,b)|(a-b).abs()).fold(0f32,f32::max);
    assert!(delta<=0.00001,"decoded PCM largest error {delta}");
}

#[test]
#[ignore="requires REDUX_TEST_FFMPEG with the AC-3 encoder and SPDIF/AVI muxers"]
fn avi_iec_carrier_guard_end_to_end() {
    let _thread=crate::BloodThread::enter().expect("Blood thread");
    let root=scratch();
    fs::create_dir_all(&root).unwrap();
    let dir=tempfile::Builder::new().prefix("case-").tempdir_in(&root).unwrap();
    let (burst,avi)=make_carrier(dir.path());
    let path=avi.to_str().unwrap();
    let bytes=fs::read(&avi).unwrap();
    assert_eq!(crate::demux_avi::carrier_status(&bytes),crate::demux_avi::CarrierStatus::Valid);
    let expected=decode_reference(&burst);
    let mut decoder=Decoder::open_media(path,&Cancel::default(),false).expect("open valid carrier");
    assert!(decoder.direct_reader(),"IEC carrier must use the indexed direct reader");
    assert_eq!(decoder.splitter(),Some("avi"));
    assert!(decoder.metadata().tracks.iter().any(|t|t.kind==TrackKind::Audio && t.codec=="ac3"),"missing AC-3 stream");
    let actual=collect_audio(&mut decoder);
    assert_pcm_matches(&actual,&expected);
    decoder.seek(0).expect("seek to start");
    assert_pcm_matches(&collect_audio(&mut decoder),&expected);
    drop(decoder);

    let sync=[0x72,0xf8,0x1f,0x4e];
    let at=bytes.windows(sync.len()).position(|w|w==sync).expect("fixture IEC sync");
    let mut broken=bytes.clone();
    broken[at+4]=0xff;
    let damaged=dir.path().join("damaged.avi");
    fs::write(&damaged,&broken).unwrap();
    assert_eq!(crate::demux_avi::carrier_status(&broken),crate::demux_avi::CarrierStatus::Invalid);
    let err=Decoder::open_media(damaged.to_str().unwrap(),&Cancel::default(),false).err().expect("damaged IEC must not fall back to PCM");
    assert!(err.to_ascii_lowercase().contains("carrier"),"unexpected error: {err}");

    let truncated=dir.path().join("truncated.avi");
    let partial=&bytes[..at+100];
    fs::write(&truncated,partial).unwrap();
    assert_eq!(crate::demux_avi::carrier_status(partial),crate::demux_avi::CarrierStatus::Invalid);
    let err=Decoder::open_media(truncated.to_str().unwrap(),&Cancel::default(),false).err().expect("truncated IEC must not fall back to PCM");
    assert!(err.to_ascii_lowercase().contains("carrier"),"unexpected error: {err}");

    // Remux a partial final burst so RIFF and AVI indices remain valid.
    let mut partial_burst=fs::read(&burst).unwrap();
    partial_burst.truncate(partial_burst.len()-4);
    let incomplete=dir.path().join("incomplete.spdif");
    fs::write(&incomplete,partial_burst).unwrap();
    let incomplete_avi=dir.path().join("incomplete.avi");
    mux_carrier(&incomplete,&incomplete_avi);
    let incomplete_data=fs::read(&incomplete_avi).unwrap();
    assert_eq!(crate::demux_avi::carrier_status(&incomplete_data),crate::demux_avi::CarrierStatus::Invalid);
    let err=Decoder::open_media(incomplete_avi.to_str().unwrap(),&Cancel::default(),false).err().expect("partial final burst must not fall back to PCM");
    assert!(err.to_ascii_lowercase().contains("carrier"),"unexpected error: {err}");
}

#[test]
#[ignore="requires REDUX_TEST_FFMPEG with PCM and AVI muxers"]
fn avi_ordinary_pcm_stays_pcm_and_matches_ffmpeg() {
    let _thread=crate::BloodThread::enter().expect("Blood thread");
    let root=scratch();fs::create_dir_all(&root).unwrap();
    let dir=tempfile::Builder::new().prefix("pcm-").tempdir_in(&root).unwrap();
    let avi=dir.path().join("ordinary.avi");
    ffmpeg(&["-f".as_ref(),"lavfi".as_ref(),"-i".as_ref(),"testsrc2=size=64x64:rate=5:duration=0.6".as_ref(),
        "-f".as_ref(),"lavfi".as_ref(),"-i".as_ref(),"aevalsrc=0.15*sin(2*PI*330*t)|0.1*sin(2*PI*550*t):s=48000:c=stereo".as_ref(),
        "-t".as_ref(),"0.6".as_ref(),"-c:v".as_ref(),"mpeg4".as_ref(),"-bf".as_ref(),"0".as_ref(),"-threads".as_ref(),"1".as_ref(),
        "-c:a".as_ref(),"pcm_s16le".as_ref(),"-f".as_ref(),"avi".as_ref(),avi.as_os_str()]);
    let bytes=fs::read(&avi).unwrap();
    assert_eq!(crate::demux_avi::carrier_status(&bytes),crate::demux_avi::CarrierStatus::NotCarrier);
    let expected=decode_reference(&avi);
    let mut decoder=Decoder::open_media(avi.to_str().unwrap(),&Cancel::default(),false).expect("ordinary PCM open");
    assert!(decoder.direct_reader(),"ordinary PCM should retain the direct AVI path");
    assert!(decoder.metadata().tracks.iter().any(|t|t.kind==TrackKind::Audio && t.codec=="pcm_s16le"));
    assert_pcm_matches(&collect_audio(&mut decoder),&expected);
}

#[test]
#[ignore="requires REDUX_TEST_FFMPEG with AVI, MPEG-4, AAC, MP3, AC-3 and PCM encoders"]
fn avi_compressed_audio_duration_and_rewind_match_reference() {
    let _thread=crate::BloodThread::enter().expect("Blood thread");
    let root=scratch();fs::create_dir_all(&root).unwrap();
    let dir=tempfile::Builder::new().prefix("avi-timing-").tempdir_in(&root).unwrap();
    for codec in ["aac","libmp3lame","ac3","pcm_s16le"] {
        let path=dir.path().join(format!("{codec}.avi"));
        ffmpeg(&["-f".as_ref(),"lavfi".as_ref(),"-i".as_ref(),"testsrc2=size=64x64:rate=10:duration=0.8".as_ref(),
            "-f".as_ref(),"lavfi".as_ref(),"-i".as_ref(),"anoisesrc=r=48000:d=1.2:seed=1".as_ref(),
            "-map".as_ref(),"0:v".as_ref(),"-map".as_ref(),"1:a".as_ref(),"-c:v".as_ref(),"mpeg4".as_ref(),
            "-bf".as_ref(),"2".as_ref(),"-threads".as_ref(),"1".as_ref(),"-c:a".as_ref(),codec.as_ref(),
            "-f".as_ref(),"avi".as_ref(),path.as_os_str()]);
        let name=path.to_str().unwrap();
        let mut reference=Decoder::open_options(name,&Cancel::default(),false).unwrap();
        let mut direct=Decoder::open_media(name,&Cancel::default(),false).unwrap();
        assert!(direct.direct_reader(),"{codec} should use AVI direct mode");
        assert_eq!(direct.metadata().duration_ms,reference.metadata().duration_ms,"{codec} duration");
        reference.select_track(TrackKind::Audio,Some(1)).unwrap();direct.select_track(TrackKind::Audio,Some(1)).unwrap();
        let expected=collect_audio(&mut reference);let actual=collect_audio(&mut direct);
        assert!(!expected.is_empty(),"{codec} decoded no audio");
        assert!(actual==expected,"{codec} initial decoded samples differ");
        direct.seek(0).unwrap();assert!(collect_audio(&mut direct)==actual,"{codec} rewind differs from fresh decode");
    }
}

#[test]
#[ignore="requires REDUX_TEST_FFMPEG with AVI, MPEG-4, AAC and AC-3 encoders"]
fn avi_aac_and_ac3_tracks_match_reference() {
    let _thread=crate::BloodThread::enter().expect("Blood thread");
    let root=scratch();fs::create_dir_all(&root).unwrap();
    let dir=tempfile::Builder::new().prefix("avi-aac-ac3-").tempdir_in(&root).unwrap();
    let path=dir.path().join("mixed.avi");
    ffmpeg(&["-f".as_ref(),"lavfi".as_ref(),"-i".as_ref(),"testsrc2=size=64x64:rate=10:duration=0.8".as_ref(),
        "-f".as_ref(),"lavfi".as_ref(),"-i".as_ref(),"anoisesrc=r=48000:d=0.8:seed=1".as_ref(),
        "-f".as_ref(),"lavfi".as_ref(),"-i".as_ref(),"anoisesrc=r=44100:d=0.8:seed=2".as_ref(),
        "-map".as_ref(),"0:v".as_ref(),"-map".as_ref(),"1:a".as_ref(),"-map".as_ref(),"2:a".as_ref(),
        "-c:v".as_ref(),"mpeg4".as_ref(),"-bf".as_ref(),"2".as_ref(),"-threads".as_ref(),"1".as_ref(),
        "-c:a:0".as_ref(),"aac".as_ref(),"-c:a:1".as_ref(),"ac3".as_ref(),"-shortest".as_ref(),"-f".as_ref(),"avi".as_ref(),path.as_os_str()]);
    for track in [1,2] {
        let name=path.to_str().unwrap();
        let mut reference=Decoder::open_options(name,&Cancel::default(),false).unwrap();
        let mut direct=Decoder::open_media(name,&Cancel::default(),false).unwrap();
        assert!(direct.direct_reader(),"AAC/AC-3 fixture should use direct mode");
        assert_eq!(direct.metadata().duration_ms,reference.metadata().duration_ms);
        reference.select_track(TrackKind::Audio,Some(track)).unwrap();direct.select_track(TrackKind::Audio,Some(track)).unwrap();
        let expected=collect_audio(&mut reference);let actual=collect_audio(&mut direct);
        assert!(!expected.is_empty() && actual==expected,"track {track} decoded samples differ");
    }
}
