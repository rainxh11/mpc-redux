use super::*;

#[test]
fn startup_profile_reaches_real_player_and_output_consumers() {
    const CHILD: &str = "BLOOD_OUTPUT_STARTUP_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let scratch = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.cache/blood-settings-output-live");
        std::fs::create_dir_all(&scratch).unwrap();
        let scratch = std::fs::canonicalize(scratch).unwrap();
        let profile = scratch.join(".cache/blood-settings-compat/profiles")
            .join(format!("case-output-{}", std::process::id()));
        std::fs::create_dir_all(&profile).unwrap();
        let profile = std::fs::canonicalize(profile).unwrap();
        std::fs::write(profile.join("blood-settings-v1.txt"), concat!(
            "o\taudio_gain_cdb\t600\n", "o\tBalance\t25\n",
            "o\tAutoVolumeControl\t1\n", "o\tNormLevel\t60\n",
            "o\tvideo_brightness\t20\n", "o\tvideo_contrast\t150\n",
            "o\tvideo_hwdecode\t0\n", "o\tvideo_deinterlace\t2\n",
            "o\tvideo_prefetch_frames\t2\n", "o\taudio_width\t0\n",
            "o\tbBitstreamAC3\t1\n", "o\taudio_pcm_dither\t0\n"
        )).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "engine::playback::settings_output_tests::startup_profile_reaches_real_player_and_output_consumers", "--nocapture"])
            .current_dir(&scratch).env(CHILD,"1").env("BLOOD_SETTINGS_SHARED_TEST","1")
            .env("BLOOD_SETTINGS_TEST",&profile).env("MPC_REDUX_CONFIG_DIR",&scratch)
            .status().unwrap();
        assert!(status.success(), "isolated startup child failed");
        return;
    }
    let _blood=crate::BloodThread::enter().expect("Blood runtime");
    assert!(!settings::pcm_dither());
    assert_eq!(crate::pipeline::decoder_settings(false),(false,2));
    assert_eq!(crate::pipeline::decoder_settings(true),(false,2));
    assert!(crate::decode::encoded::Options::from_settings().enabled(crate::bitstream::Codec::Ac3));
    crate::with_player(|p| {
        p.service();
        assert_eq!(p.audio.gain_db,6.0);
        assert_eq!(p.audio.balance,0.25);
        assert!(p.audio.auto_gain);
        assert_eq!(p.audio.target_peak,0.6);
        assert_eq!(p.video.brightness,0.2);
        assert_eq!(p.video.contrast,1.5);
        let mut q=Queue::default();
        for _ in 0..2 { q.video.push_back(Picture{width:1,height:1,bgra:vec![0;4],raw:None,timestamp:0}); }
        assert!(!q.has_room());
        q.video.pop_back();
        assert!(q.has_room());
        let mut samples=[0.8,0.0];
        p.mixer.process(&mut samples).unwrap();
        assert!((samples[0]-samples[1]).abs()<0.0001, "{samples:?}");
        settings::set("audio_gain_cdb",-600);
        settings::set("nBalance",-50);
        settings::set("video_brightness",-30);
        p.service();
        assert_eq!(p.audio.gain_db,-6.0);
        assert_eq!(p.audio.balance,-0.5);
        assert_eq!(p.video.brightness,-0.3);
        let generation=p.transport.open();
        assert!(p.transport.ready(generation,1000,0));
        p.sync_transport();
        p.audio.auto_gain=false;
        p.audio.balance=0.0;
        p.audio.set_gain_db(0.0).unwrap();
        let samples: Vec<f32>=(0..256).flat_map(|i| [0.25, i as f32 / 256.0]).collect();
        let plain=p.audio.process_pcm16(&samples).unwrap();
        settings::set("audio_pcm_dither",1);
        p.sync_transport();
        let dithered=p.audio.process_pcm16(&samples).unwrap();
        assert_ne!(plain,dithered);
    });
}

#[test]
fn decoder_options_keep_audio_only_hardware_disabled() {
    let _blood=crate::BloodThread::enter().expect("Blood runtime");
    settings::set("video_hwdecode",1);
    settings::set("video_deinterlace",1);
    assert_eq!(crate::pipeline::decoder_settings(false),(true,1));
    assert_eq!(crate::pipeline::decoder_settings(true),(false,1));
    settings::set("video_hwdecode",0);
    assert_eq!(crate::pipeline::decoder_settings(false),(false,1));
}

#[test]
fn scaler_setting_changes_headless_rendered_dimensions() {
    let _blood=crate::BloodThread::enter().expect("Blood runtime");
    let pixels=vec![10,20,30,255, 200,30,10,255, 40,150,90,255, 220,200,190,255];
    settings::set("video_scaler",0);
    let (w,h,original)=crate::shaders::process_view(2,2,pixels.clone(),4,4).unwrap();
    assert_eq!((w,h),(2,2));
    assert_eq!(original,pixels);
    settings::set("video_scaler",1);
    let (w,h,scaled)=crate::shaders::process_view(2,2,pixels,4,4).unwrap();
    assert_eq!((w,h,scaled.len()),(4,4,64));
    assert!(scaled.chunks_exact(4).any(|p| p[0] != scaled[0]));
}
