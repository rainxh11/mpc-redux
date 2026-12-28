use std::path::{Path, PathBuf};

/// MPC-BE's TEXTBAR_TITLE mode supplies both lines of the playback header.
/// The graph may only know the private URL of a selected stream.
pub fn playback_header(
    style: i32,
    selected: Option<&str>,
    bar: impl Fn(i32) -> String,
) -> (String, String) {
    const FILENAME: i32 = 1;
    const TITLE: i32 = 2;
    const FULL_PATH: i32 = 3;
    if style == 0 {
        return Default::default();
    }
    if style != TITLE {
        return (
            selected.map_or_else(|| bar(style), str::to_owned),
            String::new(),
        );
    }
    let graph_name = bar(FILENAME);
    let name = selected
        .and_then(|path| path.rsplit(['/', '\\']).next())
        .unwrap_or(&graph_name)
        .trim();
    let title = bar(TITLE);
    let title = title.trim();
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let redundant = [name, stem, graph_name.trim()]
        .iter()
        .any(|candidate| title.eq_ignore_ascii_case(candidate));
    let private = selected.is_some()
        && (title.contains("://") || title.starts_with("magnet:") || title == bar(FULL_PATH));
    let detail = if redundant || private { "" } else { title };
    (name.to_owned(), detail.to_owned())
}

pub fn http(source: &str) -> bool {
    source.split_once("://").is_some_and(|(scheme, _)| {
        scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
    })
}

pub fn direct_download(source: &str) -> bool {
    let path = source
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    http(source)
        && !is_torrent(source)
        && ![".m3u8", ".mpd", ".m3u", ".pls"]
            .iter()
            .any(|ext| path.ends_with(ext))
}

pub fn is_archive(source: &str) -> bool {
    if source.contains("://") || is_torrent(source) {
        return false;
    }
    let Some(ext) = Path::new(source).extension().and_then(|s| s.to_str()) else {
        return false;
    };
    ext.eq_ignore_ascii_case("zip")
        || ext.eq_ignore_ascii_case("rar")
        || (ext.len() == 3
            && ext.as_bytes()[0].eq_ignore_ascii_case(&b'r')
            && ext.as_bytes()[1..].iter().all(u8::is_ascii_digit))
}

pub fn is_torrent(source: &str) -> bool {
    if source
        .split('?')
        .next()
        .is_some_and(|s| s.eq_ignore_ascii_case("magnet:"))
    {
        return true;
    }
    // A '#' in a local file or folder name is literal, even before the extension.
    let path = if http(source) {
        source.split(['?', '#']).next().unwrap_or_default()
    } else {
        source
    };
    path.to_ascii_lowercase().ends_with(".torrent")
}

/// Keep MPC-BE's append shortcut for ordinary local files. A link, archive
/// or video with sidecar captions needs the player's dedicated open path.
pub fn append_paste(paths: &[PathBuf], has_media_or_playlist: bool) -> bool {
    has_media_or_playlist
        && !paths.is_empty()
        && paths.iter().all(|path| {
            let source = path.to_string_lossy();
            !http(&source) && !is_torrent(&source) && !is_archive(&source) && !is_subtitle(path)
        })
}

pub fn read_clipboard(cx: &gpui::App) -> Option<Vec<PathBuf>> {
    cx.read_from_clipboard().as_ref().and_then(clipboard_paths)
}

/// Explorer offers a file list. Copy as path produces one quoted path per line.
pub fn clipboard_paths(item: &gpui::ClipboardItem) -> Option<Vec<PathBuf>> {
    for entry in &item.entries {
        if let gpui::ClipboardEntry::ExternalPaths(files) = entry
            && !files.paths().is_empty()
        {
            return Some(files.paths().to_vec());
        }
    }
    let text = item.text()?;
    let lines = text
        .lines()
        .map(|s| s.trim().trim_matches('"'))
        .filter(|s| !s.is_empty());
    let paths: Vec<_> = lines.map(PathBuf::from).collect();
    (!paths.is_empty()
        && paths.iter().all(|p| {
            let s = p.to_string_lossy();
            http(&s) || is_torrent(&s) || p.is_file()
        }))
    .then_some(paths)
}

pub(crate) fn is_subtitle(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(mpc_stream::is_subtitle_extension)
}

/// Compare MPC-BE's provider paths with the directory and torrent listings.
/// Do not open files or resolve junctions on the GPUI thread (especially UNC).
pub(crate) fn subtitle_key(path: &Path) -> String {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    let key = absolute.to_string_lossy().replace('/', "\\").to_lowercase();
    if let Some(tail) = key.strip_prefix(r"\\?\unc\") {
        format!(r"\\{tail}")
    } else if let Some(tail) = key.strip_prefix(r"\\?\")
        && tail.as_bytes().get(1) == Some(&b':')
    {
        tail.to_owned()
    } else {
        key
    }
}

pub fn subtitle_path(path: &Path) -> PathBuf {
    if path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("sub"))
    {
        let index = path.with_extension("idx");
        if index.is_file() {
            return index;
        }
    }
    path.to_owned()
}

pub fn split_selection(paths: &[PathBuf]) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut sources = Vec::new();
    let mut subtitles = Vec::new();
    for path in paths {
        if is_subtitle(path)
            && !http(&path.to_string_lossy())
            && !is_torrent(&path.to_string_lossy())
            && !path.is_dir()
        {
            let path = subtitle_path(path);
            if !subtitles
                .iter()
                .any(|p: &PathBuf| p.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
            {
                subtitles.push(path);
            }
        } else {
            sources.push(path.clone());
        }
    }
    (sources, subtitles)
}

pub fn subtitles_for(video: &Path) -> Vec<PathBuf> {
    let Some(parent) = video.parent() else {
        return vec![];
    };
    let parent = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    let mut files: Vec<_> = std::fs::read_dir(parent)
        .into_iter()
        .flatten()
        .flatten()
        .map(|d| d.path())
        .filter(|p| is_subtitle(p) && p.is_file() && subtitle_path(p) == *p)
        .collect();
    let stem = video
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    files.sort_by_cached_key(|p| {
        let name = p
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        let sibling = name
            .strip_prefix(&stem)
            .is_some_and(|suffix| suffix.starts_with(['.', ' ', '-', '_', '[', '(']));
        (!sibling, name)
    });
    files
}

pub fn size_label(bytes: u64) -> String {
    let mut n = bytes as f64;
    for unit in ["B", "KiB", "MiB", "GiB", "TiB"] {
        if n < 1024. || unit == "TiB" {
            return format!("{n:.1} {unit}");
        }
        n /= 1024.;
    }
    unreachable!()
}

pub fn limit_label(kib: u32) -> String {
    match kib {
        0 => "Unlimited".into(),
        n if n.is_multiple_of(1024) => format!("{} MiB/s", n / 1024),
        n => format!("{n} KiB/s"),
    }
}

pub fn rate_label(bytes: u64) -> String {
    if bytes < 1024 { format!("{bytes} B/s") } else { format!("{}/s", size_label(bytes)) }
}

pub fn transfer_label(downloaded: u64, total: Option<u64>, bytes_per_second: u64) -> String {
    let total = total.map(size_label).unwrap_or_else(|| "unknown".into());
    format!(
        "{}/s   {} / {total}",
        size_label(bytes_per_second),
        size_label(downloaded)
    )
}

pub fn fractions(spans: &[mpc_stream::Span], size: u64) -> Vec<(f64, f64)> {
    if size == 0 {
        return vec![];
    }
    spans
        .iter()
        .filter_map(|s| {
            let end = s.end.min(size);
            (s.start < end).then_some((s.start as f64 / size as f64, end as f64 / size as f64))
        })
        .collect()
}

#[cfg(test)]
mod subtitles {
    use super::*;
    #[test]
    fn subtitle_origins_match_windows_paths_without_combining_sibling_folders() {
        let key = |p: &str| subtitle_key(Path::new(p));
        assert_eq!(key("Subs/Épisode.en.SRT"), key("./subs/épisode.en.srt"));
        assert_ne!(key("one/movie.srt"), key("two/movie.srt"));
        assert_ne!(key("one/movie.srt"), key("one/movie.ass"));
        #[cfg(windows)]
        {
            assert_eq!(
                key(r"\\?\D:\Subtitles\movie.srt"),
                key("d:/subtitles/Movie.SRT")
            );
            assert_eq!(
                key(r"\\?\UNC\server\share\file.srt"),
                key(r"\\server\share\FILE.SRT")
            );
        }
    }

    #[test]
    fn ordinary_paste_preserves_the_current_queue_and_file_order() {
        use gpui::{ClipboardEntry, ClipboardItem, ExternalPaths};
        let paths = ["episode 2.mkv", "episode 1.mp4"].map(PathBuf::from);
        for count in 1..=2 {
            let mut item = ClipboardItem::new_string("ignored".into());
            item.entries
                .push(ClipboardEntry::ExternalPaths(ExternalPaths(
                    paths[..count].to_vec().into(),
                )));
            let pasted = clipboard_paths(&item).unwrap();
            assert_eq!(pasted, paths[..count]);
            assert!(append_paste(&pasted, true));
            assert!(!append_paste(&pasted, false));
        }
        for source in [
            "https://host/movie.mp4",
            "magnet:?xt=urn:btih:123",
            "video.torrent",
            "video.rar",
            "video.zip",
            "track.srt",
        ] {
            assert!(!append_paste(&[source.into()], true), "{source}");
        }
        assert!(!append_paste(
            &["video.mkv".into(), "video.ass".into()],
            true
        ));
        assert!(!append_paste(&[], true));
    }

    #[test]
    fn paste_keeps_links_and_prefers_explorer_files() {
        use gpui::{ClipboardEntry, ClipboardItem, ExternalPaths};
        let link = "https://host/video.TORRENT?signature=123#part";
        let mut item = ClipboardItem::new_string(format!(" \"{link}\" \r\n"));
        assert_eq!(clipboard_paths(&item).unwrap()[0].to_str(), Some(link));
        let files = vec![
            PathBuf::from("Season A/Part 2.torrent"),
            PathBuf::from("movie.srt"),
        ];
        item.entries
            .push(ClipboardEntry::ExternalPaths(ExternalPaths(
                files.clone().into(),
            )));
        assert_eq!(clipboard_paths(&item), Some(files));
        assert_eq!(
            clipboard_paths(&ClipboardItem::new_string("random text".into())),
            None
        );
        let magnet = "magnet:?xt=urn:btih:123&dn=Movie%20A";
        assert_eq!(
            clipboard_paths(&ClipboardItem::new_string(magnet.into())).unwrap()[0].to_str(),
            Some(magnet)
        );
    }

    #[test]
    fn copied_movie_with_multiple_captions_keeps_one_vobsub_pair() {
        let dir = tempfile::tempdir().unwrap();
        let files = [
            "movie.idx",
            "movie.sub",
            "movie.mkv",
            "another track.sub",
            "日本語.srt",
            "timed.LRC",
        ]
        .map(|name| {
            let path = dir.path().join(name);
            std::fs::write(&path, []).unwrap();
            path
        });
        let text = files
            .iter()
            .map(|p| format!("\"{}\"", p.display()))
            .collect::<Vec<_>>()
            .join("\r\n");
        let paths = clipboard_paths(&gpui::ClipboardItem::new_string(text)).unwrap();
        let (videos, tracks) = split_selection(&paths);
        assert_eq!(videos, files[2..3]);
        assert_eq!(
            tracks,
            [&files[0], &files[3], &files[4], &files[5]].map(Clone::clone)
        );
        let link = PathBuf::from("http://example.com/stream.srt");
        assert_eq!(split_selection(std::slice::from_ref(&link)).0, [link]);
    }

    #[test]
    fn adjacent_episode_numbers_are_not_a_match() {
        let dir = tempfile::tempdir().unwrap();
        for file in ["episode 10.srt", "episode 1.fr.srt", "aaa.srt"] {
            std::fs::write(dir.path().join(file), []).unwrap();
        }
        let files = subtitles_for(&dir.path().join("Episode 1.mkv"));
        assert!(files[0].ends_with("episode 1.fr.srt"));
        assert!(files[1].ends_with("aaa.srt"));
    }

    #[test]
    fn offers_other_titles_but_prioritizes_siblings_and_groups_vobsub() {
        let dir = tempfile::tempdir().unwrap();
        for file in [
            "fox.en.SRT",
            "fox.ASS",
            "fox.lrc",
            "also.vtt",
            "paired.idx",
            "paired.sub",
            "abc.mkv",
            "readme.txt",
        ] {
            std::fs::write(dir.path().join(file), []).unwrap();
        }
        let found = subtitles_for(&dir.path().join("fox.mkv"));
        assert_eq!(
            found
                .iter()
                .map(|p| p.file_name().unwrap().to_str().unwrap())
                .collect::<Vec<_>>(),
            ["fox.ASS", "fox.en.SRT", "fox.lrc", "also.vtt", "paired.idx"]
        );
    }
}
#[cfg(test)]
mod playback {
    use super::*;
    #[test]
    fn playback_header_uses_the_current_episode_and_optional_metadata() {
        let filename = "Episode S02E02.mkv";
        let header = |style, title: &str| {
            playback_header(style, None, |mode| match mode {
                1 => filename.to_owned(),
                2 => title.to_owned(),
                3 => format!(r"C:\shows\{filename}"),
                _ => unreachable!(),
            })
        };
        assert_eq!(
            header(2, "  Season two  "),
            (filename.to_owned(), "Season two".to_owned())
        );
        for title in ["", "\r\n", "Episode S02E02", "episode s02e02.MKV"] {
            assert_eq!(header(2, title), (filename.to_owned(), String::new()));
        }
        assert_eq!(header(0, "Season two"), Default::default());
        assert_eq!(
            header(1, "Season two"),
            (filename.to_owned(), String::new())
        );
        assert_eq!(
            header(3, "Season two"),
            (format!(r"C:\shows\{filename}"), String::new())
        );
    }

    #[test]
    fn stream_header_never_substitutes_a_private_graph_name_for_metadata() {
        let url = "http://127.0.0.1:9999/token";
        for path in ["season/第2話.mkv", r"season\第2話.mkv", "第2話.mkv"] {
            for (title, expected) in [
                ("Series", "Series"),
                ("token", ""),
                (url, ""),
                ("第2話.mkv", ""),
            ] {
                let lines = playback_header(2, Some(path), |mode| match mode {
                    1 => "token".into(),
                    2 => title.to_owned(),
                    3 => url.to_owned(),
                    _ => unreachable!(),
                });
                assert_eq!(lines, ("第2話.mkv".to_owned(), expected.to_owned()));
            }
        }
    }

    #[test]
    fn only_local_archive_members_route_to_the_ram_buffer() {
        for s in ["movie.ZIp", "clip.rar", "clip.R10", "clip.part12.rar"] {
            assert!(is_archive(s));
        }
        for s in [
            "https://a/clip.rar",
            "magnet:?dn=movie.rar",
            "clip.rar.mkv",
            "clip.r9",
            "clip.rst",
        ] {
            assert!(!is_archive(s));
        }
    }

    #[test]
    fn transfer_readout_displays_verified_bytes() {
        assert_eq!(
            transfer_label(4096, Some(1048576), 2048),
            "2.0 KiB/s   4.0 KiB / 1.0 MiB"
        );
        assert_eq!(transfer_label(0, None, 0), "0.0 B/s   0.0 B / unknown");
    }
    #[test]
    fn only_torrent_sources_route_to_rqbit() {
        assert!(direct_download("HTTP://media.local/video.mp4?auth=7"));
        assert!(!direct_download("https://media.local/stream.m3u8?q=1"));
        assert!(!direct_download("https://media.local/film.torrent"));
        assert!(is_torrent("MAGNET:?xt=urn:btih:aa"));
        assert!(is_torrent("https://localhost/file.TORRENT?t=7"));
        assert!(is_torrent("http://localhost/file.torrent#part"));
        assert!(is_torrent(r"C:\試験 #1.TORRENT"));
        assert!(is_torrent(r"\\server\share #2\movie.torrent"));
        assert!(!is_torrent(r"C:\movie.torrent#1.mkv"));
        assert!(!is_torrent("https://localhost/movie.mp4#file.torrent"));
        assert!(!is_torrent(
            "https://localhost/movie.mp4?file=other.torrent"
        ));
    }
    #[test]
    fn availability_clips_to_selected_file_and_keeps_holes() {
        use mpc_stream::Span;
        let spans = [
            Span { start: 0, end: 10 },
            Span {
                start: 50,
                end: 130,
            },
        ];
        assert_eq!(fractions(&spans, 100), [(0., 0.1), (0.5, 1.)]);
        assert!(fractions(&spans, 0).is_empty());
        assert_eq!(size_label(1536), "1.5 KiB");
    }
}
