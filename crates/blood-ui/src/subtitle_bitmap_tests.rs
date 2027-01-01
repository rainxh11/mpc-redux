use super::*;

#[test]
fn external_vobsub_export_preserves_tracks_and_rejects_stale_or_partial_pairs() {
    let _blood = crate::BloodThread::enter().expect("Blood runtime");
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.cache/blood-vobsub-file-export").join(format!("{}-{:?}", std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
    let base = root.parent().unwrap().to_path_buf(); std::fs::create_dir_all(&base).unwrap();
    std::fs::create_dir(&root).unwrap();
    let base = std::fs::canonicalize(base).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    let idx = root.join("input.idx");
    let input = "# VobSub index file, v7\nsize: 2x2\npalette: 000000, ff0000, 00ff00, 0000ff, 444444, 555555, 666666, 777777, 888888, 999999, aaaaaa, bbbbbb, cccccc, dddddd, eeeeee, ffffff\nlangidx: 0\nid: en, index: 0\ntimestamp: 00:00:01:250, filepos: 000000000\nid: fr, index: 1\ndelay: +00:00:01:000\ntimestamp: 00:00:01:250, filepos: 000000800\n";
    let spu: &[u8] = &[0,36,0,6,0x90,0xa0,0,0,0,30,0,3,0x32,0x10,4,0xff,0xff,5,0,0,1,0,0,1,6,0,4,0,5,255,0,90,0,30,2,255];
    let mut data = Vec::new();
    for stream in [32, 33] {
        data.extend_from_slice(&[0,0,1,0xba,0x44,0,4,0,4,1,0,0,3,0]);
        data.extend_from_slice(&[0,0,1,189,0,40,128,0,0,stream]); data.extend_from_slice(spu);
        data.extend_from_slice(&[0,0,1,0xbe,0x07,0xbe]); data.extend(std::iter::repeat_n(0xff, 1982));
    }
    std::fs::write(&idx, input).unwrap(); std::fs::write(idx.with_extension("sub"), &data).unwrap();
    let mut fixture = crate::vobsub::VobSub::default();
    fixture.load(idx.to_str().unwrap()).expect("load generated MPEG-PS fixture");
    assert_eq!(parse_idx_tracks(input.as_bytes()).unwrap().len(), 2);
    crate::with_player(|p| { p.subtitles = Subtitles::default(); let generation = p.transport.open(); assert!(p.transport.ready(generation, 10000, 0)); });
    let idx_w = crate::wide(&idx.to_string_lossy());
    assert_eq!(unsafe { mpc_load_subtitle(0, idx_w.as_ptr(), std::ptr::null(), std::ptr::null()) }, 1, "{}", crate::ERROR.with_borrow(|e| e.clone()));
    assert_eq!(mpc_select_subtitle_track(1), 1);
    let (mut bitmap, mut encoding, mut style, mut name) = (0, 0, 0, std::ptr::null());
    let open = |bitmap: &mut i32, encoding: &mut u32, style: &mut i32, name: &mut *const u16| unsafe { mpc_subtitle_export_open(bitmap, encoding, style, name) };
    let source = open(&mut bitmap, &mut encoding, &mut style, &mut name);
    assert!(!source.is_null()); assert_eq!(bitmap, 1);
    let wrong = crate::wide(&root.join("wrong.srt").to_string_lossy());
    assert_eq!(unsafe { mpc_subtitle_export_save(source, wrong.as_ptr(), 0, 65001, 0) }, 0);
    let existing = root.join("collision.sub"); std::fs::write(&existing, b"original").unwrap();
    let collision = crate::wide(&root.join("collision.idx").to_string_lossy());
    assert_eq!(unsafe { mpc_subtitle_export_save(source, collision.as_ptr(), 0, 65001, 0) }, 0);
    assert!(!root.join("collision.idx").exists()); assert_eq!(std::fs::read(existing).unwrap(), b"original");
    let out = root.join("out.SUB"); let out_w = crate::wide(&out.to_string_lossy());
    assert_eq!(unsafe { mpc_subtitle_export_save(source, out_w.as_ptr(), 0, 65001, 0) }, 2);
    assert_eq!(std::fs::read(&out).unwrap(), data);
    let written_idx = root.join("out.idx");
    let text = std::fs::read_to_string(&written_idx).unwrap();
    assert!(text.contains("langidx: 1")); assert!(text.contains("id: en, index: 0")); assert!(text.contains("id: fr, index: 1"));
    let mut reload = crate::vobsub::VobSub::default(); reload.load(written_idx.to_str().unwrap()).unwrap();
    assert!(reload.set_track(1)); assert_eq!(reload.revision(1250), 0); assert_ne!(reload.revision(2300), 0);
    assert!(reload.set_track(0)); assert_ne!(reload.revision(1250), 0); assert_eq!(reload.revision(2300), 0);
    assert_eq!(mpc_select_subtitle_track(0), 1);
    let stale = crate::wide(&root.join("stale.idx").to_string_lossy());
    assert_eq!(unsafe { mpc_subtitle_export_save(source, stale.as_ptr(), 0, 65001, 0) }, -1);
    assert!(!root.join("stale.idx").exists()); unsafe { mpc_subtitle_export_close(source) };
    // Reopen the exported pair using the real load ABI and check its default language.
    let copy = crate::wide(&written_idx.to_string_lossy());
    assert_eq!(unsafe { mpc_load_subtitle(0, copy.as_ptr(), std::ptr::null(), std::ptr::null()) }, 1);
    crate::with_player(|p| assert_eq!(p.subtitles.external[p.subtitles.selected.unwrap()].vob_track, Some(1)));
    let resolved = std::fs::canonicalize(&root).unwrap();
    assert_eq!(resolved.parent(), Some(base.as_path()));
    std::fs::remove_dir_all(resolved).unwrap();
}
