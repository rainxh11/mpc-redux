//! A separate, short-lived menu keeps the player hidden for transport commands.
use super::{
    Action, Command, Panel, PlaybackMenu, Player, State, Theme,
    panels::{MenuRow, icon, shortcut_hint},
    prefs,
};
use gpui::{prelude::*, *};
use mpc_typography::{Type, Typeset};

const TITLE: &str = "MPC-REDUX tray menu";
const ROW_HEIGHT: f32 = 34.;

type Item = (&'static str, String, String, Option<Command>);
type Dispatch = Box<dyn FnOnce(Option<Command>, &mut App)>;

fn items(
    state: &State,
    playback: &PlaybackMenu,
    keys: &[prefs::Shortcut],
    root: Vec<MenuRow>,
) -> Vec<Item> {
    let mut rows = Vec::with_capacity(root.len() + 5);
    rows.push(("restore", "Show player".into(), String::new(), None));
    if state.load == 2 {
        let play = if state.play == 2 {
            (888, "pause", "Pause")
        } else {
            (887, "play", "Play")
        };
        for (id, icon, label) in [play, (890, "stop", "Stop")] {
            if playback.allows(id) {
                rows.push((
                    icon,
                    label.into(),
                    shortcut_hint(keys, &id.to_string()),
                    Some(Command::Playback(id)),
                ));
            }
        }
    }
    let (icon, label) = if state.muted != 0 {
        ("volume", "Unmute")
    } else {
        ("mute", "Mute")
    };
    rows.push((
        icon,
        label.into(),
        shortcut_hint(keys, "909"),
        Some(Command::Ui(Action::ToggleMute)),
    ));
    rows.extend(
        root.into_iter()
            .map(|(icon, label, hint, cmd)| (icon, label, hint, Some(cmd))),
    );
    rows.push((
        "close",
        "Exit".into(),
        shortcut_hint(keys, "816"),
        Some(Command::Ui(Action::Close)),
    ));
    rows
}

pub(super) fn open(
    player: &Player,
    w: &mut Window,
    cx: &mut Context<Player>,
) -> Task<anyhow::Result<WindowHandle<TrayMenu>>> {
    let store = player.services.prefs.read(cx);
    let keys = &store.snapshot().shortcuts;
    let theme = store.themes().menu.clone();
    let rows = items(
        &player.state,
        &player.services.engine.playback_menu(),
        keys,
        player.root_rows(Panel::More, keys),
    );
    let parent = w.window_handle();
    let player = cx.weak_entity();
    let display_id = w.display(cx).map(|d| d.id());
    let options = WindowOptions {
        display_id,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            display_id,
            size(
                px(336.),
                px((ROW_HEIGHT * rows.len() as f32 + 14.).min(620.)),
            ),
            cx,
        ))),
        titlebar: Some(TitlebarOptions {
            appears_transparent: true,
            ..Default::default()
        }),
        window_background: WindowBackgroundAppearance::Transparent,
        kind: WindowKind::PopUp,
        show: false,
        focus: false,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    cx.open_window(options, move |w, cx| {
        let dispatch: Dispatch = Box::new(move |command, cx| {
            let _ = parent.update(cx, |_, w, cx| {
                let _ = player.update(cx, |player, cx| player.tray_action(command, w, cx));
            });
        });
        // GPUI must register the popup before Windows delivers resize and
        // activation events. Native placement clips to the tray work area.
        let count = rows.len();
        let menu = cx.new(|cx| TrayMenu::new(rows, theme, dispatch, w, cx));
        w.defer(cx, move |w, cx| {
            if !cx.windows().contains(&parent) || !super::present_tray(w, count) {
                w.remove_window();
            }
        });
        menu
    })
}

pub(super) struct TrayMenu {
    dispatch: Option<Dispatch>,
    theme: Theme,
    rows: Vec<Item>,
    focus: FocusHandle,
    cursor: Option<usize>,
    scroll: ScrollHandle,
}

fn move_cursor(key: &str, cursor: Option<usize>, count: usize, page: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    match (key, cursor) {
        ("home", _) | ("down" | "pagedown", None) => Some(0),
        ("end", _) | ("up" | "pageup", None) => Some(last),
        ("down", Some(i)) => Some((i + 1) % count),
        ("up", Some(i)) => Some(i.checked_sub(1).unwrap_or(last)),
        ("pageup", Some(i)) => Some(i.saturating_sub(page)),
        ("pagedown", Some(i)) => Some((i + page).min(last)),
        _ => None,
    }
}

impl TrayMenu {
    fn new(
        rows: Vec<Item>,
        theme: Theme,
        dispatch: Dispatch,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        w.set_window_title(TITLE);
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        cx.observe_window_activation(w, |this, w, cx| {
            if !w.is_window_active() {
                this.close(w, cx);
            }
        })
        .detach();
        Self {
            dispatch: Some(dispatch),
            theme,
            rows,
            focus,
            cursor: None,
            scroll: ScrollHandle::new(),
        }
    }

    pub(super) fn close(&mut self, w: &mut Window, _: &mut Context<Self>) {
        self.dispatch = None;
        w.remove_window();
    }

    fn choose(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(dispatch) = self.dispatch.take() {
            let command = self.rows[index].3.clone();
            self.close(w, cx);
            // Release the popup before restoring the player or opening a dialog.
            cx.defer(move |cx| dispatch(command, cx));
        }
    }

    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = match event.keystroke.key.as_str() {
            "tab" if event.keystroke.modifiers == Modifiers::shift() => "up",
            _ if event.keystroke.modifiers.modified() => return,
            "tab" => "down",
            key => key,
        };
        match key {
            "escape" | "left" => self.close(w, cx),
            "enter" | "space" | "right" => {
                if !event.is_held
                    && let Some(i) = self.cursor
                    && (key != "right" || matches!(self.rows[i].3, Some(Command::Show(_))))
                {
                    self.choose(i, w, cx);
                }
            }
            _ => {
                let page = (self.scroll.bounds().size.height / px(ROW_HEIGHT)).floor() as usize;
                let Some(i) = move_cursor(key, self.cursor, self.rows.len(), page.max(1)) else {
                    return;
                };
                self.cursor = Some(i);
                // Show player and Exit stay pinned above and below the scroll area.
                self.scroll
                    .scroll_to_item(i.saturating_sub(1).min(self.rows.len() - 3));
                cx.notify();
            }
        }
        cx.stop_propagation();
        w.prevent_default();
    }

    fn row(&self, i: usize, cx: &Context<Self>) -> Stateful<Div> {
        let t = &self.theme;
        let (image, label, hint, command) = &self.rows[i];
        let selected = self.cursor == Some(i);
        div()
            .id(("tray-item", i))
            .role(Role::MenuItem)
            .aria_label(label.clone())
            .aria_selected(selected)
            .flex()
            .items_center()
            .flex_none()
            .w_full()
            .h(px(ROW_HEIGHT))
            .px(px(9.))
            .gap(px(9.))
            .rounded(px(6.))
            .cursor_pointer()
            .when(selected, |s| {
                s.aria_active_descendant()
                    .bg(rgb(t.accent).opacity(0.16))
                    .text_color(rgb(t.accent))
            })
            .child(icon(image, t.accent, 17.))
            .child(div().flex_1().min_w_0().truncate().child(label.clone()))
            .when(!hint.is_empty(), |row| {
                row.child(
                    div()
                        .typeset(Type::Help)
                        .text_color(rgb(t.muted))
                        .max_w(relative(0.43))
                        .truncate()
                        .child(hint.clone()),
                )
            })
            .when(matches!(command, Some(Command::Show(_))), |row| {
                row.child(icon("chevron-right", t.muted, 14.))
            })
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if this.cursor != Some(i) {
                    this.cursor = Some(i);
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, w, cx| this.choose(i, w, cx)))
    }
}

impl Render for TrayMenu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = &self.theme;
        let last = self.rows.len() - 1;
        let scroll = self.scroll.clone();
        let ink = rgb(t.text).opacity(0.33);
        div()
            .id("tray-menu")
            .role(Role::Menu)
            .aria_label(TITLE)
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .on_mouse_down_out(cx.listener(|this, _, w, cx| this.close(w, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, w, cx| this.close(w, cx)),
            )
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .rounded(px(10.))
            .border_1()
            .border_color(rgb(t.edge))
            .p(px(6.))
            .bg(rgb(t.panel))
            .text_color(rgb(t.text))
            .typeset(Type::Label)
            .child(self.row(0, cx).typeset(Type::GroupHeading))
            .child(
                div()
                    .id("tray-actions")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .on_scroll(cx.listener(|this, _, _, cx| {
                        if this.cursor.take().is_some() {
                            cx.notify();
                        }
                    }))
                    .children((1..last).map(|i| self.row(i, cx))),
            )
            .child(self.row(last, cx).border_t_1().border_color(rgb(t.edge)))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, _| {
                        let max = scroll.max_offset().y;
                        let viewport = scroll.bounds();
                        let height = viewport.size.height;
                        if max > px(0.) && height > px(24.) {
                            let thumb = (height * (height / (height + max))).max(px(24.));
                            let offset =
                                (height - thumb) * (-scroll.offset().y / max).clamp(0., 1.);
                            let rect = Bounds::new(
                                point(bounds.left(), viewport.top() + offset),
                                size(bounds.size.width, thumb),
                            );
                            w.paint_quad(fill(rect, ink).corner_radii(px(1.5)));
                        }
                    },
                )
                .absolute()
                .right(px(2.))
                .top_0()
                .bottom_0()
                .w(px(3.)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Command, Panel, PlaybackMenu, State, TrayMenu, items, prefs};
    use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px, size};
    use std::{cell::RefCell, rc::Rc};

    #[test]
    fn tray_keeps_every_root_command_and_only_offers_available_transport_actions() {
        let mut state = State {
            load: 2,
            play: 2,
            muted: 1,
            ..Default::default()
        };
        let mut playback = PlaybackMenu {
            commands: vec![887, 888, 890],
            ..Default::default()
        };
        let root = vec![
            (
                "disc",
                "DVD navigation".into(),
                String::new(),
                Command::Show(Panel::Disc),
            ),
            (
                "previous",
                "Previous".into(),
                "PgUp".into(),
                Command::Ui(Action::Previous),
            ),
            (
                "settings",
                "Settings".into(),
                "O".into(),
                Command::Ui(Action::Settings),
            ),
        ];
        let rows = items(&state, &playback, &[], root.clone());
        assert_eq!(rows.len(), root.len() + 5);
        assert!(rows[0].3.is_none());
        assert!(matches!(rows[1].3, Some(Command::Playback(888))));
        assert!(matches!(rows[2].3, Some(Command::Playback(890))));
        assert_eq!(rows[3].1, "Unmute");
        assert!(matches!(rows[3].3, Some(Command::Ui(Action::ToggleMute))));
        for (row, (image, label, hint, command)) in rows[4..].iter().zip(root) {
            assert!(row == &(image, label, hint, Some(command)));
        }
        assert!(matches!(
            rows.last().unwrap().3,
            Some(Command::Ui(Action::Close))
        ));
        state.play = 1;
        playback.commands.retain(|id| *id != 890);
        let rows = items(&state, &playback, &[], vec![]);
        assert!(matches!(rows[1].3, Some(Command::Playback(887))));
        assert_eq!(rows.len(), 4);
        let idle = items(&State::default(), &playback, &[], vec![]);
        assert_eq!(idle.len(), 3);
        assert_eq!(idle[1].1, "Mute");
    }

    #[test]
    fn small_tray_scrolls_to_the_chosen_command_and_dismisses_before_dispatch() {
        let mut app = TestAppContext::single();
        app.add_empty_window();
        let sent = Rc::new(RefCell::new(Vec::new()));
        let open = |app: &mut TestAppContext| {
            let sent = sent.clone();
            app.open_window(size(px(336.), px(184.)), |w, cx| {
                let root = (0..24)
                    .map(|i| {
                        (
                            "video",
                            format!("Video {i}"),
                            String::new(),
                            Command::Video(i),
                        )
                    })
                    .collect();
                TrayMenu::new(
                    items(&State::default(), &PlaybackMenu::default(), &[], root),
                    prefs::THEMES[0].clone(),
                    Box::new(move |command, cx| {
                        assert_eq!(cx.windows().len(), 1);
                        sent.borrow_mut().push(command);
                    }),
                    w,
                    cx,
                )
            })
        };

        let menu = open(&mut app);
        app.simulate_keystrokes(menu.into(), "end escape");
        assert_eq!(app.windows().len(), 1);
        assert!(sent.borrow().is_empty());

        let menu = open(&mut app);
        let scroll = menu
            .update(&mut app, |this, _, _| this.scroll.clone())
            .unwrap();
        let mut visual = VisualTestContext::from_window(menu.into(), &app);
        visual.simulate_keystrokes("end up");
        visual.update(|w, cx| w.draw(cx).clear(cx));
        assert!(scroll.offset().y < px(0.));
        visual.simulate_keystrokes("enter");
        assert!(matches!(sent.take().as_slice(), [Some(Command::Video(23))]));

        let menu = open(&mut app);
        let mut visual = VisualTestContext::from_window(menu.into(), &app);
        visual.simulate_click(point(px(120.), px(58.)), Modifiers::default());
        assert!(matches!(
            sent.take().as_slice(),
            [Some(Command::Ui(Action::ToggleMute))]
        ));
    }
}
