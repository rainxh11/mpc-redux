use super::{
    Command, MenuRow, Panel, Player, PlaylistOptions, Role, Theme, button, choice_hint, icon, prefs,
};
use gpui::{prelude::*, *};

fn back(label: &str, target: Panel) -> MenuRow {
    (
        "chevron-left",
        label.into(),
        String::new(),
        Command::Show(target),
    )
}

fn edit(id: u32, image: &'static str, label: &str) -> MenuRow {
    (
        image,
        label.into(),
        String::new(),
        Command::PlaylistEdit(id),
    )
}

pub(super) fn choice(options: &PlaylistOptions, id: u32) -> Option<(Role, bool)> {
    let role = match id {
        1..=4 if options.explorer() => Role::RadioButton,
        6 if options.explorer() => Role::CheckBox,
        9 | 14..=19 => Role::CheckBox,
        _ => return None,
    };
    Some((role, options.checked(id)))
}

pub(super) fn options_rows(
    options: &PlaylistOptions,
    has_items: bool,
    keys: &[prefs::Shortcut],
) -> Vec<MenuRow> {
    let mut rows = vec![back("Playlist", Panel::Playlist)];
    for (id, image, label) in [
        (1, "type", "Sort by name"),
        (2, "clock", "Sort by modified date"),
        (3, "clock", "Sort by creation date"),
        (4, "properties", "Sort by size"),
        (5, "folder", "Sort by path"),
        (6, "arrow-down", "Reverse order"),
        (7, "playlist", "Randomize order"),
        (8, "reset", "Restore original order"),
        (10, "reset", "Refresh Explorer"),
        (11, "trash", "Remove missing items"),
        (12, "trash", "Clear playlist"),
        (9, "playlist", "Shuffle"),
        (14, "next", "Play next on error"),
        (15, "warning", "Skip invalid items"),
        (16, "clock", "Determine duration"),
        (17, "fullscreen", "Hide playlist in fullscreen"),
        (18, "search", "Show search"),
        (19, "about", "Show tooltips"),
    ] {
        if !options.allows(id) || (!has_items && matches!(id, 1..=8 | 11 | 12)) {
            continue;
        }
        let mut row = edit(id, image, label);
        if id == 12 {
            row.3 = Command::Show(Panel::ClearPlaylist);
        } else if id == 18 && !keys.iter().any(|key| key.key == "f3") {
            row.2 = "F3".into();
        }
        rows.push(row);
    }
    rows
}

pub(super) fn clear_rows(options: &PlaylistOptions, has_items: bool) -> Vec<MenuRow> {
    let mut rows = vec![back("Playlist options", Panel::PlaylistOptions)];
    if has_items && options.allows(12) {
        rows.push(edit(12, "trash", "Clear playlist"));
    }
    rows
}

pub(super) fn item_rows(
    options: &PlaylistOptions,
    playlist: &[(u32, String, String, bool)],
    selected: Option<u32>,
    path: Option<&str>,
) -> Vec<MenuRow> {
    let mut rows = vec![back("Playlist", Panel::Playlist)];
    if !options.valid {
        return rows;
    }
    // An item can move or disappear while the menu is open. Resolve it against
    // the complete playlist rather than using its position in the search results.
    let Some((index, (id, _, _, folder))) = playlist
        .iter()
        .enumerate()
        .find(|(_, item)| Some(item.0) == selected)
    else {
        return rows;
    };
    let (image, label) = if *folder {
        ("folder", "Open folder")
    } else {
        ("play", "Play")
    };
    rows.push((image, label.into(), String::new(), Command::PlayItem(*id)));
    if path.is_some_and(available_path) {
        rows.push((
            "link",
            "Copy path".into(),
            String::new(),
            Command::CopyPlaylistPath,
        ));
    }
    if !*folder {
        rows.push((
            "properties",
            "File properties".into(),
            String::new(),
            Command::Properties(Some(*id)),
        ));
    }
    if index > 0 && options.allows(20) {
        rows.push(edit(20, "arrow-up", "Move up"));
    }
    if index + 1 < playlist.len() && options.allows(21) {
        rows.push(edit(21, "arrow-down", "Move down"));
    }
    if options.allows(13) {
        rows.push(edit(13, "close", "Remove from playlist"));
    }
    rows
}

fn available_path(path: &str) -> bool {
    !path.is_empty() && !path.starts_with("http://127.0.0.1:")
}

pub(super) fn item_hint(label: String, path: Option<&str>, folder: bool) -> Option<String> {
    match path.filter(|path| available_path(path)) {
        Some(path) if path != label => Some(format!("{label}\n{path}")),
        None if folder => None,
        _ => Some(label),
    }
}

pub(super) fn header_actions(player: &Player, t: &Theme, w: &Window, cx: &Context<Player>) -> Div {
    let compact = w.viewport_size().width < px(530.);
    let mut actions = div().flex().gap(px(if compact { 4. } else { 8. }));
    let stream = player.selected.is_some();
    let explorer = !stream && player.playlist_options.explorer();
    let mut add =
        |id: &'static str, image: &str, text: &'static str, label: &'static str, cmd: Command| {
            let small = compact || text.is_empty();
            let action = button(cx, id, image, if small { "" } else { text }, cmd, t, false)
                .role(Role::Button)
                .aria_label(label)
                .accessibility_id(id)
                .tab_index(0)
                .focus_visible(|s| s.bg(rgb(t.accent).opacity(0.18)))
                .when(small, |el| el.px(px(0.)).gap(px(0.)).w(px(36.)))
                .when(!small, |el| el.px(px(10.)));
            actions.extend([choice_hint(action, label.into(), t.scrim).into_any_element()]);
        };
    if !stream {
        add(
            "playlist-tabs",
            "layers",
            "Tabs",
            "Playlist tabs",
            Command::PlaylistTabs(0x10009),
        );
        if !explorer && !player.playlist.is_empty() {
            add(
                "playlist-save",
                "download",
                "Save",
                "Save playlist",
                Command::SavePlaylist,
            );
        }
    }
    if !explorer {
        let name = if stream { "Open files" } else { "Add files" };
        add("playlist-add", "plus", name, name, Command::AddFiles);
    }
    if !stream && player.playlist_options.valid {
        add(
            "playlist-options",
            "advanced",
            "",
            "Playlist options",
            Command::Show(Panel::PlaylistOptions),
        );
    }
    actions
}

pub(super) fn search_field(player: &Player, t: &Theme, w: &Window, cx: &Context<Player>) -> Div {
    let focus = player.playlist_search.read(cx).focus.clone();
    let focused = focus.is_focused(w);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .h(px(36.))
        .px(px(10.))
        .rounded(px(8.))
        .bg(rgb(t.raised))
        .border_1()
        .border_color(rgb(if focused { t.accent } else { t.edge }))
        .cursor_text()
        .on_mouse_down(MouseButton::Left, move |_, w, cx| w.focus(&focus, cx))
        .child(icon("search", t.muted, 16.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h(px(20.))
                .child(player.playlist_search.clone()),
        )
}

pub(super) fn item_action(
    row: Stateful<Div>,
    id: u32,
    name: &str,
    manage: bool,
    t: &Theme,
    cx: &Context<Player>,
) -> Stateful<Div> {
    let (image, label, cmd) = if manage {
        (
            "more",
            format!("Item options · {name}"),
            Command::PlaylistItem(id),
        )
    } else {
        (
            "properties",
            "File properties".into(),
            Command::Properties(Some(id)),
        )
    };
    let action = div()
        .id(("item-action", id as usize))
        .role(Role::Button)
        .aria_label(label)
        .accessibility_id(format!("playlist-action-{id}"))
        .tab_index(0)
        .flex_none()
        .p(px(6.))
        .rounded(px(6.))
        .hover(|s| s.bg(rgb(t.text).opacity(0.09)))
        .focus_visible(|s| s.bg(rgb(t.accent).opacity(0.18)))
        .child(icon(image, t.text, 16.))
        .on_click(cx.listener(move |this, _, w, cx| {
            cx.stop_propagation();
            this.dispatch(cmd.clone(), w, cx);
        }));
    let hint = if manage {
        "Item options"
    } else {
        "File properties"
    };
    row.child(choice_hint(action, hint.into(), t.scrim))
        .when(manage, |row| {
            row.on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.end_press();
                    this.right_menu = false;
                    this.right_button = false;
                }),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(move |this, _, w, cx| {
                    cx.stop_propagation();
                    this.right_menu = false;
                    this.right_button = false;
                    this.dispatch(Command::PlaylistItem(id), w, cx);
                }),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn edits(rows: &[MenuRow]) -> Vec<u32> {
        rows.iter()
            .filter_map(|row| match row.3 {
                Command::PlaylistEdit(id) => Some(id),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn playlist_options_keep_clear_behind_confirmation() {
        let options = PlaylistOptions {
            valid: true,
            flags: 2 | (1 << 7),
            ..PlaylistOptions::default()
        };
        let rows = options_rows(&options, true, &[]);
        assert!(matches!(rows[0].3, Command::Show(Panel::Playlist)));
        assert_eq!(edits(&rows), [1, 5, 6, 7, 8, 11, 9, 14, 15, 16, 17, 18, 19]);
        assert!(
            rows.iter()
                .any(|row| matches!(row.3, Command::Show(Panel::ClearPlaylist)))
        );
        assert_eq!(choice(&options, 9), Some((Role::CheckBox, true)));
        assert!(choice(&options, 6).is_none());
        let confirm = clear_rows(&options, true);
        assert!(matches!(
            confirm[0].3,
            Command::Show(Panel::PlaylistOptions)
        ));
        assert_eq!(edits(&confirm), [12]);
        assert_eq!(clear_rows(&options, false).len(), 1);
        let empty = options_rows(&options, false, &[]);
        assert_eq!(edits(&empty), [9, 14, 15, 16, 17, 18, 19]);
        assert!(
            !empty
                .iter()
                .any(|row| matches!(row.3, Command::Show(Panel::ClearPlaylist)))
        );
    }

    #[test]
    fn explorer_shows_sort_state_without_playlist_mutations() {
        let options = PlaylistOptions {
            valid: true,
            sort: 3,
            flags: 1 | 4,
            ..PlaylistOptions::default()
        };
        assert_eq!(
            edits(&options_rows(&options, true, &[])),
            [1, 2, 3, 4, 6, 10, 9, 14, 15, 17, 18, 19]
        );
        for id in 1..=4 {
            assert_eq!(choice(&options, id), Some((Role::RadioButton, id == 3)));
        }
        assert_eq!(choice(&options, 6), Some((Role::CheckBox, true)));
        assert_eq!(clear_rows(&options, true).len(), 1);
        let items = [(70, "Music".into(), String::new(), true)];
        let rows = item_rows(&options, &items, Some(70), Some("D:/Music"));
        assert!(matches!(rows[1].3, Command::PlayItem(70)));
        assert_eq!(rows[1].1, "Open folder");
        assert!(matches!(rows[2].3, Command::CopyPlaylistPath));
        assert_eq!(rows.len(), 3);
        let drives = item_rows(&options, &items, Some(70), Some(""));
        assert_eq!(drives.len(), 2);
        assert!(item_hint("Parent folder".into(), None, true).is_none());
    }

    #[test]
    fn item_menu_resolves_stable_ids_and_current_move_boundaries() {
        let options = PlaylistOptions {
            valid: true,
            ..PlaylistOptions::default()
        };
        let mut items = [30, 17, 42].map(|id| (id, "Duplicate".into(), String::new(), false));
        let rows = item_rows(&options, &items, Some(17), Some("D:/a.mkv"));
        assert!(matches!(rows[0].3, Command::Show(Panel::Playlist)));
        assert!(matches!(rows[1].3, Command::PlayItem(17)));
        assert!(matches!(rows[2].3, Command::CopyPlaylistPath));
        assert!(matches!(rows[3].3, Command::Properties(Some(17))));
        assert_eq!(edits(&rows), [20, 21, 13]);
        items.swap(1, 0);
        assert_eq!(
            edits(&item_rows(&options, &items, Some(17), None)),
            [21, 13]
        );
        items.swap(0, 2);
        assert_eq!(
            edits(&item_rows(&options, &items, Some(17), None)),
            [20, 13]
        );
        for selected in [None, Some(99)] {
            assert_eq!(item_rows(&options, &items, selected, None).len(), 1);
        }
    }

    #[test]
    fn search_hint_respects_assigned_f3_and_paths_are_not_duplicated() {
        let options = PlaylistOptions {
            valid: true,
            flags: 1 << 7,
            ..PlaylistOptions::default()
        };
        let hint = |keys: &[prefs::Shortcut]| {
            options_rows(&options, false, keys)
                .into_iter()
                .find(|row| matches!(row.3, Command::PlaylistEdit(18)))
                .unwrap()
                .2
        };
        assert_eq!(choice(&options, 18), Some((Role::CheckBox, true)));
        assert_eq!(hint(&[]), "F3");
        let assigned = prefs::Shortcut {
            id: "815".into(),
            key: "f3".into(),
            label: String::new(),
            default: String::new(),
        };
        assert!(hint(&[assigned]).is_empty());
        assert_eq!(
            item_hint("a.mkv".into(), Some("D:/a.mkv"), false).as_deref(),
            Some("a.mkv\nD:/a.mkv")
        );
        assert_eq!(
            item_hint("a.mkv".into(), Some("a.mkv"), false).as_deref(),
            Some("a.mkv")
        );
    }
}
