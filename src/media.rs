use std::path::{Path, PathBuf};

pub fn http(source: &str) -> bool {
    let lower = source.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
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

pub fn is_torrent(source: &str) -> bool {
    let path = source
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    path == "magnet:" || path.ends_with(".torrent")
}

pub fn subtitles_for(video: &Path) -> Vec<PathBuf> {
    let Some(parent) = video.parent() else {
        return vec![];
    };
    let mut files: Vec<_> = std::fs::read_dir(parent)
        .into_iter()
        .flatten()
        .flatten()
        .map(|d| d.path())
        .filter(|p| {
            let ext = p
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase();
            matches!(
                ext.as_str(),
                "ass"
                    | "ssa"
                    | "sub"
                    | "idx"
                    | "srt"
                    | "smi"
                    | "sami"
                    | "sup"
                    | "vtt"
                    | "usf"
                    | "ssf"
                    | "psb"
                    | "xss"
                    | "rt"
                    | "s2k"
                    | "mpl"
                    | "mks"
                    | "ttml"
            ) && p.is_file()
                && !(ext == "sub" && p.with_extension("idx").is_file())
        })
        .collect();
    files.sort_by_cached_key(|p| {
        let name = p
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        (
            !name.starts_with(
                &video
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase(),
            ),
            name,
        )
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
    fn offers_other_titles_but_prioritizes_siblings_and_groups_vobsub() {
        let dir = tempfile::tempdir().unwrap();
        for file in [
            "fox.en.SRT",
            "fox.ASS",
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
            ["fox.ASS", "fox.en.SRT", "also.vtt", "paired.idx"]
        );
    }
}
#[cfg(test)]
mod playback {
    use super::*;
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
