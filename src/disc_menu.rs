use super::{Command, MenuRow, Panel, open_media::DiscSources, prefs, shortcut_hint};

pub(super) fn rows(sources: &DiscSources, back: Panel, keys: &[prefs::Shortcut]) -> Vec<MenuRow> {
    let mut rows = vec![
        (
            "chevron-left",
            "Player".into(),
            String::new(),
            Command::Show(back),
        ),
        (
            "folder",
            "Open DVD or Blu-ray folder…".into(),
            shortcut_hint(keys, "801"),
            Command::DiscFolder,
        ),
    ];
    if sources.images {
        rows.push((
            "disc",
            "Open disc image…".into(),
            shortcut_hint(keys, "1090"),
            Command::DiscImage,
        ));
    }
    if sources.optical {
        // Keep refresh at the same index when the scan replaces the drive list.
        rows.push((
            "reset",
            "Refresh drives".into(),
            String::new(),
            Command::RefreshDiscs,
        ));
        if !sources.scanning {
            rows.extend(sources.drives.iter().map(|(letter, label)| {
                (
                    "disc",
                    label.clone(),
                    String::new(),
                    Command::Optical(*letter),
                )
            }));
        }
    }
    rows
}

pub(super) fn status(sources: &DiscSources) -> Option<&'static str> {
    if !sources.optical {
        None
    } else if sources.scanning {
        Some("Scanning for optical drives…")
    } else if sources.drives.is_empty() {
        Some("No playable discs found.")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disc_actions_follow_origin_capabilities_and_custom_shortcuts() {
        let keys = [("801", "ctrl-d"), ("1090", "alt-shift-i")].map(|(id, key)| prefs::Shortcut {
            id: id.into(),
            key: key.into(),
            label: String::new(),
            default: String::new(),
        });
        let mut sources = DiscSources {
            images: false,
            optical: false,
            scanning: false,
            drives: vec![(u16::from(b'D'), "D:".into())],
        };
        for back in [Panel::More, Panel::Short] {
            for images in [false, true] {
                sources.images = images;
                let menu = rows(&sources, back, &keys);
                assert!(matches!(menu[0].3, Command::Show(panel) if panel == back));
                assert!(matches!(menu[1].3, Command::DiscFolder));
                assert_eq!(menu[1].2, "Ctrl+D");
                assert_eq!(menu.len(), if images { 3 } else { 2 });
                assert_eq!(status(&sources), None);
                if images {
                    assert!(matches!(menu[2].3, Command::DiscImage));
                    assert_eq!(menu[2].2, "Alt+Shift+I");
                }
            }
        }
    }

    #[test]
    fn refresh_keeps_its_position_and_drives_keep_their_letters() {
        let mut sources = DiscSources {
            images: true,
            optical: true,
            scanning: true,
            drives: Vec::new(),
        };
        let scanning = rows(&sources, Panel::Short, &[]);
        assert_eq!(status(&sources), Some("Scanning for optical drives…"));
        assert!(matches!(scanning[3].3, Command::RefreshDiscs));
        sources.scanning = false;
        assert_eq!(status(&sources), Some("No playable discs found."));
        sources.drives = vec![
            (u16::from(b'F'), "F: Concert".into()),
            (u16::from(b'J'), "J: Film".into()),
        ];
        let ready = rows(&sources, Panel::Short, &[]);
        assert_eq!(status(&sources), None);
        assert!(matches!(ready[3].3, Command::RefreshDiscs));
        assert_eq!(ready[4].1, "F: Concert");
        assert!(matches!(ready[4].3, Command::Optical(letter) if letter == u16::from(b'F')));
        assert!(matches!(ready[5].3, Command::Optical(letter) if letter == u16::from(b'J')));
        sources.scanning = true;
        assert_eq!(rows(&sources, Panel::Short, &[]).len(), scanning.len());
    }
}
