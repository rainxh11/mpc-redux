//! Synthetic scheduling policy checks; no recording is started.
use super::*;
#[test]
fn schedule_overlap_expiry_and_restart_state_use_private_profile() {
    const CHILD:&str="BLOOD_TUNER_SCHEDULE_419_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let profile=std::env::current_dir().unwrap().join(".cache/blood-tuner-runtime-blood").join(format!("schedule-profile-{}",std::process::id()));
        std::fs::create_dir_all(&profile).unwrap();
        let status=std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact","devices::tuner_schedule_tests::schedule_overlap_expiry_and_restart_state_use_private_profile","--test-threads=1"]).env(CHILD,"1").env("BLOOD_DEVICES_TEST",&profile).env("MPC_REDUX_CONFIG_DIR",&profile).status().unwrap();
        assert!(status.success(),"schedule child failed in {profile:?}");return;
    }
    let _runtime=crate::BloodThread::enter().unwrap();
    let root=device_profile_dir();std::fs::create_dir_all(&root).unwrap();
    let source=root.join("synthetic.ts");std::fs::write(&source,b"local fixture").unwrap();
    let first=root.join("one.mkv");let second=root.join("two.mkv");
    assert!(add_schedule(100,200,50,&source,&first).is_ok());
    assert!(add_schedule(199,300,50,&source,&second).unwrap_err().contains("overlaps"));
    assert!(add_schedule(200,300,50,&source,&second).is_ok());
    assert!(add_schedule(300,400,50,&source,&first).unwrap_err().contains("destination"));
    assert!(poll_schedules(200).unwrap_err().contains("elapsed"));
    assert_eq!(schedules()[0].state,3);assert_eq!(schedules()[1].state,0);
    assert!(add_schedule(300,400,200,&source,&first).is_ok());
    let text=format!("10\t20\t1\t{}\t{}\n",source.display(),root.join("restart.mkv").display());
    std::fs::write(schedule_file(),text).unwrap();
    let recovered=load_schedules();assert_eq!(recovered.len(),1);assert_eq!(recovered[0].state,3);
}
