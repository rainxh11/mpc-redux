use super::*;

fn audio_metadata() -> crate::decode::Metadata {
    crate::decode::Metadata { duration_ms:Some(10000),width:0,height:0,fps:0.0,sample_aspect_ratio:None,frame_rate:None,chapters:Vec::new(),tracks:vec![
        crate::decode::Track{format:[0;7],stream_index:1,kind:TrackKind::Audio,codec:"pcm_s16le".into(),language:None,title:None},
        crate::decode::Track{format:[0;7],stream_index:2,kind:TrackKind::Audio,codec:"pcm_s16le".into(),language:None,title:None},
    ] }
}
fn controls() -> crate::abi::TrackControls {
    let mut c=crate::abi::TrackControls::default(); assert_eq!(unsafe{crate::tracks::mpc_get_track_controls(&mut c)},1); c
}
#[test]
fn configured_toggle_and_active_steps_use_distinct_state_through_abi() {
    let _blood=crate::BloodThread::enter().unwrap();
    settings::set("iAudioTimeShift",120); settings::set("bAudioTimeShift",0);
    crate::with_player(|p| {
        p.apply_configured_audio_delay(); p.metadata=Some(audio_metadata()); p.source="synthetic".into();
        let generation=p.transport.open(); assert!(p.transport.ready(generation,10000,0)); assert!(p.transport.control(3,1));
    });
    let c=controls(); assert_eq!((c.audio_delay,c.audio_shift),(0,0));
    assert_eq!(crate::filters::mpc_active_open(),3); assert!(crate::filters::mpc_active_select(2)>0);
    let name=crate::wide("session.audio_delay"); let value=crate::wide("50");
    assert_eq!(unsafe{crate::filters::mpc_active_set(name.as_ptr(),value.as_ptr())},1);
    assert_eq!(crate::with_player(|p|(p.audio_delay,p.audio_shift,p.audio.time_shift_ms)),(50,false,0));
    assert_eq!(controls().audio_delay,0);
    assert_eq!(crate::filters::mpc_active_open(),3); assert!(crate::filters::mpc_active_select(2)>0);
    assert_eq!(crate::commands::mpc_command(905),1);
    assert_eq!(unsafe{crate::filters::mpc_active_set(name.as_ptr(),value.as_ptr())},0);
    let c=controls(); assert_eq!((c.audio_delay,c.audio_shift),(10,0));
    assert_eq!(settings::get("iAudioTimeShift",0),120); assert_eq!(settings::get("bAudioTimeShift",1),0);
    assert_eq!(crate::with_player(|p|p.audio.timestamp(1000).unwrap()),1010);
    assert_eq!(crate::commands::mpc_command(906),1); assert_eq!(controls().audio_delay,0);
    assert_eq!(crate::commands::mpc_command(995),1);
    let c=controls(); assert_eq!((c.audio_delay,c.audio_shift),(120,1));
    assert_eq!(crate::with_player(|p|p.audio.timestamp(1000).unwrap()),1120);
    assert_eq!(crate::commands::mpc_command(905),1); assert_eq!(controls().audio_delay,130);
    assert_eq!(settings::get("iAudioTimeShift",0),120);
    crate::with_player(|p|assert!(p.select_stream(TrackKind::Audio,Some(2))));
    assert_eq!(controls().audio_delay,130);
    assert_eq!(crate::commands::mpc_command(995),1);
    let c=controls(); assert_eq!((c.audio_delay,c.audio_shift),(0,0));
    assert_eq!(crate::with_player(|p|p.audio.timestamp(1000).unwrap()),1000);
    crate::with_player(|p|p.set_audio_delay(86_400_000,true));
    assert_eq!(crate::commands::mpc_command(905),0);
    assert_eq!(crate::with_player(|p|p.audio.time_shift_ms),86_400_000);
    crate::with_player(|p|p.set_audio_delay(-86_400_000,true));
    assert_eq!(crate::commands::mpc_command(906),0);
    crate::with_player(|p| {assert!(p.transport.control(3,-1)); p.selected_external=None;});
    assert_eq!(crate::commands::mpc_command(905),0); assert_eq!(crate::commands::mpc_command(995),0);
    assert_eq!(settings::get("bAudioTimeShift",1),0);
}

#[test]
fn new_media_uses_configuration_and_launch_override_restores_prior_session() {
    let _blood=crate::BloodThread::enter().unwrap();
    settings::set("iAudioTimeShift",120); settings::set("bAudioTimeShift",1);
    let mut player=Player::default(); assert_eq!((player.audio_delay,player.audio_shift,player.audio.time_shift_ms),(120,true,120));
    let root=std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.cache/blood-audio-delay-state");
    std::fs::create_dir_all(&root).unwrap();
    let file=root.join(format!("synthetic-{}-{:?}.wav",std::process::id(),std::thread::current().id()).replace(['(',')'],""));
    let mut wav=Vec::new(); wav.extend_from_slice(b"RIFF"); wav.extend_from_slice(&38u32.to_le_bytes()); wav.extend_from_slice(b"WAVEfmt "); wav.extend_from_slice(&16u32.to_le_bytes()); wav.extend_from_slice(&1u16.to_le_bytes()); wav.extend_from_slice(&1u16.to_le_bytes()); wav.extend_from_slice(&48000u32.to_le_bytes()); wav.extend_from_slice(&96000u32.to_le_bytes()); wav.extend_from_slice(&2u16.to_le_bytes()); wav.extend_from_slice(&16u16.to_le_bytes()); wav.extend_from_slice(b"data"); wav.extend_from_slice(&2u32.to_le_bytes()); wav.extend_from_slice(&[0,0]); std::fs::write(&file,wav).unwrap();
    player.set_audio_delay(250,true);
    assert!(player.start_source(file.to_string_lossy().into_owned(),0,None,false));
    assert_eq!((player.audio_delay,player.audio_shift,player.audio.time_shift_ms),(120,true,120));
    player.set_audio_delay(90,false);
    extern "C" fn visit(_: *mut std::ffi::c_void, _: i32, _: *const u16, _: usize) {}
    crate::opening::enqueue_test_launch(["/dubdelay".into(),"dub DELAY -250ms.ac3".into(),file.display().to_string()]);
    assert_eq!(unsafe{crate::opening::mpc_take_launch(1,std::ptr::null_mut(),visit,std::ptr::null_mut())},0);
    assert!(player.start_source(file.to_string_lossy().into_owned(),0,None,false));
    assert_eq!((player.audio_delay,player.audio_shift,player.audio.time_shift_ms),(-250,true,-250));
    assert!(player.start_source(file.to_string_lossy().into_owned(),0,None,false));
    assert_eq!((player.audio_delay,player.audio_shift,player.audio.time_shift_ms),(90,false,0));
    player.close(); std::fs::remove_file(file).unwrap();
}
