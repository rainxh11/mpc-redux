// High word uses Windows ACCEL modifier flags. Keep keypad keys distinct
// from the number row, including on non-US layouts.
const KEYS: &[(i32, &str)] = &[
    (8, "backspace"),
    (9, "tab"),
    (13, "enter"),
    (27, "escape"),
    (32, "space"),
    (33, "pageup"),
    (34, "pagedown"),
    (35, "end"),
    (36, "home"),
    (37, "left"),
    (38, "up"),
    (39, "right"),
    (40, "down"),
    (45, "insert"),
    (46, "delete"),
    (93, "apps"),
    (106, "numpad-multiply"),
    (107, "numpad-add"),
    (109, "numpad-subtract"),
    (110, "numpad-decimal"),
    (111, "numpad-divide"),
    (186, ";"),
    (187, "="),
    (188, ","),
    (189, "-"),
    (190, "."),
    (191, "/"),
    (192, "`"),
    (219, "["),
    (220, "\\"),
    (221, "]"),
    (222, "'"),
];
const CHAR_ACCEL: i32 = 0x2000_0000;
const FALT: i32 = 16;
const MODS: [(&str, i32); 3] = [("ctrl-", 8), ("alt-", FALT), ("shift-", 4)];

fn character_label(unit: u16) -> String {
    match char::from_u32(unit.into()) {
        Some(' ') => "Char Space".into(),
        Some('\t') => "Char Tab".into(),
        Some('\r') => "Char CR".into(),
        Some('\n') => "Char LF".into(),
        Some(c)
            if c.is_ascii_graphic() || (!c.is_whitespace() && c.escape_debug().count() == 1) =>
        {
            format!("Char {c:?}")
        }
        // Keep invisible characters and lone UTF-16 surrogates distinct without
        // injecting controls, bidi formatting or replacement glyphs into menus.
        _ => format!("Char U+{unit:04X}"),
    }
}

// Keep serialized chords layout-independent. These are labels only, shared
// by the settings search, command menus and playback control tooltips.
pub fn display(input: &str) -> String {
    let mut key = input;
    let mut hint = String::new();
    while let Some((modifier, rest)) = key.split_once('-') {
        hint.push_str(match modifier {
            "ctrl" => "Ctrl+",
            "alt" => "Alt+",
            "shift" => "Shift+",
            "fn" => "Fn+",
            "win" => "Win+",
            _ => break,
        });
        key = rest;
    }
    if let Some(hex) = key.strip_prefix("char-")
        && hex.len() == 4
        && let Ok(unit) = u16::from_str_radix(hex, 16)
    {
        return hint + &character_label(unit);
    }
    let label = match key {
        "backspace" => "Backspace",
        "escape" => "Escape",
        "delete" => "Delete",
        "pageup" => "PgUp",
        "pagedown" => "PgDn",
        "numpad-add" => "Numpad Add",
        "numpad-subtract" => "Numpad Subtract",
        "numpad-multiply" => "Numpad Multiply",
        "numpad-divide" => "Numpad Divide",
        "numpad-decimal" => "Numpad Decimal",
        _ if key.starts_with("numpad") && key.len() == 7 => {
            hint.push_str("Numpad ");
            &key[6..]
        }
        "vk1" => "Left mouse button",
        "vk2" => "Right mouse button",
        "vk3" => "Cancel",
        "vk4" => "Middle mouse button",
        "vk5" => "Mouse X1",
        "vk6" => "Mouse X2",
        "vk12" => "Clear",
        "vk16" => "Shift",
        "vk17" => "Ctrl",
        "vk18" => "Alt",
        "vk19" => "Pause",
        "vk20" => "Caps Lock",
        "vk21" => "Hangul",
        "vk22" => "IME On",
        "vk23" => "Junja",
        "vk24" => "Final",
        "vk25" => "Kanji",
        "vk26" => "IME Off",
        "vk28" => "Convert",
        "vk29" => "Non Convert",
        "vk30" => "Accept",
        "vk31" => "Mode Change",
        "vk41" => "Select",
        "vk42" => "Print",
        "vk43" => "Execute",
        "vk44" => "Print Screen",
        "vk47" => "Help",
        "vk91" => "Left Win",
        "vk92" => "Right Win",
        "vk95" => "Sleep",
        "vk108" => "Numpad Separator",
        "vk144" => "Num Lock",
        "vk145" => "Scroll Lock",
        "vk146" => "OEM FJ Jisho",
        "vk147" => "OEM FJ Masshou",
        "vk148" => "OEM FJ Touroku",
        "vk149" => "OEM FJ Loya",
        "vk150" => "OEM FJ Roya",
        "vk160" => "Left Shift",
        "vk161" => "Right Shift",
        "vk162" => "Left Ctrl",
        "vk163" => "Right Ctrl",
        "vk164" => "Left Alt",
        "vk165" => "Right Alt",
        "vk166" => "Browser Back",
        "vk167" => "Browser Forward",
        "vk168" => "Browser Refresh",
        "vk169" => "Browser Stop",
        "vk170" => "Browser Search",
        "vk171" => "Browser Favorites",
        "vk172" => "Browser Home",
        "vk173" => "Volume Mute",
        "vk174" => "Volume Down",
        "vk175" => "Volume Up",
        "vk176" => "Media Next Track",
        "vk177" => "Media Previous Track",
        "vk178" => "Media Stop",
        "vk179" => "Media Play/Pause",
        "vk180" => "Launch Mail",
        "vk181" => "Launch Media Select",
        "vk182" => "Launch App 1",
        "vk183" => "Launch App 2",
        "vk223" => "OEM 8",
        "vk225" => "OEM AX",
        "vk226" => "OEM 102",
        "vk227" => "ICO Help",
        "vk228" => "ICO 00",
        "vk229" => "Process Key",
        "vk230" => "ICO Clear",
        "vk231" => "Packet",
        "vk233" => "OEM Reset",
        "vk234" => "OEM Jump",
        "vk235" => "OEM PA1",
        "vk236" => "OEM PA2",
        "vk237" => "OEM PA3",
        "vk238" => "OEM WS Ctrl",
        "vk239" => "OEM CU Sel",
        "vk240" => "OEM ATTN",
        "vk241" => "OEM Finish",
        "vk242" => "OEM Copy",
        "vk243" => "OEM Auto",
        "vk244" => "OEM ENLW",
        "vk245" => "OEM Backtab",
        "vk246" => "ATTN",
        "vk247" => "CRSEL",
        "vk248" => "EXSEL",
        "vk249" => "EREOF",
        "vk250" => "Play",
        "vk251" => "Zoom",
        "vk252" => "Noname",
        "vk253" => "PA1",
        "vk254" => "OEM Clear",
        _ => return hint + &key.to_uppercase(),
    };
    hint + label
}

pub fn describe(code: i32) -> String {
    let k = code & 0xffff;
    if code & CHAR_ACCEL != 0 {
        // Imported non-FVIRTKEY bindings compare UTF-16 units, with only Alt
        // as a modifier. Hex keeps 'A' and 'a' distinct in case-folded lookups.
        let prefix = if code & (FALT << 16) != 0 { "alt-" } else { "" };
        return format!("{prefix}char-{k:04x}");
    }
    let key = match k {
        0 => return String::new(),
        48..=57 | 65..=90 => (k as u8 as char).to_ascii_lowercase().to_string(),
        96..=105 => format!("numpad{}", k - 96),
        112..=135 => format!("f{}", k - 111),
        _ => KEYS
            .iter()
            .find(|(v, _)| *v == k)
            .map(|(_, s)| s.to_string())
            .unwrap_or_else(|| format!("vk{k}")),
    };
    let mut name = String::new();
    for (prefix, flag) in MODS {
        if (code >> 16) & flag != 0 {
            name.push_str(prefix)
        }
    }
    name + &key
}

pub fn encode(input: &str) -> Result<i32, String> {
    if input.is_empty() {
        return Ok(0);
    }
    let lower = input.to_ascii_lowercase();
    let mut key = lower.as_str();
    let mut mods = 0;
    while let Some((prefix, flag)) = MODS.iter().find(|(prefix, _)| key.starts_with(prefix)) {
        mods |= *flag;
        key = &key[prefix.len()..];
    }
    let code = (1..=254)
        .find(|k| describe(*k) == key)
        .ok_or_else(|| "Unsupported Windows shortcut".to_string())?;
    if code == 13 && (mods == 0 || mods == FALT) {
        return Err("Enter is reserved for fullscreen. Alt+Enter is disabled.".into());
    }
    Ok(code | (mods << 16))
}

pub fn media_label(raw: &str) -> String {
    if raw.is_empty() {
        return "Unbound".into();
    }
    raw.split('_')
        .map(|part| match part {
            "NEXTTRACK" => "Next track".into(),
            "PREVIOUSTRACK" => "Previous track".into(),
            "MCE" | "TV" | "DVD" | "DWM" => part.to_owned(),
            _ => {
                let mut word = part.to_ascii_lowercase();
                if let Some(first) = word.get_mut(..1) {
                    first.make_ascii_uppercase();
                }
                word
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

// MPC-BE stores the name as one quoted token in a 128-character buffer.
// Reject delimiters which would truncate all later bindings on the next load.
pub fn remote_name(input: &str) -> Result<String, String> {
    let alias = input.trim().replace(' ', "_");
    if alias.encode_utf16().count() > 125
        || alias
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '"')
    {
        return Err("Use at most 125 characters without quotes or control characters.".into());
    }
    Ok(alias)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imported_characters_preserve_case_and_alt_without_aliasing_virtual_keys() {
        for (unit, label) in [
            ('A', "Char 'A'"),
            ('a', "Char 'a'"),
            ('p', "Char 'p'"),
            ('-', "Char '-'"),
            ('+', "Char '+'"),
            ('é', "Char 'é'"),
            ('字', "Char '字'"),
        ] {
            let packed = CHAR_ACCEL | unit as i32;
            let key = describe(packed);
            assert_eq!(display(&key), label);
            assert_eq!(
                display(&describe(packed | (FALT << 16))),
                format!("Alt+{label}")
            );
            assert_ne!(display(&describe(unit as i32)), label);
            assert!(encode(&key).is_err());
        }
        assert_eq!(display(&describe(0x61)), "Numpad 1");
        assert_eq!(display(&describe(0x70)), "F1");
        assert_eq!(encode("a").unwrap(), 0x41);
    }

    #[test]
    fn imported_character_labels_never_emit_invisible_or_invalid_units() {
        for (unit, label) in [
            (0, "Char U+0000"),
            (9, "Char Tab"),
            (10, "Char LF"),
            (13, "Char CR"),
            (32, "Char Space"),
            (0x7f, "Char U+007F"),
            (0xa0, "Char U+00A0"),
            (0x202e, "Char U+202E"),
            (0xd800, "Char U+D800"),
            (0xdfff, "Char U+DFFF"),
        ] {
            let key = describe(CHAR_ACCEL | unit);
            assert_eq!(key, format!("char-{unit:04x}"));
            assert_eq!(display(&key), label);
        }
        assert_eq!(describe(0), "");
    }

    #[test]
    fn character_conflicts_match_only_the_same_unit_and_alt_state() {
        use crate::{Shortcut, Snapshot};
        let lower = CHAR_ACCEL | 0x61;
        let data = Snapshot {
            shortcuts: [
                ("upper", CHAR_ACCEL | 0x41),
                ("alt", lower | (FALT << 16)),
                ("virtual", 0x41),
                ("keypad", 0x61),
                ("lower", lower),
            ]
            .map(|(id, code)| Shortcut {
                id: id.into(),
                label: id.into(),
                key: describe(code),
                default: String::new(),
            })
            .into(),
            ..Default::default()
        };
        assert_eq!(data.conflicts("other", &describe(lower)), ["lower"]);
        assert_eq!(data.conflicts("other", "a"), ["virtual"]);
        assert_eq!(data.shortcut_conflict("lower", &describe(lower)), None);
    }

    #[test]
    fn labels_keep_the_keypad_and_media_keys_distinct_with_modifiers() {
        for (key, label) in [
            (8, "Backspace"),
            (27, "Escape"),
            (46, "Delete"),
            (0x31, "1"),
            (0x61, "Numpad 1"),
            (0x6b, "Numpad Add"),
            (0x90, "Num Lock"),
            (0xa6, "Browser Back"),
            (0xb3, "Media Play/Pause"),
            (0xbd, "-"),
            (0xe2, "OEM 102"),
        ] {
            let packed = key | (28 << 16);
            let raw = describe(packed);
            assert_eq!(display(&raw), format!("Ctrl+Alt+Shift+{label}"));
            assert_eq!(encode(&raw).unwrap(), packed);
        }
        assert_eq!(display(""), "");
    }

    #[test]
    fn reset_preview_uses_the_resulting_table_and_reports_each_chord_once() {
        use crate::{Shortcut, Snapshot};
        let data = Snapshot {
            shortcuts: [
                ("800", "Open", "space", "ctrl-o"),
                ("889", "Play/Pause", "p", "space"),
                ("890", "Stop", "ctrl-o", ""),
            ]
            .map(|(id, label, key, default)| Shortcut {
                id: id.into(),
                label: label.into(),
                key: key.into(),
                default: default.into(),
            })
            .into(),
            ..Default::default()
        };
        assert_eq!(
            data.reset_conflicts(&["889".into()]),
            ["SPACE · Open, Play/Pause"]
        );
        assert_eq!(
            data.reset_conflicts(&["800".into(), "889".into()]),
            ["Ctrl+O · Open, Stop"]
        );
        assert!(
            data.reset_conflicts(&["800".into(), "889".into(), "890".into()])
                .is_empty()
        );
    }

    #[test]
    fn modifier_keypad_and_oem_bindings_round_trip() {
        for key in [
            8, 32, 33, 34, 35, 36, 37, 38, 39, 40, 46, 48, 65, 93, 96, 97, 105, 107, 109, 112, 116,
            121, 190, 219, 221,
        ] {
            for mods in [0, 4, 8, 12, 16, 24, 28] {
                let packed = key | (mods << 16);
                assert_eq!(encode(&describe(packed)).unwrap(), packed);
            }
        }
        assert_ne!(encode("1"), encode("numpad1"));
    }
    #[test]
    fn remote_profile_and_media_labels() {
        assert_eq!(media_label("MEDIA_NEXTTRACK"), "Media Next track");
        assert_eq!(media_label(""), "Unbound");
        assert_eq!(remote_name("  Play Movie ").unwrap(), "Play_Movie");
        assert!(remote_name("too\nmany").is_err());
        assert!(remote_name("bad\"").is_err());
        assert!(remote_name(&"x".repeat(126)).is_err());
        assert_eq!(encode("ctrl-alt-enter").unwrap(), 13 | (24 << 16));
    }
    #[test]
    fn enter_is_reserved_and_alt_enter_is_unavailable() {
        assert_eq!(describe(13), "enter");
        assert!(encode("alt-enter").is_err());
        assert!(encode("enter").is_err());
        assert_eq!(encode("ctrl-enter").unwrap(), 13 | (8 << 16));
    }
}
