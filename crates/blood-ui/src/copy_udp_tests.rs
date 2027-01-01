use super::*;
use std::{fs, net::{Ipv4Addr, UdpSocket}, path::Path, time::{Duration,Instant}};

fn scratch()->tempfile::TempDir {
    let root=Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap().join(".cache/blood-udp-save-copy");
    fs::create_dir_all(&root).unwrap();
    let canonical=fs::canonicalize(root).unwrap();
    let rendered=canonical.to_string_lossy();
    let normal=rendered.strip_prefix(r"\\?\").unwrap_or(&rendered).to_owned();
    tempfile::Builder::new().prefix("abi-").tempdir_in(normal).unwrap()
}
fn port()->u16 { UdpSocket::bind((Ipv4Addr::LOCALHOST,0)).unwrap().local_addr().unwrap().port() }
fn create(source:&str)->*mut c_void {
    assert!(crate::with_player(|p|p.playlist.open(&[source.to_string()])), "source {source}: {}",crate::ERROR.with_borrow(|e|e.clone()));
    mpc_copy_create()
}
fn status(job:*mut c_void)->CopyStatus {
    let mut value:CopyStatus=unsafe { std::mem::zeroed() };
    unsafe { mpc_copy_status(job,&mut value) };
    value
}
fn await_status(job:*mut c_void,condition:impl Fn(&CopyStatus)->bool)->CopyStatus {
    let end=Instant::now()+Duration::from_secs(7);
    loop {
        let s=status(job);
        if condition(&s) { return s; }
        assert!(Instant::now()<end,"timeout phase={} bytes={}",s.phase,s.written);
        std::thread::sleep(Duration::from_millis(10));
    }
}
fn start(job:*mut c_void,path:&Path,overwrite:i32) {
    let name=crate::wide(&path.to_string_lossy());
    unsafe { mpc_copy_start(job,name.as_ptr(),0,overwrite) };
}
fn clean(dir:&Path) { assert!(!fs::read_dir(dir).unwrap().any(|entry|entry.unwrap().file_name().to_string_lossy().starts_with(".blood-udp-"))); }

#[test]
fn abi_udp_keep_preserves_datagrams_and_existing_destination() {
    let temp=scratch(); let dst=temp.path().join("copy.ts"); let listen_port=port();
    let job=create(&format!("udp://@127.0.0.1:{listen_port}")); assert!(!job.is_null());
    assert_eq!(status(job).flags & 4,4);
    start(job,&dst,0); assert_eq!(status(job).phase,1);
    let sender=UdpSocket::bind((Ipv4Addr::LOCALHOST,0)).unwrap();
    let address=(Ipv4Addr::LOCALHOST,listen_port);
    // The first byte is a readiness marker; once counted, send each payload once.
    let end=Instant::now()+Duration::from_secs(3);
    while status(job).written==0 {
        assert!(Instant::now()<end);
        sender.send_to(b"X",address).unwrap();
        std::thread::sleep(Duration::from_millis(30));
    }
    std::thread::sleep(Duration::from_millis(250));
    let marker_count=status(job).written as usize;
    let payloads:[&[u8];3]=[b"first\0",b"second payload",b"\xff\x00\x11"];
    for data in payloads { sender.send_to(data,address).unwrap(); }
    let expected_len=marker_count+payloads.iter().map(|p|p.len()).sum::<usize>();
    await_status(job,|s|s.written>=expected_len as u64);
    unsafe { mpc_copy_stop(job,1) };
    assert_eq!(await_status(job,|s|s.phase>=3 && s.phase!=7).phase,3);
    let mut expected=vec![b'X';marker_count]; for data in payloads { expected.extend_from_slice(data); }
    assert_eq!(fs::read(&dst).unwrap(),expected);
    unsafe { mpc_copy_free(job) }; clean(temp.path());

    let second_port=port();
    let job=create(&format!("udp://127.0.0.1:{second_port}")); assert!(!job.is_null());
    start(job,&dst,0); assert_eq!(status(job).phase,6);
    assert_eq!(fs::read(&dst).unwrap(),expected);
    start(job,&dst,1);
    let address=(Ipv4Addr::LOCALHOST,second_port);
    let end=Instant::now()+Duration::from_secs(3);
    while status(job).written==0 {
        assert!(Instant::now()<end);
        sender.send_to(b"Y",address).unwrap();
        std::thread::sleep(Duration::from_millis(30));
    }
    std::thread::sleep(Duration::from_millis(250));
    let n=status(job).written as usize;
    assert_eq!(fs::read(&dst).unwrap(),expected);
    unsafe { mpc_copy_stop(job,1) };
    assert_eq!(await_status(job,|s|s.phase>=3 && s.phase!=7).phase,3);
    assert_eq!(fs::read(&dst).unwrap(),vec![b'Y';n]);
    unsafe { mpc_copy_free(job) }; clean(temp.path());
}

#[test]
fn abi_udp_cancel_close_empty_and_bad_sources() {
    let temp=scratch(); let dst=temp.path().join("cancel.ts");
    let job=create(&format!("udp://127.0.0.1:{}",port())); assert!(!job.is_null());
    start(job,&dst,0); std::thread::sleep(Duration::from_millis(300)); assert_eq!(status(job).phase,1);
    unsafe { mpc_copy_stop(job,0) };
    assert_eq!(await_status(job,|s|s.phase==5).phase,5);
    unsafe { mpc_copy_free(job) }; assert!(!dst.exists()); clean(temp.path());

    let job=create(&format!("udp://127.0.0.1:{}",port())); assert!(!job.is_null());
    start(job,&dst,0); unsafe { mpc_copy_free(job) }; assert!(!dst.exists()); clean(temp.path());

    let job=create(&format!("udp://127.0.0.1:{}",port())); assert!(!job.is_null());
    start(job,&dst,0); unsafe { mpc_copy_stop(job,1) };
    assert_eq!(await_status(job,|s|s.phase==4).phase,4);
    unsafe { mpc_copy_free(job) }; assert!(!dst.exists()); clean(temp.path());

    let job=create(&format!("udp://127.0.0.1:{}",port())); assert!(!job.is_null());
    let empty=crate::wide("");
    unsafe { mpc_copy_start(job,empty.as_ptr(),0,0) };
    assert_eq!(status(job).phase,4);
    let target=crate::wide(&dst.to_string_lossy());
    unsafe { mpc_copy_start(job,target.as_ptr(),1,0) };
    assert_eq!(status(job).phase,4);
    unsafe { mpc_copy_free(job) }; assert!(!dst.exists()); clean(temp.path());

    for source in ["udp://127.0.0.1:0","udp://1.2.3.999:1234","udp://localhost:1234","udp://1.2.3.4:"] {
        let name=crate::wide(source);
        assert_eq!(unsafe { crate::playlist::mpc_open(name.as_ptr()) },0,"{source}");
    }
    let nested=temp.path().join("untrusted.m3u");
    fs::write(&nested,format!("#EXTM3U\nudp://127.0.0.1:{}\n",port())).unwrap();
    let name=crate::wide(&nested.to_string_lossy());
    assert_eq!(unsafe { crate::playlist::mpc_open(name.as_ptr()) },0);
}

#[test]
fn abi_local_copy_still_copies_without_udp_flag() {
    let temp=scratch(); let input=temp.path().join("input.wav"); let dst=temp.path().join("copy.wav");
    let mut wav=b"RIFF\x2c\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data\x08\0\0\0".to_vec();
    wav.extend_from_slice(&[1,0,2,0,3,0,4,0]);
    fs::write(&input,&wav).unwrap();
    let job=create(input.to_str().unwrap()); assert!(!job.is_null()); assert_eq!(status(job).flags & 4,0);
    start(job,&dst,0); assert_eq!(await_status(job,|s|s.phase==3 || s.phase==4).phase,3);
    assert_eq!(fs::read(&dst).unwrap(),wav);
    unsafe { mpc_copy_free(job) }; clean(temp.path());
}

#[test]
fn abi_accepts_explicit_udp_open_and_closes_cleanly() {
    const CHILD:&str="BLOOD_UDP_COPY_OPEN_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let temp=scratch();
        let result=std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact","library::copy_udp_tests::abi_accepts_explicit_udp_open_and_closes_cleanly","--nocapture"])
            .env(CHILD,"1").env("MPC_REDUX_CONFIG_DIR",temp.path())
            .env("BLOOD_SETTINGS_TEST",temp.path()).env("BLOOD_DEVICES_TEST",temp.path())
            .current_dir(temp.path()).status().unwrap();
        assert!(result.success());
        return;
    }
    let source=format!("udp://127.0.0.1:{}",port());
    let name=crate::wide(&source);
    assert_eq!(unsafe { crate::playlist::mpc_open(name.as_ptr()) },1);
    let job=mpc_copy_create(); assert!(!job.is_null());
    assert_eq!(status(job).flags & 4,4);
    unsafe { mpc_copy_free(job) };
    crate::with_player(|player|player.close());
}
