//! Copy all descriptors before the next refresh. Only owned strings cross into GPUI.
use super::{label, wide};
use mpc_preferences::{Page, Setting, Snapshot, Value};

#[repr(C)]
#[derive(Default)]
struct Info {
    id: *const u16,
    group: *const u16,
    label: *const u16,
    help: *const u16,
    disabled: *const u16,
    value: *const u16,
    factory: *const u16,
    kind: i32,
    count: i32,
}
unsafe extern "C" {
    fn mpc_catalog_open() -> i32;
    fn mpc_catalog_get(i: i32, out: *mut Info) -> i32;
    fn mpc_catalog_choice(i: i32, j: i32) -> *const u16;
    fn mpc_catalog_error() -> *const u16;
    fn mpc_catalog_is_dialog(id: *const u16) -> i32;
    fn mpc_catalog_dialog(id: *const u16, owner: isize) -> i32;
    fn mpc_catalog_set(id: *const u16, value: *const u16) -> i32;
}
pub(super) fn page(group: &str) -> Page {
    match group.split(" › ").next().unwrap_or_default() {
        "Playback" | "DVD" => Page::Playback,
        "Player" | "Interface" | "History" | "Window size" | "Mouse" | "Logo"
        | "On-screen display" | "Formats" => Page::Player,
        "Source filters" | "Video decoders" | "Audio decoders" | "Internal filters"
        | "External filters" | "Filter priority" => Page::Filters,
        "Network" | "Web server" | "Online video" => Page::Network,
        "Capture" => Page::Devices,
        "WinLIRC" | "Media keys" => Page::Hotkeys,
        "Audio" | "Processing" => Page::Audio,
        "Subtitles" | "Rendering" => Page::Subtitles,
        name if name.starts_with("Subtitle ") => Page::Subtitles,
        "Video" | "Fullscreen" | "Frame synchronization" | "Color correction" => Page::Video,
        _ => Page::Advanced,
    }
}
fn decode(kind: i32, s: String) -> Value {
    match kind {
        0 => Value::Bool(s == "1"),
        1 => Value::Int(s.parse().unwrap_or_default()),
        2 => Value::Choice(s.parse().unwrap_or(usize::MAX)),
        4 => Value::Float(s.parse().unwrap_or_default()),
        5 | 6 => Value::Action { confirm: kind == 6 },
        _ => Value::Text(s),
    }
}

pub(super) fn append(snapshot: &mut Snapshot) {
    // SAFETY: each string is borrowed from the current catalog on this STA.
    unsafe {
        let count = mpc_catalog_open();
        if count < 0 {
            snapshot.options.push(Setting {
                id: "catalog.retry".into(),
                page: Page::Advanced,
                group: "Player".into(),
                label: "Reload settings".into(),
                description: label(mpc_catalog_error()),
                value: Value::Action { confirm: false },
                default: Value::Action { confirm: false },
                choices: vec![],
                unavailable: None,
            });
            return;
        }
        for i in 0..count {
            let mut info = Info::default();
            if mpc_catalog_get(i, &mut info) == 0 {
                continue;
            }
            let group = label(info.group);
            let disabled = label(info.disabled);
            let choices = (0..info.count)
                .map(|j| label(mpc_catalog_choice(i, j)))
                .collect();
            snapshot.options.push(Setting {
                id: format!("catalog.{}", label(info.id)),
                page: page(&group),
                group,
                label: label(info.label),
                description: label(info.help),
                value: decode(info.kind, label(info.value)),
                default: decode(info.kind, label(info.factory)),
                choices,
                unavailable: (!disabled.is_empty()).then_some(disabled),
            });
        }
    }
}
pub(super) fn set(key: &str, value: Value) -> Result<(), String> {
    if key == "retry" {
        return Ok(());
    }
    let input = match value {
        Value::Int(n) => n.to_string(),
        Value::Bool(b) => u8::from(b).to_string(),
        Value::Float(f) if f.is_finite() => f.to_string(),
        Value::Choice(n) => n.to_string(),
        Value::Text(s) if !s.contains('\0') => s,
        Value::Action { .. } => String::new(),
        _ => return Err("Invalid setting value.".into()),
    };
    // SAFETY: both strings are live for the synchronous call.
    result(unsafe { mpc_catalog_set(wide(key).as_ptr(), wide(&input).as_ptr()) })
}

fn result(status: i32) -> Result<(), String> {
    if status != 0 {
        return Ok(());
    }
    // SAFETY: copy the player thread's error before another catalog operation.
    unsafe {
        let err = mpc_catalog_error();
        Err(if err.is_null() || *err == 0 {
            "Could not apply this setting.".into()
        } else {
            label(err)
        })
    }
}

impl super::Backend {
    pub fn is_dialog_action(id: &str) -> bool {
        id.strip_prefix("catalog.").is_some_and(|key| {
            // SAFETY: synchronous lookup against the current catalog on the player thread.
            unsafe { mpc_catalog_is_dialog(wide(key).as_ptr()) != 0 }
        })
    }

    pub fn open_dialog_action(id: &str, owner: isize) -> Result<(), String> {
        let key = id
            .strip_prefix("catalog.")
            .ok_or("Unknown dialog action.")?;
        // SAFETY: the key stays alive for this call. Native dispatch checks the
        // window, its owning thread, the action type and current availability.
        result(unsafe { mpc_catalog_dialog(wide(key).as_ptr(), owner) })
    }
}
