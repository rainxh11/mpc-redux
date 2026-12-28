//! Copy all descriptors before the next refresh. Only owned strings cross into GPUI.
use super::{label, wide};
use gpui::AppContext;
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
    fn mpc_catalog_open(formats_only: i32) -> i32;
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
    append_catalog(snapshot, false);
}

fn append_catalog(snapshot: &mut Snapshot, formats_only: bool) {
    // SAFETY: each string is borrowed from the current catalog on this STA.
    unsafe {
        let count = mpc_catalog_open(formats_only.into());
        if count < 0 {
            snapshot.options.push(Setting {
                id: "catalog.retry".into(),
                page: if formats_only {
                    Page::Player
                } else {
                    Page::Advanced
                },
                group: if formats_only { "Formats" } else { "Player" }.into(),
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

// Startup Formats has no playback graph or main window. Read only the native
// association catalog and keep the same setting identifiers as normal Settings.
fn formats_snapshot() -> Snapshot {
    let mut snapshot = Snapshot::default();
    append_catalog(&mut snapshot, true);
    snapshot
}

fn formats_change(change: mpc_preferences::Change) -> Result<(), String> {
    if let mpc_preferences::Change::Set { id, value } = change
        && let Some(key) = id.strip_prefix("catalog.")
        && (key == "retry" || key.starts_with("formats."))
    {
        return set(key, value);
    }
    Err("This setting is unavailable in the Formats window.".into())
}

fn formats_report() -> Result<(), String> {
    let path = std::env::var_os("MPC_REDUX_FORMATS_REPORT")
        .map(std::path::PathBuf::from)
        .ok_or("Missing Formats report path")?;
    super::Backend::isolated_profile(&path)?;
    let snapshot = formats_snapshot();
    let mut rows = std::collections::BTreeMap::new();
    for row in snapshot.options {
        let text = match row.value {
            Value::Text(text) => text,
            Value::Bool(enabled) => enabled.to_string(),
            _ => String::new(),
        };
        rows.insert(row.id, text);
    }
    if std::env::var_os("MPC_REDUX_EDIT_FORMATS").is_some() {
        let id = "catalog.formats.icons";
        let enabled = rows.get(id).ok_or("Missing icons switch")? == "true";
        formats_change(mpc_preferences::Change::Set {
            id: id.into(),
            value: Value::Bool(!enabled),
        })?;
    }
    std::fs::write(path, serde_json::json!(rows).to_string()).map_err(|e| e.to_string())
}

#[cfg_attr(not(test), unsafe(no_mangle))]
#[cfg_attr(test, allow(dead_code))]
pub extern "C" fn canopy_start_formats(monitor: usize) -> i32 {
    std::panic::catch_unwind(|| {
        if std::env::var_os("MPC_REDUX_REPORT_ONLY").as_deref() == Some(std::ffi::OsStr::new("1")) {
            return i32::from(formats_report().is_err());
        }
        let status = std::rc::Rc::new(std::cell::Cell::new(1));
        let result = status.clone();
        gpui_platform::application()
            .with_assets(crate::assets::Assets)
            .run(move |cx| {
                if cx.graphical_environment().is_none() {
                    cx.quit();
                    return;
                }
                mpc_typography::fonts::register(cx);
                let path =
                    std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
                        .join(crate::APP_NAME)
                        .join("appearance.json");
                let store = cx.new(|_| {
                    mpc_preferences::Store::new(path, formats_snapshot(), |change, _| {
                        formats_change(change)
                    })
                    .with_reload(formats_snapshot)
                });
                let display = cx
                    .find_display(gpui::DisplayId::new(monitor as u64))
                    .map(|d| d.id());
                cx.on_window_closed(|cx, _| {
                    if cx.windows().is_empty() {
                        cx.quit();
                    }
                })
                .detach();
                cx.spawn(async move |cx| {
                    match mpc_preferences::open_formats(store, display, cx).await {
                        Ok(()) => {
                            result.set(0);
                            cx.update(|cx| cx.activate(true));
                        }
                        Err(_) => cx.update(|cx| cx.quit()),
                    }
                })
                .detach();
            });
        status.get()
    })
    .unwrap_or(1)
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
