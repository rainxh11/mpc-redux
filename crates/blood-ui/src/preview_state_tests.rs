use super::*;

#[test]
fn preview_policy_and_public_guards() {
    let _blood = crate::BloodThread::enter().expect("Blood runtime");
    unsafe extern "C" { fn redux_preview_available(load:i32, video:i32, graph:i32, visible:i32, live:i32, disc:i32)->i32; }
    for (args, expected) in [
        ((1,1,1,1,0,0),1), ((0,1,1,1,0,0),0), ((1,0,1,1,0,0),0),
        ((1,1,0,1,0,0),0), ((1,1,1,0,0,0),0), ((1,1,1,1,1,0),0),
        ((1,1,1,1,0,1),0), ((2,1,1,1,0,0),0),
    ] {
        assert_eq!(unsafe { redux_preview_available(args.0,args.1,args.2,args.3,args.4,args.5) },expected);
    }
    assert_eq!(mpc_toggle_preview(),0);
    assert_eq!(crate::stills::mpc_preview_seek(0),0);
    let mut frame=vec![0;320*180*4];
    assert_eq!(unsafe { crate::stills::mpc_preview_frame(frame.as_mut_ptr(),frame.len()) },0);
    assert_eq!(unsafe { crate::stills::mpc_preview_frame(std::ptr::null_mut(),frame.len()) },0);
}

#[test]
fn preview_source_sessions_follow_open_settings_and_toggle() {
    let _blood = crate::BloodThread::enter().expect("Blood runtime");
    crate::settings::set("fSmartSeek", 1);
    crate::settings::set("bSmartSeekOnline", 0);
    crate::with_player(|p| {
        let generation=p.transport.open();
        p.source="preview-test.mp4".into();
        assert!(p.transport.ready(generation,1000,0));
        assert!(p.transport.control(5,0));
        crate::host::preview_initialize(p);
        assert!(crate::host::preview_available(p));
    });
    assert_eq!(mpc_toggle_preview(),0);
    assert_eq!(crate::stills::mpc_preview_seek(0),0);
    assert_eq!(mpc_toggle_preview(),1);
    crate::settings::set("fSmartSeek", 0);
    assert!(crate::with_player(|p| crate::host::preview_available(p)));
    crate::with_player(|p| {
        let generation=p.transport.open();
        p.source="https://example.invalid/test.mp4".into();
        assert!(p.transport.ready(generation,1000,0));
        assert!(p.transport.control(5,0));
        crate::host::preview_initialize(p);
        assert!(!crate::host::preview_available(p));
    });
    assert_eq!(mpc_toggle_preview(),0);
    crate::settings::set("fSmartSeek", 1);
    crate::settings::set("bSmartSeekOnline", 1);
    assert!(!crate::with_player(|p| crate::host::preview_available(p)));
    crate::with_player(|p| {
        let generation=p.transport.open();
        assert!(p.transport.ready(generation,1000,0));
        assert!(p.transport.control(5,0));
        crate::host::preview_initialize(p);
        assert!(crate::host::preview_available(p));
        assert!(p.transport.control(5,-1));
        assert!(!crate::host::preview_available(p));
        p.source="bda-live:fixture".into();
        assert!(p.transport.control(5,0));
        assert!(!crate::host::preview_available(p));
        p.transport.close();
        assert!(!crate::host::preview_available(p));
    });
}
