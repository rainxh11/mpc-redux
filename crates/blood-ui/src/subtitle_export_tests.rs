use super::*;

#[test]
fn export_abi_persists_after_saved_and_handles_real_files() {
    let _blood = crate::BloodThread::enter().expect("Blood runtime");
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.cache/blood-sub-export-prefs").join(format!("{}-{:?}", std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
    std::fs::create_dir_all(&root).unwrap();
    crate::with_player(|p| {
        p.source = root.join("movie.mkv").to_string_lossy().into_owned();
        let mut custom = SubtitleStyle::default();
        custom.face = "Courier New".into();
        p.subtitles = Subtitles::default();
        p.subtitles.external.push(External { path: "captions.ass".into(), label: "captions".into(), cues: vec![Cue::new(1000, 2500, "hello".into(), "Default".into())], styles: vec![custom], authored_default_style: true, encoding: 65001, resolution: (384, 288), vobsub: None, vob_track: None, vob_forced_default: None, sup: None });
        assert!(p.subtitles.select(Some(0)));
    });
    let (mut bitmap, mut encoding, mut style, mut name) = (0, 0, 0, std::ptr::null());
    let open = |bitmap: &mut i32, encoding: &mut u32, style: &mut i32, name: &mut *const u16| unsafe { mpc_subtitle_export_open(bitmap, encoding, style, name) };
    let source = open(&mut bitmap, &mut encoding, &mut style, &mut name);
    assert!(!source.is_null());
    assert_eq!((bitmap, encoding, style), (0, 65001, 0));
    assert_eq!(unsafe { crate::wide_string(name) }, root.join("movie.mkv").to_string_lossy());
    let path = root.join("out.srt");
    let wide = crate::wide(&path.to_string_lossy());
    assert_eq!(unsafe { mpc_subtitle_export_save(source, wide.as_ptr(), 0, 1200, 1) }, 2);
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[..2], &[255, 254]);
    let companion = std::fs::read(format!("{}.style", path.display())).unwrap();
    assert_eq!(&companion[..2], &[255, 254]);
    let decoded = String::from_utf16(&companion[2..].chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>()).unwrap();
    assert!(decoded.contains("Courier New"));
    // Save itself and cancellation (closing without the callback) do not change the preference.
    unsafe { mpc_subtitle_export_close(source) };
    crate::settings::reload_subtitle_export_test_profile();
    let source = open(&mut bitmap, &mut encoding, &mut style, &mut name);
    assert_eq!(style, 0);
    mpc_subtitle_export_saved(-1);
    crate::settings::reload_subtitle_export_test_profile();
    unsafe { mpc_subtitle_export_close(source) };
    let source = open(&mut bitmap, &mut encoding, &mut style, &mut name);
    assert_eq!(style, 1);
    for (format, ext, marker) in [(1, "ssa", "Dialogue:"), (2, "ass", "Dialogue:"), (4, "smi", "SYNC"), (5, "psb", "hello")] {
        let file = root.join(format!("out.{ext}"));
        let file_w = crate::wide(&file.to_string_lossy());
        let count = unsafe { mpc_subtitle_export_save(source, file_w.as_ptr(), format, 65001, 1) };
        assert_eq!(count, if matches!(format, 1 | 2) { 1 } else { 2 });
        assert!(std::fs::read_to_string(&file).unwrap().contains(marker));
    }
    let be = root.join("big.srt");
    let be_w = crate::wide(&be.to_string_lossy());
    assert_eq!(unsafe { mpc_subtitle_export_save(source, be_w.as_ptr(), 0, 1201, 0) }, 1);
    assert_eq!(&std::fs::read(&be).unwrap()[..2], &[254, 255]);
    assert!(!std::path::PathBuf::from(format!("{}.style", be.display())).exists());
    assert_eq!(unsafe { mpc_subtitle_export_save(source, be_w.as_ptr(), 0, 42, 1) }, 0);
    let bad = crate::wide(&root.join("wrong.ass").to_string_lossy());
    assert_eq!(unsafe { mpc_subtitle_export_save(source, bad.as_ptr(), 0, 65001, 1) }, 0);
    assert_eq!(unsafe { mpc_subtitle_export_save(source, wide.as_ptr(), 3, 65001, 1) }, 0);
    let no_dir = crate::wide(&root.join("missing/out.srt").to_string_lossy());
    assert_eq!(unsafe { mpc_subtitle_export_save(source, no_dir.as_ptr(), 0, 65001, 1) }, 0);
    crate::with_player(|p| p.subtitles.bump());
    assert_eq!(unsafe { mpc_subtitle_export_save(source, wide.as_ptr(), 0, 65001, 1) }, -1);
    unsafe { mpc_subtitle_export_close(source) };
    mpc_subtitle_export_saved(0);
    crate::settings::reload_subtitle_export_test_profile();
    let source = open(&mut bitmap, &mut encoding, &mut style, &mut name);
    assert_eq!(style, 0);
    unsafe { mpc_subtitle_export_close(source) };
    crate::with_player(|p| {
        p.subtitles.external[0].styles = vec![SubtitleStyle::default()];
        p.subtitles.external[0].authored_default_style = false;
    });
    let source = open(&mut bitmap, &mut encoding, &mut style, &mut name);
    let plain = root.join("plain.srt");
    let plain_w = crate::wide(&plain.to_string_lossy());
    assert_eq!(unsafe { mpc_subtitle_export_save(source, plain_w.as_ptr(), 0, 20127, 1) }, 1);
    assert!(!std::path::PathBuf::from(format!("{}.style", plain.display())).exists());
    unsafe { mpc_subtitle_export_close(source) };
    crate::with_player(|p| {
        p.subtitles.external[0].vobsub = Some(std::sync::Arc::new(std::sync::Mutex::new(crate::vobsub::VobSub::default())));
    });
    assert!(open(&mut bitmap, &mut encoding, &mut style, &mut name).is_null());
    crate::with_player(|p| {
        p.subtitles.external.clear();
        p.subtitles.selected = None;
        p.subtitles.set_embedded_tracks(vec![SubtitleTrack { stream_index: 3, codec: "subrip".into(), language: None, title: None }]);
        assert!(p.subtitles.select(Some(0)));
        p.subtitles.push_text(3, 0, 1000, "cached packet only");
    });
    assert!(open(&mut bitmap, &mut encoding, &mut style, &mut name).is_null());
    std::fs::remove_dir_all(root).unwrap();
}
