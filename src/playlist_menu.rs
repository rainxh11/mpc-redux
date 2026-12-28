use super::{
    Command, Input, MenuRow, Panel, Player, PlaylistOptions, Role, Theme, button, choice_hint,
    icon, prefs,
};
use gpui::{prelude::*, *};
use mpc_typography::{Type, Typeset};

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
    if options.valid && !options.explorer() {
        rows.push((
            "plus",
            "Paste into playlist".into(),
            "Ctrl+V".into(),
            Command::PastePlaylist,
        ));
        if has_items {
            rows.extend([
                (
                    "check",
                    "Select all".into(),
                    "Ctrl+A".into(),
                    Command::SelectPlaylist(true),
                ),
                (
                    "layers",
                    "Invert selection".into(),
                    "Ctrl+I".into(),
                    Command::SelectPlaylist(false),
                ),
            ]);
        }
    }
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
    selection_count: usize,
) -> Vec<MenuRow> {
    let mut rows = vec![back("Playlist", Panel::Playlist)];
    let multiple = selection_count > 1;
    if !options.valid || (multiple && options.explorer()) {
        return rows;
    }
    let copy = (
        "link",
        if multiple { "Copy paths" } else { "Copy path" }.into(),
        "Ctrl+C".into(),
        Command::CopyPlaylistPath,
    );
    let remove = (
        "close",
        "Remove from playlist".into(),
        "Delete".into(),
        Command::PlaylistEdit(13),
    );
    let review_delete = (
        "trash",
        "Delete files from disk…".into(),
        "Shift+Delete".into(),
        Command::ReviewPlaylistDelete,
    );
    if multiple {
        rows.push(copy);
        if options.allows(13) {
            rows.extend([remove, review_delete]);
        }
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
        rows.push(copy);
    }
    if !*folder {
        rows.push((
            "properties",
            "File properties".into(),
            String::new(),
            Command::Properties(Some(*id)),
        ));
        if !options.explorer() {
            rows.push((
                "edit",
                "Rename entry".into(),
                "F2".into(),
                Command::Show(Panel::RenamePlaylistItem),
            ));
        }
        // Command dispatch checks the file itself. Don't query the disk on every render.
        if path.is_some_and(|path| std::path::Path::new(path).is_absolute()) {
            rows.push((
                "folder",
                "Show in folder".into(),
                String::new(),
                Command::RevealPlaylistItem,
            ));
        }
    }
    if index > 0 && options.allows(20) {
        rows.push(edit(20, "arrow-up", "Move up"));
    }
    if index + 1 < playlist.len() && options.allows(21) {
        rows.push(edit(21, "arrow-down", "Move down"));
    }
    if options.allows(13) {
        rows.push(remove);
        if !*folder && path.is_some_and(local_file_path) {
            rows.push(review_delete);
        }
    }
    rows
}

fn local_file_path(path: &str) -> bool {
    use std::path::{Component, Path, Prefix};
    let path = Path::new(path);
    path.is_absolute()
        && path.file_name().is_some()
        && match path.components().next() {
            Some(Component::Prefix(prefix)) => {
                matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
            }
            Some(Component::RootDir) => !cfg!(windows),
            _ => false,
        }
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
    input_field(&player.playlist_search, "search", t, w, cx)
}

fn input_field(
    input: &Entity<Input>,
    image: &str,
    t: &Theme,
    w: &Window,
    cx: &Context<Player>,
) -> Div {
    let focus = input.read(cx).focus.clone();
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
        .child(icon(image, t.muted, 16.))
        .child(div().flex_1().min_w_0().h(px(20.)).child(input.clone()))
}

pub(super) fn rename_field(player: &Player, t: &Theme, w: &Window, cx: &Context<Player>) -> Div {
    let hint =
        "Leave the name blank to restore the original label. The file on disk stays unchanged.";
    let actions = [
        (
            "playlist-rename-cancel",
            "close",
            "Cancel",
            Command::Show(Panel::PlaylistItem),
            false,
        ),
        (
            "playlist-rename-save",
            "check",
            "Save",
            Command::SavePlaylistLabel,
            true,
        ),
    ];
    div()
        .flex()
        .flex_none()
        .flex_col()
        .gap(px(10.))
        .px(px(4.))
        .child(input_field(&player.playlist_label, "edit", t, w, cx))
        .child(
            div()
                .id("playlist-rename-hint")
                .role(Role::Label)
                .aria_value(hint)
                .typeset(Type::Help)
                .text_color(rgb(t.muted))
                .child(hint),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.))
                .children(actions.into_iter().map(|(id, image, label, cmd, primary)| {
                    button(cx, id, image, label, cmd, t, primary)
                        .role(Role::Button)
                        .accessibility_id(id)
                        .aria_label(label)
                        .tab_index(0)
                        .px(px(8.))
                        .border_2()
                        .border_color(transparent_black())
                        .focus_visible(|s| {
                            s.border_color(rgb(if primary { t.on_accent } else { t.accent }))
                        })
                })),
        )
}

pub(super) fn deletion_review(paths: &[String], t: &Theme, cx: &Context<Player>) -> Div {
    let question = match paths.len() {
        0 => "No files to delete.".to_owned(),
        1 => "Delete 1 file from disk?".to_owned(),
        count => format!("Delete {count} files from disk?"),
    };
    let warning =
        "Windows may permanently delete these files if it can’t move them to the Recycle Bin.";
    let mut actions = div().flex().flex_wrap().justify_end().gap(px(8.)).child(
        button(
            cx,
            "playlist-delete-cancel",
            "close",
            "Cancel",
            Command::Show(Panel::Playlist),
            t,
            false,
        )
        .role(Role::Button)
        .aria_label("Cancel")
        .tab_index(0)
        .px(px(8.))
        .border_2()
        .border_color(transparent_black())
        .focus_visible(|s| s.border_color(rgb(t.accent))),
    );
    if !paths.is_empty() {
        let danger = Theme {
            raised: 0xb42336,
            text: 0xffffff,
            ..t.clone()
        };
        actions = actions.child(
            button(
                cx,
                "playlist-delete-confirm",
                "trash",
                "Delete files",
                Command::ConfirmPlaylistDelete,
                &danger,
                false,
            )
            .role(Role::Button)
            .aria_label("Delete files")
            .tab_index(0)
            .px(px(8.))
            .border_2()
            .border_color(transparent_black())
            .focus_visible(|s| s.border_color(white())),
        );
    }
    div()
        .flex()
        .flex_none()
        .flex_col()
        .min_w_0()
        .px(px(4.))
        .gap(px(10.))
        .child(
            div()
                .id("playlist-delete-count")
                .role(Role::Label)
                .aria_value(question.clone())
                .typeset(Type::GroupHeading)
                .child(question),
        )
        .when(!paths.is_empty(), |review| {
            review.child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(icon("warning", t.accent, 18.))
                    .child(
                        div()
                            .id("playlist-delete-warning")
                            .role(Role::Label)
                            .aria_value(warning)
                            .flex_1()
                            .min_w_0()
                            .whitespace_normal()
                            .typeset(Type::Label)
                            .child(warning),
                    ),
            )
        })
        .children(paths.iter().enumerate().map(|(index, path)| {
            div()
                .id(("playlist-delete-path", index))
                .role(Role::Label)
                .aria_value(path.clone())
                .min_w_0()
                .whitespace_normal()
                .typeset(Type::Help)
                .px(px(10.))
                .py(px(8.))
                .rounded(px(7.))
                .bg(rgb(t.raised))
                .child(path.clone())
        }))
        .child(actions)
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
        assert!(matches!(rows[1].3, Command::PastePlaylist));
        assert!(matches!(rows[2].3, Command::SelectPlaylist(true)));
        assert!(matches!(rows[3].3, Command::SelectPlaylist(false)));
        assert_eq!(
            [rows[1].2.as_str(), rows[2].2.as_str(), rows[3].2.as_str()],
            ["Ctrl+V", "Ctrl+A", "Ctrl+I"]
        );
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
        assert!(matches!(empty[1].3, Command::PastePlaylist));
        assert!(
            !empty
                .iter()
                .any(|row| matches!(row.3, Command::SelectPlaylist(_)))
        );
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
        let menu = options_rows(&options, true, &[]);
        assert!(
            !menu
                .iter()
                .any(|row| matches!(row.3, Command::SelectPlaylist(_) | Command::PastePlaylist))
        );
        assert_eq!(edits(&menu), [1, 2, 3, 4, 6, 10, 9, 14, 15, 17, 18, 19]);
        for id in 1..=4 {
            assert_eq!(choice(&options, id), Some((Role::RadioButton, id == 3)));
        }
        assert_eq!(choice(&options, 6), Some((Role::CheckBox, true)));
        assert_eq!(clear_rows(&options, true).len(), 1);
        let items = [(70, "Music".into(), String::new(), true)];
        let rows = item_rows(&options, &items, Some(70), Some("D:/Music"), 1);
        assert!(matches!(rows[1].3, Command::PlayItem(70)));
        assert_eq!(rows[1].1, "Open folder");
        assert!(matches!(rows[2].3, Command::CopyPlaylistPath));
        assert_eq!(rows.len(), 3);
        let drives = item_rows(&options, &items, Some(70), Some(""), 1);
        assert_eq!(drives.len(), 2);
        assert_eq!(item_rows(&options, &items, Some(70), None, 2).len(), 1);
        assert!(item_hint("Parent folder".into(), None, true).is_none());
    }

    #[test]
    fn item_menu_resolves_stable_ids_and_current_move_boundaries() {
        let options = PlaylistOptions {
            valid: true,
            ..PlaylistOptions::default()
        };
        let mut items = [30, 17, 42].map(|id| (id, "Duplicate".into(), String::new(), false));
        let local = if cfg!(windows) { "D:/a.mkv" } else { "/a.mkv" };
        let rows = item_rows(&options, &items, Some(17), Some(local), 1);
        assert!(matches!(rows[0].3, Command::Show(Panel::Playlist)));
        assert!(matches!(rows[1].3, Command::PlayItem(17)));
        assert!(matches!(rows[2].3, Command::CopyPlaylistPath));
        assert_eq!(rows[2].2, "Ctrl+C");
        assert!(matches!(rows[3].3, Command::Properties(Some(17))));
        assert!(matches!(
            rows[4].3,
            Command::Show(Panel::RenamePlaylistItem)
        ));
        assert_eq!(rows[4].2, "F2");
        assert!(matches!(rows[5].3, Command::RevealPlaylistItem));
        let remove = rows
            .iter()
            .find(|row| matches!(row.3, Command::PlaylistEdit(13)))
            .unwrap();
        assert_eq!(remove.2, "Delete");
        assert_eq!(edits(&rows), [20, 21, 13]);
        let stream = item_rows(
            &options,
            &items,
            Some(17),
            Some("https://example.org/a.mkv"),
            1,
        );
        assert!(
            !stream
                .iter()
                .any(|row| matches!(row.3, Command::RevealPlaylistItem))
        );
        items.swap(1, 0);
        assert_eq!(
            edits(&item_rows(&options, &items, Some(17), None, 1)),
            [21, 13]
        );
        items.swap(0, 2);
        assert_eq!(
            edits(&item_rows(&options, &items, Some(17), None, 1)),
            [20, 13]
        );
        for selected in [None, Some(99)] {
            assert_eq!(item_rows(&options, &items, selected, None, 0).len(), 1);
        }
    }

    #[test]
    fn multiple_items_offer_copy_removal_and_separate_disk_review() {
        let options = PlaylistOptions {
            valid: true,
            ..PlaylistOptions::default()
        };
        let items = [8, 12, 5].map(|id| (id, "Duplicate".into(), String::new(), false));
        let rows = item_rows(&options, &items, Some(12), Some("D:/a.mkv"), 2);
        assert_eq!(rows.len(), 4);
        assert!(matches!(rows[0].3, Command::Show(Panel::Playlist)));
        assert!(matches!(rows[1].3, Command::CopyPlaylistPath));
        assert_eq!(rows[1].1, "Copy paths");
        assert_eq!(rows[1].2, "Ctrl+C");
        assert!(matches!(rows[2].3, Command::PlaylistEdit(13)));
        assert_eq!(rows[2].2, "Delete");
        assert!(matches!(rows[3].3, Command::ReviewPlaylistDelete));
        assert_eq!(rows[3].2, "Shift+Delete");
    }

    #[test]
    fn disk_deletion_requires_review_and_is_hidden_for_ineligible_items() {
        let basic = PlaylistOptions {
            valid: true,
            ..PlaylistOptions::default()
        };
        let explorer = PlaylistOptions { flags: 1, ..basic };
        let local = if cfg!(windows) {
            "D:/movie.mkv"
        } else {
            "/movie.mkv"
        };
        for (options, path, folder, offer_review) in [
            (basic, Some(local), false, true),
            (basic, Some(local), true, false),
            (basic, Some("movie.mkv"), false, false),
            (basic, Some("https://example.org/movie.mkv"), false, false),
            (basic, Some(r"\\server\share\movie.mkv"), false, false),
            (basic, None, false, false),
            (explorer, Some(local), false, false),
        ] {
            let items = [(3, "Movie".into(), String::new(), folder)];
            let rows = item_rows(&options, &items, Some(3), path, 1);
            assert!(
                !rows
                    .iter()
                    .any(|row| matches!(row.3, Command::ConfirmPlaylistDelete))
            );
            let review = rows
                .iter()
                .find(|row| matches!(row.3, Command::ReviewPlaylistDelete));
            assert_eq!(review.is_some(), offer_review);
            if let Some(row) = review {
                assert_eq!(row.1, "Delete files from disk…");
                assert_eq!(row.2, "Shift+Delete");
            }
            assert_eq!(
                rows.iter()
                    .any(|row| matches!(row.3, Command::PlaylistEdit(13)) && row.2 == "Delete"),
                !options.explorer()
            );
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
