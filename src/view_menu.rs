use super::{Command, MenuRow, Panel, Role, State, prefs, shortcut_hint};

pub(super) fn choice(state: &State, id: u32) -> Option<(Role, bool)> {
    match id {
        818..=822 => Some((Role::CheckBox, state.control_bars & (1 << (id - 818)) != 0)),
        883..=886 => Some((Role::RadioButton, state.on_top == (id - 883) as i32)),
        _ => None,
    }
}

pub(super) fn rows(
    panel: Panel,
    state: &State,
    back: Panel,
    keys: &[prefs::Shortcut],
) -> Vec<MenuRow> {
    let link = |image: &'static str, label: &str, target| -> MenuRow {
        (image, label.into(), String::new(), Command::Show(target))
    };
    let action = |id: u32, image: &'static str, label: &str| -> MenuRow {
        (
            image,
            label.into(),
            shortcut_hint(keys, &id.to_string()),
            Command::View(id),
        )
    };
    let video = state.load == 2 && state.audio_only == 0;
    match panel {
        Panel::View => {
            let mut rows = vec![link("chevron-left", "Player", back)];
            if video {
                rows.push(link("frame", "Window size", Panel::WindowSize));
            }
            // OnUpdateViewCaptionmenu labels the next action in the four-mode cycle.
            let caption = match state.caption_mode {
                0 => "Hide menu",
                1 => "Frame only",
                2 => "Hide borders",
                _ => "Show title bar and menu",
            };
            rows.extend([
                link("layers", "Always on top", Panel::OnTop),
                action(817, "window", caption),
                action(818, "timeline", "Seek bar"),
                action(819, "play", "Playback controls"),
                action(820, "about", "Information"),
                action(821, "waveform", "Statistics"),
                action(822, "clock", "Status bar"),
                action(827, "maximize", "Minimal"),
                action(828, "frame", "Compact"),
                action(829, "window", "Normal"),
            ]);
            rows
        }
        Panel::WindowSize => {
            let mut rows = vec![link("chevron-left", "Window", Panel::View)];
            if video {
                rows.extend([
                    action(832, "window", "50%"),
                    action(833, "window", "100%"),
                    action(834, "window", "200%"),
                    action(968, "frame", "Auto fit"),
                ]);
            }
            rows
        }
        Panel::OnTop => vec![
            link("chevron-left", "Window", Panel::View),
            action(883, "off", "Never"),
            action(884, "layers", "Always"),
            action(885, "play", "While playing"),
            action(886, "video", "While playing video"),
        ],
        _ => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commands(rows: &[MenuRow]) -> Vec<u32> {
        rows.iter()
            .filter_map(|row| match row.3 {
                Command::View(id) => Some(id),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn window_size_requires_video_and_back_preserves_the_player_menu() {
        for (load, audio_only, video) in [(0, 0, false), (1, 0, false), (2, 1, false), (2, 0, true)]
        {
            let state = State {
                load,
                audio_only,
                ..State::default()
            };
            for back in [Panel::More, Panel::Short] {
                let menu = rows(Panel::View, &state, back, &[]);
                assert!(matches!(menu[0].3, Command::Show(panel) if panel == back));
                assert_eq!(
                    menu.iter()
                        .any(|row| matches!(row.3, Command::Show(Panel::WindowSize))),
                    video
                );
                assert!(
                    menu.iter()
                        .any(|row| matches!(row.3, Command::Show(Panel::OnTop)))
                );
                assert_eq!(
                    commands(&menu),
                    [817, 818, 819, 820, 821, 822, 827, 828, 829]
                );
            }
            let size = rows(Panel::WindowSize, &state, Panel::Short, &[]);
            assert!(matches!(size[0].3, Command::Show(Panel::View)));
            if video {
                assert_eq!(commands(&size), [832, 833, 834, 968]);
            } else {
                assert_eq!(size.len(), 1);
            }
        }
    }

    #[test]
    fn native_bar_bits_and_topmost_modes_set_the_accessible_choices() {
        let mut state = State::default();
        for bit in 0..5 {
            state.control_bars = 1 << bit;
            for id in 818..=822 {
                assert_eq!(choice(&state, id), Some((Role::CheckBox, id == 818 + bit)));
            }
        }
        let top = rows(Panel::OnTop, &state, Panel::More, &[]);
        assert!(matches!(top[0].3, Command::Show(Panel::View)));
        assert_eq!(commands(&top), [883, 884, 885, 886]);
        for mode in 0..=3 {
            state.on_top = mode;
            for id in 883..=886 {
                assert_eq!(
                    choice(&state, id),
                    Some((Role::RadioButton, id == 883 + mode as u32))
                );
            }
        }
        for id in [817, 827, 828, 829, 832, 833, 834, 968] {
            assert!(choice(&state, id).is_none());
        }
    }

    #[test]
    fn caption_command_shows_next_mode_and_configured_shortcut() {
        let keys = [prefs::Shortcut {
            id: "817".into(),
            key: "ctrl-shift-m".into(),
            label: String::new(),
            default: String::new(),
        }];
        for (caption_mode, next) in [
            (0, "Hide menu"),
            (1, "Frame only"),
            (2, "Hide borders"),
            (3, "Show title bar and menu"),
        ] {
            let state = State {
                caption_mode,
                ..State::default()
            };
            let menu = rows(Panel::View, &state, Panel::More, &keys);
            let row = menu
                .iter()
                .find(|row| matches!(row.3, Command::View(817)))
                .unwrap();
            assert_eq!(row.1, next);
            assert_eq!(row.2, "Ctrl+Shift+M");
        }
    }
}
