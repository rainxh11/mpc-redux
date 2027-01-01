//! Exercise the same queue, command ABI and output device used by the GUI.
//! Fixtures carry silence so the test does not change or play through the
//! user's media library. A fresh process owns all profiles and control state.
use super::*;
use crate::{commands, host, with_player};
use std::{fs, process::Command, thread, time::Duration};
#[path="dvd_controls_tests.rs"]
mod dvd_controls;
#[path="track_reopen_tests.rs"]
mod reopen;
#[path="embedded_media_tests.rs"]
mod embedded_media;
#[path="hls_playback_tests.rs"]
mod hls_playback;
#[path="radio_playback_tests.rs"]
mod radio_playback;

fn drive(label: &str, ready: impl Fn(&Player) -> bool) {
    let until = Instant::now() + Duration::from_secs(12);
    loop {
        host::service();
        if with_player(|p| ready(p)) { return; }
        if Instant::now() >= until || with_player(|p| p.transport.state().load==3) {
            let error=crate::ERROR.with_borrow(Clone::clone);
            with_player(|p| panic!("{label} did not complete: {error}, state {:?}, source {:?}, presented {:?}, queue {}/{}, audio frames {}",
                p.transport.state(), p.source, p.presented.as_ref().map(|x| x.timestamp),
                p.queue.video.len(), p.queue.audio.len(), p.audio_frames));
        }
        thread::sleep(Duration::from_millis(5));
    }
}

fn fixture(file:&Path, options: &[&str]) {
    let output = Command::new(std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG"))
        .args(["-nostdin","-y","-loglevel","error","-filter_threads","1"]).args(options)
        .args(["-threads","1"]).arg(file).output().unwrap();
    assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
}
fn open(path:&Path) {
    let name = crate::wide(path.to_str().unwrap());
    assert_eq!(unsafe { crate::playlist::mpc_open(name.as_ptr()) },1);
}

#[test]
#[ignore = "requires FFmpeg encoders and a Windows render endpoint"]
fn player_lifecycle_with_real_decode_and_silent_output() {
    const CHILD:&str="BLOOD_PLAYER_LIFECYCLE";
    if std::env::var_os(CHILD).is_none() {
        let home=std::env::temp_dir().join(format!("redux-graph-{}",std::process::id()));
        fs::create_dir(&home).unwrap();
        let status=Command::new(std::env::current_exe().unwrap())
            .args(["--exact","engine::tests::player_lifecycle_with_real_decode_and_silent_output","--ignored","--nocapture"])
            .env(CHILD,"1").env("MPC_REDUX_CONFIG_DIR",&home)
            .env("BLOOD_SETTINGS_TEST",&home).env("BLOOD_DEVICES_TEST",&home)
            .current_dir(&home).status().unwrap();
        assert!(status.success(),"isolated playback test failed in {home:?}");
        fs::remove_dir_all(&home).unwrap();
        return;
    }
    crate::initialize().unwrap();
    let root=crate::profile_dir();
    let clip=root.join("clip-م.mp4");
    let dub=root.join("clip-م.fr.wav");
    let srt=root.join("clip-م.en.srt");
    fixture(&clip,&[
        "-f","lavfi","-i","testsrc2=size=320x180:rate=25:duration=4",
        "-f","lavfi","-i","anullsrc=r=48000:cl=stereo:d=4",
        "-c:v","libx264","-g","10","-bf","2","-c:a","aac",
        "-metadata:s:a:0","language=eng","-movflags","+faststart"
    ]);
    fixture(&dub,&["-f","lavfi","-i","anullsrc=r=44100:cl=stereo:d=4","-c:a","pcm_s16le"]);
    fs::write(&srt,"1\n00:00:00,000 --> 00:00:01,750\nFirst caption\n\n2\n00:00:01,800 --> 00:00:03,700\nSecond caption\n").unwrap();
    let bad=root.join("broken.mp4");
    fs::write(&bad,b"invalid media").unwrap();
    // A forwarded delay is one-shot, even if opening the source fails.
    extern "C" fn visit(_: *mut std::ffi::c_void, _: i32, _: *const u16, _: usize) {}
    with_player(|p| p.set_audio_delay(90, false));
    crate::opening::enqueue_test_launch(["/dubdelay".into(), "dub DELAY -250ms.ac3".into(), bad.display().to_string()]);
    assert_eq!(unsafe{crate::opening::mpc_take_launch(1,std::ptr::null_mut(),visit,std::ptr::null_mut())},0);
    open(&bad);
    with_player(|p|assert_eq!((p.audio_delay,p.audio_shift,p.audio.time_shift_ms),(-250,true,-250)));
    drive("malformed file",|p| p.transport.state().load==3);
    assert!(!crate::ERROR.with_borrow(String::is_empty));
    crate::settings::set("fSmartSeek", 1);
    open(&clip);
    with_player(|p| {
        assert_eq!((p.audio_delay,p.audio_shift,p.audio.time_shift_ms),(90,false,0));
        p.set_audio_delay(0, false);
    });
    drive("first frames",|p| p.rendered>=3 && p.audio_frames>=4800);
    assert!(crate::settings::timeline::preview_visible(true));
    assert_eq!(commands::mpc_toggle_preview(), 0);
    assert!(!crate::settings::timeline::preview_visible(true));
    assert_eq!(crate::settings::get("fSmartSeek", 0), 1);
    assert_eq!(commands::mpc_toggle_preview(), 1);
    assert!(crate::settings::timeline::preview_visible(true));
    with_player(|p| {
        assert_eq!(p.splitter,Some("mp4"));
        assert_eq!(p.transport.state().audio,1);
        assert_eq!(p.selected_external,None);
        assert!(!p.output_failed);
        assert_eq!(p.external_audio.len(),1);
        assert_eq!(p.subtitles.visible_text(500).trim(),"First caption");
        let frame=p.presented.as_ref().unwrap();
        assert_eq!((frame.width,frame.height),(320,180));
        assert!(frame.bgra.chunks_exact(4).any(|pixel| pixel[2] > 190 && pixel[1]<80));
    });
    assert_eq!(commands::mpc_toggle_playback(),2);
    let paused=with_player(|p| (p.transport.state().position,p.rendered));
    thread::sleep(Duration::from_millis(120));
    host::service();
    assert_eq!(paused,with_player(|p|(p.transport.state().position,p.rendered)));
    assert_eq!(commands::mpc_seek(-1),0);
    for at in [3100, 160, 2000, 1120, 3280, 2040] {
        assert_eq!(commands::mpc_seek(at),1);
    }
    drive("paused seek",|p| p.presented.as_ref().is_some_and(|f| f.timestamp==2040));
    with_player(|p| {
        assert_eq!(p.transport.state().play,1);
        assert_eq!(p.transport.state().position,2040);
        assert_eq!(p.subtitles.visible_text(2040).trim(),"Second caption");
        assert!(p.queue.video.len() <= 8 && p.queue.audio.len() <= 96);
        assert!(p.select_external_audio(0));
    });
    drive("external audio", |p| p.secondary_stream.is_some() && !p.queue.audio.is_empty());
    with_player(|p| {
        assert_eq!(p.selected_external,Some(0));
        assert!(p.select_stream(TrackKind::Audio,Some(1)));
        assert_eq!(p.selected_external,None);
        assert!(p.transport.rate(30,p.now()));
    });
    assert_eq!(commands::mpc_toggle_playback(),1);
    drive("resumed at 1.5x", |p| p.transport.state().position >= 2300 && p.presented.as_ref().is_some_and(|f| f.timestamp>=2200));
    with_player(|p| {
        assert!(p.transport.rate(20,p.now()));
        assert!(p.transport.repeat(2320,2760,false));
    });
    let serial=with_player(|p| p.transport.state().serial);
    drive("repeat interval",|p| p.transport.state().serial != serial && (2320..2760).contains(&p.transport.state().position));
    with_player(|p| assert!(p.transport.repeat(-1,-1,false)));
    assert_eq!(commands::mpc_seek(3520),1);
    drive("end of file", |p| p.transport.state().ended != 0);
    with_player(|p| {
        assert!(p.rendered>4 && p.audio_frames>4800);
        assert!(!p.output_failed);
        assert!(p.queue.video_bytes <= 64*1024*1024);
    });
    assert_eq!(commands::mpc_toggle_playback(),0);
    drive("restart", |p| p.presented.as_ref().is_some_and(|x| x.timestamp<800) && p.transport.state().play==2);
    open(&dub);
    drive("replace source",|p| p.transport.state().load==2 && p.audio_frames>0);
    with_player(|p| {
        assert_eq!(p.splitter,Some("wav"));
        assert_eq!(p.transport.state().video,-1);
        assert!(p.presented.is_none());
        assert!(p.subtitles.selected_index().is_none());
    });
    let tv = root.join("services.ts");
    fixture(&tv,&[
        "-f","lavfi","-i","anullsrc=r=48000:cl=stereo:d=5",
        "-map","0:a","-map","0:a","-map","0:a","-c:a","mp2",
        "-streamid","0:256","-streamid","1:257","-streamid","2:258",
        "-program","program_num=12:st=0","-program","program_num=35:st=1:st=2",
        "-metadata:s:a:1","language=eng","-metadata:s:a:2","language=fra",
    ]);
    let path=tv.to_str().unwrap();
    assert!(host::open_service(path,35,Some(258)));
    drive("DVB service",|p| p.transport.state().load==2 && p.audio_frames>0);
    with_player(|p| {
        assert!(p.direct_reader, "MPEG TS service selection must use the Blood demuxer");
        assert_eq!(p.stream_ids,vec![(0,256),(1,257),(2,258)]);
    });
    assert_eq!(host::active_service(),Some((path.into(),35,Some(258))));
    assert!(!host::select_service_audio(path,35,256));
    assert!(!host::select_service_audio(path,12,256));
    assert!(host::select_service_audio(path,35,257));
    assert_eq!(host::active_service(),Some((path.into(),35,Some(257))));
    let frames=with_player(|p| p.audio_frames);
    drive("DVB audio switch",|p| p.audio_frames>frames);
    assert!(host::open_service(path,12,None));
    drive("DVB tune",|p| p.transport.state().load==2 && p.audio_frames>0);
    assert_eq!(host::active_service(),Some((path.into(),12,Some(256))));
    assert!(host::open_service(path,500,None));
    drive("missing DVB program",|p| p.transport.state().load==3);
    assert!(host::active_service().is_none());
    exercise_frame_step(&root);
    exercise_title_clock(&root);
    dvd_controls::exercise_menu(&root);
    crate::shutdown();
    with_player(|p| assert!(p.pipeline.is_none() && p.output.is_none() && p.transport.state().load==0));
}

fn exercise_frame_step(root: &Path) {
    let clip = root.join("uneven.mkv");
    fixture(&clip, &[
        "-f", "lavfi", "-i", "testsrc2=size=96x64:rate=10:duration=1",
        "-vf", "setpts=N*(N+1)/2", "-fps_mode", "vfr", "-c:v", "ffv1",
    ]);
    open(&clip);
    drive("variable-rate opening", |p| p.presented.is_some());
    assert_eq!(commands::mpc_command(888),1);
    assert_eq!(commands::mpc_seek(0),1);
    drive("variable-rate reset", |p| !p.queue.priming && p.presented.as_ref().is_some_and(|f|f.timestamp == 0));
    for (id, expected) in [(891,100),(891,300),(891,600),(892,300),(892,100),(891,300)] {
        assert_eq!(commands::mpc_command(id),1);
        drive("variable-rate step", |p| p.key_seek.is_none() && !p.queue.priming &&
            p.presented.as_ref().is_some_and(|f| f.timestamp == expected));
        with_player(|p| {
            assert_eq!(p.transport.state().play,1);
            assert_eq!(p.transport.state().position,expected);
        });
    }
    // No service callback intervenes. This explicit seek must win even if
    // the lookup happened to complete immediately in its worker.
    assert_eq!(commands::mpc_command(891),1);
    assert_eq!(commands::mpc_seek(1500),1);
    drive("seek supersedes pending step", |p| p.presented.as_ref().is_some_and(|f|f.timestamp==1500));
    with_player(|p| {
        assert!(p.key_seek.is_none());
        assert_eq!(p.transport.state().position,1500);
    });
}

fn exercise_title_clock(root:&Path) {
    let disc=root.join("dvd");
    let cell=|color:&str|{
        let file = root.join(format!("{color}.vob"));
        fixture(&file,&["-f","lavfi","-i",&format!("color=c={color}:size=160x112:rate=25:duration=1"),
            "-c:v","mpeg2video","-g","5","-bf","0","-f","vob"]);
        fs::read(file).unwrap()
    };
    crate::disc::dvd::tests::authored_pair(&disc,&cell("red"),&cell("blue"));
    let name=crate::wide(disc.to_str().unwrap());
    assert_eq!(unsafe{crate::disc::mpc_open_disc(name.as_ptr(),0,0)},1);
    let red=|p:&Player|p.presented.as_ref().is_some_and(|f|f.bgra[2]>200 && f.bgra[0]<60);
    let blue=|p:&Player|p.presented.as_ref().is_some_and(|f|f.bgra[0]>200 && f.bgra[2]<60);
    drive("DVD first cell",red);
    with_player(|p| {
        assert!(p.direct_reader, "DVD cell should use the Blood program stream reader");
        assert_eq!(p.splitter, Some("mpeg"));
    });
    assert_eq!(commands::mpc_toggle_playback(),2);
    assert_eq!(with_player(|p|p.timeline().1),2000);
    assert_eq!(commands::mpc_seek(1240),1);
    drive("DVD seek across cell",blue);
    with_player(|p| {
        assert_eq!(p.transport.state().play,1);
        assert_eq!(p.timeline(),(1240,2000));
        assert_eq!(p.transport.state().position,240);
    });
    let (mut pos,mut len,mut fps)=(0,0,0.0);
    unsafe {commands::mpc_goto_info(&mut pos,&mut len,&mut fps);}
    assert_eq!((pos,len),(12_400_000,20_000_000));
    assert_eq!(commands::mpc_seek(2001),0);
    assert_eq!(commands::mpc_goto_seek(7_600_000,0),1);
    drive("DVD return to first cell",red);
    assert_eq!(with_player(|p|p.timeline().0),760);
    assert_eq!(commands::mpc_toggle_playback(),1);
    drive("DVD automatic transition",blue);
    assert_eq!(with_player(|p|p.transport.state().play),2);
    assert_eq!(commands::mpc_command(890),1);
    drive("DVD stop at title start",|p|p.transport.state().load==2 && p.timeline().0==0);
    assert_eq!(with_player(|p|p.transport.state().play),0);
    assert_eq!(commands::mpc_command(887),1);
    drive("DVD restart first cell",red);
}
