use super::*;

fn channel(service:u16)->Channel {
    let key=ChannelKey {pref:i32::from(service),frequency:474000,service:u32::from(service),transport:5,network:1};
    let spec=tuner_live::Broadcast::new(474000,8000,service.into(),5,1).unwrap();
    Channel {key,number:i32::from(service),radio:false,encrypted:false,name:"Synthetic".into(),source:PathBuf::from(spec.stored()),audio:vec![],events:vec![],verified:true}
}
fn start(channel:Channel,path:&str,ready:bool) -> i64 {
    let key=channel.key;
    NAV.with(|n| {let mut n=n.borrow_mut();n.saved=vec![channel];n.broadcast_active=Some((path.into(),key));});
    NAV_TRACKED.set(true);
    crate::with_player(|p| {
        p.close();
        let generation=p.transport.open();
        p.source=path.to_owned();
        p.set_navigation_test_live(true);
        p.programs.0=vec![[key.service as i32,2,256,1]];
        if ready { assert!(p.transport.ready(generation,0,0)); assert!(p.transport.control(5,2)); }
        generation
    })
}
fn activate(generation:i64) {
    crate::with_player(|p| {assert!(p.transport.ready(generation,0,0));assert!(p.transport.control(5,2));});
}
#[test]
fn navigation_drain_tracks_live_load_hide_close_and_stale_sources() {
    NAV.with(|n| *n.borrow_mut()=Navigation::default());
    NAV_TRACKED.set(false);
    crate::with_player(|p| {*p=crate::Player::default();});
    assert_eq!(mpc_navigation_auto_show(),0);
    let failed=start(channel(6),"bda-live:failed",false);
    crate::with_player(|p| assert!(p.transport.fail(failed,1)));
    assert_eq!(crate::input::mpc_next_command(),0);
    assert_eq!(mpc_navigation_auto_show(),0);
    let generation=start(channel(7),"bda-live:synthetic-a",false);
    assert_eq!(crate::input::mpc_next_command(),0);
    assert_eq!(mpc_navigation_auto_show(),0);
    activate(generation);
    crate::with_player(|p|p.programs.0[0][0]=99);
    assert_eq!(crate::input::mpc_next_command(),0);
    assert_eq!(mpc_navigation_auto_show(),0);
    crate::with_player(|p|p.programs.0[0][0]=7);
    crate::with_player(|p|p.queued.push_back(815));
    assert_eq!(crate::input::mpc_next_command(),815);
    assert_eq!(crate::input::mpc_next_command(),NAVIGATION_DEVICE_COMMAND);
    assert_eq!(mpc_navigation_auto_show(),1);
    assert_eq!(mpc_navigation_auto_show(),1); // UI rechecks at window creation.
    assert_eq!(crate::input::mpc_next_command(),0);
    mpc_navigation_visible(0);
    assert!(navigation_visibility::read(&device_profile_dir()));
    assert!(navigation_init().hidden);
    assert_eq!(mpc_navigation_auto_show(),0);
    assert_eq!(crate::input::mpc_next_command(),0);
    mpc_navigation_visible(1);
    assert!(!navigation_visibility::read(&device_profile_dir()));
    assert_eq!(crate::input::mpc_next_command(),0);
    // A hidden navigation preference suppresses a new valid playback.
    mpc_navigation_visible(0);
    start(channel(8),"bda-live:synthetic-b",true);
    assert_eq!(crate::input::mpc_next_command(),0);
    assert_eq!(mpc_navigation_auto_show(),0);
    // An explicit show allows future opens; the current visible window needs no event.
    mpc_navigation_visible(1);
    start(channel(9),"bda-live:synthetic-c",true);
    assert_eq!(crate::input::mpc_next_command(),0);
    NAV.with(|n| {let mut n=n.borrow_mut();n.visible=false;n.hidden=false;});
    // Closing after a queued request invalidates and removes the stale command.
    start(channel(10),"bda-live:synthetic-d",true);
    navigation_poll();
    assert_eq!(mpc_navigation_auto_show(),1);
    crate::with_player(|p|p.close());
    assert_eq!(mpc_navigation_auto_show(),0);
    assert_eq!(crate::input::mpc_next_command(),0);
    // An otherwise matching source in file playback is not a live capture.
    start(channel(14),"bda-live:synthetic-file",true);
    crate::with_player(|p|p.set_navigation_test_live(false));
    assert_eq!(crate::input::mpc_next_command(),0);
    assert_eq!(mpc_navigation_auto_show(),0);
    crate::with_player(|p|p.set_navigation_test_live(true));
    // Replacing a queued source with a nonbroadcast source cannot open navigation.
    start(channel(11),"bda-live:synthetic-e",true);
    navigation_poll();
    crate::with_player(|p|p.source="C:\\video.mkv".into());
    assert_eq!(mpc_navigation_auto_show(),0);
    assert_eq!(crate::input::mpc_next_command(),0);
    // A replacement broadcast discards the old command and issues one for its own generation.
    start(channel(12),"bda-live:synthetic-f",true);
    navigation_poll();
    start(channel(13),"bda-live:synthetic-g",true);
    assert_eq!(crate::input::mpc_next_command(),NAVIGATION_DEVICE_COMMAND);
    assert_eq!(mpc_navigation_auto_show(),1);
    assert_eq!(crate::input::mpc_next_command(),0);
    mpc_navigation_visible(1);
    assert_eq!(mpc_navigation_auto_show(),0);
    crate::with_player(|p|p.close());
    NAV_TRACKED.set(false);
}
