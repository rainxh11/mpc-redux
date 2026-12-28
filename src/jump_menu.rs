use super::{Command, JumpKind, JumpTarget, MenuRow, Panel, Role, SharedString};

pub(super) fn status(targets: &[JumpTarget]) -> Option<&'static str> {
    targets
        .is_empty()
        .then_some("No jump targets available for this media.")
}

pub(super) fn heading(targets: &[JumpTarget], index: usize) -> Option<SharedString> {
    let kind = targets.get(index)?.kind;
    if index > 0 && targets[index - 1].kind == kind {
        return None;
    }
    Some(
        match kind {
            JumpKind::BluRay => "Blu-ray playlists",
            JumpKind::Online => "Online video formats",
            JumpKind::Chapter => "Chapters",
            JumpKind::DvdTitle => "DVD titles",
            JumpKind::DvdChapter => "DVD chapters",
            JumpKind::Channel => "TV channels",
        }
        .into(),
    )
}

pub(super) fn choice(targets: &[JumpTarget], index: usize) -> Option<(Role, bool)> {
    Some((Role::RadioButton, targets.get(index)?.selected))
}

pub(super) fn enabled(targets: &[JumpTarget], index: usize) -> bool {
    targets.get(index).is_some_and(|target| target.enabled)
}

pub(super) fn rows(targets: &[JumpTarget], back: Panel) -> Vec<MenuRow> {
    let mut rows = Vec::with_capacity(targets.len() + 1);
    rows.push((
        "chevron-left",
        "Player".into(),
        String::new(),
        Command::Show(back),
    ));
    // The native list is already grouped in navigation order. Keep its indices
    // intact, including any DVD choices blocked by user operation restrictions.
    for group in targets.chunk_by(|a, b| a.kind == b.kind) {
        let (image, fallback) = match group[0].kind {
            JumpKind::BluRay => ("disc", "Playlist"),
            JumpKind::Online => ("video", "Format"),
            JumpKind::Chapter | JumpKind::DvdChapter => ("chapters", "Chapter"),
            JumpKind::DvdTitle => ("disc", "Title"),
            JumpKind::Channel => ("network", "Channel"),
        };
        let longest = group
            .iter()
            .filter_map(|target| target.ms)
            .max()
            .unwrap_or(0);
        let start = rows.len() - 1;
        for (offset, target) in group.iter().enumerate() {
            let label = if target.name.trim().is_empty() {
                // ChapGet may fail for an earlier chapter, leaving a gap in native IDs.
                let number = if target.kind == JumpKind::Chapter {
                    target
                        .id
                        .checked_sub(group[0].id)
                        .map(|delta| u64::from(delta) + 1)
                } else {
                    None
                };
                format!("{fallback} {}", number.unwrap_or(offset as u64 + 1))
            } else {
                target.name.trim().replace(['\t', '\r', '\n'], " ")
            };
            let mut info = target
                .ms
                .map(|ms| mpc_typography::clock(ms, longest))
                .unwrap_or_default();
            if !target.enabled {
                if !info.is_empty() {
                    info.push_str(" · ");
                }
                info.push_str("Unavailable");
            }
            rows.push((
                if target.selected { "check" } else { image },
                label,
                info,
                Command::JumpTarget(start + offset),
            ));
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(kind: JumpKind, id: u32, name: &str, ms: Option<u64>) -> JumpTarget {
        JumpTarget {
            kind,
            id,
            name: name.into(),
            ms,
            selected: false,
            enabled: true,
        }
    }

    #[test]
    fn empty_menu_keeps_the_origin_and_has_no_selectable_target() {
        for back in [Panel::More, Panel::Short] {
            let menu = rows(&[], back);
            assert_eq!(menu.len(), 1);
            assert!(matches!(menu[0].3, Command::Show(panel) if panel == back));
        }
        assert_eq!(
            status(&[]),
            Some("No jump targets available for this media.")
        );
        assert!(heading(&[], 0).is_none() && choice(&[], 0).is_none());
        assert!(!enabled(&[], 0));
    }

    #[test]
    fn blu_ray_durations_and_chapter_start_times_are_grouped_separately() {
        let mut targets = [
            target(JumpKind::BluRay, 0, "00001.mpls", Some(90_000)),
            target(JumpKind::BluRay, 1, "", Some(3_601_999)),
            target(JumpKind::Chapter, 2, "A & B\tIntro", Some(0)),
            target(JumpKind::Chapter, 4, "  ", Some(62_999)),
        ];
        targets[1].selected = true;
        targets[2].selected = true;
        let menu = rows(&targets, Panel::More);
        assert!(status(&targets).is_none());
        assert_eq!(heading(&targets, 0).as_deref(), Some("Blu-ray playlists"));
        assert!(heading(&targets, 1).is_none());
        assert_eq!(heading(&targets, 2).as_deref(), Some("Chapters"));
        assert_eq!(menu[1].2, "00:01:30");
        assert_eq!(menu[2].1, "Playlist 2");
        assert_eq!(menu[2].2, "01:00:01");
        assert_eq!(menu[3].1, "A & B Intro");
        assert_eq!(menu[3].2, "00:00");
        assert_eq!(menu[4].1, "Chapter 3");
        assert_eq!(menu[4].2, "01:02");
        for (i, row) in menu[1..].iter().enumerate() {
            assert!(matches!(row.3, Command::JumpTarget(index) if index == i));
            assert_eq!(
                choice(&targets, i),
                Some((Role::RadioButton, targets[i].selected))
            );
            assert_eq!(row.0 == "check", targets[i].selected);
        }
    }

    #[test]
    fn restricted_dvd_choices_retain_selection_and_do_not_shift_navigation() {
        let mut targets = [
            target(JumpKind::DvdTitle, 0, "", None),
            target(JumpKind::DvdTitle, 1, "", None),
            target(JumpKind::DvdChapter, 2, "", None),
        ];
        targets[0].enabled = false;
        targets[0].selected = true;
        targets[1].enabled = false;
        let menu = rows(&targets, Panel::Short);
        assert_eq!(heading(&targets, 0).as_deref(), Some("DVD titles"));
        assert_eq!(heading(&targets, 2).as_deref(), Some("DVD chapters"));
        assert_eq!(menu[1].1, "Title 1");
        assert_eq!(menu[1].2, "Unavailable");
        assert_eq!(choice(&targets, 0), Some((Role::RadioButton, true)));
        assert!(!enabled(&targets, 0) && enabled(&targets, 2));
        assert_eq!(menu[3].1, "Chapter 1");
        assert!(matches!(menu[3].3, Command::JumpTarget(2)));
    }

    #[test]
    fn online_formats_and_sparse_channel_ids_use_the_snapshot_index() {
        let formats = [target(JumpKind::Online, 0, "1080p · AVC", None)];
        assert_eq!(
            heading(&formats, 0).as_deref(),
            Some("Online video formats")
        );
        let menu = rows(&formats, Panel::Short);
        assert_eq!(menu[1].1, "1080p · AVC");
        assert!(menu[1].2.is_empty());
        let channels = [
            target(JumpKind::Channel, 8, "", None),
            target(JumpKind::Channel, 65, "News", None),
        ];
        assert_eq!(heading(&channels, 0).as_deref(), Some("TV channels"));
        let menu = rows(&channels, Panel::Short);
        assert_eq!(menu[1].1, "Channel 1");
        assert_eq!(menu[2].1, "News");
        assert!(matches!(menu[2].3, Command::JumpTarget(1)));
        assert!(!enabled(&channels, 2));
    }
}
