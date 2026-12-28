//! Compact library menus share the management window's snapshot checks.
use super::{
    Command, Panel,
    panels::{MenuRow, shortcut_hint},
    prefs,
    sessions::{Action, Snapshot, Tab},
};

impl Panel {
    pub(super) fn quick_menu(self) -> bool {
        matches!(self, Self::Recent | Self::Favorites | Self::ClearHistory)
    }
}

pub(super) fn native_command(id: i32) -> Option<Command> {
    Some(match id {
        1006 => Command::Show(Panel::Recent),
        1018 => Command::Library(Tab::History),
        936 => Command::Show(Panel::Favorites),
        937 => Command::Library(Tab::Files),
        938 => Command::Library(Tab::Add),
        _ => return None,
    })
}

pub(super) fn rows(
    panel: Panel,
    snapshot: &Snapshot,
    local: bool,
    keys: &[prefs::Shortcut],
) -> Vec<MenuRow> {
    let mut rows = Vec::new();
    let hint = |id| shortcut_hint(keys, id);
    match panel {
        Panel::Recent => {
            rows.push((
                "history",
                "History".into(),
                hint("1018"),
                Command::Library(Tab::History),
            ));
            if !snapshot.history.is_empty() {
                rows.push((
                    "trash",
                    "Clear history".into(),
                    String::new(),
                    Command::Show(Panel::ClearHistory),
                ));
            }
            rows.extend(snapshot.history.iter().enumerate().map(|(index, item)| {
                (
                    "play",
                    item.title.clone(),
                    String::new(),
                    Command::PlaySession(Tab::History, index),
                )
            }));
        }
        Panel::Favorites => {
            if local && !snapshot.suggest.is_empty() {
                rows.push((
                    "favorite",
                    "Add favorite".into(),
                    hint("938"),
                    Command::Library(Tab::Add),
                ));
            }
            rows.push((
                "settings",
                "Organize favorites".into(),
                hint("937"),
                Command::Library(Tab::Files),
            ));
            for (tab, icon, items) in [
                (Tab::Files, "play", &snapshot.files),
                (Tab::Dvds, "disc", &snapshot.dvds),
            ] {
                rows.extend(items.iter().enumerate().map(|(index, item)| {
                    (
                        icon,
                        item.title.clone(),
                        item.position.clone(),
                        Command::PlaySession(tab, index),
                    )
                }));
            }
        }
        Panel::ClearHistory => {
            rows.push((
                "chevron-left",
                "Cancel".into(),
                String::new(),
                Command::Show(Panel::Recent),
            ));
            if !snapshot.history.is_empty() {
                rows.push((
                    "trash",
                    "Clear history".into(),
                    String::new(),
                    Command::ConfirmClearHistory,
                ));
            }
        }
        _ => {}
    }
    rows
}

pub(super) fn status(panel: Panel, snapshot: &Snapshot) -> Option<&'static str> {
    match panel {
        Panel::Recent if snapshot.history.is_empty() => Some("No playback history yet."),
        Panel::Favorites if snapshot.files.is_empty() && snapshot.dvds.is_empty() => {
            Some("No favorites yet.")
        }
        _ => None,
    }
}

pub(super) fn action(panel: Panel, snapshot: &Snapshot, command: &Command) -> Option<Action> {
    match (panel, command) {
        (Panel::ClearHistory, Command::ConfirmClearHistory) if !snapshot.history.is_empty() => {
            Some(Action::ClearHistory)
        }
        (_, Command::PlaySession(tab, index)) => {
            let items = match (panel, tab) {
                (Panel::Recent, Tab::History) => &snapshot.history,
                (Panel::Favorites, Tab::Files) => &snapshot.files,
                (Panel::Favorites, Tab::Dvds) => &snapshot.dvds,
                _ => return None,
            };
            items.get(*index).map(|_| Action::Play(*tab, *index))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::sessions::Item;
    use super::*;

    fn item(label: &str) -> Item {
        Item {
            title: label.into(),
            path: r"D:\private\file.mkv".into(),
            position: "00:31:02".into(),
        }
    }

    #[test]
    fn popup_commands_are_distinct_from_library_management() {
        for (id, command) in [
            (1006, Command::Show(Panel::Recent)),
            (1018, Command::Library(Tab::History)),
            (936, Command::Show(Panel::Favorites)),
            (937, Command::Library(Tab::Files)),
            (938, Command::Library(Tab::Add)),
        ] {
            assert!(native_command(id) == Some(command));
        }
        assert!(native_command(975).is_none());
    }

    #[test]
    fn history_requires_confirmation_and_keeps_native_indices_for_identical_titles() {
        let mut snapshot = Snapshot::default();
        assert_eq!(rows(Panel::Recent, &snapshot, true, &[]).len(), 1);
        assert!(status(Panel::Recent, &snapshot).is_some());
        assert!(
            action(
                Panel::ClearHistory,
                &snapshot,
                &Command::ConfirmClearHistory
            )
            .is_none()
        );
        snapshot.history = vec![item("Movie"), item("Movie")];
        let recent = rows(Panel::Recent, &snapshot, true, &[]);
        assert!(recent[0].3 == Command::Library(Tab::History));
        assert!(recent[1].3 == Command::Show(Panel::ClearHistory));
        assert_eq!(recent[3].1, "Movie");
        assert!(recent[3].2.is_empty());
        assert!(matches!(
            action(Panel::Recent, &snapshot, &recent[3].3),
            Some(Action::Play(Tab::History, 1))
        ));
        assert!(action(Panel::Favorites, &snapshot, &recent[3].3).is_none());
        assert!(action(Panel::Recent, &snapshot, &Command::ConfirmClearHistory).is_none());
        let confirm = rows(Panel::ClearHistory, &snapshot, true, &[]);
        assert!(confirm[0].3 == Command::Show(Panel::Recent));
        assert!(matches!(
            action(Panel::ClearHistory, &snapshot, &confirm[1].3),
            Some(Action::ClearHistory)
        ));
    }

    #[test]
    fn favorites_gate_add_and_keep_file_and_dvd_positions_without_exposing_paths() {
        let mut snapshot = Snapshot::default();
        assert!(status(Panel::Favorites, &snapshot).is_some());
        assert_eq!(rows(Panel::Favorites, &snapshot, true, &[]).len(), 1);
        snapshot.suggest.push(r"D:\private\source".into());
        snapshot.files.push(item("Feature"));
        snapshot.dvds.push(item("Director's cut"));
        let menu = rows(Panel::Favorites, &snapshot, true, &[]);
        assert!(menu[0].3 == Command::Library(Tab::Add));
        assert!(menu[1].3 == Command::Library(Tab::Files));
        assert!(rows(Panel::Favorites, &snapshot, false, &[])[0].3 == Command::Library(Tab::Files));
        for (index, tab, name) in [(2, Tab::Files, "Feature"), (3, Tab::Dvds, "Director's cut")] {
            let row = &menu[index];
            assert_eq!(row.1, name);
            assert_eq!(row.2, "00:31:02");
            assert!(
                matches!(action(Panel::Favorites, &snapshot, &row.3), Some(Action::Play(t, 0)) if t == tab)
            );
        }
        snapshot.files.clear();
        assert!(action(Panel::Favorites, &snapshot, &menu[2].3).is_none());
    }
}
