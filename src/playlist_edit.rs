//! Editable playlist panels share the selected MPC-BE tab and stable item IDs.
use super::*;
use std::collections::HashSet;

type Row = (u32, String, String, bool);

#[cfg(test)]
mod tests {
    use super::{Command, Modifiers, Panel, Row, Selection, list_action};
    use std::collections::HashSet;

    fn rows() -> [Row; 4] {
        [(42, "Зима"), (35, "Spring"), (7, "ЗИМА"), (29, "Autumn")]
            .map(|(id, name)| (id, name.to_owned(), String::new(), false))
    }

    #[test]
    fn typing_finds_first_and_enter_cycles_case_insensitive_matches() {
        let rows = rows();
        let mut s = Selection::default();
        s.select(29);
        for (next, index) in [(false, 0), (true, 2), (true, 0)] {
            assert_eq!(s.search(&rows, "зима", next, false), Some(index));
            assert_eq!(s.single(), Some(rows[index].0));
        }
        for query in ["", "missing"] {
            assert_eq!(s.search(&rows, query, false, false), None);
            assert_eq!(s.single(), Some(42));
        }
    }

    #[test]
    fn explorer_search_excludes_the_synthetic_parent_but_keeps_drives() {
        let mut rows = rows();
        let mut s = Selection::default();
        rows[0] = (1, "Parent folder".into(), String::new(), true);
        assert_eq!(s.search(&rows, "parent", false, true), None);
        rows[0].1 = "D:".into();
        assert_eq!(s.search(&rows, "d:", false, true), Some(0));
    }

    #[test]
    fn range_selection_reverses_and_invert_can_leave_an_empty_selection() {
        let rows = rows();
        let mut s = Selection::default();
        s.refresh(&rows, 35, None);
        assert_eq!(s.single(), Some(35));
        s.choose(&rows, 3, false, true);
        assert_eq!(s.ids, HashSet::from([35, 7, 29]));
        s.choose(&rows, 0, false, true);
        assert_eq!(s.ids, HashSet::from([42, 35]));
        s.choose(&rows, 2, true, false);
        s.choose(&rows, 0, true, false);
        assert_eq!(s.ids, HashSet::from([35, 7]));
        s.all(&rows, false);
        assert_eq!(s.ids, HashSet::from([42, 29]));
        s.all(&rows, true);
        assert_eq!(s.len(), 4);
        s.all(&rows, false);
        s.refresh(&rows, 35, Some(0));
        assert_eq!(s.len(), 0);
    }

    #[test]
    fn stable_ids_survive_sort_and_removal_selects_a_live_neighbor() {
        let mut rows = rows().to_vec();
        let mut s = Selection::default();
        s.select(42);
        rows.reverse();
        s.refresh(&rows, 35, Some(0));
        assert_eq!(s.position(&rows), Some(3));
        rows.pop();
        s.refresh(&rows, 29, Some(3));
        assert_eq!(s.single(), Some(35));
        s.refresh(&[], 29, Some(2));
        assert_eq!(s.len(), 0);
        assert_eq!(s.cursor, None);
    }

    #[test]
    fn list_shortcuts_are_scoped_to_editable_tabs_and_exact_modifiers() {
        let ctrl = Modifiers::control();
        let none = Modifiers::default();
        assert!(matches!(
            list_action("c", ctrl, true),
            Some(Command::CopyPlaylistPath)
        ));
        assert!(matches!(
            list_action("v", ctrl, false),
            Some(Command::PastePlaylist)
        ));
        assert!(matches!(
            list_action("a", ctrl, false),
            Some(Command::SelectPlaylist(true))
        ));
        assert!(matches!(
            list_action("i", ctrl, false),
            Some(Command::SelectPlaylist(false))
        ));
        assert!(matches!(
            list_action("f2", none, false),
            Some(Command::Show(Panel::RenamePlaylistItem))
        ));
        assert!(matches!(
            list_action("delete", none, false),
            Some(Command::PlaylistEdit(13))
        ));
        assert!(matches!(
            list_action("delete", Modifiers::shift(), false),
            Some(Command::ReviewPlaylistDelete)
        ));
        assert!(list_action("delete", Modifiers::shift(), true).is_none());
        for (key, mods) in [
            ("a", ctrl),
            ("i", ctrl),
            ("v", ctrl),
            ("f2", none),
            ("delete", none),
        ] {
            assert!(list_action(key, mods, true).is_none());
        }
        for (key, mods) in [("a", none), ("enter", ctrl), ("down", ctrl), ("f2", ctrl)] {
            assert!(list_action(key, mods, false).is_none());
        }
    }
}

fn list_action(key: &str, mods: Modifiers, explorer: bool) -> Option<Command> {
    if key == "delete" && mods == Modifiers::shift() && !explorer {
        return Some(Command::ReviewPlaylistDelete);
    }
    if mods == Modifiers::control() {
        return Some(match key {
            "c" => Command::CopyPlaylistPath,
            "v" if !explorer => Command::PastePlaylist,
            "a" | "i" if !explorer => Command::SelectPlaylist(key == "a"),
            _ => return None,
        });
    }
    if mods.modified() {
        return None;
    }
    match key {
        "delete" if !explorer => Some(Command::PlaylistEdit(13)),
        "f2" if !explorer => Some(Command::Show(Panel::RenamePlaylistItem)),
        _ => None,
    }
}

#[derive(Default)]
pub(super) struct Selection {
    ids: HashSet<u32>,
    cursor: Option<u32>,
    anchor: Option<u32>,
}

impl Selection {
    pub(super) fn contains(&self, id: u32) -> bool {
        self.ids.contains(&id)
    }
    pub(super) fn len(&self) -> usize {
        self.ids.len()
    }
    pub(super) fn single(&self) -> Option<u32> {
        if self.len() == 1 {
            self.ids.iter().copied().next()
        } else {
            None
        }
    }
    pub(super) fn select(&mut self, id: u32) {
        self.ids.clear();
        self.ids.insert(id);
        self.anchor = Some(id);
        self.cursor = Some(id);
    }
    fn position(&self, rows: &[Row]) -> Option<usize> {
        rows.iter().position(|row| Some(row.0) == self.cursor)
    }
    fn refresh(&mut self, rows: &[Row], playing: u32, fallback: Option<usize>) {
        let live: HashSet<_> = rows.iter().map(|r| r.0).collect();
        self.ids.retain(|id| live.contains(id));
        if rows.is_empty() {
            *self = Self::default();
        } else if !self.cursor.is_some_and(|id| live.contains(&id)) {
            let id = rows
                .iter()
                .find(|row| self.contains(row.0))
                .map(|r| r.0)
                .or_else(|| fallback.map(|i| rows[i.min(rows.len() - 1)].0))
                .or_else(|| live.contains(&playing).then_some(playing))
                .unwrap_or(rows[0].0);
            self.cursor = Some(id);
            if self.ids.is_empty() {
                self.select(id);
            }
        }
        if !self.anchor.is_some_and(|id| live.contains(&id)) {
            self.anchor = self.cursor;
        }
    }
    fn choose(&mut self, rows: &[Row], index: usize, toggle: bool, extend: bool) {
        let Some(&(id, ..)) = rows.get(index) else {
            return;
        };
        if extend {
            let start = rows
                .iter()
                .position(|r| Some(r.0) == self.anchor)
                .unwrap_or(index);
            if !toggle {
                self.ids.clear();
            }
            self.ids.extend(
                rows[start.min(index)..=start.max(index)]
                    .iter()
                    .map(|r| r.0),
            );
            self.cursor = Some(id);
        } else if toggle {
            if !self.ids.remove(&id) {
                self.ids.insert(id);
            }
            self.anchor = Some(id);
            self.cursor = Some(id);
        } else {
            self.select(id);
        }
    }
    fn all(&mut self, rows: &[Row], all: bool) {
        self.ids = rows
            .iter()
            .map(|r| r.0)
            .filter(|id| all || !self.contains(*id))
            .collect();
    }
    fn search(&mut self, rows: &[Row], query: &str, next: bool, explorer: bool) -> Option<usize> {
        if query.is_empty() {
            return None;
        }
        let start = if next {
            self.position(rows).map_or(0, |i| i + 1)
        } else {
            0
        };
        let index = (start..rows.len()).chain(0..start).find(|&i| {
            !(explorer && i == 0 && rows[i].3 && rows[i].1 == "Parent folder")
                && rows[i].1.to_lowercase().contains(query)
        })?;
        self.select(rows[index].0);
        Some(index)
    }
}

impl Player {
    pub(super) fn playlist_input(&self) -> Option<(PlaylistOptions, usize)> {
        (self.panel == Panel::Playlist && self.playlist_options.valid && self.selected.is_none())
            .then_some((self.playlist_options, self.playlist.len()))
    }

    fn find_playlist_entry(&mut self, next: bool) {
        if let Some(index) = self.playlist_selection.search(
            &self.playlist,
            &self.playlist_query,
            next,
            self.playlist_options.explorer(),
        ) {
            self.playlist_scroll.scroll_to_item(index);
        }
    }

    pub(super) fn init_playlist_search(
        search: &Entity<Input>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = search.read(cx).focus.clone();
        cx.on_focus(&focus, window, |this, w, cx| {
            this.services
                .engine
                .sync(this.state.load == 2, true, this.playlist_input(), w, cx);
        })
        .detach();
        cx.on_blur(&focus, window, |this, w, cx| {
            this.services.engine.sync(
                this.state.load == 2,
                this.panel.editing(),
                this.playlist_input(),
                w,
                cx,
            );
        })
        .detach();
        cx.observe(search, |this, input, cx| {
            let query = input.read(cx).content.to_lowercase();
            if this.playlist_query != query {
                this.playlist_query = query;
                this.find_playlist_entry(false);
                cx.notify();
            }
        })
        .detach();
    }

    pub(super) fn read_playlist(&mut self) {
        let old_tab = self.playlist_options.tab_id;
        let old_index = self.playlist_selection.position(&self.playlist);
        if self.selected.is_some() {
            self.playlist_options = PlaylistOptions::default();
            self.playlist_paths.clear();
            self.playlist = vec![(
                self.state.playlist_id,
                self.title.clone(),
                String::new(),
                false,
            )];
        } else {
            self.playlist_options = self.services.engine.playlist_options();
            (self.playlist, self.playlist_paths) = self.services.engine.playlist();
        }
        let changed = old_tab != self.playlist_options.tab_id;
        if changed {
            self.playlist_selection = Selection::default();
        }
        self.playlist_selection.refresh(
            &self.playlist,
            self.state.playlist_id,
            old_index.filter(|_| !changed),
        );
        if let Some(i) = self.playlist_selection.position(&self.playlist) {
            self.playlist_scroll.scroll_to_item(i);
        }
        self.playlist_item = None;
    }

    pub(super) fn search_visible(&self) -> bool {
        self.panel == Panel::Playlist
            && self.selected.is_none()
            && self.playlist_options.checked(18)
    }

    pub(super) fn playlist_search_focused(&self, w: &Window, cx: &App) -> bool {
        self.search_visible() && self.playlist_search.read(cx).focus.is_focused(w)
    }

    pub(super) fn clear_playlist_search(&mut self, cx: &mut Context<Self>) {
        self.playlist_query.clear();
        self.playlist_search
            .update(cx, |search, cx| search.reset(String::new(), cx));
    }

    pub(super) fn playlist_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = e.keystroke.key.as_str();
        let mods = e.keystroke.modifiers;
        if self.panel == Panel::DeletePlaylistFiles && key == "escape" {
            if !e.is_held {
                self.show(Panel::Playlist, w, cx);
            }
            cx.stop_propagation();
            w.prevent_default();
            return true;
        }
        if self.panel == Panel::RenamePlaylistItem {
            if !matches!(key, "enter" | "escape") {
                return true;
            }
            if !e.is_held && !mods.modified() {
                if key == "escape" {
                    self.show(Panel::Playlist, w, cx);
                } else {
                    self.dispatch(Command::SavePlaylistLabel, w, cx);
                }
            }
            w.prevent_default();
            cx.stop_propagation();
            return true;
        }
        if self.playlist_input().is_none() {
            return false;
        }
        let focused = self.playlist_search_focused(w, cx);
        let explorer = self.playlist_options.explorer();
        let navigate = matches!(key, "up" | "down" | "home" | "end" | "pageup" | "pagedown");
        if focused && matches!(key, "enter" | "f3") && !mods.modified() {
            self.find_playlist_entry(true);
        } else if !mods.modified() && key == "f3" {
            // The native input hook consumes custom assignments first.
            if !self.search_visible() {
                self.edit_playlist(18, w, cx);
            }
            if self.search_visible() {
                w.focus(&self.playlist_search.read(cx).focus.clone(), cx);
            }
        } else if focused && key == "escape" {
            self.clear_playlist_search(cx);
            w.focus(&self.focus, cx);
        } else if focused {
            return true;
        } else if navigate && !mods.control && !mods.alt && self.playlist.len() > 1 {
            let pos = self
                .playlist_selection
                .position(&self.playlist)
                .unwrap_or_default();
            let page = self
                .playlist_scroll
                .bottom_item()
                .saturating_sub(self.playlist_scroll.top_item())
                .max(1);
            let last = self.playlist.len() - 1;
            let index = match key {
                "up" => pos.saturating_sub(1),
                "down" => (pos + 1).min(last),
                "home" => 0,
                "end" => last,
                "pageup" => pos.saturating_sub(page),
                _ => (pos + page).min(last),
            };
            self.playlist_selection
                .choose(&self.playlist, index, false, mods.shift && !explorer);
            self.playlist_scroll.scroll_to_item(index);
            w.focus(&self.focus, cx);
        } else if key == "enter" && !mods.modified() && self.focus.is_focused(w) {
            if !e.is_held
                && let Some(id) = self.playlist_selection.single()
            {
                self.dispatch(Command::PlayItem(id), w, cx);
            }
        } else if key == "menu" && !mods.modified() {
            if let Some(row) = self
                .playlist
                .iter()
                .find(|row| self.playlist_selection.contains(row.0))
            {
                self.dispatch(Command::PlaylistItem(row.0), w, cx);
            }
        } else if explorer && key == "backspace" && !mods.modified() {
            if let Some((id, label, _, true)) = self.playlist.first()
                && label == "Parent folder"
            {
                self.dispatch(Command::PlayItem(*id), w, cx);
            }
        } else if let Some(action) = list_action(key, mods, explorer) {
            if !e.is_held {
                self.dispatch(action, w, cx);
            }
        } else {
            return false;
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
        true
    }

    pub(super) fn playlist_click(
        &mut self,
        id: u32,
        mods: Modifiers,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.playlist_input().is_none()
            || self.playlist_options.explorer()
            || !(mods.control || mods.shift)
        {
            return false;
        }
        if let Some(index) = self.playlist.iter().position(|row| row.0 == id) {
            self.playlist_selection
                .choose(&self.playlist, index, mods.control, mods.shift);
            w.focus(&self.focus, cx);
            cx.notify();
        }
        true
    }

    pub(super) fn select_playlist(&mut self, all: bool, w: &mut Window, cx: &mut Context<Self>) {
        if !self.playlist_options.explorer() && self.selected.is_none() {
            self.playlist_selection.all(&self.playlist, all);
            self.show(Panel::Playlist, w, cx);
        }
    }

    fn can_change_playlist(&mut self) -> bool {
        if self.session.opening != Opening::Idle
            || !matches!(self.services.engine.state().load, 0 | 2)
        {
            self.show_notice("Wait until the player finishes opening or closing media.".into());
            return false;
        }
        self.selected.is_none() && self.playlist_options.valid && self.panel.playlist_menu()
    }

    pub(super) fn review_playlist_delete(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.panel, Panel::Playlist | Panel::PlaylistItem)
            || self.playlist_selection.len() == 0
            || self.playlist_options.explorer()
            || !self.can_change_playlist()
        {
            return;
        }
        let ids = self.playlist_selection.ids.iter().copied().collect();
        match self
            .services
            .engine
            .review_delete(self.playlist_options.tab_id, ids)
        {
            Ok(review) => {
                self.deletion = Some(review);
                self.show(Panel::DeletePlaylistFiles, w, cx);
            }
            Err(reason) => self.show_notice(reason.into()),
        }
    }

    pub(super) fn confirm_playlist_delete(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.panel != Panel::DeletePlaylistFiles {
            return;
        }
        if !self.can_change_playlist() {
            self.show(Panel::Playlist, w, cx);
            return;
        }
        let Some(review) = self.deletion.take() else {
            return;
        };
        let ids = self.playlist_selection.ids.iter().copied().collect();
        let result = self
            .services
            .engine
            .confirm_delete(review, self.playlist_options.tab_id, ids);
        match result {
            Ok((closed, failed)) => {
                if closed {
                    self.retire_file(w);
                }
                self.show(Panel::Playlist, w, cx);
                if closed
                    && failed == 0
                    && let Some(id) = self.playlist_selection.single()
                {
                    self.dispatch(Command::PlayItem(id), w, cx);
                }
                if failed != 0 {
                    let noun = if failed == 1 { "file" } else { "files" };
                    self.show_notice(format!(
                        "Removed playlist entries. Windows could not delete {failed} {noun}."
                    ));
                }
            }
            Err(reason) => {
                self.show(Panel::Playlist, w, cx);
                self.show_notice(reason.into());
            }
        }
    }

    pub(super) fn save_playlist_label(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.panel != Panel::RenamePlaylistItem || !self.can_change_playlist() {
            return;
        }
        if let Some(id) = self.playlist_item {
            let label = &self.playlist_label.read(cx).content;
            if let Err(reason) =
                self.services
                    .engine
                    .playlist_rename(self.playlist_options.tab_id, id, label)
            {
                self.show_notice(reason.into());
            }
        }
        self.show(Panel::Playlist, w, cx);
    }

    pub(super) fn reveal_playlist_item(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.panel == Panel::PlaylistItem
            && let Some(id) = self.playlist_item
        {
            if !self
                .services
                .engine
                .playlist_reveal(self.playlist_options.tab_id, id)
            {
                self.show_notice("Could not show this file in Explorer.".into());
            }
            self.show(Panel::Playlist, w, cx);
        }
    }

    pub(super) fn paste_playlist(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_change_playlist() || self.playlist_options.explorer() {
            return;
        }
        if !self
            .services
            .engine
            .playlist_paste(self.playlist_options.tab_id)
        {
            self.show_notice("No playlist entries could be added from the clipboard.".into());
        }
        self.show(Panel::Playlist, w, cx);
    }

    pub(super) fn edit_playlist(&mut self, action: u32, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_change_playlist()
            || (action == 12 && self.panel != Panel::ClearPlaylist)
            || (matches!(action, 20 | 21) && self.panel != Panel::PlaylistItem)
        {
            return;
        }
        let result = if action == 13 {
            if self.playlist_selection.len() == 0 || !self.playlist_options.allows(13) {
                return;
            }
            let ids: Vec<_> = self.playlist_selection.ids.iter().copied().collect();
            self.services
                .engine
                .playlist_remove(self.playlist_options.tab_id, &ids)
        } else {
            self.services
                .engine
                .playlist_edit(self.playlist_options, action, self.playlist_item)
        };
        let target = match result {
            Ok(closed) => {
                if closed {
                    if w.is_fullscreen() && self.state.exit_end != 0 {
                        w.toggle_fullscreen();
                    }
                    self.retire_file(w);
                }
                if matches!(action, 9 | 14..=19) {
                    self.playlist_options = self.services.engine.playlist_options();
                    if action == 18 {
                        self.clear_playlist_search(cx);
                    }
                    self.panel
                } else {
                    Panel::Playlist
                }
            }
            Err(message) => {
                self.show_notice(message.into());
                Panel::Playlist
            }
        };
        self.show(target, w, cx);
    }

    pub(super) fn copy_playlist_path(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.panel, Panel::Playlist | Panel::PlaylistItem) || self.selected.is_some() {
            return;
        }
        let copied = if !self.playlist_options.explorer() {
            let ids: Vec<_> = self.playlist_selection.ids.iter().copied().collect();
            self.services
                .engine
                .playlist_copy(self.playlist_options.tab_id, &ids)
        } else if let Some(id) = self.playlist_selection.single()
            && let Some(path) = self.playlist_paths.get(&id)
            && self.services.engine.playlist_options().tab_id == self.playlist_options.tab_id
            && let Some((_, _, _, directory)) = self.playlist.iter().find(|row| row.0 == id)
            && PlaylistOptions::path(self.services.engine.item_path(id), *directory).as_ref()
                == Some(path)
        {
            cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
            true
        } else {
            false
        };
        if copied {
            self.show_notice(
                if self.playlist_selection.len() > 1 {
                    "Paths copied."
                } else {
                    "Path copied."
                }
                .into(),
            );
        } else {
            self.show_notice("This item has no available path.".into());
        }
        self.show(Panel::Playlist, w, cx);
    }
}
