//! Real, locally generated ASF direct-reader playback and seek regressions.
use super::{Cancel, Decoder, Frame};
use std::{fs, path::PathBuf, process::Command};

fn fixture(codec: &str, audio_first: bool, negative_start: bool) -> (tempfile::TempDir, PathBuf) {
    let root = option_env!("CARGO_MANIFEST_DIR")
        .and_then(|p| std::path::Path::new(p).parent()?.parent())
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| std::env::current_dir().unwrap());
    let scratch = root.join(".cache/blood-asf-media-tests");
    fs::create_dir_all(&scratch).unwrap();
    let dir = tempfile::Builder::new().prefix("asf-").tempdir_in(scratch).unwrap();
    let path = dir.path().join("fixture.wmv");
    let mut cmd = Command::new(std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG"));
    cmd.args(["-nostdin", "-v", "error", "-y", "-filter_threads", "1",
        "-f", "lavfi", "-i", "testsrc2=size=96x64:rate=10:duration=2",
        "-f", "lavfi", "-i", "anoisesrc=color=white:sample_rate=48000:duration=2:seed=348",
        "-f", "lavfi", "-i", "anoisesrc=color=white:sample_rate=48000:duration=2:seed=349",
        "-filter_complex", "[1:a][2:a]amerge=inputs=2[a]"]);
    if audio_first { cmd.args(["-map", "[a]", "-map", "0:v"]); }
    else { cmd.args(["-map", "0:v", "-map", "[a]"]); }
    let output = cmd.args(["-c:v", codec, "-g", "5", "-c:a", "wmav2", "-ar", "48000",
        "-ac", "2", "-b:a", "128k", "-threads", "1"]).arg(&path).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    if negative_start {
        let mut bytes = fs::read(&path).unwrap();
        let guid = [0xa1, 0xdc, 0xab, 0x8c, 0x47, 0xa9, 0xcf, 0x11, 0x8e, 0xe4, 0x00, 0xc0, 0x0c, 0x20, 0x53, 0x65];
        let offset = bytes.windows(guid.len()).position(|w| w == guid).unwrap() + 80;
        let preroll = u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap());
        bytes[offset..offset + 8].copy_from_slice(&(preroll + 120).to_le_bytes());
        fs::write(&path, bytes).unwrap();
    }
    (dir, path)
}

#[derive(Debug, PartialEq)]
enum Output {
    Video(i64, u32, u32, Vec<u8>),
    Audio(i64, Vec<f32>),
}

fn collect(decoder: &mut Decoder) -> Vec<Output> {
    let mut out = Vec::new();
    while let Some(frame) = decoder.next_frame().unwrap() {
        out.push(match frame {
            Frame::Video { timestamp_ms, width, height, bgra } => Output::Video(timestamp_ms, width, height, bgra),
            Frame::Audio { timestamp_ms, samples } => Output::Audio(timestamp_ms, samples),
            Frame::Subtitle(_) => panic!("unexpected subtitle"),
        });
        assert!(out.len() < 1024, "unbounded decode");
    }
    out
}

#[test]
#[ignore = "requires pinned FFmpeg and the experimental static Blood decoder"]
fn multitrack_asf_direct_matches_decoder_and_seeks() {
    let _thread = crate::BloodThread::enter().unwrap();
    for (codec, audio_first, negative_start) in [("wmv2", false, false), ("wmv1", false, false), ("wmv2", true, false), ("wmv2", false, true)] {
        let (_dir, path) = fixture(codec, audio_first, negative_start);
        let name = path.to_str().unwrap();
        let data = fs::read(&path).unwrap();
        let index = crate::demux_asf::direct(&data).expect("ASF Blood packetizer rejected fixture");
        assert_eq!(index.streams.len(), 2);
        assert!(index.index.packets.iter().any(|p| p.key && index.streams[p.stream as usize].kind == 1));
        let mut reference = Decoder::open_options(name, &Cancel::default(), false).unwrap();
        let mut direct = Decoder::open_media(name, &Cancel::default(), false).unwrap();
        assert!(direct.direct_reader(), "ASF fell back to FFmpeg demuxing");
        assert_eq!(direct.splitter(), Some("asf"));
        assert!(direct.seekable());
        assert_eq!(direct.origin_ms(), reference.origin_ms());
        if negative_start { assert!(direct.origin_ms() < 0); }
        assert_eq!(direct.metadata().duration_ms, reference.metadata().duration_ms);
        for target in [None, Some(0), Some(225), Some(600), Some(1150), Some(0)] {
            if let Some(ms) = target { reference.seek(ms).unwrap(); direct.seek(ms).unwrap(); }
            let mut want = collect(&mut reference);
            let mut got = collect(&mut direct);
            if target.is_none() {
                assert!(direct.keyframes().len() >= 2, "{codec}: missing video keyframes");
                assert_eq!(direct.keyframes(), reference.keyframes());
            }
            // Demuxers may return different preroll before the requested time.
            // Presentation drops those complete frames, then both paths must agree.
            if let Some(ms) = target {
                let visible = |f: &Output| match f { Output::Video(t, ..) | Output::Audio(t, ..) => *t >= ms };
                want.retain(visible);
                got.retain(visible);
            }
            assert!(got.iter().any(|f| matches!(f, Output::Video(..))), "{codec} {target:?} no video");
            assert!(got.iter().any(|f| matches!(f, Output::Audio(_, samples) if samples.iter().any(|v| *v != 0.0))), "{codec} {target:?} no audio");
            assert!(got.iter().any(|f| matches!(f, Output::Audio(_, samples) if samples.chunks_exact(2).any(|s| s[0] != s[1]))), "{codec} {target:?} lost stereo separation");
            assert_eq!(got.len(), want.len(), "{codec} audio_first={audio_first} seek={target:?} frame count");
            for (i, (actual, expected)) in got.iter().zip(&want).enumerate() {
                assert!(actual == expected, "{codec} audio_first={audio_first} seek={target:?} frame {i} differs");
            }
        }
    }
}

#[test]
#[ignore = "requires pinned FFmpeg libx264 and the experimental static Blood decoder"]
fn hxvs_interleaved_fragments_decode_and_seek() {
    fn run(args: &[&str]) -> Vec<u8> {
        let result=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG"))
            .args(["-nostdin","-v","error"]).args(args).output().unwrap();
        assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr)); result.stdout
    }
    fn rec(out:&mut Vec<u8>, kind:&[u8;4], pts:u32, key:u32, body:&[u8]) {
        out.extend_from_slice(kind); out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&pts.to_le_bytes()); out.extend_from_slice(&key.to_le_bytes()); out.extend_from_slice(body);
    }
    fn stream_frames(frames:Vec<Output>, video:bool, target:i64)->Vec<Output> {
        frames.into_iter().filter(|f| match f {
            Output::Video(t,..)=>video && *t>=target,
            Output::Audio(t,..)=>!video && *t>=target,
        }).collect()
    }
    let _thread=crate::BloodThread::enter().unwrap();
    let root=option_env!("CARGO_MANIFEST_DIR").and_then(|p|std::path::Path::new(p).parent()?.parent())
        .map(std::path::Path::to_path_buf).unwrap_or_else(||std::env::current_dir().unwrap());
    let scratch=root.join(".cache/blood-dvr-recorded-tv"); fs::create_dir_all(&scratch).unwrap();
    let dir=tempfile::Builder::new().prefix("hxvs-").tempdir_in(scratch).unwrap();
    let v=dir.path().join("video.h264"); let a=dir.path().join("audio.alaw");
    run(&["-y","-f","lavfi","-i","testsrc2=size=64x48:rate=5:duration=1","-an","-c:v","libx264",
        "-preset","ultrafast","-tune","zerolatency","-x264-params","aud=1:keyint=2:min-keyint=2:scenecut=0:bframes=0:repeat-headers=1",
        "-threads","1","-f","h264",v.to_str().unwrap()]);
    run(&["-y","-f","lavfi","-i","anoisesrc=color=white:sample_rate=8000:duration=1:seed=378",
        "-ac","1","-c:a","pcm_alaw","-f","alaw",a.to_str().unwrap()]);
    let raw=fs::read(&v).unwrap(); let audio=fs::read(&a).unwrap(); assert_eq!(audio.len(),8000);
    let starts:Vec<_>=raw.windows(5).enumerate().filter_map(|(i,w)|(&w[..4]==b"\0\0\0\x01" && w[4]&31==9).then_some(i)).collect();
    assert_eq!(starts.len(),5); assert_eq!(starts[0],0);
    let mut contiguous=b"HXVS\0\0\0\0\0\0\0\0\0\0\0\0".to_vec(); let mut interleaved=contiguous.clone();
    for i in 0..5 {
        let frame=&raw[starts[i]..starts.get(i+1).copied().unwrap_or(raw.len())];
        let stamp=0xffffff00u32.wrapping_add(i as u32*200); let key=u32::from(i%2==0);
        let sound=[&[0,0,0,0][..],&audio[i*1600..(i+1)*1600]].concat(); let at=0xffffff80u32.wrapping_add(i as u32*200);
        rec(&mut contiguous,b"HXVF",stamp,key,frame); rec(&mut contiguous,b"HXAF",at,0,&sound);
        if i==0 || i==2 {let n=frame.len()/2; rec(&mut interleaved,b"HXVF",stamp,key,&frame[..n]); rec(&mut interleaved,b"HXAF",at,0,&sound); rec(&mut interleaved,b"HXVF",stamp,key,&frame[n..]);}
        else {rec(&mut interleaved,b"HXVF",stamp,key,frame); rec(&mut interleaved,b"HXAF",at,0,&sound);}
    }
    let normal=dir.path().join("normal.hxvs"); let crossed=dir.path().join("crossed.hxvs"); fs::write(&normal,contiguous).unwrap(); fs::write(&crossed,&interleaved).unwrap();
    let index=crate::demux_dvr::direct(&interleaved).expect("interleaved HXVS rejected");
    assert_eq!(index.index.packets.len(),10); assert_eq!((index.index.packets[0].stream,index.index.packets[1].stream),(1,0));
    let mut baseline=Decoder::open_media(normal.to_str().unwrap(),&Cancel::default(),false).unwrap();
    let mut direct=Decoder::open_media(crossed.to_str().unwrap(),&Cancel::default(),false).unwrap();
    assert!(baseline.direct_reader() && direct.direct_reader(),"HXVS used fallback"); assert_eq!(direct.splitter(),Some("hxvs"));
    for target in [None,Some(0),Some(400),Some(600),Some(0)] {
        if let Some(ms)=target {baseline.seek(ms).unwrap(); direct.seek(ms).unwrap();}
        let reference=collect(&mut baseline); let actual=collect(&mut direct);
        for video in [true,false] {
            let want=stream_frames(reference.iter().map(|f|match f {Output::Video(t,w,h,b)=>Output::Video(*t,*w,*h,b.clone()),Output::Audio(t,a)=>Output::Audio(*t,a.clone())}).collect(),video,target.unwrap_or(0));
            let got=stream_frames(actual.iter().map(|f|match f {Output::Video(t,w,h,b)=>Output::Video(*t,*w,*h,b.clone()),Output::Audio(t,a)=>Output::Audio(*t,a.clone())}).collect(),video,target.unwrap_or(0));
            assert!(!got.is_empty(),"missing stream {video} at {target:?}");
            assert!(got==want,"stream {video} differs at {target:?}");
        }
        if target.is_none() {
            let expected=run(&["-i",v.to_str().unwrap(),"-filter_threads","1","-vf","scale=flags=bilinear","-pix_fmt","bgra","-f","rawvideo","-threads","1","pipe:1"]);
            let actual_bytes:Vec<u8>=actual.iter().filter_map(|f|if let Output::Video(_,_,_,b)=f {Some(b.as_slice())} else {None}).flatten().copied().collect();
            assert_eq!(actual_bytes.len(),expected.len(),"FFmpeg video length mismatch");
            let delta=actual_bytes.iter().zip(&expected).map(|(&a,&b)|(i16::from(a)-i16::from(b)).abs()).max().unwrap();
            assert!(delta<=3,"FFmpeg video maximum channel difference {delta}");
            let expected_audio=run(&["-f","alaw","-ar","8000","-ac","1","-i",a.to_str().unwrap(),
                "-af","aformat=sample_fmts=flt,aresample=48000:osf=flt","-ac","2","-f","f32le","-threads","1","pipe:1"]);
            let audio_bytes:Vec<u8>=actual.iter().filter_map(|f|if let Output::Audio(_,samples)=f {Some(samples)} else {None})
                .flat_map(|samples|samples.iter().flat_map(|x|x.to_le_bytes())).collect();
            assert_eq!(audio_bytes.len(),expected_audio.len(),"FFmpeg audio length mismatch");
            assert!(audio_bytes==expected_audio,"FFmpeg audio samples differ");
        }
    }
}
