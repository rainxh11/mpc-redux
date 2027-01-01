use super::*;
#[test]
fn output_native_alias_validation_effective_values_reload() {
    if std::env::var_os("BLOOD_OUTPUT_RELOAD_CHILD").is_some() {
        assert_eq!(get("Balance", 0), -42);
        assert_eq!(get("AutoVolumeControl", 0), 1);
        assert_eq!(get("NormLevel", 75), 80);
        assert_eq!(output_value("video_scaler", 0), 3);
        assert_eq!(output_value("audio_prefetch_ms", 150), 220);
        let text = std::fs::read_to_string(path().unwrap()).unwrap();
        assert!(text.contains("o\tNormLevel\t0\n"));
        assert!(text.contains("o\tvideo_scaler\t4\n"));
        assert!(text.contains("o\tUnknownRenderer\t7\n"));
        assert!(text.contains("o\tnBalance\t-42\n"));
        assert!(text.contains("o\taudio_norm_limit\t80\n"));
        return;
    }
    std::fs::write(path().unwrap(), "o\tBalance\t-42\no\tAutoVolumeControl\t1\no\tNormLevel\t80\no\tNormLevel\t0\no\tvideo_scaler\t4\no\tUnknownRenderer\t7\n").unwrap();
    assert_eq!(get("nBalance", 0), -42);
    assert_eq!(get("bAudioAutoVolumeControl", 0), 1);
    assert_eq!(get("audio_norm_limit", 75), 80);
    assert_eq!(output_value("video_scaler", 0), 0);
    set("video_scaler", 4);
    assert_eq!(output_value("video_scaler", 0), 0);
    set("video_scaler", 3);
    set("audio_prefetch_ms", 220);
    set("audio_prefetch_ms", 251);
    assert_eq!(output_value("audio_prefetch_ms", 150), 220);
    assert_eq!(unsafe { redux_settings_output_effective(9, 4, 2) }, 2);
    assert_eq!(unsafe { redux_settings_output_effective(9, 4, 9) }, 0);
    assert!(definition("AudioRenderer").is_none());
    flush();
    let root = path().unwrap().parent().unwrap().to_owned();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "settings::tests::output_native_alias_validation_effective_values_reload"])
        .env("BLOOD_SETTINGS_SHARED_TEST", "1")
        .env("BLOOD_SETTINGS_TEST", root)
        .env("BLOOD_OUTPUT_RELOAD_CHILD", "1")
        .status().unwrap();
    assert!(status.success());
}
#[test]
fn timeline_native_aliases_and_temporary_preview_roundtrip() {
    if std::env::var_os("BLOOD_TIMELINE_CHILD").is_some() {
        assert_eq!(get("fSmartSeek", 0), 1);
        assert_eq!(get("UseSmartSeek", 0), 1);
        assert_eq!(get("fChapterMarker", 1), 0);
        assert_eq!(get("ChapterMarker", 1), 0);
        assert!(!timeline::preview_visible(true));
        assert!(timeline::preview_reset(true));
        let saved = std::fs::read_to_string(path().unwrap()).unwrap();
        assert!(saved.contains("unknown\tkeep"));
        assert!(saved.contains("o\tUseSmartSeek\t2"));
        assert!(saved.contains("o\tfSmartSeek\t1"));
        assert!(saved.contains("o\tfChapterMarker\t0"));
        return;
    }
    std::fs::write(path().unwrap(), "unknown\tkeep\no\tUseSmartSeek\t1\no\tUseSmartSeek\t2\no\tChapterMarker\t0\n").unwrap();
    let (mut p, mut m) = (9, 9);
    unsafe { mpc_seek_defaults(&mut p, &mut m) };
    assert_eq!((p, m), (1, 0));
    assert!(timeline::preview_reset(true));
    assert_eq!(timeline::preview_toggle(true), Some(false));
    assert!(!timeline::preview_visible(true));
    assert_eq!(get("fSmartSeek", 0), 1);
    assert_eq!(timeline::preview_toggle(true), Some(true));
    assert_eq!(timeline::preview_toggle(false), None);
    assert!(!timeline::preview_visible(false));
    assert!(!timeline::preview_reset(false));
    assert!(timeline::preview_reset(true));
    timeline::preview_clear();
    assert!(!timeline::preview_visible(true));
    mpc_seek_options(0, 1);
    assert!(!timeline::preview_reset(true));
    assert_eq!(timeline::preview_toggle(true), None);
    mpc_seek_options(-8, 0);
    assert!(timeline::preview_reset(true));
    flush();
    let root = path().unwrap().parent().unwrap().to_owned();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "settings::tests::timeline_native_aliases_and_temporary_preview_roundtrip"])
        .env("BLOOD_SETTINGS_SHARED_TEST", "1")
        .env("BLOOD_SETTINGS_TEST", root)
        .env("BLOOD_TIMELINE_CHILD", "1")
        .status().unwrap();
    assert!(status.success());
}

#[test]
fn timeline_preserves_caller_fallbacks_and_normalizes_options() {
    let (mut p, mut m) = (7, -3);
    unsafe { mpc_seek_defaults(&mut p, &mut m) };
    assert_eq!((p, m), (7, -3));
    mpc_seek_options(0, -7);
    unsafe { mpc_seek_defaults(&mut p, &mut m) };
    assert_eq!((p, m), (0, 1));
    unsafe { mpc_seek_defaults(std::ptr::null_mut(), &mut m) };
}
fn set_catalog(id: &str, value: &str) -> i32 {
    unsafe { mpc_catalog_set(crate::wide(id).as_ptr(), crate::wide(value).as_ptr()) }
}
#[test]
fn formats_validate_and_query_windows_read_only() {
    assert_eq!(mpc_catalog_open(1), 6);
    assert_eq!(
        set_catalog("formats.category.0.extensions", "*.MP4; .mkv,foo"),
        1
    );
    assert!(supports_extension("C:/clip.MP4"));
    assert!(supports_extension("C:/clip.foo"));
    assert!(!supports_extension("C:/clip.exe"));
    assert_eq!(
        set_catalog("formats.category.0.extensions", "mp4;*.bad/path"),
        0
    );
    assert!(supports_extension("x.mp4"));
    assert!(default_application("bad/ext").is_none());
    let _ = default_application("mp3");
}
#[test]
fn endpoint_choice_and_missing_device_fall_back_without_system_changes() {
    assert!(restore_endpoint());
    assert_eq!(crate::endpoints::selected(), "");
    let _ = mpc_catalog_open(0);
    assert_eq!(set_catalog("av.audio_output", "0"), 1);
    assert_eq!(crate::endpoints::selected(), "");
    assert_eq!(set_catalog("av.audio_output", "999999"), 0);
}
#[test]
fn option_and_binding_profiles_round_trip() {
    let _ = mpc_catalog_open(0);
    assert_eq!(set_catalog("av.pitch", "0"), 1);
    assert_eq!(get("audio_pitch_preserving", 1), 0);
    assert_eq!(set_catalog("general.history", "0"), 1);
    assert_eq!(get("KeepHistory", 1), 0);
    assert_eq!(set_catalog("subtitles.delay_step", "1500"), 1);
    assert_eq!(get("SubDelayInterval", 500), 1500);
    assert_eq!(set_catalog("hotkey.global.889", "1"), 1);
    assert_eq!(set_catalog("hotkey.global_enabled", "1"), 1);
    assert_eq!(unsafe { mpc_bind(889, 65, std::ptr::null(), 0) }, 1);
    assert_eq!(unsafe { mpc_set_remote(889, 0, 14, std::ptr::null()) }, 1);
    assert_eq!(
        unsafe { mpc_set_remote(889, 1, 0, crate::wide("test_remote").as_ptr()) },
        1
    );
    assert_eq!(unsafe { mpc_set_remote(889, 2, 3, std::ptr::null()) }, 1);
    flush();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "settings::tests::profile_child"])
        .env("BLOOD_SETTINGS_SHARED_TEST", "1")
        .env("BLOOD_SETTINGS_TEST", path().unwrap().parent().unwrap())
        .env("BLOOD_SETTINGS_RELOAD", "1")
        .status()
        .unwrap();
    assert!(status.success());
}
#[test]
fn profile_child() {
    if std::env::var_os("BLOOD_SETTINGS_RELOAD").is_some() {
        assert_eq!(get("audio_pitch_preserving", 1), 0);
        assert_eq!(resolve_key(65, 0), 889);
        assert_eq!(get("bGlobalShortcuts", 0), 1);
        assert!(STATE.with(|s| s.borrow().global.contains(&889)));
        let b = STATE.with(|s| {
            s.borrow()
                .bindings
                .iter()
                .find(|b| b.id == 889)
                .cloned()
                .unwrap()
        });
        assert_eq!(b.alias, "test_remote");
        assert_eq!(b.repeat, 3);
        assert_eq!(b.media, 14);
    }
}
#[test]
fn unavailable_endpoint_preserves_preference_without_activating_device() {
    STATE.with(|s| s.borrow_mut().endpoint = "not-a-real-wasapi-endpoint".into());
    assert!(!restore_endpoint());
    assert_eq!(crate::endpoints::selected(), "");
    assert_eq!(
        STATE.with(|s| s.borrow().endpoint.clone()),
        "not-a-real-wasapi-endpoint"
    );
}
#[test]
fn malformed_profile_records_are_preserved() {
    if std::env::var_os("BLOOD_SETTINGS_PRESERVE_CHILD").is_some() {
        let file = path().unwrap();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "unknown\tvalue\nb\tbad\tdata\no\tFutureOption\t7\n").unwrap();
        assert_eq!(get("nVolumeStep", 5), 5);
        set("nVolumeStep", 7);
        flush();
        let saved = std::fs::read_to_string(file).unwrap();
        assert!(saved.contains("unknown\tvalue"));
        assert!(saved.contains("b\tbad\tdata"));
        assert!(saved.contains("o\tFutureOption\t7"));
        return;
    }
    let root = path()
        .unwrap()
        .parent()
        .unwrap()
        .join(format!("preserve-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "settings::tests::malformed_profile_records_are_preserved",
        ])
        .env("BLOOD_SETTINGS_PRESERVE_CHILD", "1")
        .env("BLOOD_SETTINGS_SHARED_TEST", "1")
        .env("BLOOD_SETTINGS_TEST", &root)
        .status()
        .unwrap();
    assert!(status.success());
}
#[test]
fn unreadable_profile_is_never_overwritten() {
    if std::env::var_os("BLOOD_SETTINGS_INVALID_CHILD").is_some() {
        let file = path().unwrap();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, [0xff, 0xfe, 0x80]).unwrap();
        let _ = get("nVolumeStep", 5);
        set("nVolumeStep", 7);
        flush();
        assert_eq!(std::fs::read(file).unwrap(), [0xff, 0xfe, 0x80]);
        return;
    }
    let root = path()
        .unwrap()
        .parent()
        .unwrap()
        .join(format!("invalid-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "settings::tests::unreadable_profile_is_never_overwritten",
        ])
        .env("BLOOD_SETTINGS_INVALID_CHILD", "1")
        .env("BLOOD_SETTINGS_SHARED_TEST", "1")
        .env("BLOOD_SETTINGS_TEST", &root)
        .status()
        .unwrap();
    assert!(status.success());
}
#[test]
fn mouse_catalog_changes_real_input_config_and_rejects_bad_values() {
    let _ = mpc_catalog_open(0);
    assert_eq!(set_catalog("mouse.hold", "1"), 1);
    assert_eq!(set_catalog("mouse.hold_delay", "400"), 1);
    assert_eq!(set_catalog("mouse.hold_multiplier", "4"), 1);
    assert_eq!(set_catalog("mouse.hold_multiplier", "5"), 0);
    let choice = CATALOG.with(|c| {
        c.borrow()
            .iter()
            .find(|r| r.id == crate::wide("mouse.binding.1.1"))
            .unwrap()
            .choice_ids
            .iter()
            .position(|x| x == "889")
            .unwrap()
    });
    assert_eq!(set_catalog("mouse.binding.1.1", &choice.to_string()), 1);
    let config = crate::input::mouse_config();
    assert!(config.hold);
    assert_eq!(config.hold_delay_ms, 400);
    assert_eq!(config.hold_multiplier, 4);
    assert_eq!(config.bindings[1][1], 889);
    flush();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "settings::tests::mouse_restore_child"])
        .env("BLOOD_SETTINGS_SHARED_TEST", "1")
        .env("BLOOD_SETTINGS_TEST", path().unwrap().parent().unwrap())
        .env("BLOOD_MOUSE_RELOAD", "1")
        .status()
        .unwrap();
    assert!(status.success());
}
#[test]
fn mouse_restore_child() {
    if std::env::var_os("BLOOD_MOUSE_RELOAD").is_some() {
        assert!(restore_mouse_config());
        let c = crate::input::mouse_config();
        assert!(c.hold);
        assert_eq!(c.hold_delay_ms, 400);
        assert_eq!(c.bindings[1][1], 889);
    }
}
#[test]
fn video_scaler_and_audio_dsp_ranges() {
    let _ = mpc_catalog_open(0);
    assert_eq!(set_catalog("av.scaler", "3"), 1);
    assert_eq!(get("video_scaler", 0), 3);
    assert_eq!(set_catalog("av.scaler", "4"), 0);
    assert_eq!(set_catalog("av.crossfeed", "90"), 1);
    assert_eq!(get("audio_crossfeed", 0), 90);
    assert_eq!(set_catalog("av.width", "201"), 0);
    assert_eq!(set_catalog("av.bass", "-12"), 1);
    assert_eq!(set_catalog("av.treble", "13"), 0);
}

#[test]
fn sidecar_options_validate_and_survive_restart() {
    if std::env::var_os("BLOOD_SIDECAR_WRITE_CHILD").is_some() {
        assert_eq!(languages(true), "");
        assert_eq!(languages(false), "");
        assert_eq!(
            folders(true),
            [".", "audio", "sound *"]
                .into_iter()
                .map(PathBuf::from)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            folders(false),
            [".", "subtitles", "*subs", "*sub", "sub *"]
                .into_iter()
                .map(PathBuf::from)
                .collect::<Vec<_>>()
        );
        assert_eq!(get("fAutoloadAudio", 1), 1);
        assert_eq!(get("iSubtitleRenderer", 1), 1);
        assert_eq!(get("fForcedSubtitles", 0), 0);
        let _ = mpc_catalog_open(0);
        assert_eq!(set_catalog("sidecar.autoload_audio", "0"), 1);
        assert_eq!(set_catalog("sidecar.enable_subtitles", "0"), 1);
        assert_eq!(set_catalog("sidecar.enable_subtitles", "2"), 0);
        assert_eq!(get("iSubtitleRenderer", 1), 0);
        assert_eq!(set_catalog("sidecar.forced_subtitles", "1"), 1);
        assert_eq!(
            set_catalog("sidecar.audio_languages", "en; fr, EN pt-BR"),
            1
        );
        assert_eq!(set_catalog("sidecar.subtitle_languages", "ar,fr"), 1);
        assert_eq!(
            set_catalog("sidecar.audio_folders", r".;audio;Media\sound *"),
            1
        );
        assert_eq!(
            set_catalog("sidecar.subtitle_folders", ".;字幕;*subs;sub *"),
            1
        );
        assert_eq!(languages(true), "en,fr,pt-BR");
        assert_eq!(
            folders(true),
            [".", "audio", "Media/sound *"]
                .into_iter()
                .map(PathBuf::from)
                .collect::<Vec<_>>()
        );
        let previous = folders(false);
        for input in [
            "/absolute",
            r"C:\secret",
            r"C:relative",
            r"\\server\share",
            "../parent",
            "a/../../parent",
            "*subs/nested",
            "https://example.test",
            "safe\nother",
        ] {
            assert_eq!(
                set_catalog("sidecar.subtitle_folders", input),
                0,
                "accepted unsafe path {input}"
            );
            assert_eq!(folders(false), previous);
        }
        for input in ["-en", "en--US", "en/secret", "fr\nother"] {
            assert_eq!(set_catalog("sidecar.audio_languages", input), 0);
            assert_eq!(languages(true), "en,fr,pt-BR");
        }
        let export = path()
            .unwrap()
            .parent()
            .unwrap()
            .join("sidecar-export.toml");
        let wide = crate::wide(export.to_str().unwrap());
        assert_eq!(
            unsafe { mpc_export_settings(wide.as_ptr(), wide.as_ptr(), 2) },
            1
        );
        let exported = std::fs::read_to_string(export).unwrap();
        assert!(exported.contains("audio_languages = \"en,fr,pt-BR\""));
        assert!(exported.contains("subtitle_folders = \".;字幕;*subs;sub *\""));
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "settings::tests::sidecar_reload_child"])
            .env("BLOOD_SETTINGS_SHARED_TEST", "1")
            .env("BLOOD_SETTINGS_TEST", path().unwrap().parent().unwrap())
            .env("BLOOD_SIDECAR_RELOAD_CHILD", "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = path()
        .unwrap()
        .parent()
        .unwrap()
        .join(format!("sidecar-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "settings::tests::sidecar_options_validate_and_survive_restart",
        ])
        .env("BLOOD_SETTINGS_SHARED_TEST", "1")
        .env("BLOOD_SETTINGS_TEST", &root)
        .env("BLOOD_SIDECAR_WRITE_CHILD", "1")
        .status()
        .unwrap();
    assert!(status.success());
}
#[test]
fn sidecar_reload_child() {
    if std::env::var_os("BLOOD_SIDECAR_RELOAD_CHILD").is_some() {
        assert_eq!(get("fAutoloadAudio", 1), 0);
        assert_eq!(get("iSubtitleRenderer", 1), 0);
        assert_eq!(get("fForcedSubtitles", 0), 1);
        assert_eq!(languages(true), "en,fr,pt-BR");
        assert_eq!(languages(false), "ar,fr");
        assert_eq!(
            folders(false),
            [".", "字幕", "*subs", "sub *"]
                .into_iter()
                .map(PathBuf::from)
                .collect::<Vec<_>>()
        );
    }
}
#[test]
fn unsafe_persisted_sidecar_folders_are_ignored_and_preserved() {
    if std::env::var_os("BLOOD_SIDECAR_UNSAFE_CHILD").is_some() {
        let file = path().unwrap();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "s\t3\t../escape\ns\t2\t\\\\server\\share\n").unwrap();
        assert_eq!(
            folders(true),
            [".", "audio", "sound *"]
                .into_iter()
                .map(PathBuf::from)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            folders(false),
            [".", "subtitles", "*subs", "*sub", "sub *"]
                .into_iter()
                .map(PathBuf::from)
                .collect::<Vec<_>>()
        );
        set("fAutoloadAudio", 0);
        flush();
        let saved = std::fs::read_to_string(file).unwrap();
        assert!(saved.contains("s\t3\t../escape"));
        assert!(saved.contains("s\t2\t\\\\server\\share"));
        return;
    }
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = path()
        .unwrap()
        .parent()
        .unwrap()
        .join(format!("sidecar-invalid-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "settings::tests::unsafe_persisted_sidecar_folders_are_ignored_and_preserved",
        ])
        .env("BLOOD_SETTINGS_SHARED_TEST", "1")
        .env("BLOOD_SETTINGS_TEST", &root)
        .env("BLOOD_SIDECAR_UNSAFE_CHILD", "1")
        .status()
        .unwrap();
    assert!(status.success());
}
#[test]
fn media_catalog_enforces_policy_and_survives_reload() {
    if std::env::var_os("BLOOD_MEDIA_RELOAD_CHILD").is_some() {
        assert_eq!(get("video_hwdecode", 1), 0);
        assert_eq!(get("video_deinterlace", 0), 2);
        assert_eq!(get("audio_replaygain", 0), 0);
        assert_eq!(get("audio_replaygain_preamp_cdb", 0), -650);
        assert_eq!(get("audio_norm_limit", 75), 80);
        assert_eq!(get("fullscreen_refresh_match", 0), 1);
        assert_eq!(get("audio_prefetch_ms", 150), 120);
        assert_eq!(get("video_prefetch_frames", 8), 4);
        assert_eq!(get("fForcedSubtitles", 0), 1);
        return;
    }
    let _ = mpc_catalog_open(0);
    assert_eq!(set_catalog("media.hwdecode", "1"), 1);
    assert!(
        !path().unwrap().exists(),
        "an unchanged default should not create a profile"
    );
    assert_eq!(get("nJumpDistS", 1000), 1000);
    assert_eq!(get("nJumpDistM", 5000), 5000);
    assert_eq!(get("nJumpDistL", 20000), 20000);
    assert_eq!(set_catalog("playback.jump_small", "1300"), 1);
    assert_eq!(get("nJumpDistS", 1000), 1300);
    assert_eq!(set_catalog("playback.jump_small", "0"), 0);
    assert_eq!(set_catalog("media.hwdecode", "0"), 1);
    assert_eq!(set_catalog("media.deinterlace", "2"), 1);
    assert_eq!(set_catalog("media.deinterlace", "3"), 0);
    assert_eq!(set_catalog("media.replaygain_preamp", "-6.5"), 0);
    assert_eq!(set_catalog("media.replaygain", "1"), 1);
    let _ = mpc_catalog_open(0);
    let disabled = CATALOG.with(|c| {
        c.borrow()
            .iter()
            .find(|r| r.id == crate::wide("media.replaygain_preamp"))
            .unwrap()
            .disabled
            .clone()
    });
    assert_eq!(disabled, [0]);
    assert_eq!(set_catalog("media.replaygain_preamp", "-6.5"), 1);
    assert_eq!(get("audio_replaygain_preamp_cdb", 0), -650);
    assert_eq!(set_catalog("media.replaygain_preamp", "-20.01"), 0);
    assert_eq!(set_catalog("media.normalization_limit", "80"), 0);
    assert_eq!(set_catalog("av.autovolume", "1"), 1);
    assert_eq!(set_catalog("media.normalization_limit", "80"), 1);
    assert_eq!(set_catalog("media.normalization_limit", "0"), 0);
    assert_eq!(set_catalog("media.refresh_match", "1"), 1);
    assert_eq!(set_catalog("media.audio_prefetch", "120"), 1);
    assert_eq!(set_catalog("media.video_prefetch", "4"), 1);
    assert_eq!(set_catalog("media.video_prefetch", "9"), 0);
    assert_eq!(set_catalog("sidecar.forced_subtitles", "1"), 1);
    assert_eq!(set_catalog("media.replaygain", "0"), 1);
    assert_eq!(get("audio_replaygain_preamp_cdb", 0), -650);
    assert_eq!(set_catalog("media.replaygain_preamp", "2.0"), 0);
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "settings::tests::media_catalog_enforces_policy_and_survives_reload",
        ])
        .env("BLOOD_SETTINGS_SHARED_TEST", "1")
        .env("BLOOD_SETTINGS_TEST", path().unwrap().parent().unwrap())
        .env("BLOOD_MEDIA_RELOAD_CHILD", "1")
        .status()
        .unwrap();
    assert!(status.success());
}
#[test]
fn native_alias_defaults_and_legacy_bounds_roundtrip() {
    if std::env::var_os("BLOOD_COMPAT_RELOAD_CHILD").is_some() {
        assert_eq!(get("bKeepHistory", 1), 1);
        assert_eq!(get("KeepHistory", 1), 1);
        assert_eq!(get("nSubDelayInterval", 500), 2300);
        assert_eq!(get("SubDelayInterval", 500), 2300);
        assert_eq!(get("nAutoFitFactor", 50), 100);
        assert_eq!(get("bRememberPlaylistItems", 1), 0);
        assert_eq!(get("bRememberSelectedTracks", 0), 1);
        let saved = std::fs::read_to_string(path().unwrap()).unwrap();
        assert!(saved.contains("unknown\tuntouched"));
        assert!(saved.contains("o\tKeepHistory\t1"));
        assert!(saved.contains("o\tSubDelayInterval\t2300"));
        return;
    }
    let file = path().unwrap();
    std::fs::write(&file,"o\tbKeepHistory\t0\no\tnSubDelayInterval\t1200\no\tnAutoFitFactor\t100\no\tbRememberPlaylistItems\t0\no\tbRememberSelectedTracks\t1\nunknown\tuntouched\n").unwrap();
    assert_eq!(get("KeepHistory", 1), 0);
    assert_eq!(get("bKeepHistory", 1), 0);
    assert_eq!(get("SubDelayInterval", 500), 1200);
    assert_eq!(get("nSubDelayInterval", 500), 1200);
    assert_eq!(get("nAutoFitFactor", 50), 100);
    assert_eq!(get("bRememberPlaylistItems", 1), 0);
    assert_eq!(get("bRememberSelectedTracks", 0), 1);
    let _ = mpc_catalog_open(0);
    assert_eq!(set_catalog("general.fit_size", "100"), 0);
    assert_eq!(get("nAutoFitFactor", 50), 100);
    set("bKeepHistory", 1);
    set("nSubDelayInterval", 2300);
    flush();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "settings::tests::native_alias_defaults_and_legacy_bounds_roundtrip",
        ])
        .env("BLOOD_SETTINGS_SHARED_TEST", "1")
        .env("BLOOD_SETTINGS_TEST", file.parent().unwrap())
        .env("BLOOD_COMPAT_RELOAD_CHILD", "1")
        .status()
        .unwrap();
    assert!(status.success());
}
#[test]
fn native_defaults_and_numeric_boundaries() {
    assert_eq!(definition("nAutoFitFactor").unwrap().default, 50);
    assert_eq!(definition("iSeekBarTextStyle").unwrap().default, 2);
    assert_eq!(definition("bRememberPlaylistItems").unwrap().default, 1);
    assert_eq!(definition("bRememberSelectedTracks").unwrap().default, 0);
    let _ = mpc_catalog_open(0);
    assert_eq!(set_catalog("general.fit_size", "19"), 0);
    assert_eq!(set_catalog("general.fit_size", "80"), 1);
    assert_eq!(set_catalog("general.fit_size", "81"), 0);
    assert_eq!(set_catalog("general.remember_playlist", "0"), 1);
    assert_eq!(get("bRememberPlaylistItems", 1), 0);
    assert_eq!(set_catalog("playback.remember_tracks", "1"), 1);
    assert_eq!(get("bRememberSelectedTracks", 0), 1);
    assert_eq!(set_catalog("playback.remember_tracks", "2"), 0);
}
#[test]
fn unchanged_text_and_explicit_defaults_use_compat_policy() {
    let _ = mpc_catalog_open(0);
    let file = path().unwrap();
    assert_eq!(unsafe { mpc_reset_bindings(&889, 1) }, 1);
    assert_eq!(unsafe { mpc_set_remote(889, 0, 14, std::ptr::null()) }, 1);
    assert!(!file.exists());
    assert_eq!(set_catalog("sidecar.audio_languages", ""), 1);
    assert!(!file.exists());
    assert_eq!(set_catalog("general.remember_playlist", "1"), 1);
    assert!(file.exists());
    let before = std::fs::read(&file).unwrap();
    assert_eq!(set_catalog("general.remember_playlist", "1"), 1);
    assert_eq!(std::fs::read(&file).unwrap(), before);
}
#[test]
fn compat_parallel_policy_stress() {
    let mut threads = Vec::new();
    for _ in 0..8 {
        threads.push(std::thread::spawn(|| {
            for _ in 0..5000 {
                assert_eq!(canonical_key("bKeepHistory"), "KeepHistory");
                assert_eq!(canonical_key("SubDelayInterval"), "SubDelayInterval");
                assert_eq!(canonical_key("video_hwdecode"), "video_hwdecode");
            }
        }));
    }
    for thread in threads {
        thread.join().unwrap();
    }
}
#[test]
fn compat_parallel_format_queries() {
    let mut workers = Vec::new();
    for _ in 0..4 {
        workers.push(std::thread::spawn(|| {
            for _ in 0..8 {
                assert_eq!(mpc_catalog_open(1), 6)
            }
        }));
    }
    for worker in workers {
        worker.join().unwrap();
    }
}

#[test]
fn interface_catalog_defaults_bounds_and_reload() {
    let cases = [
        ("general.tooltip", "fUseTimeTooltip", 1, "0"),
        ("general.tooltipposition", "nTimeTooltipPosition", 0, "1"),
        ("general.playlistfont", "iPlsFontPercent", 100, "175"),
        ("general.flybar", "fFlybar", 1, "0"),
        ("general.taskbar", "fUseWin7TaskBar", 1, "0"),
        ("general.smartonline", "bSmartSeekOnline", 0, "1"),
    ];
    if std::env::var_os("BLOOD_CATALOG_RELOAD_CHILD").is_some() {
        for (_, key, default, value) in cases {
            assert_eq!(get(key, default), value.parse::<i32>().unwrap());
        }
        return;
    }
    let _ = mpc_catalog_open(0);
    for (id, key, default, value) in cases {
        assert_eq!(definition(key).unwrap().default, default);
        assert_eq!(get(key, default), default);
        let found = CATALOG.with(|rows| rows.borrow().iter().any(|row| row.id == crate::wide(id)));
        assert!(found, "missing catalog row {id}");
        assert_eq!(set_catalog(id, value), 1);
        assert_eq!(get(key, default), value.parse::<i32>().unwrap());
    }
    for (id, invalid) in [
        ("general.tooltip", "2"),
        ("general.tooltipposition", "2"),
        ("general.playlistfont", "99"),
        ("general.playlistfont", "201"),
        ("general.flybar", "-1"),
        ("general.taskbar", "2"),
        ("general.smartonline", "2"),
    ] {
        assert_eq!(set_catalog(id, invalid), 0, "accepted {id}={invalid}");
    }
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "settings::tests::interface_catalog_defaults_bounds_and_reload",
        ])
        .env("BLOOD_SETTINGS_SHARED_TEST", "1")
        .env("BLOOD_SETTINGS_TEST", path().unwrap().parent().unwrap())
        .env("BLOOD_CATALOG_RELOAD_CHILD", "1")
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn option_contract_mce_and_bitstream_roundtrip() {
    fn index(id: &str) -> i32 {
        for i in 0..mpc_option_count() {
            let mut info = std::mem::MaybeUninit::<OptionInfo>::uninit();
            assert_eq!(unsafe { mpc_option_get(i, info.as_mut_ptr()) }, 1);
            let info = unsafe { info.assume_init() };
            if unsafe { crate::wide_string(info.id) } == id {
                return i;
            }
        }
        panic!("missing option {id}")
    }
    let keys = ["bBitstreamAC3", "bBitstreamEAC3", "bBitstreamDTS"];
    if std::env::var_os("BLOOD_OPTIONS_RELOAD_CHILD").is_some() {
        assert_eq!(get(keys[0], 0), 1);
        assert_eq!(get(keys[1], 0), 0);
        assert_eq!(get(keys[2], 0), 1);
        assert_eq!(get("nAudioWindowMode", 0), 2);
        assert_eq!(resolve_media_key(0x10209), 889);
        let mut text = [0u16; 256];
        assert_eq!(
            unsafe { mpc_option_text(index("strWinLircAddr"), 0, text.as_mut_ptr(), text.len()) },
            1
        );
        assert_eq!(
            unsafe { crate::wide_string(text.as_ptr()) },
            "localhost:9876"
        );
        return;
    }
    for key in keys {
        assert!(
            CATALOG_DEFS
                .iter()
                .any(|row| row.key == key && row.kind == 0)
        );
        assert_eq!(get(key, 0), 0);
        assert!(effects_supported(key));
        set(key, 2);
        assert_eq!(get(key, 0), 0);
    }
    set(keys[0], 1);
    set(keys[2], 1);
    flush();
    assert_eq!(get(keys[1], 0), 0);
    let opt = index("nAudioWindowMode");
    let mut info = std::mem::MaybeUninit::<OptionInfo>::uninit();
    assert_eq!(unsafe { mpc_option_get(opt, info.as_mut_ptr()) }, 1);
    let info = unsafe { info.assume_init() };
    assert_eq!((info.kind, info.count), (2, 2));
    let (mut val, mut name) = (0, std::ptr::null());
    assert_eq!(unsafe { mpc_option_choice(opt, 1, &mut val, &mut name) }, 1);
    assert_eq!(val, 2);
    assert!(!unsafe { crate::wide_string(name) }.is_empty());
    assert_eq!(mpc_option_set(opt, 1), 0);
    assert_eq!(mpc_option_set(opt, 2), 1);
    assert_eq!(unsafe { mpc_option_choice(opt, 2, &mut val, &mut name) }, 0);
    let text_idx = index("strWinLircAddr");
    let mut text = [0u16; 256];
    assert_eq!(
        unsafe { mpc_option_text(text_idx, 1, text.as_mut_ptr(), text.len()) },
        1
    );
    assert_eq!(
        unsafe { crate::wide_string(text.as_ptr()) },
        "127.0.0.1:8765"
    );
    assert_eq!(
        unsafe { mpc_option_set_text(text_idx, crate::wide("bad address").as_ptr()) },
        0
    );
    assert_eq!(
        unsafe { mpc_option_set_text(text_idx, crate::wide("localhost:9876").as_ptr()) },
        1
    );
    let mut found = false;
    for i in 0..1000 {
        if unsafe { mpc_media_key(i, &mut val, &mut name) } == 0 {
            break;
        }
        let label = unsafe { crate::wide_string(name) };
        assert!(!label.is_empty());
        if label == "MCE_DETAILS" {
            assert_eq!(val, 0x10209);
            found = true;
        }
    }
    assert!(found);
    assert_eq!(
        unsafe { mpc_set_remote(889, 0, 0x10209, std::ptr::null()) },
        1
    );
    assert_eq!(resolve_media_key(0x10209), 889);
    assert_eq!(mpc_winlirc_status(), -1);
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "settings::tests::option_contract_mce_and_bitstream_roundtrip",
        ])
        .env("BLOOD_SETTINGS_SHARED_TEST", "1")
        .env("BLOOD_SETTINGS_TEST", path().unwrap().parent().unwrap())
        .env("BLOOD_OPTIONS_RELOAD_CHILD", "1")
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn effects_seek_menu_and_real_sidecar_consumer() {
    let cases = [
        ("bRemainingTime", 0, 1),
        ("bShowMilliSecs", 0, 1),
        ("iCaptionMenuMode", 0, 3),
        ("nCS", 19, 7),
        ("fFlybarOnTop", 0, 1),
        ("nPlaybackWindowMode", 0, 3),
    ];
    if std::env::var_os("BLOOD_EFFECTS_RELOAD_CHILD").is_some() {
        for (key, default, value) in cases {
            assert_eq!(get(key, default), value);
        }
        assert_eq!(get("fSmartSeek", 0), 1);
        assert_eq!(get("fChapterMarker", 0), 1);
        let options = crate::sidecar::Options::from_settings();
        assert!(!options.autoload_audio);
        assert!(!options.autoload_subtitles);
        assert!(options.forced_only);
        return;
    }
    for (key, default, value) in cases {
        assert_eq!(definition(key).unwrap().default, default);
        assert_eq!(get(key, default), default);
        set(key, value);
        assert_eq!(get(key, default), value);
    }
    set("nAudioWindowMode", 1);
    assert_eq!(get("nAudioWindowMode", 0), 0);
    set("nCS", 32);
    assert_eq!(get("nCS", 19), 7);
    set("iCaptionMenuMode", 4);
    assert_eq!(get("iCaptionMenuMode", 0), 3);
    let (mut previews, mut markers) = (0, 0);
    unsafe { mpc_seek_defaults(&mut previews, &mut markers) };
    assert_eq!((previews, markers), (0, 0));
    mpc_seek_options(1, 1);
    unsafe { mpc_seek_defaults(&mut previews, &mut markers) };
    assert_eq!((previews, markers), (1, 1));
    for i in 0..mpc_option_count() {
        let mut info = std::mem::MaybeUninit::<OptionInfo>::uninit();
        assert_eq!(unsafe { mpc_option_get(i, info.as_mut_ptr()) }, 1);
        let info = unsafe { info.assume_init() };
        let id = unsafe { crate::wide_string(info.id) };
        assert!(!["fSmartSeek", "fChapterMarker"].contains(&id.as_str()));
    }
    assert_eq!(
        definition("iSubtitleRenderer").unwrap().name,
        "Autoload external subtitles"
    );
    let defaults = crate::sidecar::Options::from_settings();
    assert!(defaults.autoload_audio && defaults.autoload_subtitles && !defaults.forced_only);
    set("fAutoloadAudio", 0);
    set("iSubtitleRenderer", 0);
    set("fForcedSubtitles", 1);
    let updated = crate::sidecar::Options::from_settings();
    assert!(!updated.autoload_audio && !updated.autoload_subtitles && updated.forced_only);
    flush();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "settings::tests::effects_seek_menu_and_real_sidecar_consumer",
        ])
        .env("BLOOD_SETTINGS_SHARED_TEST", "1")
        .env("BLOOD_SETTINGS_TEST", path().unwrap().parent().unwrap())
        .env("BLOOD_EFFECTS_RELOAD_CHILD", "1")
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn migration_list_normalization_and_profile_roundtrip() {
    assert_eq!(
        formats::normalize("*.MP4; .mkv,MP4 \tfoo").unwrap(),
        "mp4 mkv foo"
    );
    assert_eq!(formats::normalize(" ").unwrap(), "");
    assert!(formats::normalize("*.bad/path").is_err());
    assert!(formats::normalize("mp4\u{000b}mkv").is_err());
    assert!(formats::normalize(&"a".repeat(4097)).is_err());
    let extensions = (0..257)
        .map(|i| format!("e{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    assert!(formats::normalize(&extensions).is_err());
    assert_eq!(
        sidecar_preferences::languages("en; fr, EN pt-BR").unwrap(),
        "en,fr,pt-BR"
    );
    assert_eq!(sidecar_preferences::languages(";  ").unwrap(), "");
    assert!(sidecar_preferences::languages("fr\u{0085}en").is_err());
    assert!(sidecar_preferences::languages("en--US").is_err());
    let tags = (0..65)
        .map(|i| format!("x{i}"))
        .collect::<Vec<_>>()
        .join(",");
    assert!(sidecar_preferences::languages(&tags).is_err());
    assert!(valid_endpoint("fake-synthetic-id"));
    assert!(!valid_endpoint("bad\tendpoint"));
    assert!(!valid_endpoint(&"x".repeat(4097)));
    if std::env::var_os("BLOOD_MIGRATION_RELOAD_CHILD").is_some() {
        assert_eq!(languages(true), "EN,fr");
        assert_eq!(get("KeepHistory", 1), 0);
        assert_eq!(get("nAutoFitFactor", 50), 100);
        assert!(supports_extension("clip.MP4"));
        let saved = std::fs::read_to_string(path().unwrap()).unwrap();
        assert!(saved.contains("unknown\tuntouched"));
        assert!(saved.contains("o\tKeepHistory\t0"));
        assert!(saved.contains("o\tnAutoFitFactor\t100"));
        assert!(saved.contains("f\t1\tbad/path"));
        assert!(saved.contains("s\t0\tEN,fr"));
        assert!(saved.contains("f\t0\tmp4 mkv"));
        return;
    }
    std::fs::write(
        path().unwrap(),
        "unknown\tuntouched\no\tbKeepHistory\t0\no\tnAutoFitFactor\t100\nf\t1\tbad/path\ns\t0\tEN;en fr\nf\t0\t*.MP4;.mkv,MP4\n",
    )
    .unwrap();
    assert_eq!(languages(true), "EN,fr");
    assert!(supports_extension("clip.mkv"));
    flush();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "settings::tests::migration_list_normalization_and_profile_roundtrip",
        ])
        .env("BLOOD_SETTINGS_SHARED_TEST", "1")
        .env("BLOOD_SETTINGS_TEST", path().unwrap().parent().unwrap())
        .env("BLOOD_MIGRATION_RELOAD_CHILD", "1")
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn pcm_dither_catalog_and_folder_normalization_roundtrip() {
    assert_eq!(
        sidecar_preferences::folders("  . ; 字幕 ;*subs;sub *;字幕  ").unwrap(),
        ".;字幕;*subs;sub *"
    );
    assert_eq!(
        sidecar_preferences::folders(r".\audio\.; AUDIO ;Media\sound *\").unwrap(),
        "audio;Media/sound *"
    );
    assert_eq!(
        sidecar_preferences::folders("\u{2003} . \u{2003}; ./foo/./bar/ ;").unwrap(),
        ".;foo/bar"
    );
    assert_eq!(sidecar_preferences::folders(" ; ").unwrap(), "");
    for invalid in [
        "../parent",
        "a/../x",
        "a//b",
        r"a\\b",
        "/absolute",
        r"C:\path",
        "*x/child",
        "a?b",
        "safe\nother",
    ] {
        assert!(
            sidecar_preferences::folders(invalid).is_err(),
            "accepted {invalid:?}"
        );
    }
    let names = (0..65)
        .map(|i| format!("folder{i}"))
        .collect::<Vec<_>>()
        .join(";");
    assert!(sidecar_preferences::folders(&names).is_err());
    if std::env::var_os("BLOOD_DITHER_RELOAD_CHILD").is_some() {
        assert!(!pcm_dither());
        let saved = std::fs::read_to_string(path().unwrap()).unwrap();
        assert!(saved.contains("o\taudio_pcm_dither\t0"));
        return;
    }
    assert!(pcm_dither());
    let definition = definition("audio_pcm_dither").unwrap();
    assert_eq!(
        (definition.min, definition.max, definition.default),
        (0, 1, 1)
    );
    assert!(
        CATALOG_DEFS
            .iter()
            .any(|d| d.id == "av.pcm_dither" && d.key == "audio_pcm_dither" && d.kind == 0)
    );
    // Present the real setting to the ABI without enumerating system endpoints.
    CATALOG.with(|rows| {
        rows.borrow_mut().push(CatalogRow {
            id: crate::wide("av.pcm_dither"),
            group: crate::wide("Audio"),
            name: crate::wide("Dither"),
            help: crate::wide(""),
            disabled: crate::wide(""),
            value: crate::wide("1"),
            factory: crate::wide("1"),
            kind: 0,
            choices: vec![],
            choice_ids: vec![],
        })
    });
    assert_eq!(set_catalog("av.pcm_dither", "2"), 0);
    assert!(pcm_dither());
    assert_eq!(set_catalog("av.pcm_dither", "0"), 1);
    assert!(!pcm_dither());
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "settings::tests::pcm_dither_catalog_and_folder_normalization_roundtrip",
        ])
        .env("BLOOD_SETTINGS_SHARED_TEST", "1")
        .env("BLOOD_SETTINGS_TEST", path().unwrap().parent().unwrap())
        .env("BLOOD_DITHER_RELOAD_CHILD", "1")
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn profile_dvd_option_records_and_quoted_export_roundtrip() {
    if std::env::var_os("BLOOD_PROFILE_ROUNDTRIP_CHILD").is_some() {
        assert!(dvd_start_main_title());
        assert!(!pcm_dither());
        assert_eq!(languages(true), "EN,fr");
        assert!(supports_extension("movie.MP4"));
        STATE.with(|state| {
            let s = state.borrow();
            assert_eq!(s.endpoint, "synthetic-endpoint");
            assert!(s.global.contains(&889));
            let fullscreen = s.bindings.iter().find(|b| b.id == 831).unwrap();
            assert_eq!(fullscreen.key, 13);
            let command = s.bindings.iter().find(|b| b.id == 889).unwrap();
            assert_eq!(command.alias, "test\"\\name");
        });
        let saved = std::fs::read_to_string(path().unwrap()).unwrap();
        for raw in [
            "unknown\tuntouched",
            "o\tbStartMainTitle\t2",
            "o\tbStartMainTitle\t1\textra",
            "b\tbroken\trecord",
        ] {
            assert!(saved.contains(raw), "lost {raw:?}");
        }
        return;
    }
    let defaults = mouse::defaults()
        .iter()
        .map(i32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let profile = format!(
        "unknown\tuntouched\no\tbStartMainTitle\t1\no\tbStartMainTitle\t2\no\tbStartMainTitle\t1\textra\no\taudio_pcm_dither\t0\ns\t0\tEN;en fr\nf\t0\t*.MP4,.mkv\nm\t{defaults}\ne\tsynthetic-endpoint\ng\t889\nl\tlocalhost:8765\nb\t831\t-1\t0\t5\t\nb\tbroken\trecord\n"
    );
    std::fs::write(path().unwrap(), profile).unwrap();
    assert!(dvd_start_main_title());
    assert!(!pcm_dither());
    assert!(effects_supported("bStartMainTitle"));
    assert_eq!(definition("bStartMainTitle").unwrap().default, 0);
    assert!(
        CATALOG_DEFS
            .iter()
            .any(|d| d.id == "network.dvd.maintitle" && d.key == "bStartMainTitle")
    );
    assert_eq!(
        unsafe { mpc_set_remote(889, 1, 0, crate::wide("bad\talias").as_ptr()) },
        0
    );
    assert_eq!(
        unsafe { mpc_set_remote(889, 1, 0, crate::wide("badé").as_ptr()) },
        0
    );
    assert_eq!(
        unsafe { mpc_set_remote(889, 1, 0, crate::wide("test\"\\name").as_ptr()) },
        1
    );
    let root = path().unwrap().parent().unwrap().to_owned();
    let stage = root.join("synthetic-export.toml");
    let destination = root.join("synthetic-destination.toml");
    assert_eq!(
        unsafe {
            mpc_export_settings(
                crate::wide(stage.to_str().unwrap()).as_ptr(),
                crate::wide(destination.to_str().unwrap()).as_ptr(),
                2,
            )
        },
        1
    );
    let exported = std::fs::read_to_string(stage).unwrap();
    assert!(exported.contains("alias = \"test\\\"\\\\name\""));
    assert!(exported.contains("bStartMainTitle = 1"));
    let ini_stage = root.join("synthetic-export.ini");
    let ini_destination = root.join("synthetic-destination.ini");
    assert_eq!(
        unsafe {
            mpc_export_settings(
                crate::wide(ini_stage.to_str().unwrap()).as_ptr(),
                crate::wide(ini_destination.to_str().unwrap()).as_ptr(),
                0,
            )
        },
        1
    );
    let ini = std::fs::read_to_string(ini_stage).unwrap();
    assert!(ini.contains("bStartMainTitle = 1\n"));
    assert!(ini.contains("889 = ") && ini.contains("test\"\\name"));
    flush();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "settings::tests::profile_dvd_option_records_and_quoted_export_roundtrip",
        ])
        .env("BLOOD_SETTINGS_SHARED_TEST", "1")
        .env("BLOOD_SETTINGS_TEST", &root)
        .env("BLOOD_PROFILE_ROUNDTRIP_CHILD", "1")
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn dvd_start_default_is_off_and_catalog_persists_changes() {
    assert!(!dvd_start_main_title());
    assert_eq!(definition("bStartMainTitle").unwrap().default, 0);
    CATALOG.with(|rows| {
        rows.borrow_mut().push(CatalogRow {
            id: crate::wide("network.dvd.maintitle"),
            group: crate::wide("DVD"),
            name: crate::wide("Start main title"),
            help: crate::wide(""),
            disabled: crate::wide(""),
            value: crate::wide("0"),
            factory: crate::wide("0"),
            kind: 0,
            choices: vec![],
            choice_ids: vec![],
        })
    });
    assert_eq!(set_catalog("network.dvd.maintitle", "1"), 1);
    assert!(dvd_start_main_title());
    assert_eq!(set_catalog("network.dvd.maintitle", "2"), 0);
    assert!(dvd_start_main_title());
    set("bStartMainTitle", 2);
    assert!(dvd_start_main_title());
}

#[test]
fn blood_storage_parses_serializes_and_roundtrips_legacy_profiles() {
    for (text, expected) in [
        ("0", Some(0)),
        ("+00042", Some(42)),
        ("-0", Some(0)),
        ("-2147483648", Some(i32::MIN)),
        ("2147483647", Some(i32::MAX)),
        ("2147483648", None),
        ("-2147483649", None),
        ("+", None),
        ("", None),
        (" 1", None),
        ("١", None),
    ] {
        assert_eq!(storage_i32(text), expected, "{text:?}");
    }
    assert_eq!(storage_index("+0001"), Some(1));
    assert_eq!(storage_index("-0"), None);
    let mut bytes = String::new();
    storage_append(&mut bytes, 0, &[i32::MIN], "gain").unwrap();
    storage_append(&mut bytes, 1, &[889, 65, 14, i32::MIN], "go").unwrap();
    storage_append(&mut bytes, 2, &[1], "字幕").unwrap();
    storage_append(&mut bytes, 3, &[0; 36], "").unwrap();
    storage_append(&mut bytes, 4, &[], "fake-endpoint").unwrap();
    storage_append(&mut bytes, 5, &[889], "").unwrap();
    storage_append(&mut bytes, 6, &[0], "mp4 mkv").unwrap();
    storage_append(&mut bytes, 7, &[], "localhost:8765").unwrap();
    storage_append(&mut bytes, 8, &[], "unknown\tkept").unwrap();
    let expected = format!(
        "o\tgain\t-2147483648\nb\t889\t65\t14\t-2147483648\tgo\ns\t1\t字幕\nm\t{}\ne\tfake-endpoint\ng\t889\nf\t0\tmp4 mkv\nl\tlocalhost:8765\nunknown\tkept\n",
        vec!["0"; 36].join(",")
    );
    assert_eq!(bytes, expected);
    assert!(storage_append(&mut String::new(), 3, &[1], "").is_err());
    for format in [0, 2] {
        let mut exported = String::new();
        storage_export(&mut exported, 0, format, &[-7], "gain", "").unwrap();
        storage_export(&mut exported, 1, format, &[], "label", "字幕\"\\").unwrap();
        storage_export(&mut exported, 2, format, &[0; 36], "", "").unwrap();
        storage_export(&mut exported, 3, format, &[], "", "fake-endpoint").unwrap();
        storage_export(&mut exported, 4, format, &[0], "", "mp4 mkv").unwrap();
        storage_export(&mut exported, 5, format, &[889], "", "").unwrap();
        storage_export(&mut exported, 6, format, &[], "", "localhost:8765").unwrap();
        storage_export(&mut exported, 7, format, &[889, 65, 14, -2], "", "go").unwrap();
        let mouse = if format == 2 {
            format!("values = [{}]\n", vec!["0"; 36].join(", "))
        } else {
            format!("values = {}\n", vec!["0"; 36].join(","))
        };
        let tail = if format == 2 {
            "endpoint = \"fake-endpoint\"\ncategory_0 = \"mp4 mkv\"\ncommand_889 = true\naddress = \"localhost:8765\"\n\n[[bindings]]\nid = 889\nkey = 65\nmedia = 14\nrepeat = -2\nalias = \"go\"\n"
        } else {
            "endpoint = fake-endpoint\ncategory_0 = mp4 mkv\ncommand_889 = 1\naddress = localhost:8765\n889 = 65,14,-2,go\n"
        };
        assert_eq!(
            exported,
            format!("gain = -7\nlabel = \"字幕\\\"\\\\\"\n{mouse}{tail}")
        );
    }
    if std::env::var_os("BLOOD_STORAGE_RELOAD_CHILD").is_some() {
        assert_eq!(get("nLoops", 1), 3);
        assert_eq!(get("nBalance", 0), -100);
        assert_eq!(get("KeepHistory", 1), 0);
        assert_eq!(get("bStartMainTitle", 0), 1);
        assert_eq!(get("audio_pcm_dither", 1), 0);
        assert_eq!(languages(true), "EN,fr");
        assert!(supports_extension("clip.MP4"));
        STATE.with(|cell| {
            let s = cell.borrow();
            assert_eq!(s.endpoint, "fake-endpoint");
            assert_eq!(s.lirc_address, "localhost:8765");
            assert!(s.global.contains(&889));
            assert_eq!(s.mouse[7], 499);
            let b = s.bindings.iter().find(|b| b.id == 889).unwrap();
            assert_eq!(
                (b.key, b.media, b.repeat, b.alias.as_str()),
                (65, 14, i32::MIN, "go")
            );
        });
        let saved = std::fs::read_to_string(path().unwrap()).unwrap();
        for line in [
            "o\tnLoops\t2147483648",
            "o\tUnknownFuture\t7",
            "s\t999999999999999999999\tbad",
            "f\t-0\tbad/path",
            "b\tbad\trecord",
            "unknown\tkept",
        ] {
            assert!(saved.contains(line), "missing {line:?}");
        }
        for line in [
            "o\tnLoops\t3\n",
            "o\tnBalance\t-100\n",
            "o\tKeepHistory\t0\n",
            "s\t0\tEN,fr\n",
            "f\t0\tmp4 mkv\n",
            "b\t889\t65\t14\t-2147483648\tgo\n",
        ] {
            assert!(saved.contains(line), "missing {line:?}");
        }
        assert!(!saved.contains("o\tnLoops\t+0002"));
        flush();
        assert_eq!(std::fs::read_to_string(path().unwrap()).unwrap(), saved);
        return;
    }
    let mut mouse = mouse::defaults();
    mouse[7] = 499;
    let valid_mouse = mouse
        .iter()
        .map(i32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(storage_mouse(&valid_mouse), Some(mouse.clone()));
    assert!(storage_mouse("1,2").is_none());
    assert!(storage_mouse(&format!("{valid_mouse},0")).is_none());
    let mouse_text = mouse
        .iter()
        .map(i32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let old = format!(
        "unknown\tkept\no\tnLoops\t+0002\no\tnLoops\t3\no\tnLoops\t2147483648\no\tnBalance\t-100\no\tbKeepHistory\t0\no\tbStartMainTitle\t1\no\taudio_pcm_dither\t0\no\tUnknownFuture\t7\ns\t+0\tEN;en fr\ns\t999999999999999999999\tbad\nf\t+0\t*.MP4;.mkv,MP4\nf\t-0\tbad/path\nm\t{mouse_text}\ne\tfake-endpoint\ng\t889\nl\tlocalhost:8765\nb\t889\t65\t14\t-2147483648\tgo\nb\tbad\trecord\n"
    );
    std::fs::write(path().unwrap(), old).unwrap();
    assert_eq!(get("nLoops", 1), 3);
    flush();
    let root = path().unwrap().parent().unwrap().to_owned();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "settings::tests::blood_storage_parses_serializes_and_roundtrips_legacy_profiles",
        ])
        .env("BLOOD_SETTINGS_SHARED_TEST", "1")
        .env("BLOOD_SETTINGS_TEST", &root)
        .env("BLOOD_STORAGE_RELOAD_CHILD", "1")
        .status()
        .unwrap();
    assert!(status.success());
    assert!(!std::fs::read_dir(root).unwrap().any(|entry| {
        entry
            .unwrap()
            .path()
            .extension()
            .is_some_and(|x| x.to_string_lossy().starts_with("tmp-"))
    }));
}

#[test]
fn output_consumer_clamps_before_blood_validation() {
    let _blood = crate::BloodThread::enter().expect("Blood runtime");
    for (key, invalid, fallback, min, max, expected) in [
        ("video_prefetch_frames", 50, 8, 1, 8, 8),
        ("audio_prefetch_ms", 1, 150, 20, 250, 20),
        ("audio_norm_limit", 0, 75, 1, 100, 1),
    ] {
        let index = index_of(key).unwrap();
        STATE.with(|state| {
            let mut state = state.borrow_mut();
            state.values[index] = invalid;
            state.present[index] = 1;
        });
        assert_eq!(output_clamped(key, fallback, min, max), expected);
        assert_eq!(output_value(key, fallback), fallback);
    }
}
