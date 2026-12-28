use super::{
    Command, MenuRow, Page, Panel, Role, SharedString, TrackControls, prefs, shortcut_hint,
};

pub(super) fn audio_actions(controls: &TrackControls, keys: &[prefs::Shortcut]) -> Vec<MenuRow> {
    let mut rows = Vec::new();
    if controls.can_load_audio != 0 {
        rows.push((
            "folder",
            "Load audio file…".into(),
            shortcut_hint(keys, "1035"),
            Command::LoadAudio,
        ));
    }
    if controls.can_audio != 0 {
        rows.push((
            "advanced",
            "Audio controls".into(),
            String::new(),
            Command::Show(Panel::AudioControls),
        ));
    }
    rows.push((
        "settings",
        "Audio settings".into(),
        String::new(),
        Command::Page(Page::Audio),
    ));
    rows
}

pub(super) fn choice(controls: &TrackControls, id: u32) -> Option<(Role, bool)> {
    let checked = match id {
        995 => controls.audio_shift,
        994 => controls.auto_volume,
        1171 => controls.enabled,
        1175 => controls.default_style,
        1176 => controls.forced_only,
        1177..=1179 => return Some((Role::RadioButton, controls.stereo == id as i32)),
        _ => return None,
    };
    Some((Role::CheckBox, checked != 0))
}

pub(super) fn heading(controls: &TrackControls, id: u32) -> Option<SharedString> {
    let delay = |name: &str, ms: i32| {
        let sign = if ms > 0 { "+" } else { "" };
        format!("{name} delay {sign}{ms} ms").into()
    };
    let level = |name: &str, db: f64| {
        let sign = if db > 0. { "+" } else { "" };
        format!("{name} {sign}{db:.1} dB").into()
    };
    Some(match id {
        906 => delay("Audio", controls.audio_delay),
        970 => level("Gain", controls.gain),
        1150 => level("Center level", controls.center),
        24000 => delay("Subtitle", controls.subtitle_delay),
        1177 => "Stereo subtitles".into(),
        1100 => "Position".into(),
        1107 => "Text size".into(),
        _ => return None,
    })
}

fn adjust(keys: &[prefs::Shortcut], id: u32, image: &'static str, label: &str) -> MenuRow {
    (
        image,
        label.into(),
        shortcut_hint(keys, &id.to_string()),
        Command::Adjust(id),
    )
}

pub(super) fn audio_rows(controls: &TrackControls, keys: &[prefs::Shortcut]) -> Vec<MenuRow> {
    let mut rows = vec![(
        "chevron-left",
        "Audio".into(),
        String::new(),
        Command::Show(Panel::Audio),
    )];
    if controls.can_audio == 0 {
        return rows;
    }
    rows.extend([
        adjust(keys, 906, "arrow-left", "Audio earlier by 10 ms"),
        adjust(keys, 905, "arrow-right", "Audio later by 10 ms"),
        adjust(keys, 995, "clock", "Use saved audio delay"),
        adjust(keys, 994, "waveform", "Automatic volume control"),
    ]);
    // OnPlayVolumeGain ignores all four commands during automatic volume control.
    if controls.allows(970) {
        rows.extend([
            adjust(keys, 970, "arrow-up", "Increase gain"),
            adjust(keys, 971, "arrow-down", "Decrease gain"),
            adjust(keys, 972, "reset", "Reset gain"),
            adjust(keys, 973, "volume", "Set gain to +10 dB"),
        ]);
    }
    rows.extend([
        adjust(keys, 1150, "arrow-up", "Increase center level"),
        adjust(keys, 1151, "arrow-down", "Decrease center level"),
    ]);
    rows
}

pub(super) fn subtitle_rows(controls: &TrackControls, keys: &[prefs::Shortcut]) -> Vec<MenuRow> {
    let mut rows = vec![
        (
            "chevron-left",
            "Subtitles".into(),
            String::new(),
            Command::Show(Panel::Captions),
        ),
        adjust(keys, 1171, "subtitles", "Enable subtitles"),
    ];
    if controls.can_style != 0 {
        rows.push((
            "type",
            "Subtitle styles".into(),
            shortcut_hint(keys, "1172"),
            Command::TrackStyles,
        ));
    }
    if controls.allows(1173) {
        rows.push(adjust(keys, 1173, "reset", "Reload subtitles"));
    }
    rows.extend([
        adjust(keys, 1175, "type", "Use default style"),
        adjust(keys, 1176, "subtitles", "Forced subtitles only"),
    ]);
    if controls.allows(24000) {
        for (id, image, direction) in [
            (24000, "arrow-left", "earlier"),
            (24001, "arrow-right", "later"),
        ] {
            rows.push(adjust(
                keys,
                id,
                image,
                &format!("Subtitles {direction} by {} ms", controls.subtitle_step),
            ));
        }
    }
    rows.extend([
        adjust(keys, 1177, "off", "Stereo off"),
        adjust(keys, 1178, "frame", "Side by side"),
        adjust(keys, 1179, "frame", "Top and bottom"),
    ]);
    if controls.allows(1100) {
        rows.extend([
            adjust(keys, 1100, "arrow-up", "Move up"),
            adjust(keys, 1101, "arrow-down", "Move down"),
            adjust(keys, 1102, "arrow-left", "Move left"),
            adjust(keys, 1103, "arrow-right", "Move right"),
            adjust(keys, 1104, "reset", "Reset position"),
        ]);
    }
    if controls.allows(1107) {
        rows.extend([
            adjust(keys, 1107, "arrow-down", "Decrease font size"),
            adjust(keys, 1108, "arrow-up", "Increase font size"),
        ]);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adjustments(rows: &[MenuRow]) -> Vec<u32> {
        rows.iter()
            .filter_map(|row| match row.3 {
                Command::Adjust(id) => Some(id),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn load_audio_and_switcher_availability_are_independent() {
        let mut controls = TrackControls::default();
        for (load, audio) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            controls.can_load_audio = load;
            controls.can_audio = audio;
            let rows = audio_actions(&controls, &[]);
            assert_eq!(
                rows.iter().any(|r| matches!(r.3, Command::LoadAudio)),
                load != 0
            );
            assert_eq!(
                rows.iter()
                    .any(|r| matches!(r.3, Command::Show(Panel::AudioControls))),
                audio != 0
            );
            assert!(matches!(rows.last().unwrap().3, Command::Page(Page::Audio)));
        }
    }

    #[test]
    fn automatic_volume_hides_only_manual_gain() {
        let mut controls = TrackControls {
            can_audio: 1,
            audio_delay: 10,
            audio_shift: 1,
            gain: 0.5,
            center: -1.5,
            ..TrackControls::default()
        };
        let rows = audio_rows(&controls, &[]);
        assert!(matches!(rows[0].3, Command::Show(Panel::Audio)));
        assert_eq!(
            adjustments(&rows),
            [906, 905, 995, 994, 970, 971, 972, 973, 1150, 1151]
        );
        assert_eq!(
            heading(&controls, 906).as_deref(),
            Some("Audio delay +10 ms")
        );
        assert_eq!(heading(&controls, 970).as_deref(), Some("Gain +0.5 dB"));
        assert_eq!(
            heading(&controls, 1150).as_deref(),
            Some("Center level -1.5 dB")
        );
        assert_eq!(choice(&controls, 995), Some((Role::CheckBox, true)));
        assert_eq!(choice(&controls, 994), Some((Role::CheckBox, false)));
        controls.auto_volume = 1;
        assert_eq!(choice(&controls, 994), Some((Role::CheckBox, true)));
        assert_eq!(
            adjustments(&audio_rows(&controls, &[])),
            [906, 905, 995, 994, 1150, 1151]
        );
    }

    #[test]
    fn subtitle_commands_follow_stream_capabilities_and_configured_step() {
        let mut controls = TrackControls::default();
        let rows = subtitle_rows(&controls, &[]);
        assert!(matches!(rows[0].3, Command::Show(Panel::Captions)));
        assert_eq!(adjustments(&rows), [1171, 1175, 1176, 1177, 1178, 1179]);
        assert!(!rows.iter().any(|row| matches!(row.3, Command::TrackStyles)));
        controls.can_delay = 1;
        controls.subtitle_delay = -125;
        controls.subtitle_step = 125;
        controls.can_position = 1;
        let keys = [prefs::Shortcut {
            id: "24001".into(),
            key: "alt-numpad-add".into(),
            label: String::new(),
            default: String::new(),
        }];
        let rows = subtitle_rows(&controls, &keys);
        let later = rows
            .iter()
            .find(|row| matches!(row.3, Command::Adjust(24001)))
            .unwrap();
        assert_eq!(later.1, "Subtitles later by 125 ms");
        assert_eq!(later.2, "Alt+Numpad Add");
        assert_eq!(
            heading(&controls, 24000).as_deref(),
            Some("Subtitle delay -125 ms")
        );
        assert!(adjustments(&rows).ends_with(&[1100, 1101, 1102, 1103, 1104]));
        controls.can_style = 1;
        controls.can_reload = 1;
        controls.can_resize = 1;
        let rows = subtitle_rows(&controls, &[]);
        assert!(rows.iter().any(|row| matches!(row.3, Command::TrackStyles)));
        assert!(adjustments(&rows).contains(&1173));
        assert!(adjustments(&rows).ends_with(&[1107, 1108]));
    }

    #[test]
    fn subtitle_toggles_are_independent_of_the_stereo_radio_group() {
        let controls = TrackControls {
            enabled: 1,
            forced_only: 1,
            stereo: 1178,
            ..TrackControls::default()
        };
        for id in [1171, 1175, 1176] {
            assert_eq!(choice(&controls, id), Some((Role::CheckBox, id != 1175)));
        }
        for id in 1177..=1179 {
            assert_eq!(choice(&controls, id), Some((Role::RadioButton, id == 1178)));
        }
        assert!(choice(&controls, 1173).is_none());
    }
}
