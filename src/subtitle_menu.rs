use super::{Command, Entry, EntryKind, MenuRow, PathBuf, TrackKind, media, prefs::Track};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Choices {
    pub rows: Vec<MenuRow>,
    pub headings: Vec<(usize, &'static str)>,
    pub selected: Option<usize>,
}

impl Choices {
    fn track(&mut self, track: &Track, icon: &'static str, source: &str) {
        let label = if track.id == -1 {
            "Off"
        } else {
            track
                .label
                .strip_prefix("External  ·  ")
                .or_else(|| track.label.strip_prefix("Embedded  ·  "))
                .unwrap_or(&track.label)
        };
        let name = if label.trim().is_empty() {
            format!("Track {}", track.id.saturating_add(1))
        } else {
            label.to_owned()
        };
        if track.selected {
            self.selected = Some(self.rows.len());
        }
        let context = if name == source {
            String::new()
        } else {
            source.to_owned()
        };
        self.rows.push((
            if track.selected { "check" } else { icon },
            name,
            context,
            Command::Track(TrackKind::Subtitle, track.id, track.path.clone()),
        ));
    }
}

pub(super) fn choices(
    tracks: &[Track],
    entries: &[Entry],
    cached: &HashMap<usize, PathBuf>,
    local: &[PathBuf],
    archive: bool,
) -> Choices {
    // Keep the picker order independent of the order in which MPC opened streams.
    // Only downloaded torrent entries have a native path to match.
    let mut files = Vec::new();
    let mut by_path = HashMap::new();
    if !archive {
        for entry in entries.iter().filter(|e| e.kind == EntryKind::Subtitle) {
            if let Some(path) = cached.get(&entry.id) {
                by_path.insert(media::subtitle_key(path), files.len());
            }
            files.push((
                "download",
                entry.name.clone(),
                media::size_label(entry.bytes),
                Command::TorrentSub(entry.id),
            ));
        }
    }
    let torrent_count = files.len();
    for path in local {
        // A cached file discovered beside a saved video still belongs to its torrent.
        let std::collections::hash_map::Entry::Vacant(slot) =
            by_path.entry(media::subtitle_key(path))
        else {
            continue;
        };
        slot.insert(files.len());
        files.push((
            "folder",
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            String::new(),
            Command::Sidecar(path.clone()),
        ));
    }

    let mut menu = Choices::default();
    let mut embedded = Vec::new();
    let mut external = Vec::new();
    let mut loaded: HashMap<usize, Vec<&Track>> = HashMap::new();
    for track in tracks.iter().filter(|t| t.kind == TrackKind::Subtitle) {
        if track.id == -1 {
            menu.track(track, "off", "");
        } else if let Some(path) = &track.path
            && let Some(&index) = by_path.get(&media::subtitle_key(path))
        {
            loaded.entry(index).or_default().push(track);
        } else if track.path.is_some() || track.label.starts_with("External  ·  ") {
            external.push(track);
        } else {
            embedded.push(track);
        }
    }
    for (heading, group) in [("Embedded", embedded), ("External tracks", external)] {
        if !group.is_empty() {
            menu.headings.push((menu.rows.len(), heading));
            for track in group {
                menu.track(track, "subtitles", "");
            }
        }
    }
    for (index, file) in files.into_iter().enumerate() {
        if index == torrent_count {
            menu.headings.push((
                menu.rows.len(),
                if archive {
                    "Beside the archive"
                } else {
                    "In the video folder"
                },
            ));
        } else if index == 0 {
            menu.headings.push((menu.rows.len(), "From this torrent"));
        }
        if let Some(streams) = loaded.get(&index) {
            for track in streams {
                menu.track(track, "subtitles", &file.1);
            }
        } else {
            menu.rows.push(file);
        }
    }
    menu
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: i32, name: &str, path: Option<&str>) -> Track {
        Track {
            kind: TrackKind::Subtitle,
            id,
            label: name.into(),
            selected: id == 41,
            path: path.map(PathBuf::from),
        }
    }

    fn entry(id: usize, name: &str) -> Entry {
        Entry {
            id,
            name: name.into(),
            kind: EntryKind::Subtitle,
            bytes: 128,
        }
    }

    #[test]
    fn loaded_streams_replace_one_file_in_place_and_keep_native_order_and_selection() {
        let tracks = [
            track(
                73,
                "External  ·  Track 74 · English",
                Some("movies/Film.mks"),
            ),
            track(2, "External  ·  Custom", Some("elsewhere/Film.mks")),
            track(
                41,
                "External  ·  Track 42 · English",
                Some("MOVIES/film.MKS"),
            ),
            track(9, "Embedded  ·  Français", None),
            track(-1, "Off", None),
        ];
        let local = ["movies/first.srt", "movies/Film.mks", "movies/last.ass"].map(PathBuf::from);
        let menu = choices(&tracks, &[], &HashMap::new(), &local, false);
        assert_eq!(
            menu.headings,
            [
                (1, "Embedded"),
                (2, "External tracks"),
                (3, "In the video folder")
            ]
        );
        assert_eq!(menu.selected, Some(5));
        assert_eq!(menu.rows[5].0, "check");
        assert_eq!(menu.rows[4].1, "Track 74 · English");
        assert_eq!(menu.rows[5].1, "Track 42 · English");
        assert_eq!(menu.rows[4].2, "Film.mks");
        assert_eq!(menu.rows[5].2, "Film.mks");
        let native = |id| {
            let track = tracks.iter().find(|t| t.id == id).unwrap();
            Command::Track(TrackKind::Subtitle, id, track.path.clone())
        };
        assert!(
            menu.rows.iter().map(|row| &row.3).eq([
                native(-1),
                native(9),
                native(2),
                Command::Sidecar(local[0].clone()),
                native(73),
                native(41),
                Command::Sidecar(local[2].clone()),
            ]
            .iter())
        );
    }

    #[test]
    fn cached_paths_select_the_original_torrent_folder_without_matching_titles() {
        let entries = [entry(7, "one/movie.en.srt"), entry(9, "two/movie.en.srt")];
        let cached = HashMap::from([(9, PathBuf::from("private-cache/subtitle.srt"))]);
        let tracks = [
            track(
                4,
                "External  ·  English",
                Some("private-cache/subtitle.srt"),
            ),
            track(6, "External  ·  one/movie.en.srt", None),
        ];
        let local = [
            PathBuf::from("movie.en.srt"),
            PathBuf::from("private-cache/subtitle.srt"),
        ];
        let menu = choices(&tracks, &entries, &cached, &local, false);
        assert_eq!(
            menu.headings,
            [
                (0, "External tracks"),
                (1, "From this torrent"),
                (3, "In the video folder")
            ]
        );
        assert_eq!(menu.rows.len(), 4);
        assert!(matches!(
            menu.rows[0].3,
            Command::Track(TrackKind::Subtitle, 6, None)
        ));
        assert!(matches!(menu.rows[1].3, Command::TorrentSub(7)));
        assert_eq!(menu.rows[1].1, "one/movie.en.srt");
        assert!(matches!(
            menu.rows[2].3,
            Command::Track(TrackKind::Subtitle, 4, Some(_))
        ));
        assert_eq!(menu.rows[2].1, "English");
        assert_eq!(menu.rows[2].2, "two/movie.en.srt");
        assert!(matches!(menu.rows[3].3, Command::Sidecar(_)));
        let unloaded = choices(&[], &entries, &cached, &[], false);
        assert!(matches!(unloaded.rows[1].3, Command::TorrentSub(9)));
    }

    #[test]
    fn archive_ignores_torrent_entries_and_unmatched_streams_remain_selectable() {
        let entries = [entry(1, "other.srt")];
        let cached = HashMap::from([(1, PathBuf::from("cache/subtitle.srt"))]);
        let tracks = [
            track(8, "External  ·  Other", Some("cache/subtitle.srt")),
            track(7, "External  ·  Film.idx", Some("Film.idx")),
            track(2, "External  ·  Commentary", Some("Film.idx")),
        ];
        let menu = choices(
            &tracks,
            &entries,
            &cached,
            &[PathBuf::from("Film.idx")],
            true,
        );
        assert_eq!(
            menu.headings,
            [(0, "External tracks"), (1, "Beside the archive")]
        );
        assert_eq!(menu.rows.len(), 3);
        assert_eq!(menu.rows[1].1, "Film.idx");
        assert!(menu.rows[1].2.is_empty());
        assert_eq!(menu.rows[2].2, "Film.idx");
        assert!(
            menu.rows
                .iter()
                .all(|row| matches!(row.3, Command::Track(TrackKind::Subtitle, ..)))
        );
    }
}
