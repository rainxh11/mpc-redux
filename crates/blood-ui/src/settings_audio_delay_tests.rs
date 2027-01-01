use super::*;

#[test]
fn native_audio_shift_options_persist_with_bounds_and_preserve_other_records() {
    let _blood=crate::BloodThread::enter().unwrap();
    const CHILD:&str="MPC_BLOOD_AUDIO_DELAY_RESTART_CHILD";
    if std::env::var_os(CHILD).is_some() {
        assert_eq!(get("bAudioTimeShift",1),0); assert_eq!(get("iAudioTimeShift",0),-600000);
        let p=crate::engine::Player::default(); assert_eq!((p.audio_delay,p.audio_shift,p.audio.time_shift_ms),(-600000,false,0));
        return;
    }
    let profile=path().unwrap();
    std::fs::write(&profile,"o\tbAudioTimeShift\t1\no\tiAudioTimeShift\t-123\no\tiAudioTimeShift\t600001\no\tUnknownFutureSetting\t77\n").unwrap();
    STATE.with(|s|*s.borrow_mut()=initial());
    assert_eq!(get("bAudioTimeShift",0),1); assert_eq!(get("iAudioTimeShift",0),-123);
    let find=|key:&str| (0..mpc_option_count()).find(|&i|legacy_numeric(i).is_some_and(|o|o.id==key)).unwrap();
    let enabled=find("bAudioTimeShift"); let amount=find("iAudioTimeShift");
    assert_eq!(mpc_option_set(amount,600001),0); assert_eq!(mpc_option_set(amount,-600001),0);
    assert_eq!(get("iAudioTimeShift",0),-123);
    assert_eq!(mpc_option_set(amount,600000),1); assert_eq!(mpc_option_set(enabled,0),1);
    STATE.with(|s|*s.borrow_mut()=initial());
    assert_eq!(get("bAudioTimeShift",1),0); assert_eq!(get("iAudioTimeShift",0),600000);
    let content=std::fs::read_to_string(&profile).unwrap();
    assert!(content.contains("o\tUnknownFutureSetting\t77"));
    assert!(content.contains("o\tiAudioTimeShift\t600001"));
    assert_eq!(mpc_option_set(amount,-600000),1);
    STATE.with(|s|*s.borrow_mut()=initial()); assert_eq!(get("iAudioTimeShift",0),-600000);
    let status=std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact","settings::audio_delay_tests::native_audio_shift_options_persist_with_bounds_and_preserve_other_records","--nocapture"])
        .env(CHILD,"1").env("BLOOD_SETTINGS_SHARED_TEST","1").env("BLOOD_SETTINGS_TEST",profile.parent().unwrap()).status().unwrap();
    assert!(status.success());
    crate::with_player(|p|p.set_audio_delay(90,true));
    assert_eq!(mpc_option_set(amount,-600000),1);
    assert_eq!(crate::with_player(|p|(p.audio_delay,p.audio_shift,p.audio.time_shift_ms)),(-600000,false,0));
    STATE.with(|s|s.borrow_mut().profile_error=Some("synthetic read failure".into()));
    assert!(save_audio_shift_enabled(true).is_err());
    assert_eq!(get("bAudioTimeShift",1),0);
    STATE.with(|s|s.borrow_mut().profile_error=None);
}
