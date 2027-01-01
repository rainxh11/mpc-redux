use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static N: AtomicU64 = AtomicU64::new(0);
        let root=Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap().join(".cache/blood-playlist-state-blood");
        fs::create_dir_all(&root).unwrap();
        let path = root.join(format!(
            "playlist-persist-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn entry(id: u32, path: &str, label: &str) -> PlaylistEntry {
    PlaylistEntry {
        id,
        path: path.into(),
        label: label.into(),
        folder: false,
        audio: vec![],
        subtitles: vec![],
        chapters: vec![],
        duration_ms: None,
    }
}
fn sample() -> Playlist {
    let mut p = Playlist::default();
    p.tabs[0].entries = vec![
        entry(10, "C:\\missing\\雪.mkv", "雪 🎵"),
        entry(11, "https://example.invalid/stream", "Remote"),
    ];
    let mut second = entry(12, "D:\\missing\\الحلقة.mkv", "الحلقة");
    second.audio.push("D:\\missing\\صوت.aac".into());
    second.subtitles.push("D:\\missing\\字幕.srt".into());
    p.tabs.push(Tab {
        id: 3,
        name: "رحلة 🎧".into(),
        entries: vec![second],
        explorer: None,
        sort: 1,
        reverse: false,
    });
    p.active = 1;
    p.current = Some(12);
    p.selected = Some(12);
    p.playing_path = Some("D:\\missing\\الحلقة.mkv".into());
    p.next_id = 13;
    p.next_tab = 4;
    p.flags = 130;
    p
}
#[test]
fn unicode_tabs_attachments_and_playing_id_roundtrip_without_opening_sources() {
    let p = sample();
    let bytes = encode(&p, true).unwrap();
    let result = decode(&bytes, true).unwrap();
    assert_eq!(result.tabs.len(), 2);
    assert_eq!(
        result.tabs[0]
            .entries
            .iter()
            .map(|e| e.id)
            .collect::<Vec<_>>(),
        vec![10, 11]
    );
    assert_eq!(result.tabs[0].entries[0].label, "雪 🎵");
    assert_eq!(result.tabs[1].name, "رحلة 🎧");
    assert_eq!(result.active, 1);
    assert_eq!(result.current, Some(12));
    assert_eq!(result.selected, Some(12));
    assert_eq!(result.path(), Some("D:\\missing\\الحلقة.mkv"));
    assert_eq!(
        result.tabs[1].entries[0].audio,
        vec!["D:\\missing\\صوت.aac"]
    );
    assert_eq!(
        result.tabs[1].entries[0].subtitles,
        vec!["D:\\missing\\字幕.srt"]
    );
    assert_eq!(result.next_id, 13);
    assert_eq!(result.next_tab, 4);
    assert_eq!(result.flags, 130);
}
#[test]
fn remember_off_omits_only_main_items_and_clears_stale_selection() {
    let mut p = sample();
    p.active = 0;
    p.current = Some(10);
    p.selected = Some(10);
    p.playing_path = Some(p.tabs[0].entries[0].path.clone());
    let all = encode(&p, true).unwrap();
    let disabled = decode(&all, false).unwrap();
    assert!(disabled.tabs[0].entries.is_empty());
    assert_eq!(disabled.tabs[1].entries.len(), 1);
    assert_eq!(disabled.current, None);
    assert_eq!(disabled.selected, None);
    let filtered = encode(&p, false).unwrap();
    let restored = decode(&filtered, true).unwrap();
    assert!(restored.tabs[0].entries.is_empty());
    assert_eq!(restored.tabs[1].entries.len(), 1);
    assert_eq!(restored.current, None);
}
#[test]
fn malformed_profiles_and_every_truncation_are_rejected() {
    let data = encode(&sample(), true).unwrap();
    for n in 0..data.len() {
        assert!(decode(&data[..n], true).is_err(), "truncation {n}")
    }
    let mut bad = data.clone();
    bad[0] = b'X';
    assert!(decode(&bad, true).is_err());
    let mut bad = data.clone();
    bad[8] = 9;
    assert!(decode(&bad, true).is_err());
    let mut bad = data.clone();
    bad[36..40].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(decode(&bad, true).is_err());
}
#[test]
fn missing_stale_and_remote_paths_are_restored_as_data_only() {
    let dir = Fixture::new();
    assert!(load_from(&dir.0, true).unwrap().is_none());
    let p = sample();
    save_to(&dir.0, &p, true).unwrap();
    let restored = load_from(&dir.0, true).unwrap().unwrap();
    assert_eq!(restored.tabs[0].entries[0].path, "C:\\missing\\雪.mkv");
    assert_eq!(
        restored.tabs[0].entries[1].path,
        "https://example.invalid/stream"
    );
}
#[test]
fn failed_save_keeps_previous_profile_and_cleans_staging() {
    let dir = Fixture::new();
    let mut p = sample();
    save_to(&dir.0, &p, true).unwrap();
    let original = fs::read(dir.0.join(FILE)).unwrap();
    p.tabs[0].entries[0].path.clear();
    assert!(save_to(&dir.0, &p, true).is_err());
    assert_eq!(fs::read(dir.0.join(FILE)).unwrap(), original);
    let other = Fixture::new();
    let blocked = other.0.join(FILE);
    fs::create_dir(&blocked).unwrap();
    fs::write(blocked.join("sentinel"), b"keep").unwrap();
    assert!(save_to(&other.0, &sample(), true).is_err());
    assert_eq!(fs::read(blocked.join("sentinel")).unwrap(), b"keep");
    assert_eq!(fs::read_dir(&other.0).unwrap().count(), 1);
}
#[test]
fn duplicate_ids_and_bad_ownership_are_rejected() {
    let mut p = sample();
    p.tabs[1].entries[0].id = 10;
    assert!(encode(&p, true).is_err());
    let mut p = sample();
    p.tabs[1].id = 1;
    assert!(encode(&p, true).is_err());
}
#[test]
fn explorer_snapshot_restores_without_enumeration_and_keeps_order() {
    let mut p = sample();
    p.tabs.push(Tab {
        id: 4,
        name: "Browse".into(),
        entries: vec![
            PlaylistEntry {
                id: 13,
                path: "Z:\\not-present\\child".into(),
                label: "child".into(),
                folder: true,
                audio: vec![],
                subtitles: vec![],
                chapters: vec![],
                duration_ms: None,
            },
            entry(14, "Z:\\not-present\\stale.mkv", "stale"),
        ],
        explorer: Some(PathBuf::from("Z:\\not-present")),
        sort: 4,
        reverse: true,
    });
    p.next_id = 15;
    p.next_tab = 5;
    p.active = 2;
    p.current = Some(14);
    p.selected = Some(13);
    p.playing_path = Some(p.tabs[2].entries[1].path.clone());
    let bytes = encode(&p, true).unwrap();
    let r = decode(&bytes, true).unwrap();
    assert_eq!(r.active, 2);
    assert_eq!(
        r.tabs[2].explorer.as_deref(),
        Some(Path::new("Z:\\not-present"))
    );
    assert_eq!(r.tabs[2].sort, 4);
    assert!(r.tabs[2].reverse);
    assert_eq!(
        r.tabs[2].entries.iter().map(|e| e.id).collect::<Vec<_>>(),
        vec![13, 14]
    );
    assert_eq!(r.selected, Some(13));
    assert_eq!(r.current, Some(14));
}
#[test]
fn cue_chapters_survive_profile_restore() {
    let mut p = sample();
    p.tabs[1].entries[0].chapters = vec![
        crate::decode::Chapter {
            start_ms: 0,
            end_ms: 1500,
            title: Some("序章".into()),
        },
        crate::decode::Chapter {
            start_ms: 1500,
            end_ms: i64::MAX,
            title: Some("آخر".into()),
        },
    ];
    let data = encode(&p, true).unwrap();
    let restored = decode(&data, true).unwrap();
    let chapters = restored.current_chapters();
    assert_eq!(chapters.len(), 2);
    assert_eq!((chapters[0].start_ms, chapters[0].end_ms), (0, 1500));
    assert_eq!(chapters[1].title.as_deref(), Some("آخر"));
    assert_eq!(chapters[1].end_ms, i64::MAX);
}
#[test]
fn duration_metadata_survives_persistence() {
    let mut p = sample();
    p.tabs[1].entries[0].duration_ms = Some(62375);
    let data = encode(&p, true).unwrap();
    let restored = decode(&data, true).unwrap();
    assert_eq!(restored.tabs[1].entries[0].duration_ms, Some(62375));
}

#[test]
fn empty_active_tab_and_cross_tab_selection_survive_file_roundtrip() {
    let dir = Fixture::new();
    let mut p = sample();
    p.tabs.push(Tab { id: 4, name: "Empty".into(), entries: vec![], explorer: None, sort: 1, reverse: false });
    p.next_tab = 5;
    p.active = 2;
    p.current = Some(12);
    p.selected = Some(10);
    p.playing_path = Some(p.tabs[1].entries[0].path.clone());
    save_to(&dir.0, &p, true).unwrap();
    let r = load_from(&dir.0, true).unwrap().unwrap();
    assert_eq!(r.tabs.len(), 3);
    assert!(r.tabs[2].entries.is_empty());
    assert_eq!(r.active, 2);
    assert_eq!((r.current, r.selected), (Some(12), Some(10)));
    assert_eq!(r.path(), p.path());
    assert_eq!((r.next_id, r.next_tab), (13, 5));
    let filtered = load_from(&dir.0, false).unwrap().unwrap();
    assert_eq!(filtered.active, 2);
    assert_eq!((filtered.current, filtered.selected), (Some(12), None));
    assert!(filtered.tabs[0].entries.is_empty());
    assert!(filtered.tabs[2].entries.is_empty());
}

#[test]
fn malformed_profile_never_replaces_existing_session() {
    let dir = Fixture::new();
    let original = sample();
    save_to(&dir.0, &original, true).unwrap();
    let good = fs::read(dir.0.join(FILE)).unwrap();
    let mut live = sample();
    live.active = 0;
    live.selected = Some(11);
    for bad in [&good[..good.len() - 1], &good[..good.len() / 2], b"BPLST01\ninvalid".as_slice()] {
        fs::write(dir.0.join(FILE), bad).unwrap();
        assert!(restore_from(&mut live, &dir.0, true).is_err());
        assert_eq!(live.active, 0);
        assert_eq!(live.selected, Some(11));
        assert_eq!(live.current, Some(12));
        assert_eq!(live.tabs.len(), 2);
    }
    fs::write(dir.0.join(FILE), good).unwrap();
    restore_from(&mut live, &dir.0, true).unwrap();
    assert_eq!((live.active, live.current, live.selected), (1, Some(12), Some(12)));
}

#[test]
fn legacy_golden_bytes_roundtrip_duplicate_unicode_tab_names() {
    let hex = "42504c535430310a010000000300000001000000010000000200000004000000020100000000000000000000020000000100000000000000010000000000000000000000000000000600000000000000e9878de8a487030000000100000001000000000000000000000000000000000000001200000002000000433a5c6d697373696e675ce99baa2e6d6b76c3a9040000000100000000000000000000000000000000000000000000000a00000000000000443a5ce99fb32e616163020000000300000000000000010000000000000000000000000000000600000000000000e9878de8a487060000000200000001000000010000000000000000000000000000000000000000000000";
    let bytes:Vec<u8>=hex.as_bytes().chunks_exact(2).map(|n|u8::from_str_radix(std::str::from_utf8(n).unwrap(),16).unwrap()).collect();
    let restored=decode(&bytes,true).unwrap();
    assert_eq!(restored.tabs[0].name,"重複");
    assert_eq!(restored.tabs[1].name,"重複");
    assert_eq!(restored.tabs[0].entries[0].audio,["D:\\音.aac"]);
    assert_eq!(encode(&restored,true).unwrap(),bytes);
}

#[test]
fn legacy_golden_bytes_keep_metadata_and_attachment_order() {
    let hex="42504c535430310a01000000010000000100000001000000020000000200000000000000000000000000000002000000010000000000000001000000000000000000000000000000010000000000000054030000000100000001000000000000000000000000000000000000000100000001000000504c0800000001000000d2040000000000000000000000000000000000000000000000000000070000000100000000000000000000003702000000000000010000000300000000000000e5ba8f04000000010000000000000000000000000000000000000000000000010000000000000041040000000100000000000000000000000000000000000000000000000100000000000000420500000001000000000000000000000000000000000000000000000001000000000000005805000000010000000000000000000000000000000000000000000000010000000000000059060000000100000001000000040000000000000000000000000000000000000000000000";
    let bytes:Vec<u8>=hex.as_bytes().chunks_exact(2).map(|n|u8::from_str_radix(std::str::from_utf8(n).unwrap(),16).unwrap()).collect();
    let restored=decode(&bytes,true).unwrap();
    let e=&restored.tabs[0].entries[0];
    assert_eq!(e.audio,["A","B"]);
    assert_eq!(e.subtitles,["X","Y"]);
    assert_eq!(e.duration_ms,Some(1234));
    assert_eq!(e.chapters[0].title.as_deref(),Some("序"));
    assert_eq!(encode(&restored,true).unwrap(),bytes);
}

#[test]
fn stale_identity_and_interrupted_write_preserve_profile() {
    let dir=Fixture::new();
    let mut p=sample();
    save_to(&dir.0,&p,true).unwrap();
    let before=fs::read(dir.0.join(FILE)).unwrap();
    let mut stale=before.clone();
    stale[16..20].copy_from_slice(&999u32.to_le_bytes());
    assert!(decode(&stale,true).is_err());
    p.current=Some(999); p.selected=Some(998);
    let decoded=decode(&encode(&p,true).unwrap(),true).unwrap();
    assert_eq!((decoded.current,decoded.selected),(None,None));
    let error=save_with(&dir.0,&p,true,|file,data|{
        file.write_all(&data[..data.len()/2])?;
        Err(std::io::Error::new(std::io::ErrorKind::Interrupted,"synthetic interruption"))
    });
    assert!(error.is_err());
    assert_eq!(fs::read(dir.0.join(FILE)).unwrap(),before);
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(),1);
}

#[test]
fn remember_off_ignores_oversized_main_entries() {
    let mut p=sample();
    p.tabs[0].entries[0].path="x".repeat(1_048_577);
    assert!(encode(&p,true).is_err());
    let saved=encode(&p,false).unwrap();
    let restored=decode(&saved,true).unwrap();
    assert!(restored.tabs[0].entries.is_empty());
    assert_eq!(restored.tabs[1].entries.len(),1);
}
