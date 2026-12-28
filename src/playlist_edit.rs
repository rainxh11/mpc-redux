//! Editable playlist panels share the selected MPC-BE tab and stable item IDs.
use super::*;

impl Player {
    pub(super) fn init_playlist_search(
        search: &Entity<Input>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = search.read(cx).focus.clone();
        cx.on_focus(&focus, window, |this, w, cx| {
            this.services.engine.sync(this.state.load == 2, true, w, cx);
        })
        .detach();
        cx.on_blur(&focus, window, |this, w, cx| {
            this.services
                .engine
                .sync(this.state.load == 2, this.panel.editing(), w, cx);
        })
        .detach();
        cx.observe(search, |this, input, cx| {
            let query = input.read(cx).content.trim().to_lowercase();
            if this.playlist_query != query {
                this.playlist_query = query;
                cx.notify();
            }
        })
        .detach();
    }

    pub(super) fn read_playlist(&mut self) {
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

    pub(super) fn playlist_matches(&self, label: &str) -> bool {
        !self.search_visible()
            || self.playlist_query.is_empty()
            || label.to_lowercase().contains(&self.playlist_query)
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
        if self.panel != Panel::Playlist || !self.playlist_options.valid {
            return false;
        }
        let focused = self.playlist_search_focused(w, cx);
        let key = e.keystroke.key.as_str();
        if !e.keystroke.modifiers.modified() && key == "f3" {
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
        } else if focused && key == "enter" {
            if !e.is_held
                && !e.keystroke.modifiers.modified()
                && let Some(&(id, ..)) = self
                    .playlist
                    .iter()
                    .find(|(_, label, ..)| self.playlist_matches(label))
            {
                self.dispatch(Command::PlayItem(id), w, cx);
            }
        } else {
            // Let the focused GPUiKit input consume typing and navigation.
            return focused;
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
        true
    }

    pub(super) fn edit_playlist(&mut self, action: u32, w: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_some()
            || !self.panel.playlist_menu()
            || (action == 12 && self.panel != Panel::ClearPlaylist)
            || (matches!(action, 13 | 20 | 21) && self.panel != Panel::PlaylistItem)
        {
            return;
        }
        if self.session.opening != Opening::Idle
            || !matches!(self.services.engine.state().load, 0 | 2)
        {
            self.show_notice("Wait until the player finishes opening or closing media.".into());
            return;
        }
        let target = match self.services.engine.playlist_edit(
            self.playlist_options,
            action,
            self.playlist_item,
        ) {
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
        if self.panel == Panel::PlaylistItem
            && self.selected.is_none()
            && let Some(id) = self.playlist_item
            && let Some(path) = self.playlist_paths.get(&id)
            && self.services.engine.playlist_options().tab_id == self.playlist_options.tab_id
            && let Some((_, _, _, directory)) = self.playlist.iter().find(|row| row.0 == id)
            && PlaylistOptions::path(self.services.engine.item_path(id), *directory).as_ref()
                == Some(path)
        {
            cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
            self.show_notice("Path copied.".into());
        } else {
            self.show_notice("This item has no available path.".into());
        }
        self.show(Panel::Playlist, w, cx);
    }
}
