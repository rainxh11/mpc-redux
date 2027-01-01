//! Target-based MPEG elementary-video seek regressions.  This module is a
//! test-only child of `decode`, so it uses the real owned decoder and reader.
use super::{Cancel, Decoder, Frame};
use std::{ffi::OsStr, path::{Path, PathBuf}, process::Command};

unsafe extern "C" {
    fn redux_splitter_seek_mode(rows:*const i64, len:usize, video:i32, audio:i32,
        subtitle:i32, target:i64, mode:i32)->i64;
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Picture { time:i64, known:bool, width:u32, height:u32, bgra:Vec<u8> }

fn run(cmd:&mut Command, what:&str)->std::process::Output {
    let out=cmd.output().unwrap_or_else(|e|panic!("could not run {what}: {e}"));
    assert!(out.status.success(),"{what}: {}",String::from_utf8_lossy(&out.stderr));
    out
}

fn ffmpeg()->std::ffi::OsString {
    std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG to the FFmpeg executable")
}

fn ffprobe(ffmpeg:&OsStr)->PathBuf {
    Path::new(ffmpeg).with_file_name(if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" })
}

fn make_mpeg(ffmpeg:&OsStr, root:&Path, codec:&str, extension:&str)->PathBuf {
    let path=root.join(format!("closed-{codec}.{extension}"));
    run(Command::new(ffmpeg).args([
        "-hide_banner","-loglevel","error","-nostdin","-y","-filter_threads","1",
        "-f","lavfi","-i","testsrc2=size=96x64:rate=25:duration=1",
        "-c:v",codec,"-bf","2","-g","12","-flags","+cgop",
        "-sc_threshold","1000000000","-threads","1",
        "-f",if codec=="mpeg1video" {"mpeg1video"} else {"mpeg2video"},
    ]).arg(&path),"create closed-GOP MPEG fixture");
    path
}

fn pictures(d:&mut Decoder)->Vec<Picture> {
    let mut result=Vec::new();
    while let Some(frame)=d.next_frame().expect("decode frame") {
        match frame {
            Frame::Video{timestamp_ms,width,height,bgra} => {
                let known=d.video_timestamp_known();
                assert_eq!(bgra.len(),(width as usize)*(height as usize)*4);
                result.push(Picture{time:timestamp_ms,known,width,height,bgra});
            }
            _ => panic!("unexpected non-video frame"),
        }
        assert!(result.len()<=128,"unbounded decode");
    }
    result
}

fn reference(ffmpeg:&OsStr, probe:&Path, path:&Path)->(Vec<Option<i64>>,Vec<u8>) {
    // Force the raw MJPEG demuxer: automatic probing may choose jpeg_pipe.
    let mjpeg=path.extension().is_some_and(|ext|ext.eq_ignore_ascii_case("mjpg"));
    let mut frame_cmd=Command::new(probe);
    frame_cmd.args(["-v","error"]);
    if mjpeg {frame_cmd.args(["-f","mjpeg"]);}
    frame_cmd.args(["-select_streams","v:0","-show_frames","-show_entries",
        "frame=best_effort_timestamp_time","-of","flat"]).arg(path);
    let frames=run(&mut frame_cmd,"ffprobe frame timestamps");
    let text=std::str::from_utf8(&frames.stdout).unwrap();
    let times:Vec<Option<i64>>=text.lines().filter_map(|line|{
        let (key,value)=line.split_once('=')?;
        if !key.ends_with(".best_effort_timestamp_time") {return None}
        let value=value.trim_matches('"');
        if value=="N/A" { return Some(None) }
        let seconds:f64=value.parse().expect("invalid ffprobe timestamp");
        Some(Some((seconds*1000.0).round() as i64))
    }).collect();
    let mut pixels_cmd=Command::new(ffmpeg);
    pixels_cmd.args(["-hide_banner","-loglevel","error","-nostdin","-threads","1"]);
    if mjpeg {pixels_cmd.args(["-f","mjpeg"]);}
    pixels_cmd.arg("-i").arg(path).args([
        "-map","0:v:0","-fps_mode","passthrough","-sws_flags","bilinear",
        "-pix_fmt","bgra","-f","rawvideo","-threads","1","pipe:1",
    ]);
    let raw=run(&mut pixels_cmd,"FFmpeg reference BGRA decode");
    (times,raw.stdout)
}

fn verify_hazard(probe:&Path, path:&Path) {
    let out=run(Command::new(probe).args([
        "-v","error","-select_streams","v:0","-show_packets","-show_entries",
        "packet=pts_time,dts_time,duration_time,flags","-of","csv=p=0",
    ]).arg(path),"ffprobe GOP packet timing");
    let text=std::str::from_utf8(&out.stdout).unwrap();
    assert!(text.lines().any(|line| {
        let c:Vec<_>=line.trim().split(',').collect();
        c.len()>=4 && c[0]=="N/A" && c[1]=="0.400000" && c[2]=="0.040000" && c[3].contains('K')
    }),"fixture did not reproduce the 400ms I-packet hazard: {text}");
}

fn verify_seek_modes(path:&Path) {
    let data=std::fs::read(path).unwrap();
    let parsed=crate::demux_rawvideo::direct(&data).expect("Blood MPEG parser rejected generated stream");
    let second=parsed.index.packets.iter().position(|p|p.key && p.dts==400_000).expect("second GOP");
    assert_eq!((parsed.index.packets[second].pts,parsed.index.packets[second].duration),
        (crate::splitter_api::UNKNOWN,40_000));
    let storage=crate::splitters::Storage::from_index(parsed.index,data).expect("packet ownership");
    let (address,count)=storage.table();
    let select=|target,mode| unsafe {
        redux_splitter_seek_mode(address as *const i64,usize::try_from(count).unwrap()*10,0,-1,-1,target,mode)
    };
    assert_eq!(select(410_000,0),second as i64,"fixture must exercise the old wrong-DTS choice");
    assert_eq!(select(410_000,1),0,"target is before the second I-picture presentation");
    assert_eq!(select(439_999,1),0);
    assert_eq!(select(440_000,1),second as i64);
}

#[test]
#[ignore = "requires REDUX_TEST_FFMPEG, FFprobe and MPEG-1/2 encoders"]
fn closed_gop_mpeg_seek_keeps_visible_frame_at_410ms() {
    let _runtime=crate::BloodThread::enter().expect("Blood thread");
    let ffmpeg=ffmpeg();
    let probe=ffprobe(&ffmpeg);
    let root=tempfile::tempdir().expect("temporary fixtures");
    for (codec,extension) in [("mpeg1video","m1v"),("mpeg2video","m2v")] {
        let path=make_mpeg(&ffmpeg,root.path(),codec,extension);
        verify_hazard(&probe,&path);
        verify_seek_modes(&path);
        let (times,raw)=reference(&ffmpeg,&probe,&path);
        let path=path.to_str().expect("temporary path is UTF-8");
        let mut d=Decoder::open_media(path,&Cancel::default(),false).expect("open direct MPEG");
        assert!(d.direct_reader(),"{codec}: FFmpeg fallback would not test the Blood path");
        assert_eq!(d.splitter(),Some("mpegvideo"));
        let baseline=pictures(&mut d);
        assert_eq!(baseline.len(),25,"{codec}");
        assert_eq!(times,baseline.iter().map(|p|p.known.then_some(p.time)).collect::<Vec<_>>(),"{codec}: frame timestamps");
        let frame_bytes=96*64*4;
        assert_eq!(raw.len(),baseline.len()*frame_bytes);
        for (p,expected) in baseline.iter().zip(raw.chunks_exact(frame_bytes)) {
            assert_eq!((p.width,p.height),(96,64));
            assert_eq!(&p.bgra,expected,"{codec}: decoded pixels at {}ms",p.time);
        }
        let before=baseline.iter().find(|p|p.known && p.time==400).expect("visible 400ms frame");
        let next=baseline.iter().find(|p|p.known && p.time==440).expect("next I picture");
        assert_ne!(before.bgra,next.bgra,"fixture must distinguish adjacent pictures");
        for target in [0,40,399,400,410,439,440,441,799,800,810,839,840,841,960] {
            d.seek(target).unwrap_or_else(|e|panic!("{codec} seek {target}: {e}"));
            let decoded=pictures(&mut d);
            let expected=baseline.iter().rposition(|p|p.known && p.time<=target).unwrap_or(0);
            let actual=decoded.iter().position(|p|p==&baseline[expected]).unwrap_or_else(||{
                panic!("{codec} target {target} skipped visible frame {}ms; got {:?}",
                    baseline[expected].time,decoded.iter().map(|p|p.time).collect::<Vec<_>>())
            });
            assert_eq!(&decoded[actual..],&baseline[expected..],"{codec} target {target} changed the decoded suffix");
        }
    }
}

fn check_elementary_regressions(cases:&[(&str,&str,&[&str])]) {
    let _runtime=crate::BloodThread::enter().expect("Blood thread");
    let ffmpeg=ffmpeg();
    let probe=ffprobe(&ffmpeg);
    let root=tempfile::tempdir().expect("temporary fixtures");
    for &(name,format,options) in cases {
        let path=root.path().join(name);
        run(Command::new(&ffmpeg).args([
            "-hide_banner","-loglevel","error","-nostdin","-y","-filter_threads","1",
            "-f","lavfi","-i","testsrc2=size=96x64:rate=25:duration=1",
        ]).args(options).args(["-threads","1"]).arg(&path),"create elementary regression fixture");
        let (times,raw)=reference(&ffmpeg,&probe,&path);
        let mut d=Decoder::open_media(path.to_str().unwrap(),&Cancel::default(),false).expect("open elementary stream");
        assert!(d.direct_reader(),"{name}: direct reader fell back");
        assert_eq!(d.splitter(),Some(format));
        let decoded=pictures(&mut d);
        assert_eq!(decoded.len(),25,"{name}");
        if matches!(format, "h264" | "hevc") {
            // Raw access units have no packet PTS. Presentation still needs a clock
            // that advances in decoded order and restarts from zero on a seek.
            assert_eq!(decoded.iter().map(|p|p.time).collect::<Vec<_>>(),
                (0..25).map(|i|i*40).collect::<Vec<i64>>(),"{name}: display times");
            d.seek(410).unwrap();
            assert_eq!(pictures(&mut d),decoded,"{name}: untimed seek preroll");
        }
        assert_eq!(times,decoded.iter().map(|p|p.known.then_some(p.time)).collect::<Vec<_>>(),"{name}: timestamps");
        let frame_bytes=96*64*4;
        assert_eq!(raw.len(),decoded.len()*frame_bytes);
        for (p,expected) in decoded.iter().zip(raw.chunks_exact(frame_bytes)) {
            assert_eq!((p.width,p.height),(96,64));
            assert_eq!(&p.bgra,expected,"{name}: decoded pixels");
        }
        d.seek(0).unwrap();
        assert_eq!(pictures(&mut d),decoded,"{name}: rewind");
    }
}

#[test]
#[ignore = "requires REDUX_TEST_FFMPEG, FFprobe and raw-video encoders"]
fn elementary_ivf_and_mjpeg_still_decode() {
    check_elementary_regressions(&[
        ("vp8.ivf","ivf",&["-c:v","libvpx","-deadline","realtime","-cpu-used","8","-f","ivf"]),
        ("mjpeg.mjpg","mjpeg",&["-c:v","mjpeg","-q:v","4","-f","mjpeg"]),
    ]);
}

#[test]
#[ignore = "requires REDUX_TEST_FFMPEG, FFprobe, libx264 and libx265"]
fn elementary_annexb_still_decodes() {
    check_elementary_regressions(&[
        ("h264.264","h264",&["-c:v","libx264","-preset","ultrafast","-x264-params","threads=1:keyint=12:bframes=2","-f","h264"]),
        ("hevc.265","hevc",&["-c:v","libx265","-preset","ultrafast","-x265-params","pools=1:frame-threads=1:log-level=error:keyint=12:bframes=2:open-gop=0","-f","hevc"]),
    ]);
}
