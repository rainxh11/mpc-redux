use super::*;
fn broadcast_channel()->Channel {
 let spec=tuner_live::Broadcast::new(474000,8000,27,5,1).unwrap();
 Channel {key:ChannelKey {pref:7,frequency:474000,service:27,transport:5,network:1},number:7,radio:false,encrypted:false,name:"Example".into(),source:PathBuf::from(spec.stored()),audio:vec![crate::dvb::Stream {pid:101,stream_type:3,language:Some("eng".into()),subtitle_type:None,composition_page:None,ancillary_page:None}],events:Vec::new(),verified:true}
}
#[test]
fn untrusted_import_rejects_broadcast_and_saved_identity_is_checked() {
 let row="7\t474000\t27\t5\t1\t7\t0\t0\tExample\tbda-dvbt:474000:8000:27:5:1\t101,3,eng\n";
 assert!(parse_channels(row).is_err());
 let parsed=parse_channels_internal(row,true).unwrap();assert_eq!(parsed[0].audio[0].pid,101);
 assert!(parse_channels_internal(&row.replace("474000:8000:27", "474001:8000:27"),true).is_err());
 assert!(parse_channels_internal(&row.replace("101,3,eng","8191,3,eng"),true).is_err());
 assert!(parse_channels_internal(&row.replace("101,3,eng","101,3,eng;101,3,fra"),true).is_err());
}
#[test]
#[ignore = "requires an isolated test profile"]
fn saved_broadcast_loads_without_opening_hardware_and_preserves_audio() {
 const CHILD:&str="BLOOD_BROADCAST_SAVE_TEST";
 if std::env::var_os(CHILD).is_none() {
    let profile=tempfile::tempdir().unwrap();
    let status=std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact","devices::tuner_live_tests::saved_broadcast_loads_without_opening_hardware_and_preserves_audio","--ignored","--nocapture"])
        .env(CHILD,"1").env("BLOOD_DEVICES_TEST",profile.path())
        .env("MPC_REDUX_CONFIG_DIR",profile.path()).current_dir(profile.path()).status().unwrap();
    assert!(status.success());
    return
 }
 let file=channel_file();assert!(!file.exists());
 let channel=broadcast_channel();
 NAV.with(|n|{let mut n=n.borrow_mut();n.pending=vec![channel.clone()];n.scan_state=4;n.scan_job=None;});
 commit_imported_channels().unwrap();
 let loaded=navigation_init();assert_eq!(loaded.saved.len(),1);assert_eq!(loaded.saved[0].key,channel.key);
 assert_eq!(loaded.saved[0].audio[0].pid,101);assert_eq!(loaded.saved[0].audio[0].language.as_deref(),Some("eng"));
 assert!(loaded.saved[0].verified);assert!(loaded.broadcast_active.is_none());
 std::fs::remove_file(&file).unwrap();
 let imported=file.with_file_name("untrusted.tsv");
 std::fs::write(&imported,"7\t474000\t27\t5\t1\t7\t0\t0\tExample\tbda-dvbt:474000:8000:27:5:1\t101,3,eng\n").unwrap();
 assert!(import_channels(&imported).is_err());std::fs::remove_file(imported).unwrap();
 std::fs::write(&file,"malformed channel state\n").unwrap();
 assert!(save_channels(&[channel]).is_err());
 assert_eq!(std::fs::read_to_string(&file).unwrap(),"malformed channel state\n");
 std::fs::remove_file(file).unwrap();
}
#[test]
fn runtime_guard_serializes_scan_and_live_open() {
 let guard=tuner_bda::RuntimeGuard::acquire().unwrap();assert!(tuner_bda::RuntimeGuard::acquire().is_err());drop(guard);
 assert!(tuner_bda::RuntimeGuard::acquire().is_ok());
}
