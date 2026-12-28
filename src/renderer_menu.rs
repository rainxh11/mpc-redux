use super::{
    Command, MenuRow, Page, Panel, RendererControls, Role, SharedString, State, prefs,
    shortcut_hint,
};

const DIAGNOSTICS: [(u32, &str, &str); 3] = [
    (1041, "frame", "Tearing test"),
    (1042, "waveform", "Display statistics"),
    (1040, "reset", "Reset statistics"),
];

pub(super) fn entry(state: &State) -> Option<MenuRow> {
    (state.load == 2 && state.audio_only == 0).then(|| {
        (
            "chip",
            "Video renderer".into(),
            String::new(),
            Command::Show(Panel::Renderer),
        )
    })
}

pub(super) fn choice(controls: &RendererControls, id: u32) -> Option<(Role, bool)> {
    let role = match id {
        1041 | 1042 | 1046 | 1053 | 1066 | 1067 | 1120 => Role::CheckBox,
        1110..=1115 => Role::RadioButton,
        _ => return None,
    };
    Some((role, controls.checked(id)))
}

pub(super) fn heading(controls: &RendererControls, id: u32) -> Option<SharedString> {
    Some(match id {
        1040..=1042 => {
            // Some renderers expose only a single statistics toggle.
            let first = DIAGNOSTICS
                .iter()
                .find(|(cmd, _, _)| controls.allows(*cmd))?;
            if first.0 != id {
                return None;
            }
            if !controls.allows(1042) {
                "Diagnostics".into()
            } else if controls.stats >= 0 {
                format!("Diagnostics · Statistics level {}", controls.stats).into()
            } else if controls.checked(1042) {
                "Diagnostics · Statistics on".into()
            } else {
                "Diagnostics · Statistics off".into()
            }
        }
        1046 => "Synchronization".into(),
        1070 => format!("Target offset {:.1} ms", controls.offset_ms).into(),
        1075 => {
            "This restores defaults for the video renderer, synchronization and subtitle rendering."
                .into()
        }
        1110 => "Output mode".into(),
        _ => return None,
    })
}

pub(super) fn rows(
    panel: Panel,
    controls: &RendererControls,
    back: Panel,
    keys: &[prefs::Shortcut],
) -> Vec<MenuRow> {
    let action = |(id, image, label): (u32, &'static str, &str)| -> Option<MenuRow> {
        if !controls.allows(id) {
            return None;
        }
        // Exclusive fullscreen uses a separate accelerator in the native command table.
        let shortcut = if id == 1046 { 1023 } else { id };
        Some((
            image,
            label.into(),
            shortcut_hint(keys, &shortcut.to_string()),
            Command::Renderer(id),
        ))
    };
    let parent = || -> MenuRow {
        (
            "chevron-left",
            "Video renderer".into(),
            String::new(),
            Command::Show(Panel::Renderer),
        )
    };
    match panel {
        Panel::Renderer => {
            let mut rows = vec![
                (
                    "chevron-left",
                    "Player".into(),
                    String::new(),
                    Command::Show(back),
                ),
                (
                    "layers",
                    "Stereo 3D".into(),
                    String::new(),
                    Command::Show(Panel::Stereo),
                ),
                (
                    "settings",
                    "Video settings".into(),
                    String::new(),
                    Command::Page(Page::Video),
                ),
            ];
            rows.extend(
                DIAGNOSTICS
                    .into_iter()
                    .chain([
                        (1046, "fullscreen", "Exclusive fullscreen"),
                        (1053, "clock", "Frame time correction"),
                        (1066, "timeline", "Vertical sync"),
                        (1067, "chip", "Internal vertical sync"),
                        // The native decrease command adds 0.5 ms to the target and vice versa.
                        (1070, "arrow-up", "Target offset +0.5 ms"),
                        (1071, "arrow-down", "Target offset -0.5 ms"),
                    ])
                    .filter_map(action),
            );
            if controls.allows(1075) {
                rows.push((
                    "reset",
                    "Reset renderer settings".into(),
                    String::new(),
                    Command::Show(Panel::ResetRenderer),
                ));
            }
            rows
        }
        Panel::ResetRenderer => {
            let mut rows = vec![parent()];
            rows.extend(action((1075, "reset", "Restore defaults")));
            rows
        }
        Panel::Stereo => {
            let mut rows = vec![parent()];
            rows.extend(
                [
                    (1110, "video", "Auto"),
                    (1111, "frame", "Mono"),
                    (1112, "layers", "Row interleaved"),
                    (1113, "layers", "Row interleaved (2×)"),
                    (1114, "layers", "Half over/under"),
                    (1115, "layers", "Over/under"),
                    (1120, "flip-horizontal", "Swap left and right"),
                ]
                .into_iter()
                .filter_map(action),
            );
            rows
        }
        _ => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commands(menu: &[MenuRow]) -> Vec<u32> {
        menu.iter()
            .filter_map(|row| match row.3 {
                Command::Renderer(id) => Some(id),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn loaded_video_always_offers_stereo_and_video_settings() {
        let mut state = State::default();
        assert!(entry(&state).is_none());
        state.load = 2;
        assert!(matches!(
            entry(&state).unwrap().3,
            Command::Show(Panel::Renderer)
        ));
        state.audio_only = 1;
        assert!(entry(&state).is_none());

        let controls = RendererControls {
            stereo: 1113,
            swapped: 1,
            ..RendererControls::default()
        };
        for back in [Panel::Short, Panel::More] {
            let menu = rows(Panel::Renderer, &controls, back, &[]);
            assert_eq!(menu.len(), 3);
            assert!(matches!(menu[0].3, Command::Show(panel) if panel == back));
            assert!(matches!(menu[1].3, Command::Show(Panel::Stereo)));
            assert!(matches!(menu[2].3, Command::Page(Page::Video)));
        }
        let stereo = rows(Panel::Stereo, &controls, Panel::Short, &[]);
        assert!(matches!(stereo[0].3, Command::Show(Panel::Renderer)));
        assert_eq!(
            commands(&stereo),
            [1110, 1111, 1112, 1113, 1114, 1115, 1120]
        );
        for id in 1110..=1115 {
            assert_eq!(choice(&controls, id), Some((Role::RadioButton, id == 1113)));
        }
        assert_eq!(choice(&controls, 1120), Some((Role::CheckBox, true)));
    }

    #[test]
    fn evr_shows_one_diagnostics_heading_and_configured_accelerators() {
        let controls = RendererControls {
            can_evr: 1,
            can_stats: 1,
            can_reset_stats: 1,
            stats: 2,
            stats_enabled: 1,
            exclusive: 1,
            ..RendererControls::default()
        };
        let keys = [("1023", "ctrl-shift-f"), ("1042", "alt-j")].map(|(id, key)| prefs::Shortcut {
            id: id.into(),
            key: key.into(),
            label: String::new(),
            default: String::new(),
        });
        let menu = rows(Panel::Renderer, &controls, Panel::More, &keys);
        let ids = commands(&menu);
        assert_eq!(ids, [1041, 1042, 1040, 1046, 1053, 1066, 1067]);
        let headings: Vec<_> = ids
            .into_iter()
            .filter_map(|id| heading(&controls, id))
            .map(|text| text.to_string())
            .collect();
        assert_eq!(
            headings,
            ["Diagnostics · Statistics level 2", "Synchronization"]
        );
        assert_eq!(menu[4].2, "Alt+J");
        assert_eq!(menu[6].2, "Ctrl+Shift+F");
        assert_eq!(choice(&controls, 1046), Some((Role::CheckBox, true)));
        assert_eq!(choice(&controls, 1067), Some((Role::CheckBox, false)));
        assert!(choice(&controls, 1040).is_none());
    }

    #[test]
    fn binary_statistics_and_reset_only_renderers_use_first_available_row() {
        let mut controls = RendererControls {
            can_stats: 1,
            stats: -1,
            ..RendererControls::default()
        };
        assert_eq!(
            heading(&controls, 1042).as_deref(),
            Some("Diagnostics · Statistics off")
        );
        controls.stats_enabled = 1;
        assert_eq!(
            heading(&controls, 1042).as_deref(),
            Some("Diagnostics · Statistics on")
        );
        assert_eq!(choice(&controls, 1042), Some((Role::CheckBox, true)));
        controls.can_stats = 0;
        controls.can_reset_stats = 1;
        let menu = rows(Panel::Renderer, &controls, Panel::More, &[]);
        assert_eq!(commands(&menu), [1040]);
        assert_eq!(heading(&controls, 1040).as_deref(), Some("Diagnostics"));
    }

    #[test]
    fn sync_offset_direction_matches_native_effect_and_reset_requires_confirmation() {
        let mut controls = RendererControls {
            can_sync: 1,
            offset_ms: -1.5,
            ..RendererControls::default()
        };
        let menu = rows(Panel::Renderer, &controls, Panel::More, &[]);
        assert_eq!(commands(&menu), [1041, 1070, 1071]);
        assert_eq!(
            heading(&controls, 1070).as_deref(),
            Some("Target offset -1.5 ms")
        );
        assert_eq!(menu[4].1, "Target offset +0.5 ms");
        assert_eq!(menu[5].1, "Target offset -0.5 ms");
        assert!(matches!(menu[6].3, Command::Show(Panel::ResetRenderer)));
        let confirm = rows(Panel::ResetRenderer, &controls, Panel::Short, &[]);
        assert!(matches!(confirm[0].3, Command::Show(Panel::Renderer)));
        assert_eq!(commands(&confirm), [1075]);
        assert!(
            heading(&controls, 1075)
                .unwrap()
                .contains("subtitle rendering")
        );
        controls.can_sync = 0;
        assert_eq!(
            rows(Panel::ResetRenderer, &controls, Panel::Short, &[]).len(),
            1
        );
    }
}
