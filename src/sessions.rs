use std::ffi::c_void;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    History,
    Files,
    Dvds,
    Add,
}
#[derive(Clone, Debug, serde::Serialize)]
pub struct Item {
    pub title: String,
    pub path: String,
    pub position: String,
}
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub history: Vec<Item>,
    pub files: Vec<Item>,
    pub dvds: Vec<Item>,
    pub suggest: Vec<String>,
    pub remember: bool,
    pub relative: bool,
    pub can_relative: bool,
    pub(super) revision: u64,
}
pub enum Action {
    Play(Tab, usize),
    Remove(Tab, Vec<usize>),
    ClearHistory,
    RemoveMissing,
    Edit(Tab, usize, String, String),
    Move(Tab, Vec<usize>, bool),
    Add(String, bool, bool),
}

#[repr(C)]
struct NativeRow {
    title: *const u16,
    path: *const u16,
    position: *const u16,
}
unsafe extern "C" {
    fn canopy_remember_stream(path: *const u16, title: *const u16);
    fn canopy_library_load(
        context: *mut c_void,
        visitor: unsafe extern "C" fn(*mut c_void, i32, *const u16, *const u16, *const u16),
        remember: *mut i32,
        relative: *mut i32,
        can_relative: *mut i32,
        revision: *mut u64,
        mode: i32,
    );
    fn canopy_library_change(
        op: i32,
        tab: i32,
        rows: *const NativeRow,
        count: usize,
        indices: *const usize,
        n: usize,
        name: *const u16,
        path: *const u16,
        flag1: i32,
        flag2: i32,
        revision: u64,
    ) -> i32;
}
unsafe fn read_wide(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0;
    unsafe {
        while *ptr.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
    }
}
unsafe extern "C" fn visit(
    context: *mut c_void,
    tab: i32,
    title: *const u16,
    path: *const u16,
    position: *const u16,
) {
    let snapshot = unsafe { &mut *(context as *mut Snapshot) };
    let title = unsafe { read_wide(title) };
    if tab == 3 {
        snapshot.suggest.push(title);
        return;
    }
    let item = Item {
        title,
        path: unsafe { read_wide(path) },
        position: unsafe { read_wide(position) },
    };
    match tab {
        0 => snapshot.history.push(item),
        1 => snapshot.files.push(item),
        2 => snapshot.dvds.push(item),
        _ => {}
    }
}
pub fn load() -> Snapshot {
    read_view(0)
}
pub(super) fn start_screen() -> Snapshot {
    read_view(3)
}

pub(super) fn remember_stream(source: &str, title: &str) {
    let Some(path) = crate::recent::original(source) else {
        return;
    };
    if title.chars().any(char::is_control) || title.contains("://") {
        return;
    }
    if let (Ok(path), Ok(title)) = (wide(&path), wide(title)) {
        // The native history owns its copies and enforces Keep history and its limit.
        unsafe { canopy_remember_stream(path.as_ptr(), title.as_ptr()) }
    }
}
pub fn quick(tab: Tab) -> Snapshot {
    match tab {
        Tab::History => read_view(1),
        Tab::Files | Tab::Dvds => read_view(2),
        Tab::Add => Snapshot::default(),
    }
}
fn read_view(mode: i32) -> Snapshot {
    let mut snapshot = Snapshot::default();
    let (mut remember, mut relative, mut can_relative) = (0, 0, 0);
    unsafe {
        canopy_library_load(
            &mut snapshot as *mut _ as *mut c_void,
            visit,
            &mut remember,
            &mut relative,
            &mut can_relative,
            &mut snapshot.revision,
            mode,
        );
    }
    snapshot.remember = remember != 0;
    snapshot.relative = relative != 0;
    snapshot.can_relative = can_relative != 0;
    snapshot
}
// Read-only integration probe, restricted to a temporary portable profile.
pub(super) fn report(path: &std::path::Path) -> Result<(), String> {
    super::Backend::isolated_profile(path)?;
    if path.file_name() != Some(std::ffi::OsStr::new("library.json")) {
        return Err("Unexpected library report path".into());
    }
    let library = load();
    let recent = quick(Tab::History);
    let start = start_screen();
    let favorites = quick(Tab::Files);
    let report = serde_json::json!({
        "history": library.history,
        "recent": recent.history,
        "start": start.history,
        "files": favorites.files,
        "dvds": favorites.dvds,
        "separate": recent.files.is_empty() && recent.dvds.is_empty() && favorites.history.is_empty()
            && start.files.is_empty() && start.dvds.is_empty()
            && library.revision != recent.revision && recent.revision != favorites.revision
            && start.revision != recent.revision && start.revision != library.revision,
    });
    std::fs::write(path, report.to_string()).map_err(|e| e.to_string())
}
fn wide(value: &str) -> Result<Vec<u16>, String> {
    if value.contains('\0') {
        return Err("Text contains a NUL character.".into());
    }
    Ok(value.encode_utf16().chain(std::iter::once(0)).collect())
}
pub fn change(snapshot: &Snapshot, action: Action) -> Result<(), String> {
    let (op, tab, indices, name, path, flag1, flag2) = match action {
        Action::Play(t, i) => (0, t, vec![i], String::new(), String::new(), false, false),
        Action::Remove(t, i) => (1, t, i, String::new(), String::new(), false, false),
        Action::ClearHistory => (
            2,
            Tab::History,
            vec![],
            String::new(),
            String::new(),
            false,
            false,
        ),
        Action::RemoveMissing => (
            3,
            Tab::History,
            vec![],
            String::new(),
            String::new(),
            false,
            false,
        ),
        Action::Edit(t, i, name, path) => (4, t, vec![i], name, path, false, false),
        Action::Move(t, i, down) => (5, t, i, String::new(), String::new(), down, false),
        Action::Add(name, remember, relative) => (
            6,
            Tab::Add,
            vec![],
            name,
            snapshot.suggest.last().cloned().unwrap_or_default(),
            remember,
            relative,
        ),
    };
    let (tab_id, items) = match tab {
        Tab::History => (0, &snapshot.history),
        Tab::Files => (1, &snapshot.files),
        Tab::Dvds => (2, &snapshot.dvds),
        Tab::Add => (3, &snapshot.history),
    };
    if tab == Tab::Add && op != 6 {
        return Err("This action is unavailable.".into());
    }
    let mut owned = Vec::with_capacity(items.len());
    for item in items {
        owned.push((wide(&item.title)?, wide(&item.path)?, wide(&item.position)?));
    }
    let rows: Vec<NativeRow> = owned
        .iter()
        .map(|(title, path, position)| NativeRow {
            title: title.as_ptr(),
            path: path.as_ptr(),
            position: position.as_ptr(),
        })
        .collect();
    let name = wide(&name)?;
    let path = wide(&path)?;
    let ok = unsafe {
        canopy_library_change(
            op,
            tab_id,
            rows.as_ptr(),
            rows.len(),
            indices.as_ptr(),
            indices.len(),
            name.as_ptr(),
            path.as_ptr(),
            flag1 as i32,
            flag2 as i32,
            snapshot.revision,
        )
    };
    if ok != 0 {
        Ok(())
    } else {
        Err(
            "The library changed or the action could not be completed. Refresh and try again."
                .into(),
        )
    }
}
