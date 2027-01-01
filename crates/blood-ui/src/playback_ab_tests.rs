//! Headless authored-title A/B tests using locally generated media.
use super::*;
use crate::{commands,disc,host,with_player};
use std::{fs,path::{Path,PathBuf},process::Command,thread,time::{Duration,Instant}};

fn drive(label:&str,ready:impl Fn(&Player)->bool) {
    let until=Instant::now()+Duration::from_secs(15);
    loop {
        host::service();
        if with_player(|p|ready(p)) {return}
        if Instant::now()>=until || with_player(|p|p.transport.state().load==3) {
            with_player(|p|panic!("{label}: {:?}, timeline {:?}, marks {:?}, seekable {}, error {:?}",p.transport.state(),p.timeline(),p.repeat_markers(),p.seekable,crate::ERROR.with_borrow(Clone::clone)));
        }
        thread::sleep(Duration::from_millis(4));
    }
}
fn root(label:&str)->PathBuf {
    let p=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.cache/blood-disc-ab-loops/fixtures").join(format!("{label}-{}",std::process::id()));
    fs::create_dir_all(&p).unwrap();p
}
fn video(path:&Path,color:&str,format:&str,seconds:u32) {
    let mut cmd=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").unwrap());
    cmd.args(["-nostdin","-y","-loglevel","error","-f","lavfi","-i"])
        .arg(format!("color=c={color}:size=160x112:rate=25:duration={seconds}"))
        .args(["-c:v","mpeg2video","-g","5","-bf","0","-threads","1"]);
    if format=="mpegts" {cmd.args(["-streamid","0:4113","-mpegts_m2ts_mode","1"]);} else {cmd.args(["-f","vob"]);}
    let output=cmd.arg(path).output().unwrap();assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
}
fn dvd()->PathBuf {
    let p=root("dvd");let a=p.join("red.vob");let b=p.join("blue.vob");
    video(&a,"red","vob",1);video(&b,"blue","vob",1);
    disc::dvd::tests::authored_pair(&p,&fs::read(a).unwrap(),&fs::read(b).unwrap());p
}
fn be16(b:&mut[u8],p:usize,v:u16){b[p..p+2].copy_from_slice(&v.to_be_bytes())}
fn be32(b:&mut[u8],p:usize,v:u32){b[p..p+4].copy_from_slice(&v.to_be_bytes())}
fn playlist(items:&[(&[u8;5],u32,u32)])->Vec<u8> {
    let size=57;let mark=30+items.len()*size;let mut b=vec![0;mark+6];
    b[..8].copy_from_slice(b"MPLS0200");be32(&mut b,8,20);be32(&mut b,12,mark as u32);
    be32(&mut b,20,(mark-24) as u32);be16(&mut b,26,items.len() as u16);
    for (i,(clip,start,end)) in items.iter().enumerate(){let p=30+i*size;be16(&mut b,p,(size-2) as u16);b[p+2..p+7].copy_from_slice(*clip);b[p+7..p+11].copy_from_slice(b"M2TS");be32(&mut b,p+14,*start);be32(&mut b,p+18,*end);let stn=p+34;be16(&mut b,stn,21);b[stn+4]=1;b[stn+16..stn+23].copy_from_slice(&[3,1,0x10,0x11,2,0x02,0x40]);}
    be32(&mut b,mark,2);b
}
fn bluray()->PathBuf {
    let p=root("bluray");let bdmv=p.join("BDMV");let streams=bdmv.join("STREAM");let lists=bdmv.join("PLAYLIST");
    fs::create_dir_all(&streams).unwrap();fs::create_dir_all(&lists).unwrap();fs::write(bdmv.join("index.bdmv"),b"synthetic").unwrap();
    let mut starts=Vec::new();
    for (n,color) in [(1,"red"),(2,"blue")] {
        let clip=streams.join(format!("{n:05}.m2ts"));video(&clip,color,"mpegts",2);
        let out=Command::new(std::env::var_os("REDUX_TEST_FFPROBE").unwrap()).args(["-v","error","-select_streams","v:0","-show_entries","stream=start_time","-of","default=noprint_wrappers=1:nokey=1"]).arg(&clip).output().unwrap();
        assert!(out.status.success());let text=String::from_utf8(out.stdout).unwrap();let seconds=text.lines().next().unwrap().parse::<f64>().unwrap();starts.push(((seconds*1000.0).round() as u32+200)*45);
    }
    let a=(b"00001",starts[0],starts[0]+45_000);let b=(b"00002",starts[1],starts[1]+45_000);
    fs::write(lists.join("00001.mpls"),playlist(&[a,b])).unwrap();fs::write(lists.join("00002.mpls"),playlist(&[b])).unwrap();p
}
fn red(p:&Player)->bool {p.presented.as_ref().is_some_and(|f|f.bgra[2]>200 && f.bgra[0]<60)}
fn blue(p:&Player)->bool {p.presented.as_ref().is_some_and(|f|f.bgra[0]>200 && f.bgra[2]<60)}
unsafe extern "C" fn visit_menu(ctx:*mut std::ffi::c_void,id:u32,_:*const u16,checked:i32) {
    if id==967 { unsafe { *(ctx as *mut i32)=checked; } }
}
fn check_menu() {
    crate::settings::set("fLoopForever",1);
    let mut checked=-1;
    unsafe {crate::tracks::mpc_playback_menu((&mut checked as *mut i32).cast(),Some(visit_menu));}
    assert_eq!(checked,1);
    crate::settings::set("fLoopForever",0);
    unsafe {crate::tracks::mpc_playback_menu((&mut checked as *mut i32).cast(),Some(visit_menu));}
    assert_eq!(checked,0);
}
fn exercise(root:&Path,bd:bool) {
    crate::initialize().unwrap();
    crate::settings::set("video_hwdecode",0);
    let path=crate::wide(root.to_str().unwrap());assert_eq!(unsafe{disc::mpc_open_disc(path.as_ptr(),0,0)},1);
    drive("open",|p|p.seekable && p.transport.state().load==2 && red(p));
    check_menu();
    assert_eq!(commands::mpc_toggle_playback(),2);
    assert_eq!(commands::mpc_seek(400),1);drive("mark A",|p|!p.queue.priming && p.timeline().0==400 && red(p));
    assert_eq!(commands::mpc_command(1202),1);
    assert_eq!(with_player(|p|p.repeat_markers()),(400,-1));
    assert_eq!(commands::mpc_seek(1500),1);drive("mark B",|p|p.seekable && !p.queue.priming && p.timeline().0==1500 && blue(p));
    assert_eq!(commands::mpc_command(1203),1);assert_eq!(with_player(|p|p.repeat_markers()),(400,1500));
    let mut snapshot=crate::abi::State::default();assert_eq!(unsafe{host::mpc_get_snapshot(&mut snapshot)},1);
    assert_eq!((snapshot.can_repeat,snapshot.repeat_a_ms,snapshot.repeat_b_ms),(1,400,1500));
    assert_eq!(commands::mpc_toggle_playback(),1);
    drive("B to A across segments",|p|p.seekable && red(p) && p.timeline().0>=400 && p.timeline().0<1000);
    assert_eq!(with_player(|p|p.repeat_markers()),(400,1500));
    drive("cross to second segment",|p|p.seekable && blue(p) && p.timeline().0>=1000 && p.timeline().0<1500);
    drive("automatic repeat",|p|p.seekable && red(p) && p.timeline().0>=400 && p.timeline().0<1000);
    assert_eq!(with_player(|p|p.repeat_markers()),(400,1500));
    if bd {
        assert!(with_player(|p|disc::select_bluray_playlist(p,"00002.mpls")));
        drive("new title",|p|p.seekable && p.transport.state().load==2 && blue(p));
        assert_eq!(with_player(|p|p.repeat_markers()),(-1,-1));
        assert_eq!(commands::mpc_command(1202),1);
        assert!(with_player(|p|p.repeat_markers().0>=0));
        assert_eq!(unsafe{disc::mpc_open_disc(path.as_ptr(),0,0)},1);
        drive("new disc session",|p|p.seekable && p.transport.state().load==2 && red(p));
        assert_eq!(with_player(|p|p.repeat_markers()),(-1,-1));
    } else {
        assert_eq!(commands::mpc_seek(100),1);
        drive("outside loop",|p|p.seekable && p.transport.state().load==2 && p.timeline().0>=100);
        assert_eq!(with_player(|p|p.repeat_markers()),(-1,-1));
        assert_eq!(commands::mpc_toggle_playback(),2);
        assert_eq!(commands::mpc_seek(400),1);drive("running A",|p|!p.queue.priming && p.timeline().0==400);
        assert_eq!(commands::mpc_command(1202),1);
        assert_eq!(commands::mpc_seek(1500),1);drive("running B",|p|p.seekable && !p.queue.priming && p.timeline().0==1500);
        assert_eq!(commands::mpc_toggle_playback(),1);
        assert_eq!(commands::mpc_command(1203),1);
        drive("setting B while running repeats immediately",|p|p.seekable && red(p) && p.timeline().0>=400 && p.timeline().0<1000);
        let (a,b)=with_player(|p|p.repeat_markers());assert_eq!(a,400);assert!((1500..=2000).contains(&b));
        assert_eq!(commands::mpc_command(890),1);
        assert_eq!(with_player(|p|p.disc_ab),[-1,-1]);
    }
    crate::shutdown();
}
#[test] fn dvd_ab_crosses_authored_cells() {let p=dvd();exercise(&p,false);}
#[test] fn bluray_ab_crosses_trimmed_segments_and_clears_on_new_title() {let p=bluray();exercise(&p,true);}
#[test] fn nonseekable_and_live_sources_cannot_enable_repeat() {
    let _blood=crate::BloodThread::enter().unwrap();let mut p=Player::default();
    let generation=p.transport.open();assert!(p.transport.ready(generation,1000,0));
    p.seekable=false;assert!(!p.can_repeat());assert_eq!(p.repeat_markers(),(-1,-1));
    p.seekable=true;p.live=true;assert!(!p.can_repeat());
    p.live=false;assert!(p.can_repeat());
    p.transport.close();assert!(!p.can_repeat());
}

#[test] fn ordinary_file_marks_and_failed_reopen_are_safe() {
    let root=root("ordinary");let file=root.join("standalone.m2ts");video(&file,"red","mpegts",2);
    crate::initialize().unwrap();crate::settings::set("video_hwdecode",0);
    let path=crate::wide(file.to_str().unwrap());assert_eq!(unsafe{crate::playlist::mpc_open(path.as_ptr())},1);
    drive("file open",|p|p.seekable && p.transport.state().load==2 && red(p));
    assert_eq!(commands::mpc_toggle_playback(),2);
    assert_eq!(commands::mpc_seek(400),1);drive("file A",|p|!p.queue.priming && p.timeline().0==400);
    assert_eq!(commands::mpc_command(1202),1);
    assert_eq!(commands::mpc_seek(800),1);drive("file B",|p|!p.queue.priming && p.timeline().0==800);
    assert_eq!(commands::mpc_command(1203),1);assert_eq!(with_player(|p|p.repeat_markers()),(400,800));
    assert_eq!(commands::mpc_seek(100),1);assert_eq!(with_player(|p|p.repeat_markers()),(-1,-1));
    let broken=root.join("broken.m2ts");fs::write(&broken,b"not a media stream").unwrap();
    let missing=crate::wide(broken.to_str().unwrap());
    assert_eq!(unsafe{crate::playlist::mpc_open(missing.as_ptr())},1);
    assert!(with_player(|p|!p.seekable && !p.can_repeat()));
    let until=Instant::now()+Duration::from_secs(15);
    while with_player(|p|p.transport.state().load!=3) {host::service();assert!(Instant::now()<until);thread::sleep(Duration::from_millis(4));}
    assert!(with_player(|p|!p.seekable && !p.can_repeat()));
    crate::shutdown();
}
