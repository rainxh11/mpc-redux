use super::{Command, Panel, Player};
use gpui::{Context, KeyDownEvent, Modifiers, ScrollHandle, Window};

impl Panel {
    pub(super) fn uses_menu_keys(self) -> bool {
        !self.editing()
            && !matches!(
                self,
                Self::None | Self::Playlist | Self::DeletePlaylistFiles
            )
    }
}

struct Row {
    command: Command,
    label: String,
    // Headings occupy children, and the fixed caption footer is outside the scroll area.
    child: Option<usize>,
}

#[derive(Default)]
pub(super) struct MenuKeys {
    pub(super) scroll: ScrollHandle,
    rows: Vec<Row>,
    count: usize,
    focused: Option<usize>,
    reveal: bool,
    parents: Vec<Panel>,
}

impl MenuKeys {
    pub(super) fn transition(&mut self, from: Panel, to: Panel) -> Self {
        // Choosers without a Back row return to their actual parent. A
        // shortcut invoked outside a menu should dismiss directly on Left.
        use super::Step;
        use Panel::*;
        let mut parents = std::mem::take(&mut self.parents);
        if let Some(index) = parents.iter().position(|&panel| panel == to) {
            // Cancel and completed actions can return several levels at once.
            parents.truncate(index);
        } else {
            match (from, to) {
                (_, None | More | Short | Clock | TorrentLimit) => parents.clear(),
                // Refreshes and the two input modes are the same navigation level.
                _ if from == to => {}
                (GoTime | GoFrame, GoTime | GoFrame) => {}
                // F2 opens Rename directly, but Cancel opens the item menu.
                (RenamePlaylistItem, PlaylistItem) if parents.last() == Some(&Playlist) => {}
                (More | Short, _)
                | (Tools, AfterPlayback | Presets)
                | (Renderer, Stereo | ResetRenderer)
                | (VideoFrame, AspectRatio | PanScan)
                | (View, WindowSize | OnTop)
                | (
                    Playlist,
                    PlaylistItem | PlaylistOptions | RenamePlaylistItem | DeletePlaylistFiles,
                )
                | (PlaylistItem, RenamePlaylistItem | DeletePlaylistFiles)
                | (PlaylistOptions, ClearPlaylist)
                | (Audio, AudioControls)
                | (Captions, SubtitleControls | Online(Step::Query))
                | (Online(_), Online(_))
                | (Recent, ClearHistory) => parents.push(from),
                // A different shortcut replaces the current menu.
                _ => parents.clear(),
            }
        }
        Self {
            parents,
            ..Default::default()
        }
    }

    pub(super) fn player_root(&self) -> Option<Panel> {
        self.parents.first().copied().filter(|p| matches!(p, Panel::More | Panel::Short))
    }

    pub(super) fn parent(&self) -> Option<Panel> {
        self.parents.last().copied()
    }

    // Register the exact rendered commands, including conditional and async
    // choices. An index alone could silently switch the target of Enter.
    pub(super) fn row(&mut self, command: &Command, label: &str, child: Option<usize>) -> bool {
        let index = self.count;
        self.count += 1;
        if let Some(row) = self.rows.get_mut(index) {
            if row.command != *command || row.label != label {
                if self.focused == Some(index) {
                    self.focused = None;
                }
                row.command = command.clone();
                label.clone_into(&mut row.label);
            }
            row.child = child;
        } else {
            self.rows.push(Row {
                command: command.clone(),
                label: label.to_owned(),
                child,
            });
        }
        self.focused == Some(index)
    }

    pub(super) fn finish(&mut self) {
        self.rows.truncate(self.count);
        self.focused = self.focused.filter(|&i| i < self.count);
        self.count = 0;
    }

    pub(super) fn focus_rate(&mut self) {
        self.focused = self.rows.iter().position(|r| r.command == Command::RateStep(0));
        self.reveal = false;
    }

    pub(super) fn clear_focus(&mut self) {
        self.focused = None;
        self.reveal = false;
    }

    // Dashboard controls are nested inside grids. Reveal the focused control
    // once on navigation, without trapping later wheel scrolling on that row.
    pub(super) fn take_reveal(&mut self) -> bool {
        std::mem::take(&mut self.reveal)
    }

    fn page_size(&self) -> usize {
        let visible = self.scroll.top_item()..=self.scroll.bottom_item();
        self.rows
            .iter()
            .filter(|row| row.child.is_some_and(|i| visible.contains(&i)))
            .count()
            .saturating_sub(1)
            .max(1)
    }

    fn press(&mut self, key: &str, held: bool) -> Option<Command> {
        // The rate readout doubles as a reset button. Adjust it in place
        // with the horizontal arrows, including held-key repeats.
        if let Some(i) = self.focused
            && matches!(self.rows.get(i)?.command, Command::RateStep(_))
        {
            match key {
                "left" => return Some(Command::RateStep(-1)),
                "right" => return Some(Command::RateStep(1)),
                _ => {}
            }
        }
        if held && matches!(key, "enter" | "left" | "right" | "escape") {
            return None;
        }
        match key {
            "escape" => return Some(Command::Show(Panel::None)),
            "left" => return Some(Command::Show(self.parent().unwrap_or(Panel::None))),
            "enter" => return Some(self.rows.get(self.focused?)?.command.clone()),
            "right" => {
                let index = self.focused?;
                if let Command::Show(panel) = self.rows.get(index)?.command
                    && Some(panel) != self.parent()
                    && panel != Panel::None
                {
                    return Some(Command::Show(panel));
                }
                return None;
            }
            _ => {}
        }
        let last = self.rows.len().checked_sub(1)?;
        let index = match (key, self.focused) {
            ("home", _) | ("down" | "pagedown", None) => 0,
            ("end", _) | ("up" | "pageup", None) => last,
            ("up", Some(i)) => i.checked_sub(1).unwrap_or(last),
            ("down", Some(i)) => (i + 1) % self.rows.len(),
            ("pageup", Some(i)) => i.saturating_sub(self.page_size()),
            ("pagedown", Some(i)) => (i + self.page_size()).min(last),
            _ => return None,
        };
        self.focused = Some(index);
        self.reveal = true;
        if let Some(child) = self.rows[index].child {
            self.scroll.scroll_to_item(child);
        }
        None
    }
}

// Match the fixed Back control; the root player keeps its configured mouse binding.
pub(super) fn mouse_back(action: i32, parent: Option<Panel>) -> Option<Command> {
    (action == 5).then_some(parent).flatten().map(Command::Show)
}

fn navigation(key: &str, mods: Modifiers) -> Option<&str> {
    match key {
        "tab" if mods == Modifiers::shift() => Some("up"),
        _ if mods.modified() => None,
        "tab" => Some("down"),
        "up" | "down" | "left" | "right" | "home" | "end" | "pageup" | "pagedown" | "enter"
        | "escape" => Some(key),
        _ => None,
    }
}

impl Player {
    pub(super) fn menu_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if e.keystroke.key == "left"
            && e.keystroke.modifiers == Modifiers::alt()
            && (self.panel.editing() || self.playlist_search_focused(w, cx))
            && let Some(parent) = self.menu_keys.parent()
        {
            cx.stop_propagation();
            w.prevent_default();
            if !e.is_held {
                self.dispatch(Command::Show(parent), w, cx);
            }
            return;
        }
        let Some(key) = navigation(&e.keystroke.key, e.keystroke.modifiers) else {
            return;
        };
        // The playlist owns selection keys, and Left still moves the caret
        // inside its search field. Never intercept arrow keys in editors.
        if !self.panel.uses_menu_keys()
            && !(key == "left"
                && self.menu_keys.parent().is_some()
                && matches!(self.panel, Panel::Playlist | Panel::DeletePlaylistFiles)
                && !self.playlist_search_focused(w, cx))
        {
            return;
        }
        // Consume even a no-op before a focused button or native accelerator
        // can treat the same key as a second action.
        cx.stop_propagation();
        w.prevent_default();
        self.wake();
        w.focus(&self.focus, cx);
        if let Some(command) = self.menu_keys.press(key, e.is_held) {
            self.dispatch(command, w, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn side_button_uses_only_the_current_parent() {
        assert!(matches!(mouse_back(5, Some(Panel::Tools)), Some(Command::Show(Panel::Tools))));
        assert!(matches!(mouse_back(5, Some(Panel::Short)), Some(Command::Show(Panel::Short))));
        assert!(mouse_back(5, None).is_none());
        assert!(mouse_back(6, Some(Panel::Tools)).is_none());
        assert!(mouse_back(3, Some(Panel::Tools)).is_none());
    }

    fn items(menu: &mut MenuKeys, ids: &[usize]) {
        for (i, id) in ids.iter().enumerate() {
            menu.row(&Command::Video(*id), "Movie", Some(i + 1));
        }
        menu.finish();
    }

    #[test]
    fn back_returns_one_level_for_both_context_menus_and_nested_panels() {
        use super::super::Step;
        use Panel::*;
        for root in [More, Short] {
            for route in [
                &[Audio, AudioControls][..],
                &[Captions, SubtitleControls],
                &[
                    Captions,
                    Online(Step::Query),
                    Online(Step::Titles),
                    Online(Step::Languages),
                    Online(Step::Releases),
                    Online(Step::Files),
                ],
                &[VideoTracks],
                &[Volume],
                &[Repeat],
                &[Link],
                &[OpenDisc],
                &[Disc],
                &[Panel::Files],
                &[Export],
                &[JumpTo],
                &[GoFrame],
                &[GoTime],
                &[Favorites],
                &[Recent, ClearHistory],
                &[Tools, Presets],
                &[Tools, AfterPlayback],
                &[Renderer, Stereo],
                &[Renderer, ResetRenderer],
                &[VideoFrame, AspectRatio],
                &[VideoFrame, PanScan],
                &[View, WindowSize],
                &[View, OnTop],
                &[Playlist, PlaylistOptions, ClearPlaylist],
                &[Playlist, PlaylistItem, DeletePlaylistFiles],
                &[Playlist, PlaylistItem, RenamePlaylistItem],
                &[Playlist, RenamePlaylistItem],
                &[Playlist, DeletePlaylistFiles],
            ] {
                let mut menu = MenuKeys::default();
                let mut current = root;
                for &child in route {
                    menu = menu.transition(current, child);
                    assert!(menu.parent() == Some(current));
                    current = child;
                }
                for &parent in route.iter().rev().skip(1).chain([&root]) {
                    assert!(menu.press("enter", false).is_none());
                    assert!(menu.press("left", false) == Some(Command::Show(parent)));
                    menu.row(&Command::Show(parent), "Back", Option::None);
                    menu.finish();
                    menu.press("home", false);
                    assert!(menu.press("right", false).is_none());
                    assert!(menu.press("enter", false) == Some(Command::Show(parent)));
                    menu = menu.transition(current, parent);
                    current = parent;
                }
                assert!(menu.parent().is_none());
                assert!(menu.press("left", false) == Some(Command::Show(None)));
            }
        }
    }

    #[test]
    fn refresh_mode_change_cancel_and_dismiss_do_not_leave_stale_parents() {
        use Panel::*;
        let mut menu = MenuKeys::default().transition(More, GoTime);
        menu = menu.transition(GoTime, GoFrame);
        menu = menu.transition(GoFrame, GoFrame);
        assert!(menu.parents == [More]);
        menu = menu.transition(GoFrame, None);
        for direct in [
            Audio,
            Captions,
            JumpTo,
            Files,
            AfterPlayback,
            Recent,
            Playlist,
            Clock,
            TorrentLimit,
        ] {
            menu = menu.transition(None, direct);
            assert!(menu.parent().is_none());
            menu = menu.transition(direct, None);
        }
        menu = menu.transition(Short, Playlist);
        menu = menu.transition(Playlist, RenamePlaylistItem);
        menu = menu.transition(RenamePlaylistItem, PlaylistItem);
        assert!(menu.parents == [Short, Playlist]);
        menu = menu.transition(PlaylistItem, DeletePlaylistFiles);
        menu = menu.transition(DeletePlaylistFiles, Playlist);
        assert!(menu.parents == [Short]);
        menu = menu.transition(Playlist, Audio);
        assert!(menu.parent().is_none());
        menu = menu.transition(Audio, AudioControls);
        assert!(menu.parents == [Audio]);
        menu = menu.transition(AudioControls, More);
        assert!(menu.parent().is_none());
    }

    #[test]
    fn rate_adjustment_keeps_menu_navigation_and_reset_available() {
        let mut menu = MenuKeys::default();
        menu.row(&Command::RateStep(0), "Normal speed", None);
        menu.row(&Command::Playback(891), "Next frame", None);
        menu.finish();
        menu.focus_rate();
        assert!(menu.press("left", false) == Some(Command::RateStep(-1)));
        assert!(menu.press("right", true) == Some(Command::RateStep(1)));
        assert!(menu.press("enter", false) == Some(Command::RateStep(0)));
        menu.press("down", false);
        assert!(menu.press("enter", false) == Some(Command::Playback(891)));
        assert!(menu.press("left", false) == Some(Command::Show(Panel::None)));
    }

    #[test]
    fn only_unmodified_navigation_and_reverse_tab_are_local() {
        for panel in [
            Panel::None,
            Panel::Link,
            Panel::GoTime,
            Panel::GoFrame,
            Panel::Playlist,
            Panel::RenamePlaylistItem,
            Panel::DeletePlaylistFiles,
        ] {
            assert!(!panel.uses_menu_keys());
        }
        for panel in [
            Panel::Short,
            Panel::More,
            Panel::Files,
            Panel::PlaylistOptions,
            Panel::PlaylistItem,
            Panel::Captions,
            Panel::Audio,
            Panel::AudioControls,
            Panel::SubtitleControls,
            Panel::ResetRenderer,
        ] {
            assert!(panel.uses_menu_keys());
        }
        assert_eq!(navigation("tab", Modifiers::default()), Some("down"));
        assert_eq!(navigation("tab", Modifiers::shift()), Some("up"));
        for key in [
            "up", "down", "home", "end", "pageup", "pagedown", "left", "right", "enter", "escape",
        ] {
            assert_eq!(navigation(key, Modifiers::default()), Some(key));
            assert_eq!(navigation(key, Modifiers::shift()), None);
            assert_eq!(navigation(key, Modifiers::control()), None);
        }
        assert_eq!(navigation("space", Modifiers::default()), None);
        for key in ["s", "f11", "f12"] {
            assert_eq!(navigation(key, Modifiers::default()), None);
        }
    }

    #[test]
    fn no_default_activation_or_repeated_actions_even_when_the_only_row_is_destructive() {
        let mut menu = MenuKeys::default();
        for key in [
            "enter", "right", "down", "up", "home", "end", "pagedown", "pageup",
        ] {
            assert!(menu.press(key, false).is_none());
        }
        menu.row(&Command::PlaylistEdit(12), "Clear playlist", Some(1));
        menu.finish();
        assert!(menu.press("enter", false).is_none());
        menu.press("down", false);
        assert!(menu.press("right", false).is_none());
        for key in ["enter", "right", "left", "escape"] {
            assert!(menu.press(key, true).is_none());
        }
        assert!(matches!(
            menu.press("enter", false),
            Some(Command::PlaylistEdit(12))
        ));
    }

    #[test]
    fn movement_wraps_and_includes_fixed_actions_after_the_last_scrollable_row() {
        let mut menu = MenuKeys::default();
        menu.row(&Command::Video(1), "First", Some(0));
        menu.row(&Command::Video(2), "Second", Some(2));
        menu.row(&Command::Resync, "Timing", None);
        menu.finish();
        assert_eq!(menu.rows[1].child, Some(2)); // child 1 is a section heading
        for (key, index) in [
            ("up", 2),
            ("down", 0),
            ("end", 2),
            ("pagedown", 2),
            ("pageup", 1),
            ("home", 0),
            ("pageup", 0),
            ("up", 2),
        ] {
            assert!(menu.press(key, false).is_none());
            assert_eq!(menu.focused, Some(index));
        }
        assert!(matches!(menu.press("enter", false), Some(Command::Resync)));
    }

    #[test]
    fn insertion_removal_reordering_and_reused_native_ids_do_not_retarget_enter() {
        let mut menu = MenuKeys::default();
        items(&mut menu, &[2, 3]);
        menu.press("end", false);
        items(&mut menu, &[2, 3, 4]);
        assert!(matches!(
            menu.press("enter", false),
            Some(Command::Video(3))
        ));
        for next in [&[1, 2, 3, 4][..], &[2, 1, 3, 4], &[2]] {
            items(&mut menu, next);
            assert!(menu.press("enter", false).is_none());
            menu.press("home", false);
            menu.press("down", false);
        }
        menu.row(&Command::Video(2), "Different movie", Some(0));
        menu.finish();
        assert!(menu.press("enter", false).is_none());
    }

    #[test]
    fn recent_confirmation_requires_new_input_and_keeps_the_menu_origin() {
        for panel in [Panel::Recent, Panel::Favorites, Panel::ClearHistory] {
            assert!(panel.uses_menu_keys());
        }
        let mut menu = MenuKeys::default().transition(Panel::More, Panel::Recent);
        menu.row(
            &Command::Show(Panel::ClearHistory),
            "Clear history",
            Some(0),
        );
        menu.finish();
        menu.press("down", false);
        assert!(matches!(
            menu.press("right", false),
            Some(Command::Show(Panel::ClearHistory))
        ));
        menu = menu.transition(Panel::Recent, Panel::ClearHistory);
        menu.row(&Command::Show(Panel::Recent), "Cancel", Some(0));
        menu.row(&Command::ConfirmClearHistory, "Clear history", Some(2));
        menu.finish();
        assert!(menu.press("enter", false).is_none());
        menu.press("end", false);
        assert!(menu.press("enter", true).is_none());
        assert!(matches!(
            menu.press("enter", false),
            Some(Command::ConfirmClearHistory)
        ));
        assert!(matches!(
            menu.press("left", false),
            Some(Command::Show(Panel::Recent))
        ));
        menu = menu.transition(Panel::ClearHistory, Panel::Recent);
        assert!(matches!(
            menu.press("left", false),
            Some(Command::Show(Panel::More))
        ));
        menu = menu.transition(Panel::None, Panel::Favorites);
        assert!(matches!(
            menu.press("left", false),
            Some(Command::Show(Panel::None))
        ));
    }

    #[test]
    fn left_follows_back_and_origin_while_escape_always_dismisses() {
        let mut menu = MenuKeys::default().transition(Panel::Short, Panel::Audio);
        menu.row(
            &Command::Show(Panel::AudioControls),
            "Audio controls",
            Some(0),
        );
        menu.finish();
        menu.press("down", false);
        assert!(matches!(
            menu.press("right", false),
            Some(Command::Show(Panel::AudioControls))
        ));
        menu = menu.transition(Panel::Audio, Panel::AudioControls);
        assert!(menu.press("enter", false).is_none());
        menu.row(&Command::Show(Panel::Audio), "Audio", Some(0));
        menu.finish();
        menu.press("home", false);
        assert!(menu.press("right", false).is_none());
        assert!(matches!(
            menu.press("left", false),
            Some(Command::Show(Panel::Audio))
        ));
        menu = menu.transition(Panel::AudioControls, Panel::Audio);
        assert!(matches!(
            menu.press("left", false),
            Some(Command::Show(Panel::Short))
        ));
        assert!(matches!(
            menu.press("escape", false),
            Some(Command::Show(Panel::None))
        ));
        menu = menu.transition(Panel::None, Panel::Audio);
        assert!(matches!(
            menu.press("left", false),
            Some(Command::Show(Panel::None))
        ));
    }
}
