use super::{Command, TrackKind, prefs::Track, subtitle_menu::Choices};

pub(super) fn choices(tracks: &[Track]) -> Choices {
    let mut audio: Vec<_> = tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Audio)
        .collect();
    // Only the native switcher identifies files. Embedded names are free-form
    // and may themselves contain slashes, drive letters or file extensions.
    audio.sort_by_key(|track| track.path.is_some());
    let mut menu = Choices::default();
    if audio.len() > 1
        && let Some(first) = audio.iter().position(|track| track.path.is_some())
    {
        menu.headings.push((first, "External audio"));
    }
    for track in audio {
        if track.selected {
            menu.selected = Some(menu.rows.len());
        }
        let folder = track
            .path
            .as_deref()
            .and_then(|path| path.parent())
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default();
        let name = if track.label.trim().is_empty() {
            format!("Track {}", track.id.saturating_add(1))
        } else {
            track.label.clone()
        };
        menu.rows.push((
            if track.selected { "check" } else { "volume" },
            name,
            folder,
            Command::Track(TrackKind::Audio, track.id, track.path.clone()),
        ));
    }
    menu
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn audio(id: i32, label: &str, path: Option<&str>) -> Track {
        Track {
            kind: TrackKind::Audio,
            id,
            label: label.into(),
            path: path.map(Into::into),
            selected: id == 7,
        }
    }

    #[test]
    fn same_filename_in_different_folders_keeps_native_ids_order_and_selection() {
        let tracks = [
            audio(7, "Film.fr.mka", Some(r"D:\Dubs\Film.fr.mka")),
            audio(2, "English / Commentary & FX", None),
            audio(3, "Film.fr.mka", Some(r"D:\Other\Film.fr.mka")),
            audio(9, r"C:\Not a file.wav", None),
        ];
        let menu = choices(&tracks);
        assert_eq!(menu.headings, [(2, "External audio")]);
        assert_eq!(menu.selected, Some(2));
        assert_eq!(menu.rows.len(), 4);
        for (row, index) in menu.rows.iter().zip([1, 3, 0, 2]) {
            let track = &tracks[index];
            assert_eq!(row.1, track.label);
            assert_eq!(row.0, if track.selected { "check" } else { "volume" });
            assert!(matches!(&row.3, Command::Track(TrackKind::Audio, id, path)
                if *id == track.id && *path == track.path));
        }
        assert!(menu.rows[0].2.is_empty() && menu.rows[1].2.is_empty());
        assert_eq!(menu.rows[2].2, r"D:\Dubs");
        assert_eq!(menu.rows[3].2, r"D:\Other");
    }

    #[test]
    fn a_single_audio_stream_has_no_separator_even_with_subtitles() {
        let tracks = [
            Track {
                kind: TrackKind::Subtitle,
                ..audio(7, "French", None)
            },
            audio(0, "voice.flac", Some("voice.flac")),
        ];
        let menu = choices(&tracks);
        assert!(menu.headings.is_empty());
        assert!(menu.selected.is_none());
        assert_eq!(menu.rows.len(), 1);
        assert!(menu.rows[0].2.is_empty());
        assert!(
            matches!(&menu.rows[0].3, Command::Track(TrackKind::Audio, 0, Some(path))
            if path == Path::new("voice.flac"))
        );
    }

    #[test]
    fn all_external_tracks_have_one_heading_and_unnamed_audio_remains_accessible() {
        let tracks = [
            audio(0, "A.wav", Some(r"D:\A.wav")),
            audio(1, "B.wav", Some(r"D:\B.wav")),
        ];
        let menu = choices(&tracks);
        assert_eq!(menu.headings, [(0, "External audio")]);
        assert_eq!(menu.rows[0].2, r"D:\");
        let embedded = choices(&[audio(0, " ", None), audio(1, "Español", None)]);
        assert!(embedded.headings.is_empty());
        assert_eq!(embedded.rows[0].1, "Track 1");
        assert_eq!(embedded.rows[1].1, "Español");
    }
}
