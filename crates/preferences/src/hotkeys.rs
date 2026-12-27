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
const MODS: [(&str, i32); 3] = [("ctrl-", 8), ("alt-", 16), ("shift-", 4)];

pub fn describe(code: i32) -> String {
    let k = code & 0xffff;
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
    if code == 13 && (mods == 0 || mods == 16) {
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
