//! Headless ABI capture controls against generated local video files.
use super::*;
use std::{process::Command,time::{Duration,Instant}};

fn wide(path:&Path)->Vec<u16> {path.to_str().unwrap().encode_utf16().chain([0]).collect()}
fn read(index:i32,choice:i32)->Option<(CaptureInfo,String)> {
    let mut info=CaptureInfo{label:std::ptr::null(),kind:0,tab:0,enabled:0,selected:0,count:0};
    let mut out=[0u16;1024];
    if unsafe{mpc_capture_read(index,choice,&mut info,out.as_mut_ptr(),out.len() as i32)}==0{return None}
    Some((info,String::from_utf16(&out[..out.iter().position(|x|*x==0).unwrap()]).unwrap()))
}
fn generate(path:&Path,color:&str) {
    let output=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").unwrap()).args(["-nostdin","-y","-loglevel","error","-f","lavfi","-i",&format!("color=c={color}:size=64x48:rate=10:duration=1"),"-c:v","ffv1","-threads","1"]).arg(path).output().unwrap();
    assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
}
fn hashes(path:&Path)->String {
    let output=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").unwrap()).args(["-nostdin","-loglevel","error","-i"]).arg(path).args(["-map","0:v:0","-f","framemd5","-"]).output().unwrap();
    assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap().lines().filter(|l|!l.starts_with('#')).map(|l|l.rsplit(',').next().unwrap().trim()).collect::<Vec<_>>().join(",")
}
fn finished() {
    let end=Instant::now()+Duration::from_secs(15);
    loop {if let Some(result)=capture_status(){result.unwrap();return}assert!(Instant::now()<end);std::thread::sleep(Duration::from_millis(5));}
}
#[test]
fn controls_change_real_source_destination_and_container_without_overwriting() {
    let _runtime=crate::BloodThread::enter().unwrap();
    let root=PathBuf::from(std::env::var_os("MPC_REDUX_CONFIG_DIR").unwrap()).join(format!("capture-controls-{}",std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let a=root.join("red.mkv");let b=root.join("blue.mkv");generate(&a,"red");generate(&b,"blue");
    let initial=root.join("first.mkv");select_file_capture(&a,&initial).unwrap();
    let (input,_)=read(0,-1).unwrap();assert_eq!((input.kind,input.tab,input.enabled),(4,0,1));
    let (dest,_)=read(1,-1).unwrap();assert_eq!((dest.kind,dest.tab,dest.enabled),(4,3,1));
    let (container,_)=read(2,-1).unwrap();assert_eq!((container.kind,container.tab,container.count,container.selected),(0,3,5,0));
    assert!(read(2,5).is_none());assert!(read(2,-2).is_none());
    assert_eq!(unsafe{mpc_capture_change(1,-1,[0xd800u16,0].as_ptr())},0);
    assert_eq!(read(1,-1).unwrap().1,initial.to_str().unwrap());
    assert_eq!(unsafe{mpc_capture_change(0,-1,wide(&b).as_ptr())},1);
    let existing=root.join("occupied.avi");std::fs::write(&existing,b"keep").unwrap();
    assert_eq!(unsafe{mpc_capture_change(1,-1,wide(&existing).as_ptr())},0);
    assert_eq!(std::fs::read(&existing).unwrap(),b"keep");
    assert_eq!(unsafe{mpc_capture_change(2,9,std::ptr::null())},0);
    let collision=root.join("first.mp4");std::fs::write(&collision,b"keep container").unwrap();
    assert_eq!(unsafe{mpc_capture_change(2,1,std::ptr::null())},0);
    assert_eq!(std::fs::read(&collision).unwrap(),b"keep container");
    assert_eq!(unsafe{mpc_capture_change(2,2,std::ptr::null())},1);
    let output=root.join("first.avi");assert_eq!(read(1,-1).unwrap().1,output.to_str().unwrap());
    assert_eq!(mpc_capture_record(1),1);finished();
    assert_eq!(hashes(&output),hashes(&b));assert_ne!(hashes(&output),hashes(&a));
    let probe=Command::new(std::env::var_os("REDUX_TEST_FFPROBE").unwrap()).args(["-v","error","-show_entries","format=format_name","-of","default=nw=1:nk=1"]).arg(&output).output().unwrap();
    assert!(probe.status.success());assert_eq!(String::from_utf8_lossy(&probe.stdout).trim(),"avi");
    let second=root.join("second.mkv");assert_eq!(unsafe{mpc_capture_change(1,-1,wide(&second).as_ptr())},1);
    assert_eq!(mpc_capture_record(1),1);finished();assert_eq!(hashes(&second),hashes(&b));
    assert_eq!(unsafe{mpc_capture_change(1,-1,wide(&output).as_ptr())},0);
    assert_eq!(unsafe{mpc_capture_change(0,-1,wide(&root.join("missing.mkv")).as_ptr())},0);
    clear_file_capture().unwrap();
}

#[test]
fn recording_locks_controls_and_stop_leaves_destination_reusable() {
    let _runtime=crate::BloodThread::enter().unwrap();
    let root=PathBuf::from(std::env::var_os("MPC_REDUX_CONFIG_DIR").unwrap()).join(format!("capture-stop-{}",std::process::id()));
    std::fs::create_dir_all(&root).unwrap();let input=root.join("long.nut");
    let output=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").unwrap())
        .args(["-nostdin","-y","-loglevel","error","-f","lavfi","-i","testsrc2=size=640x480:rate=30:duration=5","-c:v","rawvideo","-pix_fmt","yuv420p","-threads","1","-f","nut"])
        .arg(&input).output().unwrap();assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
    let destination=root.join("recorded.nut");select_file_capture(&input,&destination).unwrap();
    assert_eq!(mpc_capture_record(1),1);
    let (info,_)=read(1,-1).unwrap();assert_eq!(info.enabled,0);
    assert_eq!(unsafe{mpc_capture_change(1,-1,wide(&root.join("other.nut")).as_ptr())},0);
    assert_eq!(unsafe{mpc_capture_change(2,0,std::ptr::null())},0);
    assert_eq!(mpc_capture_record(0),1);
    let end=Instant::now()+Duration::from_secs(15);
    let result=loop {if let Some(result)=capture_status(){break result}assert!(Instant::now()<end);std::thread::sleep(Duration::from_millis(5));};
    if result.is_ok(){assert!(destination.is_file())}else{assert!(!destination.exists())}
    let next=root.join("after-stop.nut");assert_eq!(unsafe{mpc_capture_change(1,-1,wide(&next).as_ptr())},1);
    assert_eq!(mpc_capture_record(1),1);finished();assert!(next.is_file());
    clear_file_capture().unwrap();
}
