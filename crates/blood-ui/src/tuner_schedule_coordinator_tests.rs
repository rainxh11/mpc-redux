use super::*;
use super::tuner_schedule_coordinator::{Coordinator,Recording,Stop};
use std::{fs,io::{self,Read},process::Command,sync::{Condvar,Mutex,atomic::{AtomicBool,Ordering as AO}},time::{Duration,Instant}};
#[derive(Default)] struct Signal {state:Mutex<i32>,wake:Condvar}
#[derive(Clone)] struct Control(Arc<Signal>);
impl Stop for Control {
    fn request_clean_stop(&self) {*self.0.state.lock().unwrap()=1;self.0.wake.notify_all();}
    fn cancel(&self) {*self.0.state.lock().unwrap()=2;self.0.wake.notify_all();}
}
struct Fake {control:Control,cancel:Arc<AtomicBool>,packet:Option<Vec<u8>>,tail:Option<Vec<u8>>,fault:bool,finish_error:bool}
impl Read for Fake {
    fn read(&mut self,out:&mut [u8])->io::Result<usize> {
        if self.fault {return Err(io::Error::other("synthetic overflow"))}
        if let Some(p)=self.packet.take() {out[..p.len()].copy_from_slice(&p);return Ok(p.len())}
        let mut s=self.control.0.state.lock().unwrap();
        while *s==0 && !self.cancel.load(AO::Acquire) {s=self.control.0.wake.wait_timeout(s,Duration::from_millis(10)).unwrap().0;}
        if *s==2 || self.cancel.load(AO::Acquire) {return Err(io::Error::other("cancelled"))}
        if let Some(p)=self.tail.take() {out[..p.len()].copy_from_slice(&p);return Ok(p.len())}
        Ok(0)
    }
}
impl Recording for Fake {fn finish(self)->Result<(),String> {if self.finish_error {Err("finish failed".into())}else{Ok(())}}}
fn packet()->Vec<u8> {let mut p=vec![7u8;188];p[0]=0x47;p}
fn source(cancel:Arc<AtomicBool>,kind:&str)->(Fake,Control) {
    let control=Control(Arc::new(Signal::default()));
    let data=if kind=="bad-packet" {vec![0;188]} else {packet()};
    (Fake{control:control.clone(),cancel,packet:Some(data),tail:Some(packet()),fault:kind=="overflow",finish_error:kind=="finish-error"},control)
}
fn settle(job:&mut Coordinator<Control>,now:i64)->Result<bool,String> {
    let deadline=Instant::now()+Duration::from_secs(5);
    loop {match job.step(now) {Ok(false) if Instant::now()<deadline=>std::thread::sleep(Duration::from_millis(5)),r=>return r}}
}
fn wait_release() {
    let deadline=Instant::now()+Duration::from_secs(5);
    loop {if let Ok(lease)=reserve_capture(){drop(lease);return} assert!(Instant::now()<deadline,"worker did not release reservation");std::thread::sleep(Duration::from_millis(5));}
}
#[test]
fn streamed_schedule_uses_real_store_and_synthetic_reader() {
    const CHILD:&str="BLOOD_STREAM_COORDINATOR_446_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let root=PathBuf::from(std::env::var_os("TEMP").unwrap());
        let temp=tempfile::Builder::new().prefix("profile-").tempdir_in(root).unwrap();
        for stage in ["success","cancel","overflow","bad-packet","finish-error","clock","stale","collision","drop","factory","reservation"] {
            let dir=temp.path().join(stage);fs::create_dir(&dir).unwrap();
            let status=Command::new(std::env::current_exe().unwrap())
                .args(["--exact","devices::tuner_schedule_coordinator_tests::streamed_schedule_uses_real_store_and_synthetic_reader","--nocapture"])
                .env(CHILD,stage).env("BLOOD_DEVICES_TEST",&dir).env("MPC_REDUX_CONFIG_DIR",&dir).current_dir(&dir).status().unwrap();
            assert!(status.success(),"{stage} failed");
        }
        return;
    }
    let _runtime=crate::BloodThread::enter().unwrap();
    let root=device_profile_dir();let dest=root.join("capture.ts");let stage=std::env::var(CHILD).unwrap();
    let spec=tuner_live::Broadcast::new(474000,8000,11,1,1).unwrap();
    let id=tuner_schedule_store::add_broadcast(100,200,0,spec,&dest,"Live").unwrap();
    let mode=stage.clone();
    if stage=="reservation" {
        let lease=reserve_capture().unwrap();
        assert!(Coordinator::<Control>::start::<Fake,_>(id,100,|_,c|Ok(source(c,"success"))).is_err());
        drop(lease);
    }
    let mut job=Coordinator::<Control>::start::<Fake,_>(id,100,move|s,c| {
        assert_eq!(s,spec);if mode=="factory" {Err("open failed".into())}else{Ok(source(c,&mode))}
    }).unwrap();
    match stage.as_str() {
        "success"=>{assert!(settle(&mut job,200).unwrap());assert_eq!(fs::read(&dest).unwrap(),[packet(),packet()].concat());assert_eq!(tuner_schedule_store::checked().unwrap()[0].state,2);},
        "cancel"=>{job.cancel().unwrap();assert!(!dest.exists());assert_eq!(tuner_schedule_store::checked().unwrap()[0].state,4);},
        "overflow"|"bad-packet"|"finish-error"|"factory"=>{assert!(settle(&mut job,200).is_err());assert!(!dest.exists());assert_eq!(tuner_schedule_store::checked().unwrap()[0].state,3);},
        "clock"=>{assert!(!job.step(150).unwrap());assert!(job.step(149).is_err());assert!(!dest.exists());assert_eq!(tuner_schedule_store::checked().unwrap()[0].state,3);},
        "stale"=>{let file=schedule_file();let changed=format!("{}\n",fs::read_to_string(&file).unwrap());fs::write(&file,&changed).unwrap();assert!(job.step(200).is_err());assert!(!dest.exists());assert_eq!(fs::read_to_string(file).unwrap(),changed);},
        "collision"=>{fs::write(&dest,b"existing").unwrap();assert!(settle(&mut job,200).is_err());assert_eq!(fs::read(&dest).unwrap(),b"existing");assert_eq!(tuner_schedule_store::checked().unwrap()[0].state,3);},
        "drop"=>{drop(job);assert_eq!(tuner_schedule_store::checked().unwrap()[0].state,3);wait_release();assert!(!dest.exists());return},
        "reservation"=>{
            let src=root.join("local.ts");fs::write(&src,b"fixture").unwrap();select_file_capture(&src,&root.join("manual.ts")).unwrap();
            assert!(start_capture().unwrap_err().contains("recording"));job.cancel().unwrap();assert_eq!(tuner_schedule_store::checked().unwrap()[0].state,4);
        },_=>panic!("unknown stage")
    }
    drop(job);wait_release();
    assert!(!fs::read_dir(&root).unwrap().any(|e|e.unwrap().file_name().to_string_lossy().starts_with(".blood-stream-")));
}

#[test]
fn publication_recovers_at_process_boundaries_and_rejects_changed_evidence() {
    const CHILD:&str="BLOOD_454_RECOVERY_CHILD";
    let mode=std::env::var(CHILD).unwrap_or_default();
    if mode.is_empty() {
        let temp=tempfile::Builder::new().prefix("recovery-454-").tempdir_in(std::env::var_os("TEMP").unwrap()).unwrap();
        let exe=std::env::current_exe().unwrap();
        for case in ["prepublish","prepared","linked","committed","marker-removed","collision","changed-stage","changed-stage-after-commit","changed-schedule","corrupt","replaced-output"] {
            let root=temp.path().join(case);fs::create_dir(&root).unwrap();
            if case=="prepublish" {
                let status=Command::new(&exe).args(["--exact","devices::tuner_schedule_coordinator_tests::publication_recovers_at_process_boundaries_and_rejects_changed_evidence"])
                    .env(CHILD,"prepublish").env_remove("BLOOD_454_CRASH").env("BLOOD_DEVICES_TEST",&root).env("MPC_REDUX_CONFIG_DIR",&root).status().unwrap();
                assert!(status.success());continue
            }
            let point=match case {"collision"|"changed-stage"|"changed-schedule"|"corrupt"=>"prepared","replaced-output"=>"linked","changed-stage-after-commit"=>"committed",other=>other};
            let status=Command::new(&exe).args(["--exact","devices::tuner_schedule_coordinator_tests::publication_recovers_at_process_boundaries_and_rejects_changed_evidence"])
                .env(CHILD,"create").env("BLOOD_454_CRASH",point).env("BLOOD_DEVICES_TEST",&root).env("MPC_REDUX_CONFIG_DIR",&root).status().unwrap();
            assert_eq!(status.code(),Some(86),"crash point {case}");
            let dest=root.join("capture.ts");let marker=root.join("blood-recording-pending-v1");
            let stage=||fs::read_dir(&root).unwrap().map(|e|e.unwrap().path()).find(|p|p.file_name().unwrap().to_string_lossy().starts_with(".blood-stream-")).unwrap();
            match case {
                "collision"=>fs::write(&dest,b"foreign").unwrap(),
                "changed-stage"|"changed-stage-after-commit"=>{let p=stage();let mut b=fs::read(&p).unwrap();b.push(7);fs::write(p,b).unwrap()},
                "changed-schedule"=>{let p=root.join("blood-recording-schedules-v1.tsv");let mut s=fs::read_to_string(&p).unwrap();s.push('\n');fs::write(p,s).unwrap()},
                "corrupt"=>fs::write(&marker,b"corrupt").unwrap(),
                "replaced-output"=>{fs::remove_file(&dest).unwrap();fs::write(&dest,b"foreign replacement").unwrap()},
                _=>(),
            }
            let bad=matches!(case,"collision"|"changed-stage"|"changed-stage-after-commit"|"changed-schedule"|"corrupt"|"replaced-output");
            let before=if bad {Some(fs::read(&stage()).unwrap())}else{None};
            let status=Command::new(&exe).args(["--exact","devices::tuner_schedule_coordinator_tests::publication_recovers_at_process_boundaries_and_rejects_changed_evidence"])
                .env(CHILD,if bad {"reject"}else{"recover"}).env_remove("BLOOD_454_CRASH").env("BLOOD_DEVICES_TEST",&root).env("MPC_REDUX_CONFIG_DIR",&root).status().unwrap();
            assert!(status.success(),"recovery case {case}");
            if !bad {
                let status=Command::new(&exe).args(["--exact","devices::tuner_schedule_coordinator_tests::publication_recovers_at_process_boundaries_and_rejects_changed_evidence"])
                    .env(CHILD,"recover").env_remove("BLOOD_454_CRASH").env("BLOOD_DEVICES_TEST",&root).env("MPC_REDUX_CONFIG_DIR",&root).status().unwrap();
                assert!(status.success(),"second restart {case}");
            }
            if let Some(bytes)=before {assert_eq!(fs::read(stage()).unwrap(),bytes);assert!(marker.exists());}
            if case=="collision" {assert_eq!(fs::read(&dest).unwrap(),b"foreign");}
            if case=="replaced-output" {assert_eq!(fs::read(&dest).unwrap(),b"foreign replacement");}
        }
        return
    }
    let _runtime=crate::BloodThread::enter().unwrap();
    let root=device_profile_dir();let dest=root.join("capture.ts");
    if mode=="reject" {assert!(tuner_schedule_store::checked().is_err());return}
    if mode=="recover" {
        assert_eq!(tuner_schedule_store::checked().unwrap()[0].state,2);
        assert_eq!(fs::read(&dest).unwrap(),[packet(),packet()].concat());
        assert!(!root.join("blood-recording-pending-v1").exists());
        assert_eq!(tuner_schedule_store::checked().unwrap()[0].state,2);return
    }
    let spec=tuner_live::Broadcast::new(474000,8000,11,1,1).unwrap();
    let id=tuner_schedule_store::add_broadcast(100,200,0,spec,&dest,"Live").unwrap();
    if mode=="prepublish" {
        use std::io::Write;
        let rows=tuner_schedule_store::checked().unwrap();let snapshot=tuner_schedule_store::transition(&rows,id,1).unwrap();
        let stage=root.join(".blood-stream-substituted.tmp");let mut original=fs::File::create(&stage).unwrap();
        original.write_all(&packet()).unwrap();original.sync_all().unwrap();
        let expected=tuner_schedule_store::stage_identity(&original).unwrap();drop(original);
        fs::remove_file(&stage).unwrap();fs::write(&stage,b"foreign stage").unwrap();
        let error=tuner_schedule_store::publish(&snapshot,id,&stage,expected).err().unwrap();
        assert!(error.pending);assert_eq!(fs::read(&stage).unwrap(),b"foreign stage");
        assert!(!dest.exists());assert!(!root.join("blood-recording-pending-v1").exists());return
    }
    let mut job=Coordinator::<Control>::start::<Fake,_>(id,100,|_,c|Ok(source(c,"success"))).unwrap();
    let _=settle(&mut job,200);
    panic!("fault point did not exit");
}
