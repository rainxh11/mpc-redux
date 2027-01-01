//! Real player stepping across two authored DVD cells sharing one VOB.
use crate::{commands,disc,host,with_player};
use std::{fs,process::Command,thread,time::{Duration,Instant}};

#[path="disc_step_blu_tests.rs"]
mod blu;

fn drive(label:&str,ready:impl Fn(&crate::engine::Player)->bool) {
    let end=Instant::now()+Duration::from_secs(15);
    loop {
        host::service();
        if with_player(|p|ready(p)) {return}
        if Instant::now()>=end || with_player(|p|p.transport.state().load==3) {
            with_player(|p|panic!("{label}: state {:?}, picture {:?}, error {:?}",p.transport.state(),p.presented.as_ref().map(|f|f.timestamp),crate::ERROR.with_borrow(Clone::clone)));
        }
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn authored_cells_frame_and_keyframe_steps_cross_in_both_directions() {
    crate::initialize().unwrap();
    let root=crate::profile_dir().join("disc-step-cells");fs::create_dir_all(&root).unwrap();
    let cell=|color:&str| {
        let path=root.join(format!("{color}.vob"));
        let output=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").unwrap())
            .args(["-nostdin","-y","-loglevel","error","-f","lavfi","-i",&format!("color=c={color}:size=160x112:rate=25:duration=1"),"-c:v","mpeg2video","-g","5","-bf","0","-threads","1","-f","vob"])
            .arg(&path).output().unwrap();
        assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
        fs::read(path).unwrap()
    };
    disc::dvd::tests::authored_pair(&root,&cell("red"),&cell("blue"));
    let name=crate::wide(root.to_str().unwrap());
    assert_eq!(unsafe{disc::mpc_open_disc(name.as_ptr(),0,0)},1);
    let red=|p:&crate::engine::Player|p.presented.as_ref().is_some_and(|f|f.bgra[2]>200 && f.bgra[0]<60);
    let blue=|p:&crate::engine::Player|p.presented.as_ref().is_some_and(|f|f.bgra[0]>200 && f.bgra[2]<60);
    drive("first cell",red);
    let snapshot=with_player(|p| {
        let video=p.transport.state().video as i32;
        let id=p.stream_ids.iter().find(|(index,_)|*index==video).unwrap().1;
        disc::step_snapshot(&p.source,id,video).unwrap()
    });
    let mut wrong=snapshot.segments.clone();wrong[0].video_id+=1;
    assert!(crate::frame_step::neighbor_disc_across(&wrong,0,0,1,false,&crate::decode::Cancel::default()).is_err());
    let cancelled=crate::decode::Cancel::default();cancelled.cancel();
    assert!(crate::frame_step::neighbor_disc_across(&snapshot.segments,0,0,1,false,&cancelled).is_err());
    assert_eq!(commands::mpc_toggle_playback(),2);
    assert_eq!(commands::mpc_seek(960),1);
    drive("first cell last frame",|p|p.presented.as_ref().is_some_and(|f|f.timestamp==960) && !p.queue.priming);
    assert_eq!(commands::mpc_command(891),1);
    drive("frame across forward",|p|p.key_seek.is_none() && !p.queue.priming && blue(p) && p.presented.as_ref().unwrap().timestamp==0);
    assert_eq!(with_player(|p|p.timeline().0),1000);
    assert_eq!(commands::mpc_command(892),1);
    drive("frame across backward",|p|p.key_seek.is_none() && !p.queue.priming && red(p) && p.presented.as_ref().unwrap().timestamp==960);
    assert_eq!(commands::mpc_seek(800),1);
    drive("last first-cell key",|p|!p.queue.priming && p.presented.as_ref().is_some_and(|f|f.timestamp==800));
    assert_eq!(commands::mpc_command(898),1);
    drive("key across forward",|p|p.key_seek.is_none() && !p.queue.priming && blue(p) && p.presented.as_ref().unwrap().timestamp==0);
    assert_eq!(commands::mpc_command(897),1);
    drive("key across backward",|p|p.key_seek.is_none() && !p.queue.priming && red(p) && p.presented.as_ref().unwrap().timestamp==800);
    assert_eq!(commands::mpc_seek(0),1);
    drive("title start",|p|!p.queue.priming && p.presented.as_ref().is_some_and(|f|f.timestamp==0));
    assert_eq!(commands::mpc_command(892),1);
    drive("title boundary",|p|p.key_seek.is_none());
    assert_eq!(with_player(|p|p.timeline().0),0);
    assert_eq!(commands::mpc_command(891),1);
    assert_eq!(commands::mpc_seek(400),1);
    drive("discard lookup after seek",|p|p.key_seek.is_none() && !p.queue.priming && p.presented.as_ref().is_some_and(|f|f.timestamp==400));
    assert_eq!(with_player(|p|p.timeline().0),400);
    assert!(disc::locate_title(2000).is_none());
    assert_eq!(commands::mpc_seek(2001),0);
    crate::shutdown();
}

#[test]
fn different_video_stream_in_next_cell_is_rejected() {
    crate::initialize().unwrap();
    let root=crate::profile_dir().join("disc-step-video-identity");fs::create_dir_all(&root).unwrap();
    let make=|color:&str| {
        let path=root.join(format!("{color}.vob"));
        let output=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").unwrap())
            .args(["-nostdin","-y","-loglevel","error","-f","lavfi","-i",&format!("color=c={color}:size=160x112:rate=25:duration=1"),"-c:v","mpeg2video","-g","5","-bf","0","-threads","1","-f","vob"])
            .arg(&path).output().unwrap();
        assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));fs::read(path).unwrap()
    };
    let first=make("red");let mut second=make("blue");let mut changed=0;
    for i in 0..second.len().saturating_sub(3) {
        if second[i..i+4]==[0,0,1,0xe0] {second[i+3]=0xe1;changed+=1;}
    }
    assert!(changed>0);
    disc::dvd::tests::authored_pair(&root,&first,&second);
    let name=crate::wide(root.to_str().unwrap());
    assert_eq!(unsafe{disc::mpc_open_disc(name.as_ptr(),0,0)},1);
    drive("identity first cell",|p|p.presented.is_some());
    assert_eq!(commands::mpc_toggle_playback(),2);
    assert_eq!(commands::mpc_seek(960),1);
    drive("identity boundary",|p|!p.queue.priming && p.presented.as_ref().is_some_and(|f|f.timestamp==960));
    assert_eq!(commands::mpc_command(891),1);
    drive("identity rejection",|p|p.key_seek.is_none());
    assert_eq!(with_player(|p|p.timeline().0),960);
    assert!(crate::ERROR.with_borrow(Clone::clone).contains("video stream identity"));
    crate::shutdown();
}
