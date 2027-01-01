use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "redux-playlist-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn path(&self, file: &str) -> PathBuf {
        self.0.join(file)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn record(format: u32, index: u64, path: &str, label: &str) -> String {
    let mut out = vec![0; 4096];
    let n = unsafe {
        redux_playlist_record(
            format,
            index,
            path.as_ptr(),
            path.len(),
            label.as_ptr(),
            label.len(),
            out.as_mut_ptr(),
            out.len(),
        )
    } as usize;
    String::from_utf8(out[..n].to_vec()).unwrap()
}

#[test]
fn upstream_record_contracts() {
    // Exact input records correspond to the upstream SaveMPCPlayList and
    // M_SAVEAS writers in PlayerPlaylistBar.cpp (no upstream binary invoked).
    assert_eq!(
        record(1, 2, "song.mp3", ""),
        "2,type,0\n2,filename,song.mp3\n"
    );
    assert_eq!(record(2, 2, "song.mp3", ""), "File2=song.mp3\n");
    assert_eq!(record(3, 2, "song.mp3", ""), "song.mp3\n");
    assert_eq!(
        record(4, 2, "song.mp3", ""),
        "<Entry><Ref href=\"song.mp3\"/></Entry>\n"
    );
    assert!(record(4, 1, "a&b.mkv", "").contains("a&b.mkv"));
}

#[test]
fn formats_resolve_relative_and_block_nested_network() {
    let dir = Fixture::new();
    for (name, text) in [
        (
            "a.mpcpl",
            "MPCPLAYLIST\naudio,-1\nsubtitles,-1\n1,type,0\n1,filename,clip.mkv\n",
        ),
        (
            "b.pls",
            "[playlist]\nFile1=clip.mkv\nNumberOfEntries=1\nVersion=2\n",
        ),
        ("c.m3u", "#EXTM3U\nclip.mkv\n"),
        (
            "d.asx",
            "<ASX version = \"3.0\"><Entry><Ref href = \"clip.mkv\"/></Entry></ASX>",
        ),
    ] {
        let file = dir.path(name);
        fs::write(&file, text).unwrap();
        let mut pl = Playlist::default();
        assert!(pl.open(&[file.to_string_lossy().into_owned()]), "{name}");
        assert_eq!(pl.path().unwrap(), dir.path("clip.mkv").to_string_lossy());
    }
    let network = dir.path("network.m3u");
    fs::write(&network, "https://example.com/media.mkv\n").unwrap();
    let mut pl = Playlist::default();
    assert!(pl.open(&[network.to_string_lossy().into_owned()]));
    assert_eq!(pl.path(), Some("https://example.com/media.mkv"));
    let hls = dir.path("stream.m3u8");
    fs::write(&hls, "#EXTM3U\n#EXT-X-VERSION:3\nsegment.ts\n").unwrap();
    assert!(pl.open(&[hls.to_string_lossy().into_owned()]));
    assert_eq!(pl.path().unwrap(), hls.to_string_lossy());
}

#[test]
fn explorer_navigates_without_changing_files() {
    let dir = Fixture::new();
    fs::create_dir(dir.path("sub")).unwrap();
    fs::write(dir.path("movie.mkv"), b"test").unwrap();
    let mut pl = Playlist::default();
    assert!(pl.load_explorer(dir.0.clone()));
    let sub = pl
        .entries()
        .iter()
        .find(|e| e.label == "sub")
        .unwrap()
        .clone();
    assert!(sub.folder);
    assert!(!pl.play(sub.id));
    assert!(pl.load_explorer(PathBuf::from(sub.path)));
    assert!(
        pl.entries()
            .iter()
            .any(|e| e.label == "Parent folder" && e.folder)
    );
    assert!(dir.path("movie.mkv").exists());
}

#[test]
fn stable_ids_navigation_and_failed_open_are_transactional() {
    let dir = Fixture::new();
    let mut pl = Playlist::default();
    assert!(pl.open(&["one.mkv".into(), "two.mkv".into()]));
    let first = pl.current_id().unwrap();
    assert!(pl.next());
    assert!(pl.previous());
    assert_eq!(pl.current_id(), Some(first));
    let missing = dir.path("missing.m3u");
    assert!(!pl.open(&[missing.to_string_lossy().into_owned()]));
    assert_eq!(pl.current_id(), Some(first));
    assert_eq!(pl.entries().len(), 2);
}
#[test]
fn indexed_mpcpl_keeps_primary_item_and_label() {
    let dir = Fixture::new();
    let source = dir.path("grouped.mpcpl");
    fs::write(&source,"MPCPLAYLIST\n2,type,0\n2,label,Second\n2,filename,two.mkv\n1,type,0\n1,label,First\n1,filename,one.mkv\n1,filename,audio.aac\n1,subtitle,caption.srt\n").unwrap();
    let mut pl = Playlist::default();
    assert!(pl.open(&[source.to_string_lossy().into_owned()]));
    assert_eq!(pl.entries().len(), 2);
    assert_eq!(pl.entries()[0].label, "First");
    assert_eq!(pl.entries()[1].label, "Second");
    assert_eq!(pl.entries()[0].path, dir.path("one.mkv").to_string_lossy());
    assert_eq!(
        pl.entries()[0].audio,
        vec![dir.path("audio.aac").to_string_lossy().to_string()]
    );
    assert_eq!(
        pl.entries()[0].subtitles,
        vec![dir.path("caption.srt").to_string_lossy().to_string()]
    );
    let path = "caption.srt";
    let mut out = vec![0u8; 128];
    let n = unsafe {
        redux_playlist_attachment(1, 1, path.as_ptr(), path.len(), out.as_mut_ptr(), out.len())
    } as usize;
    assert_eq!(
        std::str::from_utf8(&out[..n]).unwrap(),
        "1,subtitle,caption.srt\n"
    );
}
#[cfg(windows)]
#[test]
fn ansi_conversion_uses_windows_code_page() {
    let text = "playlist plain ascii";
    let bytes = encode_ansi(text).unwrap();
    assert_eq!(decode_ansi(&bytes).unwrap(), text);
}
#[cfg(windows)]
#[test]
fn shell_file_checks_reject_remote_and_directories() {
    let dir = Fixture::new();
    let file = dir.path("local.mkv");
    fs::write(&file, b"data").unwrap();
    assert!(playlist_shell::local_file(&file.to_string_lossy()));
    assert!(!playlist_shell::local_file(&dir.0.to_string_lossy()));
    assert!(!playlist_shell::local_file("\\\\server\\share\\file.mkv"));
    assert!(!playlist_shell::local_file("relative.mkv"));
    assert!(file.exists());
}
#[test]
fn blood_records_round_trip_into_playlist_reader() {
    let dir = Fixture::new();
    let media = dir.path("song & clip.mkv").to_string_lossy().to_string();
    for (format, ext, header, footer) in [
        (1, "mpcpl", "MPCPLAYLIST\n", ""),
        (2, "pls", "[playlist]\n", "NumberOfEntries=1\nVersion=2\n"),
        (3, "m3u", "#EXTM3U\n", ""),
        (4, "asx", "<ASX version = \"3.0\">\n", "</ASX>\n"),
    ] {
        let file = dir.path(&format!("generated.{ext}"));
        fs::write(
            &file,
            format!("{}{}{}", header, record(format, 1, &media, ""), footer),
        )
        .unwrap();
        let mut p = Playlist::default();
        assert!(p.open(&[file.to_string_lossy().into_owned()]), "{ext}");
        assert_eq!(p.path().unwrap(), media, "{ext}");
    }
}

#[test]
fn blood_permutations_match_stable_reference_and_keep_every_item() {
    for len in 0..65usize {
        let mut rows: Vec<_> = (0..len)
            .map(|i| format!("{}-{}", (i * 17) % 11, (i * 3) % 7))
            .collect();
        let original = rows.clone();
        let names = rows.clone();
        let groups = vec![0; len];
        let keys = vec![0; len];
        assert!(playlist_reorder(
            &mut rows, names, groups, keys, 0, false, 42
        ));
        let mut expected = original.clone();
        expected.sort_by(|a, b| a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase()));
        assert_eq!(rows, expected, "length {len}");
        let mut shuffled = original.clone();
        assert!(playlist_reorder(
            &mut shuffled,
            original.clone(),
            vec![0; len],
            vec![0; len],
            3,
            false,
            12345
        ));
        let mut seen = shuffled.clone();
        seen.sort();
        let mut expected_items = original;
        expected_items.sort();
        assert_eq!(seen, expected_items);
    }
}

#[test]
fn selection_validation_does_not_partially_accept_stale_or_duplicate_ids() {
    let mut pl = Playlist::default();
    assert!(pl.open(&["a".into(), "b".into(), "c".into()]));
    let ids: Vec<_> = pl.entries().iter().map(|e| e.id).collect();
    assert_eq!(
        playlist_selection(pl.entries(), &[ids[2], ids[0]]).unwrap(),
        vec![1, 0, 1]
    );
    assert_eq!(playlist_selection(pl.entries(), &[ids[0], ids[0]]), Err(0));
    assert_eq!(
        playlist_selection(pl.entries(), &[ids[0], u32::MAX]),
        Err(-1)
    );
    assert_eq!(playlist_selection(pl.entries(), &[]), Err(0));
}

#[test]
fn tab_actions_use_stable_ids_and_allow_duplicate_unicode_names() {
    crate::with_player(|p|p.playlist=Playlist::default());
    let name=crate::wide("同名 🎵");
    let bad=crate::wide("bad|name");
    assert_eq!(unsafe { mpc_playlist_tab_change(0x1000a,1,name.as_ptr()) },1);
    let first=crate::with_player(|p|p.playlist.active_id());
    assert_eq!(unsafe { mpc_playlist_tab_change(0x1000a,first,name.as_ptr()) },1);
    let second=crate::with_player(|p|p.playlist.active_id());
    assert_ne!(first,second);
    assert_eq!(unsafe { mpc_playlist_tab_change(0x1000c,first,name.as_ptr()) },-1);
    assert_eq!(unsafe { mpc_playlist_tab_change(0x1000c,second,bad.as_ptr()) },0);
    assert_eq!(unsafe { mpc_playlist_tab_change(0x10009,first,std::ptr::null()) },1);
    crate::with_player(|p| {
        assert_eq!(p.playlist.active_id(),first);
        assert_eq!(p.playlist.tabs[1].name,p.playlist.tabs[2].name);
        assert_eq!(p.playlist.selected,None);
    });
    assert_eq!(unsafe { mpc_playlist_tab_change(0x10009,u32::MAX,std::ptr::null()) },-1);
}

#[test]
fn removing_selected_and_playing_rows_updates_identity() {
    crate::with_player(|p| {
        p.playlist=Playlist::default();
        assert!(p.playlist.open(&["one.mkv".into(),"two.mkv".into()]));
        p.playlist.selected=Some(p.playlist.entries()[1].id);
    });
    let (tab,current,selected)=crate::with_player(|p|(p.playlist.active_id(),p.playlist.current.unwrap(),p.playlist.selected.unwrap()));
    assert_eq!(unsafe { mpc_playlist_remove(tab,&selected,1) },1);
    crate::with_player(|p| {
        assert_eq!(p.playlist.selected,None);
        assert_eq!(p.playlist.current,Some(current));
    });
    assert_eq!(unsafe { mpc_playlist_remove(tab,&current,1) },2);
    crate::with_player(|p| {
        assert_eq!(p.playlist.current,None);
        assert_eq!(p.playlist.path(),None);
    });
}

#[test]
fn malformed_index_records_are_rejected_without_trapping() {
    for line in [
        "",
        ",filename,a",
        "4294967296,filename,x",
        "1,filename,",
        "File0=x",
        "Title99999999999999999=x",
        "1,type",
        "9,unknown,value",
    ] {
        for format in [1u32, 2] {
            assert_eq!(
                unsafe { redux_playlist_record_info(format, line.as_ptr(), line.len()) },
                0,
                "{format} {line}"
            );
        }
    }
}
#[test]
fn recognized_unimplemented_playlist_types_fail_without_replacing_current() {
    let dir = Fixture::new();
    let mut playlist = Playlist::default();
    assert!(playlist.open(&["original.mkv".into()]));
    for ext in ["dpl", "xspf", "wpl"] {
        let file = dir.path(&format!("unsupported.{ext}"));
        fs::write(&file, b"fixture").unwrap();
        assert!(!playlist.open(&[file.to_string_lossy().into_owned()]));
        assert_eq!(playlist.path(), Some("original.mkv"));
    }
}

#[test]
fn numeric_group_order_and_reverse_match_filesystem_policy() {
    let mut values = vec![
        "small".to_owned(),
        "dir".to_owned(),
        "large".to_owned(),
        "second".to_owned(),
    ];
    let names = values.clone();
    assert!(playlist_reorder(
        &mut values,
        names,
        vec![1, 0, 1, 1],
        vec![1, 7, 4, 1],
        4,
        false,
        0
    ));
    assert_eq!(values, ["dir", "second", "small", "large"]);
    let names = values.clone();
    assert!(playlist_reorder(
        &mut values,
        names,
        vec![0; 4],
        vec![0; 4],
        2,
        true,
        0
    ));
    assert_eq!(values, ["large", "small", "second", "dir"]);
}

#[test]
fn id_exhaustion_does_not_partially_insert() {
    let mut pl = Playlist::default();
    pl.next_id = u32::MAX - 1;
    assert!(!pl.append(&["one".into(), "two".into()]));
    assert!(pl.entries().is_empty());
    assert_eq!(pl.next_id, u32::MAX - 1);
    assert!(pl.append(&["one".into()]));
    assert_eq!(pl.entries()[0].id, u32::MAX - 1);
    assert!(!pl.append(&["two".into()]));
    assert_eq!(pl.entries().len(), 1);
}
#[test]
fn cue_groups_multiple_files_and_exposes_all_chapter_times() {
    let dir = Fixture::new();
    let cue = dir.path("album.cue");
    fs::write(&cue,"PERFORMER \"Björk\"\nTITLE \"旅\"\nFILE \"one.wav\" WAVE\n TRACK 01 AUDIO\n TITLE \"First\"\n INDEX 01 00:00:00\n TRACK 02 AUDIO\n TITLE \"第二\"\n INDEX 01 01:02:37\nFILE \"two.wav\" WAVE\n TRACK 03 AUDIO\n INDEX 01 00:00:00\n").unwrap();
    let mut p = Playlist::default();
    assert!(p.open(&[cue.to_string_lossy().into_owned()]));
    assert_eq!(p.entries().len(), 2);
    assert_eq!(p.entries()[0].path, dir.path("one.wav").to_string_lossy());
    assert_eq!(p.entries()[1].path, dir.path("two.wav").to_string_lossy());
    let chapters = p.current_chapters();
    assert_eq!(chapters.len(), 2);
    assert_eq!((chapters[0].start_ms, chapters[0].end_ms), (0, 62493));
    assert_eq!(
        (chapters[1].start_ms, chapters[1].end_ms),
        (62493, i64::MAX)
    );
    assert!(chapters[1].title.as_deref().unwrap().contains("第二"));
    assert!(p.play(p.entries()[1].id));
    assert_eq!(p.current_chapters().len(), 1);
    assert_eq!(p.current_chapters()[0].end_ms, i64::MAX);
}
#[test]
fn cue_malformed_tracks_fail_without_replacing_live_playlist() {
    let dir = Fixture::new();
    let cue = dir.path("bad.cue");
    let mut p = Playlist::default();
    assert!(p.open(&["existing.mkv".into()]));
    for text in [
        "FILE \"a.wav\" WAVE\nTRACK 01 AUDIO\n",
        "FILE \"a.wav\" WAVE\nTRACK 01 AUDIO\nINDEX 01 00:60:00\n",
        "FILE \"a.wav\" WAVE\nTRACK 01 AUDIO\nINDEX 01 00:05:00\nTRACK 02 AUDIO\nINDEX 01 00:04:00\n",
        "FILE \"a.bin\" BINARY\nTRACK 01 MODE1/2352\nINDEX 01 00:00:00\n",
    ] {
        fs::write(&cue, text).unwrap();
        assert!(!p.open(&[cue.to_string_lossy().into_owned()]));
        assert_eq!(p.path(), Some("existing.mkv"));
    }
}
#[test]
fn nested_local_playlists_are_expanded_without_fetching_urls_or_losing_tracks() {
    let dir = Fixture::new();
    let top = dir.path("top.m3u");
    let child = dir.path("child.m3u");
    fs::write(
        &top,
        "#EXTM3U\nchild.m3u\nhttps://example.invalid/audio.flac\n",
    )
    .unwrap();
    fs::write(&child, "#EXTM3U\nα.flac\nβ.flac\n").unwrap();
    let mut p = Playlist::default();
    assert!(p.open(&[top.to_string_lossy().into_owned()]));
    assert_eq!(p.entries().len(), 3);
    assert_eq!(p.entries()[0].path, dir.path("α.flac").to_string_lossy());
    assert_eq!(p.entries()[2].path, "https://example.invalid/audio.flac");
    fs::write(&child, "top.m3u\n").unwrap();
    assert!(!p.open(&[top.to_string_lossy().into_owned()]));
    assert_eq!(p.entries().len(), 3);
    fs::write(&child, "missing.pls\n").unwrap();
    assert!(!p.open(&[top.to_string_lossy().into_owned()]));
    assert_eq!(p.entries().len(), 3);
}
fn timed_record(
    format: u32,
    index: u64,
    path: &str,
    label: &str,
    ms: i64,
    selected: bool,
) -> String {
    let mut out = vec![0; 4096];
    let n = unsafe {
        redux_playlist_record_timed(
            format,
            index,
            path.as_ptr(),
            path.len(),
            label.as_ptr(),
            label.len(),
            ms,
            u32::from(selected),
            out.as_mut_ptr(),
            out.len(),
        )
    } as usize;
    String::from_utf8(out[..n].to_vec()).unwrap()
}
#[test]
fn timed_mpcpl_pls_m3u_and_selection_roundtrip() {
    let dir = Fixture::new();
    let media = dir.path("雪.flac").to_string_lossy().to_string();
    for (format, ext, header, footer, expected) in [
        (1, "mpcpl", "MPCPLAYLIST\n", "", 62375),
        (
            2,
            "pls",
            "[playlist]\n",
            "NumberOfEntries=1\nVersion=2\n",
            62000,
        ),
        (3, "m3u", "#EXTM3U\n", "", 62000),
        (4, "asx", "<ASX version = \"3.0\">\n", "</ASX>\n", 62375),
    ] {
        let file = dir.path(&format!("timed.{ext}"));
        let body = timed_record(format, 1, &media, "雪 title", 62375, false);
        fs::write(&file, format!("{header}{body}{footer}")).unwrap();
        let mut p = Playlist::default();
        assert!(p.open(&[file.to_string_lossy().into_owned()]), "{ext}");
        assert_eq!(p.entries()[0].duration_ms, Some(expected), "{ext}");
        assert_eq!(p.entries()[0].label, "雪 title");
    }
    let file = dir.path("selected.mpcpl");
    let body = format!(
        "{}{}",
        timed_record(1, 1, "one.flac", "one", -1, false),
        timed_record(1, 2, "two.flac", "two", -1, true)
    );
    fs::write(&file, format!("MPCPLAYLIST\n{body}")).unwrap();
    let mut p = Playlist::default();
    assert!(p.open(&[file.to_string_lossy().into_owned()]));
    assert_eq!(p.current_id(), Some(p.entries()[1].id));
    assert_eq!(p.entries()[1].label, "two");
}
#[test]
fn utf_boms_and_asx_titles_preserve_unicode() {
    let dir = Fixture::new();
    let content = "#EXTM3U\n#EXTINF:1.250,雪\n旅.flac\n";
    for (name, bytes) in [
        (
            "utf8.m3u",
            [vec![0xef, 0xbb, 0xbf], content.as_bytes().to_vec()].concat(),
        ),
        (
            "utf16le.m3u",
            [
                vec![0xff, 0xfe],
                content.encode_utf16().flat_map(u16::to_le_bytes).collect(),
            ]
            .concat(),
        ),
        (
            "utf16be.m3u",
            [
                vec![0xfe, 0xff],
                content.encode_utf16().flat_map(u16::to_be_bytes).collect(),
            ]
            .concat(),
        ),
    ] {
        let path = dir.path(name);
        fs::write(&path, bytes).unwrap();
        let mut p = Playlist::default();
        assert!(p.open(&[path.to_string_lossy().into_owned()]), "{name}");
        assert_eq!(p.entries()[0].label, "雪");
        assert_eq!(p.entries()[0].duration_ms, Some(1250));
    }
    let file = dir.path("title.asx");
    fs::write(
        &file,
        "<ASX><Entry><Ref href=\"a.flac\"/><title>雪 &amp; 旅</title></Entry></ASX>",
    )
    .unwrap();
    let mut p = Playlist::default();
    assert!(p.open(&[file.to_string_lossy().into_owned()]));
    assert_eq!(p.entries()[0].label, "雪 & 旅");
}
#[test]
fn malformed_partial_playlists_fail_transactionally() {
    let dir = Fixture::new();
    let mut p = Playlist::default();
    assert!(p.open(&["existing.flac".into()]));
    for (name, text) in [
        (
            "bad.asx",
            "<ASX><Entry><Ref href=\"good.flac\"/></Entry><Entry><Ref href=\"bad",
        ),
        (
            "bad.pls",
            "[playlist]\nFile1=good.flac\nFile2=\nNumberOfEntries=2\n",
        ),
        (
            "bad.mpcpl",
            "MPCPLAYLIST\n1,type,0\n1,filename,good.flac\n2,type,1\n2,filename,device\n",
        ),
        ("bad.m3u", "#EXTM3U\ngood.flac\n#EXTINF:12,missing\n"),
    ] {
        let path = dir.path(name);
        fs::write(&path, text).unwrap();
        assert!(!p.open(&[path.to_string_lossy().into_owned()]), "{name}");
        assert_eq!(p.path(), Some("existing.flac"));
    }
}
#[test]
fn explicit_attachment_groups_are_atomic_and_keep_companions() {
    let dir = Fixture::new();
    let mut p = Playlist::default();
    assert!(p.open_group(
        "main.flac".into(),
        vec!["audio.aac".into()],
        vec!["sub.srt".into()]
    ));
    let id = p.current_id();
    let counter = p.next_id;
    assert!(!p.open_group("replacement.flac".into(), vec![String::new()], vec![]));
    assert_eq!(p.current_id(), id);
    assert_eq!(p.next_id, counter);
    assert_eq!(p.entries()[0].audio, ["audio.aac"]);
    assert_eq!(p.entries()[0].subtitles, ["sub.srt"]);
    let multi = dir.path("multi.m3u");
    fs::write(&multi, "one.flac\ntwo.flac\n").unwrap();
    assert!(!p.open_group(multi.to_string_lossy().into_owned(), vec![], vec![]));
    assert_eq!(p.next_id, counter);
    assert!(!p.append_group(multi.to_string_lossy().into_owned(), vec![], vec![]));
    assert_eq!(p.next_id, counter);
    assert_eq!(p.entries().len(), 1);
}
#[test]
fn mpcpl_preserves_cue_chapters_and_legacy_reader_fields() {
    let dir = Fixture::new();
    let file = dir.path("chapters.mpcpl");
    let path = dir.path("track.flac").to_string_lossy().to_string();
    let mut body = timed_record(1, 1, &path, "Album", 3200, true);
    for (start, end, title) in [(0, 1500, "one, 第一"), (1500, i64::MAX, "آخر")] {
        let mut out = vec![0u8; 256];
        let n = unsafe {
            redux_playlist_chapter_record(
                1,
                start,
                end as u64,
                1,
                title.as_ptr(),
                title.len(),
                out.as_mut_ptr(),
                out.len(),
            )
        } as usize;
        assert!(n > 0);
        body.push_str(std::str::from_utf8(&out[..n]).unwrap());
    }
    fs::write(&file, format!("MPCPLAYLIST\n{body}")).unwrap();
    let mut p = Playlist::default();
    assert!(p.open(&[file.to_string_lossy().into_owned()]));
    let chapters = p.current_chapters();
    assert_eq!(chapters.len(), 2);
    assert_eq!(chapters[0].title.as_deref(), Some("one, 第一"));
    assert_eq!(chapters[1].end_ms, i64::MAX);
    assert_eq!(p.entries()[0].duration_ms, Some(3200));
}
#[test]
fn asx_entryref_expands_local_and_rejects_remote_playlist_without_fetch() {
    let dir = Fixture::new();
    let source = dir.path("root.asx");
    let child = dir.path("child.m3u");
    fs::write(&child, "one.flac\ntwo.flac\n").unwrap();
    fs::write(&source, "<ASX><EntryRef href=\"child.m3u\"/></ASX>").unwrap();
    let mut p = Playlist::default();
    assert!(p.open(&[source.to_string_lossy().into_owned()]));
    assert_eq!(p.entries().len(), 2);
    fs::write(
        &source,
        "<ASX><EntryRef href=\"https://example.invalid/child.m3u\"/></ASX>",
    )
    .unwrap();
    assert!(!p.open(&[source.to_string_lossy().into_owned()]));
    assert_eq!(p.entries().len(), 2);
}
#[test]
fn asx_numeric_entities_and_invalid_scalars_are_handled_without_double_decoding() {
    let dir = Fixture::new();
    let file = dir.path("entities.asx");
    fs::write(&file,"<ASX><Entry><title>&#x96ea; &amp;quot;</title><Ref href=\"file&#32;one.flac\"/></Entry></ASX>").unwrap();
    let mut p = Playlist::default();
    assert!(p.open(&[file.to_string_lossy().into_owned()]));
    assert_eq!(p.entries()[0].label, "雪 &quot;");
    assert_eq!(
        p.entries()[0].path,
        dir.path("file one.flac").to_string_lossy()
    );
    fs::write(&file, "<ASX><Entry><Ref href=\"&#xD800;\"/></Entry></ASX>").unwrap();
    assert!(!p.open(&[file.to_string_lossy().into_owned()]));
    assert_eq!(p.entries().len(), 1);
}
#[test]
fn asx_empty_entry_and_invalid_index_metadata_fail_closed() {
    let dir = Fixture::new();
    let mut p = Playlist::default();
    assert!(p.open(&["previous.flac".into()]));
    for (name, body) in [
        (
            "empty.asx",
            "<ASX><Entry><Ref href=\"one.flac\"/></Entry><Entry><title>lost</title></Entry></ASX>",
        ),
        (
            "broken.mpcpl",
            "MPCPLAYLIST\n1,type,0\n1,filename,one.flac\n1,time,\n",
        ),
        ("broken.pls", "[playlist]\nFile1=one.flac\nLength1=\n"),
    ] {
        let file = dir.path(name);
        fs::write(&file, body).unwrap();
        assert!(!p.open(&[file.to_string_lossy().into_owned()]), "{name}");
        assert_eq!(p.path(), Some("previous.flac"));
    }
}
#[test]
fn nul_in_paths_or_cue_titles_fails_without_replacing_playlist() {
    let dir = Fixture::new();
    let mut p = Playlist::default();
    assert!(p.open(&["existing.flac".into()]));
    assert!(!p.open(&["bad\0.flac".into()]));
    assert_eq!(p.path(), Some("existing.flac"));
    let cue = dir.path("bad.cue");
    fs::write(
        &cue,
        b"FILE \"one.flac\" WAVE\nTRACK 01 AUDIO\nTITLE \"bad\0title\"\nINDEX 01 00:00:00\n",
    )
    .unwrap();
    assert!(!p.open(&[cue.to_string_lossy().into_owned()]));
    assert_eq!(p.path(), Some("existing.flac"));
}
#[test]
fn raw_audio_cue_preserves_only_cue_input_and_rejects_standalone_images() {
    let dir = Fixture::new();
    let cue = dir.path("raw.cue");
    let first = dir.path("雪.bin");
    let second = dir.path("two.img");
    fs::write(&first, vec![0u8; 2352 * 4]).unwrap();
    fs::write(&second, vec![0u8; 2352 * 4]).unwrap();
    fs::write(&cue,"TITLE \"Album\"\nFILE \"雪.bin\" BINARY\n TRACK 01 AUDIO\n INDEX 01 00:00:00\n TRACK 02 AUDIO\n INDEX 01 00:00:02\nFILE two.img MOTOROLA\n TRACK 03 AUDIO\n PREGAP 00:00:01\n INDEX 01 00:00:00\n").unwrap();
    let mut p = Playlist::default();
    assert!(p.open(&[cue.to_string_lossy().into_owned()]));
    assert_eq!(p.entries().len(), 1);
    assert_eq!(p.path(), Some(cue.to_str().unwrap()));
    assert!(p.current_chapters().is_empty());
    for image in [&first, &second] {
        assert!(!p.open(&[image.to_string_lossy().into_owned()]));
        assert_eq!(p.path(), Some(cue.to_str().unwrap()));
    }
    let list = dir.path("bad.m3u");
    fs::write(&list, "雪.bin\n").unwrap();
    assert!(!p.open(&[list.to_string_lossy().into_owned()]));
    assert_eq!(p.path(), Some(cue.to_str().unwrap()));
}
#[test]
fn raw_cue_rejects_mixed_invalid_or_escaping_backing_references() {
    let dir = Fixture::new();
    let cue = dir.path("bad.cue");
    let mut p = Playlist::default();
    assert!(p.open(&["original.flac".into()]));
    for body in [
        "FILE a.bin BINARY\nTRACK 01 AUDIO\nINDEX 01 00:00:00\nFILE b.wav WAVE\nTRACK 02 AUDIO\nINDEX 01 00:00:00\n",
        "FILE ../a.bin BINARY\nTRACK 01 AUDIO\nINDEX 01 00:00:00\n",
        "FILE a.bin BINARY\nTRACK 01 AUDIO\nINDEX 01 00:00:75\n",
        "FILE a.bin BINARY\nTRACK 01 MODE1/2352\nINDEX 01 00:00:00\n",
    ] {
        fs::write(&cue, body).unwrap();
        assert!(!p.open(&[cue.to_string_lossy().into_owned()]));
        assert_eq!(p.path(), Some("original.flac"));
    }
}
#[test]
fn cue_groups_equivalent_relative_paths_after_lexical_normalization() {
    let dir = Fixture::new();
    let cue = dir.path("alias.cue");
    fs::write(&cue,"FILE \"雪.wav\" WAVE\nTRACK 01 AUDIO\nTITLE \"same\"\nINDEX 01 00:00:00\nFILE \".\\雪.wav\" WAVE\nTRACK 02 AUDIO\nTITLE \"same\"\nINDEX 01 00:01:00\n").unwrap();
    let mut p = Playlist::default();
    assert!(p.open(&[cue.to_string_lossy().into_owned()]));
    assert_eq!(p.entries().len(), 1);
    let chapters = p.current_chapters();
    assert_eq!(chapters.len(), 2);
    assert_eq!(chapters[0].end_ms, 1000);
    assert_eq!(chapters[0].title, chapters[1].title);
}
#[test]
fn raw_cue_duplicate_names_remain_one_cue_and_invalid_devices_fail_closed() {
    let dir = Fixture::new();
    let cue = dir.path("dup.cue");
    let image = dir.path("同じ.bin");
    fs::write(&image, vec![0u8; 2352 * 3]).unwrap();
    fs::write(&cue,"FILE \"同じ.bin\" BINARY\nTRACK 01 AUDIO\nINDEX 01 00:00:00\nFILE \"同じ.bin\" MOTOROLA\nTRACK 02 AUDIO\nINDEX 01 00:00:00\n").unwrap();
    let mut p = Playlist::default();
    assert!(p.open(&[cue.to_string_lossy().into_owned()]));
    assert_eq!(p.entries().len(), 1);
    assert_eq!(p.path(), Some(cue.to_str().unwrap()));
    fs::write(
        &cue,
        "FILE CON.bin BINARY\nTRACK 01 AUDIO\nINDEX 01 00:00:00\n",
    )
    .unwrap();
    assert!(!p.open(&[cue.to_string_lossy().into_owned()]));
    assert_eq!(p.entries().len(), 1);
}
#[test]
fn folder_open_never_emits_standalone_raw_images() {
    let dir = Fixture::new();
    fs::write(dir.path("image.bin"), [0u8; 16]).unwrap();
    fs::write(dir.path("music.flac"), [0u8; 16]).unwrap();
    let mut p = Playlist::default();
    assert!(p.open(&[dir.0.to_string_lossy().into_owned()]));
    assert_eq!(p.entries().len(), 1);
    assert_eq!(
        p.entries()[0].path,
        dir.path("music.flac").to_string_lossy()
    );
}
#[test]
fn raw_cue_utf16_bom_is_kept_as_cue_input() {
    let dir = Fixture::new();
    let cue = dir.path("unicode.cue");
    let contents = "FILE \"音.bin\" BINARY\nTRACK 01 AUDIO\nINDEX 01 00:00:00\n";
    let mut data = vec![0xff, 0xfe];
    data.extend(contents.encode_utf16().flat_map(u16::to_le_bytes));
    fs::write(&cue, data).unwrap();
    let mut p = Playlist::default();
    assert!(p.open(&[cue.to_string_lossy().into_owned()]));
    assert_eq!(p.path(), Some(cue.to_str().unwrap()));
}
#[test]
fn large_ordinary_cue_remains_supported_but_raw_image_cue_is_bounded() {
    let dir = Fixture::new();
    let cue = dir.path("large.cue");
    let prefix = "REM 012345678901234567890123456789012345678901234567890123456789\n".repeat(17000);
    assert!(prefix.len() > 1024 * 1024);
    fs::write(
        &cue,
        format!("{prefix}FILE \"one.wav\" WAVE\nTRACK 01 AUDIO\nINDEX 01 00:00:00\n"),
    )
    .unwrap();
    let mut p = Playlist::default();
    assert!(p.open(&[cue.to_string_lossy().into_owned()]));
    assert_eq!(p.current_chapters().len(), 1);
    fs::write(
        &cue,
        format!("{prefix}FILE one.bin BINARY\nTRACK 01 AUDIO\nINDEX 01 00:00:00\n"),
    )
    .unwrap();
    assert!(!p.open(&[cue.to_string_lossy().into_owned()]));
    assert_eq!(p.current_chapters().len(), 1);
}

#[test]
fn navigation_skips_folder_rows_and_preserves_duplicate_item_identity() {
    let dir = Fixture::new();
    let media = dir.path("duplicate.mkv").to_string_lossy().into_owned();
    let mut pl = Playlist::default();
    assert!(pl.open(&[media.clone(), media.clone()]));
    let first = pl.entries()[0].id;
    let second = pl.entries()[1].id;
    assert_ne!(first, second);
    let mut folder = pl.entries()[0].clone();
    folder.folder = true;
    folder.id = 50_000;
    pl.tabs[0].entries.insert(1, folder.clone());
    folder.id += 1;
    pl.tabs[0].entries.push(folder);
    assert!(pl.next());
    assert_eq!(pl.current_id(), Some(second));
    assert_eq!(pl.path(), Some(media.as_str()));
    assert!(pl.next());
    assert_eq!(pl.current_id(), Some(first));
    assert!(pl.previous());
    assert_eq!(pl.current_id(), Some(second));
    pl.current = Some(50_001);
    assert!(pl.next());
    assert_eq!(pl.current_id(), Some(first));
    for entry in &mut pl.tabs[0].entries { entry.folder = true; }
    let before = (pl.current, pl.selected, pl.playing_path.clone());
    assert!(!pl.next());
    assert_eq!((pl.current, pl.selected, pl.playing_path.clone()), before);
}

#[test]
fn recursive_lists_fail_transactionally_and_duplicate_paths_remain_distinct() {
    let dir = Fixture::new();
    let a = dir.path("a.m3u");
    let b = dir.path("b.m3u");
    fs::write(&a, "#EXTM3U\nb.m3u\n").unwrap();
    fs::write(&b, "#EXTM3U\na.m3u\n").unwrap();
    let mut pl = Playlist::default();
    let original = dir.path("original.mkv").to_string_lossy().into_owned();
    assert!(pl.open(&[original.clone()]));
    let id = pl.current_id();
    assert!(!pl.open(&[a.to_string_lossy().into_owned()]));
    assert_eq!(pl.current_id(), id);
    assert_eq!(pl.path(), Some(original.as_str()));
    assert_eq!(pl.entries().len(), 1);
    fs::write(&b, "#EXTM3U\nsame.mkv\nsame.mkv\n").unwrap();
    assert!(pl.open(&[a.to_string_lossy().into_owned()]));
    assert_eq!(pl.entries().len(), 2);
    assert_eq!(pl.entries()[0].path, pl.entries()[1].path);
    assert_ne!(pl.entries()[0].id, pl.entries()[1].id);
    assert!(pl.next());
    assert_eq!(pl.current_id(), Some(pl.entries()[1].id));
}

#[test]
fn indexed_group_production_matches_reference_over_mixed_records() {
    fn reference(rows: &[[u64; 8]], format: u32) -> Option<Vec<u32>> {
        let mut order: Vec<usize> = (0..rows.len()).collect();
        order.sort_by_key(|&i| rows[i][0]);
        let mut current = 0;
        let mut path = false;
        let mut supported = false;
        let mut chapter_end = 0;
        for &i in &order {
            let row = rows[i];
            if row[0] != current {
                if current != 0 && (!path || !supported) { return None; }
                current = row[0];
                path = false;
                supported = format == 2;
                chapter_end = 0;
            }
            match row[1] {
                1 => { if path && format == 2 { return None; } path = true; }
                3 => supported = true,
                7 => { if chapter_end > row[4] { return None; } chapter_end = row[5]; }
                _ => (),
            }
        }
        (path && supported).then(|| order.into_iter().map(|i| i as u32).collect())
    }
    let mut state = 0x1234_5678u64;
    for format in [1, 2] {
        for _ in 0..1500 {
            let mut rows = Vec::new();
            for _ in 0..(1 + (state as usize % 24)) {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                let index = 1 + ((state >> 32) % 5);
                let field = 1 + ((state >> 24) % 7);
                let start = (state >> 16) % 10;
                rows.push([index, field, 0, 0, start, start + 2, 0, 0]);
            }
            let mut plan = vec![rows.len() as u64, 0];
            for row in &rows { plan.extend_from_slice(row); }
            let mut order = vec![0u32; rows.len()];
            let ok = unsafe { redux_playlist_indexed_group(plan.as_ptr(), plan.len(), format, order.as_mut_ptr(), order.len()) };
            match reference(&rows, format) {
                Some(expected) => { assert_eq!(ok, 1); assert_eq!(order, expected); }
                None => assert_eq!(ok, 0),
            }
        }
    }
}

#[test]
fn indexed_group_preserves_interleaved_attachment_order_and_rejects_duplicates() {
    let dir = Fixture::new();
    let file = dir.path("interleaved.mpcpl");
    fs::write(&file, "MPCPLAYLIST\n2,filename,two.mkv\n1,filename,one.mkv\n2,type,0\n1,filename,audio1.aac\n1,type,0\n1,filename,audio2.aac\n").unwrap();
    let mut p = Playlist::default();
    assert!(p.open(&[file.to_string_lossy().into_owned()]));
    assert_eq!(p.entries().len(), 2);
    assert_eq!(p.entries()[0].path, dir.path("one.mkv").to_string_lossy());
    assert_eq!(p.entries()[0].audio, vec![dir.path("audio1.aac").to_string_lossy().to_string(), dir.path("audio2.aac").to_string_lossy().to_string()]);
    let original = p.current_id();
    let duplicate = dir.path("duplicate.pls");
    fs::write(&duplicate, "[playlist]\nFile1=first.mkv\nFile1=second.mkv\n").unwrap();
    assert!(!p.open(&[duplicate.to_string_lossy().into_owned()]));
    assert_eq!(p.current_id(), original);
    assert_eq!(p.entries().len(), 2);
}

#[test]
fn relative_export_policy_preserves_unc_drive_relative_and_urls() {
    fn offsets(base: &str, paths: &[&str]) -> Vec<u64> {
        let mut text = Vec::new();
        let mut index = vec![0u64];
        for p in paths { text.extend_from_slice(p.as_bytes()); index.push(text.len() as u64); }
        let mut out = vec![0; paths.len()];
        assert_eq!(unsafe { redux_playlist_export_relative(base.as_ptr(), base.len(), text.as_ptr(), text.len(), index.as_ptr(), index.len(), out.as_mut_ptr(), out.len()) }, 1);
        out
    }
    assert_eq!(offsets(r"C:\media", &[r"C:\media\one.mkv", r"C:\media\audio.aac"]), vec![9, 9]);
    for other in [r"C:relative.mkv", r"\\server\share\one.mkv", "https://example.invalid/50%20off.mkv", "mailto:someone@example.invalid", r"C:\elsewhere\other.mkv"] {
        assert_eq!(offsets(r"C:\media", &[r"C:\media\one.mkv", other]), vec![0, 0]);
    }
    assert_eq!(offsets(r"C:\media", &[r"c:\media\one.mkv"]), vec![0]);
}

#[test]
fn mpcpl_writer_and_reader_roundtrip_relative_files_and_attachments() {
    let dir = Fixture::new();
    let primary = dir.path("50%20off.mkv").to_string_lossy().into_owned();
    let audio = dir.path("audio.aac").to_string_lossy().into_owned();
    let subtitle = dir.path("subtitle.srt").to_string_lossy().into_owned();
    let mut p = Playlist::default();
    assert!(p.open(&[primary.clone(), primary.clone()]));
    p.tabs[0].entries[0].audio.push(audio.clone());
    p.tabs[0].entries[0].subtitles.push(subtitle.clone());
    crate::with_player(|player| player.playlist = p);
    let mut count = 0usize;
    let mut directory: *const u16 = std::ptr::null();
    let handle = unsafe { mpc_playlist_export_open(&mut count, &mut directory) };
    assert!(!handle.is_null());
    assert_eq!(count, 2);
    let file = dir.path("out.mpcpl");
    let file_w = crate::wide(&file.to_string_lossy());
    assert_eq!(unsafe { mpc_playlist_export_save(handle, file_w.as_ptr(), 1, 65001, 0) }, 1);
    unsafe { mpc_playlist_export_close(handle) };
    let text = fs::read_to_string(&file).unwrap();
    assert_eq!(text.matches("filename,50%20off.mkv").count(), 2);
    assert!(text.contains("filename,audio.aac"));
    assert!(text.contains("subtitle,subtitle.srt"));
    let mut restored = Playlist::default();
    assert!(restored.open(&[file.to_string_lossy().into_owned()]));
    assert_eq!(restored.entries().len(), 2);
    assert_eq!(restored.entries()[0].path, primary);
    assert_eq!(restored.entries()[1].path, primary);
    assert_eq!(restored.entries()[0].audio, vec![audio]);
    assert_eq!(restored.entries()[0].subtitles, vec![subtitle]);
}

#[test]
fn mpcpl_writer_keeps_every_path_when_any_reference_is_remote() {
    let dir = Fixture::new();
    let local = dir.path("one.mkv").to_string_lossy().into_owned();
    let remote = "https://example.invalid/50%20off.mkv".to_owned();
    let mut p = Playlist::default();
    assert!(p.open(&[local.clone(), remote.clone()]));
    crate::with_player(|player| player.playlist = p);
    let mut count = 0usize;
    let mut directory: *const u16 = std::ptr::null();
    let handle = unsafe { mpc_playlist_export_open(&mut count, &mut directory) };
    assert!(!handle.is_null());
    let file = dir.path("remote.mpcpl");
    let file_w = crate::wide(&file.to_string_lossy());
    assert_eq!(unsafe { mpc_playlist_export_save(handle, file_w.as_ptr(), 1, 65001, 0) }, 1);
    unsafe { mpc_playlist_export_close(handle) };
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains(&local));
    assert!(text.contains(&remote));
    let mut restored = Playlist::default();
    assert!(restored.open(&[file.to_string_lossy().into_owned()]));
    assert_eq!(restored.entries()[0].path, local);
    assert_eq!(restored.entries()[1].path, remote);
}

#[test]
fn cue_reader_merges_nonadjacent_normalized_paths_and_rejects_bad_time() {
    let dir = Fixture::new();
    let cue = dir.path("nonadjacent.cue");
    let content = "TITLE \"Album\"\nFILE \"a.wav\" WAVE\n TRACK 01 AUDIO\n INDEX 01 00:00:00\nFILE \"b.wav\" WAVE\n TRACK 02 AUDIO\n INDEX 01 00:00:00\nFILE \".\\a.wav\" WAVE\n TRACK 03 AUDIO\n INDEX 01 00:02:00\n";
    fs::write(&cue, content).unwrap();
    let mut p = Playlist::default();
    assert!(p.open(&[cue.to_string_lossy().into_owned()]));
    assert_eq!(p.entries().len(), 2);
    assert_eq!(p.entries()[0].path, dir.path("a.wav").to_string_lossy());
    assert_eq!(p.entries()[1].path, dir.path("b.wav").to_string_lossy());
    assert_eq!(p.entries()[0].chapters.len(), 2);
    assert_eq!(p.entries()[0].chapters[0].end_ms, 2000);
    assert_eq!(p.entries()[0].chapters[1].end_ms, i64::MAX);
    let current = p.current_id();
    fs::write(&cue, content.replace("00:02:00", "00:00:00")).unwrap();
    assert!(!p.open(&[cue.to_string_lossy().into_owned()]));
    assert_eq!(p.current_id(), current);
    assert_eq!(p.entries()[0].chapters[0].end_ms, 2000);
}

#[test]
fn cue_group_production_matches_ordered_path_reference() {
    use std::collections::HashMap;
    let names = ["same.wav", "other.wav", "same.wav", "case.WAV"];
    let mut text = Vec::new();
    let mut offsets = vec![0u64];
    for name in names { text.extend_from_slice(name.as_bytes()); offsets.push(text.len() as u64); }
    let mut seed = 17u64;
    for _ in 0..1000 {
        let mut files = Vec::new();
        let mut times = Vec::new();
        let n = 1 + seed as usize % 35;
        for _ in 0..n {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            files.push(((seed >> 32) % names.len() as u64) as u32);
            times.push((seed >> 16) % 500);
        }
        let mut seen: HashMap<&str, (u32, usize)> = HashMap::new();
        let mut expected_groups = vec![0u32; n];
        let mut expected_ends = vec![i64::MAX as u64; n];
        let mut count = 0u32;
        let mut valid = true;
        for i in 0..n {
            let name = names[files[i] as usize];
            if let Some((id, prev)) = seen.get_mut(name) {
                expected_groups[i] = *id;
                if times[i] <= times[*prev] { valid = false; break; }
                expected_ends[*prev] = times[i];
                *prev = i;
            } else {
                expected_groups[i] = count;
                seen.insert(name, (count, i));
                count += 1;
            }
        }
        let mut groups = vec![0u32; n];
        let mut ends = vec![0u64; n];
        let ok = unsafe { redux_playlist_cue_groups(text.as_ptr(), text.len(), offsets.as_ptr(), offsets.len(), files.as_ptr(), files.len(), times.as_ptr(), times.len(), groups.as_mut_ptr(), groups.len(), ends.as_mut_ptr(), ends.len()) };
        assert_eq!(ok != 0, valid);
        if valid { assert_eq!(groups, expected_groups); assert_eq!(ends, expected_ends); }
    }
}

#[test]
fn folder_open_filters_nonmedia_sorts_naturally_and_retains_duplicates() {
    let dir = Fixture::new();
    for name in ["episode10.MKV", "episode2.mkv", "episode1.mkv", "字幕10.flac", "字幕2.flac", "ignore.txt", "cover.jpg", "nested.m3u", "disc.iso", "image.bin"] {
        fs::write(dir.path(name), b"fixture").unwrap();
    }
    fs::create_dir(dir.path("subdir")).unwrap();
    let source = dir.0.to_string_lossy().into_owned();
    let expected = ["episode1.mkv", "episode2.mkv", "episode10.MKV", "字幕2.flac", "字幕10.flac"];
    let mut pl = Playlist::default();
    assert!(pl.open(&[source.clone()]));
    assert_eq!(pl.entries().iter().map(|e| e.label.as_str()).collect::<Vec<_>>(), expected);
    assert!(pl.append(&[source.clone()]));
    assert_eq!(pl.entries().len(), 10);
    assert_eq!(pl.entries().iter().map(|e| e.label.as_str()).collect::<Vec<_>>(), expected.into_iter().chain(expected).collect::<Vec<_>>());
    assert_ne!(pl.entries()[0].id, pl.entries()[5].id);
    assert!(pl.open(&[source]));
    assert_eq!(pl.entries().iter().map(|e| e.label.as_str()).collect::<Vec<_>>(), expected);
}

#[test]
fn explorer_reverse_keeps_directories_ahead_of_media() {
    let dir = Fixture::new();
    fs::create_dir(dir.path("Folder2")).unwrap();
    fs::create_dir(dir.path("Folder10")).unwrap();
    for name in ["movie2.mkv", "movie10.mkv", "playlist.m3u", "notes.txt", "disc.iso"] {
        fs::write(dir.path(name), b"fixture").unwrap();
    }
    let mut pl = Playlist::default();
    assert!(pl.load_explorer(dir.0.clone()));
    let actual: Vec<_> = pl.entries().iter().filter(|e| e.label != "Parent folder").map(|e| e.label.as_str()).collect();
    assert_eq!(actual, ["Folder2", "Folder10", "disc.iso", "movie2.mkv", "movie10.mkv"]);
    pl.tabs[0].reverse = true;
    assert!(pl.load_explorer(dir.0.clone()));
    let actual: Vec<_> = pl.entries().iter().filter(|e| e.label != "Parent folder").map(|e| e.label.as_str()).collect();
    assert_eq!(actual, ["Folder10", "Folder2", "movie10.mkv", "movie2.mkv", "disc.iso"]);
}

#[test]
fn folder_natural_order_is_bounded_for_long_digit_sequences() {
    let mut names = vec!["file9999999999999999999999999999.mkv".to_owned(), "file10000000000000000000000000000.mkv".to_owned(), "file2.mkv".to_owned()];
    let input = names.clone();
    assert!(playlist_reorder(&mut names, input, vec![0; 3], vec![0; 3], 6, false, 0));
    assert_eq!(names, ["file2.mkv", "file9999999999999999999999999999.mkv", "file10000000000000000000000000000.mkv"]);
}
