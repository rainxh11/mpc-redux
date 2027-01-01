use super::*;
use super::tuner_schedule_ui::*;
use std::{fs,process::Command};

#[derive(Default)] struct SourceRows(Vec<(u64,String,bool,String)>);
extern "C" fn source(ctx:*mut c_void,id:u64,name:*const u16,_path:*const u16,eligible:i32,reason:*const u16,_pref:i32,_frequency:u32,_service:u32,_transport:u32,_network:u32) {
    unsafe { &mut *ctx.cast::<SourceRows>() }.0.push((id,unsafe{crate::wide_string(name)},eligible!=0,unsafe{crate::wide_string(reason)}));
}
#[derive(Default)] struct Rows(Vec<(u64,i64,i64,i32,String,String)>);
extern "C" fn row(ctx:*mut c_void,id:u64,start:i64,end:i64,state:i32,name:*const u16,dst:*const u16) {
    unsafe{&mut *ctx.cast::<Rows>()}.0.push((id,start,end,state,unsafe{crate::wide_string(name)},unsafe{crate::wide_string(dst)}));
}
fn read()->(Rows,u64) {
    let mut rows=Rows::default();let mut revision=0;
    assert_eq!(unsafe{mpc_tuner_schedule_read((&mut rows as *mut Rows).cast(),Some(row),&mut revision)},1);
    (rows,revision)
}
fn sources()->(SourceRows,u64) {
    let mut rows=SourceRows::default();let mut revision=0;
    assert_eq!(unsafe{mpc_tuner_schedule_sources((&mut rows as *mut SourceRows).cast(),Some(source),&mut revision)},1);
    (rows,revision)
}
fn channel(pref:i32,name:&str,source:PathBuf)->Channel {
    Channel{key:ChannelKey{pref,frequency:0,service:pref as u32,transport:1,network:1},number:pref,radio:false,encrypted:false,name:name.into(),source,audio:Vec::new(),events:Vec::new(),verified:true}
}
fn add(index:u64,revision:u64,start:i64,end:i64,dst:&Path)->u64 {
    let wide=crate::wide(&dst.to_string_lossy());
    unsafe{mpc_tuner_schedule_add(index,revision,start,end,wide.as_ptr())}
}

#[test]
fn abi_migrates_ids_and_rejects_stale_or_invalid_actions_without_recording() {
    const CHILD:&str="BLOOD_TUNER_SCHEDULE_427_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let root=std::env::temp_dir();
        fs::create_dir_all(&root).unwrap();
        let temp=tempfile::Builder::new().prefix("profile-").tempdir_in(root).unwrap();
        let source=temp.path().join("source.ts");fs::write(&source,b"synthetic source").unwrap();
        let legacy=format!("4102444800\t4102444860\t0\t{}\t{}\n4102444900\t4102444960\t1\t{}\t{}\n",source.display(),temp.path().join("old.ts").display(),source.display(),temp.path().join("running.ts").display());
        fs::write(temp.path().join("blood-recording-schedules-v1.tsv"),legacy).unwrap();
        for stage in ["write","read","stale","invalid"] {
            let result=Command::new(std::env::current_exe().unwrap())
                .args(["--exact","devices::tuner_schedule_ui_tests::abi_migrates_ids_and_rejects_stale_or_invalid_actions_without_recording","--nocapture"])
                .env(CHILD,stage).env("BLOOD_DEVICES_TEST",temp.path()).env("MPC_REDUX_CONFIG_DIR",temp.path())
                .current_dir(temp.path()).status().unwrap();
            assert!(result.success(),"{stage} failed");
        }
        return;
    }
    let _runtime=crate::BloodThread::enter().unwrap();
    let root=device_profile_dir();let source_path=root.join("source.ts");let file=schedule_file();
    match std::env::var(CHILD).unwrap().as_str() {
        "write"=>{
            let broadcast=tuner_live::Broadcast::new(474000,8000,11,1,1).unwrap();
            NAV.with(|n|n.borrow_mut().saved=vec![channel(1,"Local 雪",source_path.clone()),channel(2,"Live",PathBuf::from(broadcast.stored()))]);
            let (src,source_rev)=sources();
            assert_eq!(src.0.len(),2);assert!(src.0[0].2);assert!(!src.0[1].2);assert!(src.0[1].3.contains("not supported"));
            let (legacy,rev)=read();assert_eq!(legacy.0.iter().map(|r|(r.0,r.3)).collect::<Vec<_>>(),[(1,0),(2,3)]);
            let before=fs::read(&file).unwrap();
            assert_eq!(add(2,source_rev,4102445000,4102445060,&root.join("unsupported.ts")),0);
            assert_eq!(add(1,source_rev,0,1,&root.join("invalid.ts")),0);
            let exists=root.join("exists.ts");fs::write(&exists,b"keep").unwrap();
            assert_eq!(add(1,source_rev,4102445000,4102445060,&exists),0);
            assert_eq!(fs::read(&file).unwrap(),before);
            NAV.with(|n|n.borrow_mut().saved[0].name="Changed".into());
            assert_eq!(add(1,source_rev,4102445000,4102445060,&root.join("new.ts")),0);
            NAV.with(|n|n.borrow_mut().saved[0].name="Local 雪".into());
            let id=add(1,source_rev,4102445000,4102445060,&root.join("new.ts"));assert_eq!(id,3);
            assert_eq!(mpc_tuner_schedule_cancel(id,rev),0);
            let (rows,rev)=read();assert_eq!(rows.0.len(),3);
            assert_eq!(mpc_tuner_schedule_cancel(999,rev),0);
            assert_eq!(mpc_tuner_schedule_cancel(id,rev),1);
            assert_eq!(mpc_tuner_schedule_cancel(id,rev),0);
            let (rows,_)=read();assert_eq!(rows.0.iter().map(|r|(r.0,r.3)).collect::<Vec<_>>(),[(1,0),(2,3),(3,4)]);
            assert_eq!(fs::read(exists).unwrap(),b"keep");
            assert!(!root.join("new.ts").exists());
        },
        "read"=>{
            let (rows,_)=read();assert_eq!(rows.0.iter().map(|r|(r.0,r.3)).collect::<Vec<_>>(),[(1,0),(2,3),(3,4)]);
            assert_eq!(rows.0[2].4,"Local 雪");
        },
        "stale"=>{
            let (rows,rev)=read();let mut changed=fs::read_to_string(&file).unwrap();
            changed.push_str(&format!("4102445200\t4102445260\t0\t{}\t{}\n",source_path.display(),root.join("other.ts").display()));
            fs::write(&file,&changed).unwrap();
            assert_eq!(mpc_tuner_schedule_cancel(rows.0[0].0,rev),0);
            assert_eq!(fs::read_to_string(&file).unwrap(),changed);
            assert!(!fs::read_dir(&root).unwrap().any(|e|e.unwrap().file_name().to_string_lossy().starts_with(".blood-schedules-")));
        },
        "invalid"=>{
            fs::write(&file,b"invalid schedule\n").unwrap();
            let mut rows=Rows::default();let mut revision=0;
            assert_eq!(unsafe{mpc_tuner_schedule_read((&mut rows as *mut Rows).cast(),Some(row),&mut revision)},0);
            assert_eq!(fs::read(&file).unwrap(),b"invalid schedule\n");
            assert_eq!(mpc_tuner_schedule_cancel(1,1),0);
            assert_eq!(fs::read(&file).unwrap(),b"invalid schedule\n");
        },_=>panic!("unexpected stage")
    }
}


#[test]
fn broadcast_identity_is_inert_persistent_and_rejects_stale_scan() {
    const CHILD:&str="BLOOD_TUNER_IDENTITY_438_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let root=std::env::temp_dir();
        fs::create_dir_all(&root).unwrap();
        let temp=tempfile::Builder::new().prefix("profile-").tempdir_in(root).unwrap();
        for stage in ["write","read","malformed"] {
            let status=Command::new(std::env::current_exe().unwrap())
                .args(["--exact","devices::tuner_schedule_ui_tests::broadcast_identity_is_inert_persistent_and_rejects_stale_scan","--nocapture"])
                .env(CHILD,stage).env("BLOOD_DEVICES_TEST",temp.path()).env("MPC_REDUX_CONFIG_DIR",temp.path())
                .current_dir(temp.path()).status().unwrap();
            assert!(status.success(),"{stage} failed");
        }
        return;
    }
    let _runtime=crate::BloodThread::enter().unwrap();
    let root=device_profile_dir();let file=schedule_file();
    let spec=tuner_live::Broadcast::new(474000,8000,11,1,1).unwrap();
    match std::env::var(CHILD).unwrap().as_str() {
        "write"=>{
            let mut c=channel(1,"Live",PathBuf::from(spec.stored()));
            c.key.frequency=spec.frequency;c.key.service=spec.service.into();
            NAV.with(|n|n.borrow_mut().saved=vec![c]);
            let (list,rev)=sources();assert!(!list.0[0].2);
            let mut out=BroadcastIdentity{frequency:0,bandwidth:0,service:0,transport:0,network:0};
            assert_eq!(unsafe{mpc_tuner_schedule_broadcast_identity(1,rev,&mut out)},1);
            assert_eq!(out,BroadcastIdentity::from(spec));
            NAV.with(|n|n.borrow_mut().scan_generation+=1);
            assert_eq!(unsafe{mpc_tuner_schedule_broadcast_identity(1,rev,&mut out)},0);
            let (_,rev)=sources();
            NAV.with(|n|n.borrow_mut().saved[0].source=PathBuf::from(tuner_live::Broadcast::new(474000,7000,11,1,1).unwrap().stored()));
            assert_eq!(unsafe{mpc_tuner_schedule_broadcast_identity(1,rev,&mut out)},0);
            NAV.with(|n|n.borrow_mut().saved[0].source=PathBuf::from(spec.stored()));
            NAV.with(|n|n.borrow_mut().saved[0].key.service=12);
            let (_,mismatch)=sources();assert_eq!(unsafe{mpc_tuner_schedule_broadcast_identity(1,mismatch,&mut out)},0);
            NAV.with(|n|n.borrow_mut().saved[0].key.service=11);
            let (_,rev)=sources();
            assert_eq!(add(1,rev,4102445000,4102445060,&root.join("blocked.ts")),0);
            assert!(!file.exists());
            let id=prepare_broadcast(1,rev,4102445000,4102445060,4102440000,&root.join("future.ts")).unwrap();
            assert_eq!(id,1);
            let before=fs::read(&file).unwrap();
            assert!(tuner_schedule_store::add_broadcast(4102445050,4102445100,4102440000,spec,&root.join("overlap.ts"),"Live").is_err());
            assert!(tuner_schedule_store::add_broadcast(1,2,4102440000,spec,&root.join("past.ts"),"Live").is_err());
            assert_eq!(fs::read(&file).unwrap(),before);
            assert_eq!(tuner_schedule_store::add_broadcast(4102445100,4102445160,4102440000,spec,&root.join("due.ts"),"Live").unwrap(),2);
            let (rows,view)=read();assert_eq!(rows.0.len(),2);
            assert_eq!(unsafe{mpc_tuner_schedule_read_identity(id,view,&mut out)},1);
            assert_eq!(out,BroadcastIdentity::from(spec));
            assert_eq!(unsafe{mpc_tuner_schedule_read_identity(id,view+1,&mut out)},0);
            assert_eq!(tuner_schedule_store::checked().unwrap()[0].broadcast,Some(spec));
            assert!(!root.join("future.ts").exists());
        },
        "read"=>{
            assert_eq!(tuner_schedule_store::checked().unwrap()[0].broadcast,Some(spec));
            let (_,rev)=read();assert_eq!(mpc_tuner_schedule_cancel(1,rev),1);
            assert_eq!(tuner_schedule_store::checked().unwrap()[0].state,4);
            assert!(tuner_schedule_store::poll_schedules(4102445100).is_err());
            assert_eq!(tuner_schedule_store::checked().unwrap()[1].state,3);
            assert!(!root.join("due.ts").exists());
        },
        "malformed"=>{
            let bad=format!("4102445000\t4102445060\t0\tbda-dvbt:474000:8000:0:1:1\t{}\t1\tLive\tbda-dvbt\n",root.join("x.ts").display());
            fs::write(&file,&bad).unwrap();let mut rows=Rows::default();let mut rev=0;
            assert_eq!(unsafe{mpc_tuner_schedule_read((&mut rows as *mut Rows).cast(),Some(row),&mut rev)},0);
            assert_eq!(fs::read_to_string(&file).unwrap(),bad);
        },_=>panic!("unexpected stage")
    }
}
