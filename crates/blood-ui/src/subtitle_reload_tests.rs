use super::*;

fn scratch() -> std::path::PathBuf {
    let base = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.cache/blood-subtitle-reload");
    std::fs::create_dir_all(&base).unwrap();
    let path = base.join(format!("{}-{:?}", std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
    std::fs::create_dir(&path).unwrap();
    std::fs::canonicalize(path).unwrap()
}
fn cleanup(path: &std::path::Path) {
    let base = std::fs::canonicalize(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.cache/blood-subtitle-reload")).unwrap();
    let resolved = std::fs::canonicalize(path).unwrap(); assert_eq!(resolved.parent(), Some(base.as_path()));
    std::fs::remove_dir_all(resolved).unwrap();
}
fn start() {
    crate::with_player(|p| { p.subtitles = Subtitles::default(); let generation = p.transport.open(); assert!(p.transport.ready(generation, 10000, 0)); p.metadata = Some(crate::decode::Metadata { duration_ms: Some(10000), width: 0, height: 0, fps: 0.0, sample_aspect_ratio: None, frame_rate: None, tracks: Vec::new(), chapters: Vec::new() }); });
}
fn load(path: &std::path::Path) -> i32 {
    let wide = crate::wide(&path.to_string_lossy());
    unsafe { mpc_load_subtitle(0, wide.as_ptr(), std::ptr::null(), std::ptr::null()) }
}
fn open_export() -> *mut c_void {
    let (mut bitmap, mut encoding, mut style, mut name) = (0, 0, 0, std::ptr::null());
    unsafe { mpc_subtitle_export_open(&mut bitmap, &mut encoding, &mut style, &mut name) }
}
fn srt(text: &str) -> String { format!("1\r\n00:00:01,000 --> 00:00:02,000\r\n{text}\r\n\r\n") }
fn utf16(text: &str, little: bool) -> Vec<u8> {
    text.encode_utf16().flat_map(|c| if little { c.to_le_bytes() } else { c.to_be_bytes() }).collect()
}

#[test]
fn reload_command_updates_all_text_sources_atomically_per_source() {
    let _blood = crate::BloodThread::enter().unwrap(); let root = scratch(); start();
    let first = root.join("first.srt"); let second = root.join("second.srt");
    std::fs::write(&first, srt("first original")).unwrap(); std::fs::write(&second, srt("second original")).unwrap();
    assert_eq!(load(&first), 1); assert_eq!(load(&second), 1); assert_eq!(load(&first), 1);
    assert!(crate::with_player(|p| p.subtitles.can_reload()));
    let mut controls = crate::abi::TrackControls::default();
    assert_eq!(unsafe { crate::tracks::mpc_get_track_controls(&mut controls) }, 1); assert_eq!(controls.can_reload, 1);
    let old_revision = crate::with_player(|p| { p.subtitles.sessions = 1; p.subtitles.revision });
    let source = open_export(); assert!(!source.is_null());
    std::fs::write(&first, utf16(&srt("first changed"), true)).unwrap();
    std::fs::write(&second, [0xff,0xfe,0x41]).unwrap();
    // Ordinary selection continues to use the cached track.
    assert_eq!(load(&first), 1); assert_eq!(crate::with_player(|p| p.subtitles.visible_text(1500)), "first original");
    assert_eq!(crate::commands::mpc_command(1173), 0); // second source failed; first still reloads
    crate::with_player(|p| {
        assert_eq!(p.subtitles.visible_text(1500), "first changed");
        assert_eq!(p.subtitles.selected, Some(0)); assert_eq!(p.subtitles.external[0].encoding, 1200);
        assert_eq!(p.subtitles.external[1].cues[0].text, "second original");
    });
    let value = crate::wide("new"); let target = [0usize];
    assert_eq!(unsafe { mpc_cue_edit(old_revision, target.as_ptr(), 1, 10, value.as_ptr()) }, 0);
    let out = crate::wide(&root.join("stale.srt").to_string_lossy());
    assert_eq!(unsafe { mpc_subtitle_export_save(source, out.as_ptr(), 0, 65001, 0) }, -1);
    unsafe { mpc_subtitle_export_close(source) };
    std::fs::write(&second, utf16(&srt("second changed"), false)).unwrap();
    assert_eq!(crate::commands::mpc_command(1173), 1);
    assert_eq!(mpc_select_subtitle_track(1), 1);
    assert_eq!(crate::with_player(|p| (p.subtitles.visible_text(1500), p.subtitles.external[1].encoding)), ("second changed".into(), 1201));
    if let Some(legacy) = encode_system_codepage(&srt("café")) {
        if std::str::from_utf8(&legacy).is_err() {
            std::fs::write(&second, legacy).unwrap(); assert_eq!(crate::commands::mpc_command(1173), 1);
            assert_eq!(crate::with_player(|p| (p.subtitles.visible_text(1500), p.subtitles.external[1].encoding)), ("café".into(), system_codepage()));
        }
    }
    cleanup(&root);
}

#[test]
fn reload_vobsub_preserves_language_and_failed_pair() {
    let _blood = crate::BloodThread::enter().unwrap(); let root = scratch(); start();
    let idx = root.join("source.idx"); let sub = idx.with_extension("sub");
    let header = "# VobSub index file, v7\nsize: 2x2\npalette: 000000, ff0000, 00ff00, 0000ff, 444444, 555555, 666666, 777777, 888888, 999999, aaaaaa, bbbbbb, cccccc, dddddd, eeeeee, ffffff\nlangidx: 0\nid: en, index: 0\ntimestamp: 00:00:01:250, filepos: 000000000\nid: fr, index: 1\ntimestamp: 00:00:02:250, filepos: 000000800\n";
    let spu: &[u8] = &[0,36,0,6,0x90,0xa0,0,0,0,30,0,3,0x32,0x10,4,0xff,0xff,5,0,0,1,0,0,1,6,0,4,0,5,255,0,90,0,30,2,255];
    let mut data = Vec::new(); for stream in [32,33] { data.extend_from_slice(&[0,0,1,0xba,0x44,0,4,0,4,1,0,0,3,0]); data.extend_from_slice(&[0,0,1,189,0,40,128,0,0,stream]); data.extend_from_slice(spu); data.extend_from_slice(&[0,0,1,0xbe,0x07,0xbe]); data.extend(std::iter::repeat_n(0xff,1982)); }
    std::fs::write(&idx, header).unwrap(); std::fs::write(&sub, &data).unwrap();
    assert_eq!(load(&idx), 1); assert_eq!(mpc_select_subtitle_track(1), 1);
    let source = open_export(); assert!(!source.is_null());
    let before = crate::with_player(|p| p.subtitles.selected_vobsub().unwrap().revision(2250)); assert_ne!(before, 0);
    std::fs::write(&sub, [1,2,3]).unwrap(); assert_eq!(crate::commands::mpc_command(1173), 0);
    assert_eq!(crate::with_player(|p| p.subtitles.selected_vobsub().unwrap().revision(2250)), before);
    std::fs::remove_file(&idx).unwrap(); assert_eq!(crate::commands::mpc_command(1173), 0);
    assert_eq!(crate::with_player(|p| p.subtitles.selected_vobsub().unwrap().revision(2250)), before);
    std::fs::write(&sub, &data).unwrap(); std::fs::write(&idx, header.replace("00:00:02:250", "00:00:03:250")).unwrap();
    assert_eq!(crate::commands::mpc_command(1173), 1);
    crate::with_player(|p| { assert_eq!(p.subtitles.external[p.subtitles.selected.unwrap()].vob_track, Some(1)); assert_eq!(p.subtitles.selected_vobsub().unwrap().revision(2250), 0); assert_ne!(p.subtitles.selected_vobsub().unwrap().revision(3250), 0); });
    let output = crate::wide(&root.join("stale.idx").to_string_lossy());
    assert_eq!(unsafe { mpc_subtitle_export_save(source, output.as_ptr(), 0, 65001, 0) }, -1);
    unsafe { mpc_subtitle_export_close(source) }; cleanup(&root);
}
