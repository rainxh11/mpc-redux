//! Real indexed AAC seek regression, including decoder and resampler history.
use crate::decode::{Cancel,Decoder,Frame};
use std::{fs,path::Path,process::Command};

fn collect(d:&mut Decoder)->(Vec<f32>,Vec<i64>) {
    let mut audio=Vec::new();let mut video=Vec::new();
    while let Some(frame)=d.next_frame().unwrap() {
        match frame {Frame::Audio{samples,..}=>audio.extend(samples),Frame::Video{timestamp_ms,..}=>video.push(timestamp_ms),_=>{}}
    }
    (audio,video)
}

fn open(path:&Path)->Decoder {
    let d=Decoder::open_media(path.to_str().unwrap(),&Cancel::default(),false).unwrap();
    assert!(d.direct_reader());d
}

fn same_audio(a:&[f32],b:&[f32],context:&str) {
    assert_eq!(a.len(),b.len(),"{context}: length");
    if let Some(i)=a.iter().zip(b).position(|(a,b)|a.to_bits()!=b.to_bits()) {
        panic!("{context}: sample {i} differs: {} != {}",a[i],b[i]);
    }
}

#[test]
#[ignore="requires REDUX_TEST_FFMPEG"]
fn indexed_mp4_aac_seek_reconstructs_decoder_and_resampler_history() {
    let _blood=crate::BloodThread::enter().unwrap();
    let dir=tempfile::tempdir().unwrap();
    let ff=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
    for rate in [8000,44100,48000,96000] { for noise in [false,true] { for video in [false,true] {
        let path=dir.path().join(format!("{rate}-{noise}-{video}.mp4"));
        let source=if noise {format!("anoisesrc=sample_rate={rate}:duration=1.2:seed=42")} else {format!("aevalsrc=0.3*sin(2*PI*431*t)|0.2*sin(2*PI*719*t):s={rate}:d=1.2")};
        let mut cmd=Command::new(&ff);cmd.args(["-v","error","-nostdin","-y","-f","lavfi","-i"]).arg(source);
        if video {cmd.args(["-itsoffset","0.24","-f","lavfi","-i","testsrc2=size=64x48:rate=10:duration=1.2","-c:v","libx264","-pix_fmt","yuv420p","-g","8"]);}
        cmd.args(["-c:a","aac","-ac","2","-ar"]).arg(rate.to_string());
        if !noise {cmd.args(["-aac_pns","0"]);}
        let result=cmd.arg(&path).output().unwrap();assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
        let bytes=fs::read(&path).unwrap();let direct=super::direct_timed(&bytes).unwrap();
        let stream=direct.streams.iter().position(|s|s.codec=="aac").unwrap();
        let packets:Vec<_>=direct.index.packets.iter().filter(|p|p.stream as usize==stream).collect();
        assert!(packets.len()>2 && packets[0].pts<0 && packets[0].skip>0);
        let reference=Command::new(&ff).args(["-v","error","-nostdin","-i"]).arg(&path)
            .args(["-map","0:a:0","-f","f32le","-ac","2","-ar","48000","-"]).output().unwrap();
        assert!(reference.status.success(),"{}",String::from_utf8_lossy(&reference.stderr));
        let expected:Vec<f32>=reference.stdout.chunks_exact(4).map(|v|f32::from_le_bytes(v.try_into().unwrap())).collect();
        let mut warm=open(&path);let (linear,_)=collect(&mut warm);same_audio(&linear,&expected,&format!("linear {rate} {noise} {video}"));
        for ms in [500,0,800,100,2000,0,500] {
            warm.seek(ms).unwrap();let got=collect(&mut warm);
            let mut fresh=open(&path);fresh.seek(ms).unwrap();let clean=collect(&mut fresh);
            same_audio(&got.0,&clean.0,&format!("fresh/warm {rate} {noise} {video} at {ms}"));
            assert_eq!(got.1,clean.1,"video alignment {rate} {noise} {video} at {ms}");
            let start=(ms as usize*48*2).min(linear.len());
            same_audio(&got.0,&linear[start..],&format!("linear suffix {rate} {noise} {video} at {ms}"));
        }
    }}}
}

#[test]
#[ignore="requires REDUX_TEST_FFMPEG"]
fn indexed_mp4_alac_seek_matches_continuous_ffmpeg_samples() {
    let _blood=crate::BloodThread::enter().unwrap();
    let dir=tempfile::tempdir().unwrap();let ff=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
    for rate in [8000,44100,48000,88200,96000] {
        let path=dir.path().join(format!("alac-{rate}.m4a"));
        let source=format!("anoisesrc=sample_rate={rate}:duration=4.013:seed=314159");
        let made=Command::new(&ff).args(["-v","error","-nostdin","-y","-f","lavfi","-i",&source,"-ac","2","-c:a","alac","-sample_fmt","s16p"]).arg(&path).output().unwrap();
        assert!(made.status.success(),"{}",String::from_utf8_lossy(&made.stderr));
        let reference=Command::new(&ff).args(["-v","error","-nostdin","-i"]).arg(&path).args(["-map","0:a:0","-f","f32le","-ac","2","-ar","48000","-"]).output().unwrap();
        assert!(reference.status.success(),"{}",String::from_utf8_lossy(&reference.stderr));
        let expected:Vec<f32>=reference.stdout.chunks_exact(4).map(|b|f32::from_le_bytes(b.try_into().unwrap())).collect();
        let mut decoder=open(&path);let (linear,_)=collect(&mut decoder);same_audio(&linear,&expected,&format!("ALAC {rate} linear"));
        for ms in [0,1,17,777,1000,3001,3999,4013,4014,5000,777,1,0] {
            decoder.seek(ms).unwrap_or_else(|e|panic!("ALAC {rate} seek {ms}: {e}"));
            let mut got=Vec::new();let mut timestamp=None;
            while let Some(frame)=decoder.next_frame().unwrap() {
                if let Frame::Audio{samples,timestamp_ms}=frame {
                    if !samples.is_empty() && timestamp.is_none() {timestamp=Some(timestamp_ms)}
                    got.extend(samples);
                }
            }
            let first=(ms as usize*96).min(expected.len());
            same_audio(&got,&expected[first..],&format!("ALAC {rate} seek {ms}"));
            if !got.is_empty() {
                assert_eq!(timestamp,Some(ms),"ALAC {rate} seek timestamp");
                unsafe extern "C" { fn redux_graph_audio_limit(pts:i64,position:i64,target:i64,frames:i64,buffered:i64,rate:i64,limit:i64)->i64; }
                assert_eq!(unsafe{redux_graph_audio_limit(ms,ms,ms,(got.len()/2) as i64,0,100,7200)},0,"presentation re-trim");
            }
        }
    }
}
