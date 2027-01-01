use super::*;

fn set(id: &str, value: &str) -> i32 { unsafe { mpc_active_set(wide(id).as_ptr(), wide(value).as_ptr()) } }
fn selected(code:i32) -> i32 {
    let index=GRAPH.with(|g|g.borrow().as_ref().unwrap().nodes.iter().position(|n|n.code==code).unwrap());
    mpc_active_select(index as i32)
}
fn row(id:&str) -> (String,String,String) {
    GRAPH.with(|slot| {
        let g=slot.borrow(); let g=g.as_ref().unwrap();
        let i=g.rows.iter().position(|r|unsafe{crate::wide_string(r.id.as_ptr())}==id).unwrap();
        let mut out=std::mem::MaybeUninit::<RowInfo>::uninit();
        assert_eq!(unsafe { mpc_active_row(i as i32,out.as_mut_ptr()) },1);
        let out=unsafe {out.assume_init()};
        unsafe {(crate::wide_string(out.value),crate::wide_string(out.factory),crate::wide_string(out.disabled))}
    })
}

#[test]
fn active_controls_check_live_processor_and_reject_stale_or_unsupported_requests() {
    let _blood=crate::BloodThread::enter().unwrap();
    crate::settings::set("audio_gain_cdb",0); crate::settings::set("audio_replaygain",0);
    crate::settings::set("bAudioAutoVolumeControl",0); crate::settings::set("nBalance",0);
    crate::with_player(|p| {
        p.source="synthetic-filter-fixture".into();
        p.metadata=Some(crate::decode::Metadata {duration_ms:Some(10000),width:16,height:16,fps:25.0,sample_aspect_ratio:None,frame_rate:None,chapters:Vec::new(),tracks:vec![
            crate::decode::Track {format:[0;7],stream_index:0,kind:TrackKind::Video,codec:"synthetic-video".into(),language:None,title:None},
            crate::decode::Track {format:[0;7],stream_index:1,kind:TrackKind::Audio,codec:"synthetic-audio".into(),language:None,title:None},
        ]});
        let generation=p.transport.open(); assert!(p.transport.ready(generation,10000,0));
        assert!(p.transport.control(5,0)); assert!(p.transport.control(3,1));
        p.audio=crate::audio::Audio::default();
    });
    assert_eq!(mpc_active_open(),5); assert!(selected(5)>0);
    assert_eq!(row("audio.gain"),("0.00".into(),"0.00".into(),"".into()));
    assert_eq!(set("audio.gain","6.00"),1);
    let samples=crate::with_player(|p|p.audio.process(&[0.1,0.1]).unwrap());
    assert!(samples[0]>0.19 && samples[0]<0.21 && samples[1]>0.19 && samples[1]<0.21);
    assert_eq!(mpc_active_open(),5); assert!(selected(5)>0);
    assert_eq!(row("audio.gain").0,"6.00");
    assert_eq!(set("audio.gain","0.00"),1);
    let samples=crate::with_player(|p|p.audio.process(&[0.1,0.1]).unwrap());
    assert!((samples[0]-0.1).abs()<0.001);
    assert_eq!(mpc_active_open(),5); assert!(selected(5)>0);
    let revision=crate::with_player(|p|p.revision);
    assert_eq!(set("audio.output","1"),0); assert_eq!(set("audio.gain","21.00"),0);
    assert_eq!(crate::settings::get("audio_gain_cdb",0),0);
    assert_eq!(crate::with_player(|p|(p.audio.gain_db,p.revision)),(0.0,revision));
    crate::with_player(|p|p.audio.set_gain_db(3.0).unwrap());
    assert_eq!(set("audio.gain","2.50"),0);
    assert_eq!(crate::settings::get("audio_gain_cdb",0),0);
    assert_eq!(crate::with_player(|p|(p.audio.gain_db,p.revision)),(3.0,revision));
    assert_eq!(mpc_active_open(),5); assert!(selected(1)>0);
    assert_eq!(set("stream.audio","99"),0); assert_eq!(set("audio.gain","2.50"),0);
    assert_eq!(crate::with_player(|p|(p.audio.gain_db,p.revision)),(3.0,revision));
    // The committed switch can lead the live processor; do not claim its
    // dependent target is active until the processor actually enables it.
    crate::settings::set("bAudioAutoVolumeControl",1);
    assert_eq!(mpc_active_open(),5); assert!(selected(5)>0);
    assert!(!row("audio.normalization").2.is_empty());
    assert_eq!(set("audio.normalization","80"),0);
    crate::with_player(|p|p.audio.auto_gain=true);
    assert_eq!(set("audio.normalization","80"),0); // stale dependency state
    assert_eq!(crate::settings::get("audio_norm_limit",75),75);
    assert_eq!(mpc_active_open(),5); assert!(selected(5)>0);
    assert!(row("audio.normalization").2.is_empty());
    assert_eq!(set("audio.normalization","80"),1);
    assert!((crate::with_player(|p|p.audio.target_peak)-0.8).abs()<0.00001);
    // A reported output transition invalidates both graph reads and writes.
    assert_eq!(mpc_active_open(),5); assert!(selected(5)>0);
    crate::with_player(|p|p.encoded_codec=Some(crate::bitstream::Codec::Ac3));
    assert_eq!(set("audio.gain","2.00"),0);
    assert_eq!(crate::settings::get("audio_gain_cdb",0),0);
    assert_eq!(mpc_active_select(5),-1);
    crate::with_player(|p|p.encoded_codec=None);
    mpc_active_close();
}

#[test]
fn audio_delay_filter_readback_is_session_value_even_when_disabled() {
    let _blood=crate::BloodThread::enter().unwrap();
    crate::settings::set("bAudioTimeShift",0); crate::settings::set("iAudioTimeShift",120);
    crate::with_player(|p| {
        p.apply_configured_audio_delay(); p.source="synthetic-audio-shift".into();
        p.metadata=Some(crate::decode::Metadata {duration_ms:Some(10000),width:0,height:0,fps:0.0,sample_aspect_ratio:None,frame_rate:None,chapters:Vec::new(),tracks:vec![crate::decode::Track {format:[0;7],stream_index:1,kind:TrackKind::Audio,codec:"synthetic-audio".into(),language:None,title:None}]});
        let generation=p.transport.open(); assert!(p.transport.ready(generation,10000,0)); assert!(p.transport.control(3,1));
    });
    assert_eq!(mpc_active_open(),3); assert!(selected(5)>0);
    assert_eq!(set("session.audio_delay","50"),1);
    assert_eq!(mpc_active_open(),3); assert!(selected(5)>0);
    assert_eq!(row("session.audio_delay").0,"50"); assert_eq!(row("session.audio_shift").0,"0");
    assert_eq!(crate::with_player(|p|p.audio.time_shift_ms),0);
    crate::with_player(|p|p.set_audio_delay(30,true));
    assert_eq!(set("session.audio_delay","60"),0);
    assert_eq!(crate::with_player(|p|(p.audio_delay,p.audio_shift,p.audio.time_shift_ms)),(30,true,30));
    assert_eq!(crate::settings::get("iAudioTimeShift",0),120);
    mpc_active_close();
}

#[test]
fn snapshot_policy_matches_original_comparisons_for_every_identity_field() {
    let _blood=crate::BloodThread::enter().unwrap();
    let original=[1_i64,2,3,4,5,6,7,8,0,1,2,30,1,40];
    for field in 0..original.len() {
        for session in [false,true] {
            let mut current=original;
            current[field] += 1;
            let expected=original[..10]==current[..10]
                && original[10]==current[10]
                && (!session || original[11..]==current[11..]);
            let actual=unsafe { redux_filters_snapshot_current(original.as_ptr(),original.len(),current.as_ptr(),current.len(),1,1,1,1,session.into()) } == 1;
            assert_eq!(actual,expected,"field {field}, session {session}");
        }
    }
    for unequal in 0..4 {
        let mut flags=[1;4]; flags[unequal]=0;
        assert_eq!(unsafe { redux_filters_snapshot_current(original.as_ptr(),original.len(),original.as_ptr(),original.len(),flags[0],flags[1],flags[2],flags[3],0) },0);
    }
    assert_eq!(unsafe { redux_filters_snapshot_current(original.as_ptr(),13,original.as_ptr(),14,1,1,1,1,0) },0);
}
