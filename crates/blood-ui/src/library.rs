#[path = "library_store.rs"]
mod store;
#[path = "copy_udp.rs"]
pub(crate) mod copy_udp;
#[cfg(test)]
#[path = "copy_udp_tests.rs"]
mod copy_udp_tests;
#[cfg(test)]
#[path = "library_actions_tests.rs"]
mod action_tests;
use std::{
    ffi::c_void,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};
use store::{Data, Row};

#[derive(Clone, Default)]
struct View {
    revision: u64,
    mode: i32,
    tabs: [Vec<Row>; 3],
}
#[derive(Default)]
struct State {
    dir: PathBuf,
    data: Data,
    views: [View; 3],
    next: u64,
    loaded: bool,
}
fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(State::default()))
}
fn access<T>(f: impl FnOnce(&mut State) -> T) -> Option<T> {
    let mut s = state().lock().ok()?;
    let dir = crate::profile_dir();
    if !s.loaded || s.dir != dir {
        match store::load(&dir) {
            Ok(data) => {
                s.data = data;
                s.dir = dir;
                s.loaded = true;
                s.views = Default::default();
            }
            Err(e) => {
                crate::set_error(&format!("Could not read media library: {e}"));
                return None;
            }
        }
    }
    Some(f(&mut s))
}
fn persist(s: &mut State, old: Data) -> bool {
    match store::save(&s.dir, &s.data) {
        Ok(()) => true,
        Err(e) => {
            s.data = old;
            crate::set_error(&format!("Could not save media library: {e}"));
            false
        }
    }
}
pub fn remember(path: &str, title: &str) {
    let _ = access(|s| {
        let old = s.data.clone();
        if s.data.remember(path, title) {
            persist(s, old);
        }
    });
}
pub fn save_position(path: &str, ms: i64, duration: i64) {
    let _ = access(|s| {
        let old = s.data.clone();
        if s.data.save_position(path, ms, duration) {
            persist(s, old);
        }
    });
}
pub fn resume(path: &str) -> Option<i64> {
    access(|s| s.data.resume(path)).flatten()
}
pub fn last_folder() -> String {
    access(|s| s.data.folder.clone()).unwrap_or_default()
}
fn stamp(r: &Row) -> String {
    if r.position <= 1000 {
        String::new()
    } else {
        let t = r.position / 1000;
        format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    }
}
fn displayed(r: &Row, mode: i32) -> String {
    if mode == 1 || mode == 2 {
        if r.title.is_empty() {
            r.path.clone()
        } else {
            r.title.replace('\t', " ")
        }
    } else {
        r.title.clone()
    }
}
fn group(s: &State, tab: usize) -> &Vec<Row> {
    match tab {
        0 => &s.data.history,
        1 => &s.data.files,
        _ => &s.data.dvds,
    }
}
fn group_mut(s: &mut State, tab: usize) -> &mut Vec<Row> {
    match tab {
        0 => &mut s.data.history,
        1 => &mut s.data.files,
        _ => &mut s.data.dvds,
    }
}
type Visitor = unsafe extern "C" fn(*mut c_void, i32, *const u16, *const u16, *const u16);
#[repr(C)]
pub struct NativeRow {
    title: *const u16,
    path: *const u16,
    position: *const u16,
}
unsafe fn text(p: *const u16) -> Option<String> {
    if p.is_null() {
        None
    } else {
        Some(unsafe { crate::wide_string(p) })
    }
}
fn vis(ctx: *mut c_void, v: Visitor, tab: i32, title: &str, path: &str, pos: &str) {
    let a = crate::wide(title);
    let b = crate::wide(path);
    let c = crate::wide(pos);
    unsafe { v(ctx, tab, a.as_ptr(), b.as_ptr(), c.as_ptr()) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canopy_remember_stream(path: *const u16, title: *const u16) {
    if let (Some(p), Some(t)) = (unsafe { text(path) }, unsafe { text(title) }) {
        remember(&p, &t)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canopy_library_load(
    ctx: *mut c_void,
    visit: Option<Visitor>,
    remember: *mut i32,
    relative: *mut i32,
    can_relative: *mut i32,
    revision: *mut u64,
    mode: i32,
) {
    if remember.is_null()
        || relative.is_null()
        || can_relative.is_null()
        || revision.is_null()
        || visit.is_none()
        || !(0..=3).contains(&mode)
    {
        return;
    }
    let (current, loading) = crate::with_player(|p| {
        (
            (p.transport.state().load == 2)
                .then(|| p.playlist.path().map(str::to_owned))
                .flatten(),
            p.transport.state().load == 1,
        )
    });
    let keep = crate::settings::get("bKeepHistory", 1) != 0;
    let limit = crate::settings::get("iRecentFilesNumber", 20).max(0);
    let data = access(|s| {
        s.next = s.next.wrapping_add(1).max(1);
        let slot = store::view_field(mode, keep, limit, s.data.history.len(), 0).unwrap_or(0);
        let mut v = View {
            revision: s.next,
            mode,
            ..Default::default()
        };
        let history_count = if mode == 1 && loading {
            0
        } else {
            store::view_field(mode, keep, limit, s.data.history.len(), 1).unwrap_or(0)
        };
        v.tabs[0] = s.data.history[..history_count].to_vec();
        if store::view_field(mode, keep, limit, s.data.history.len(), 2) == Some(1) {
            v.tabs[1] = s.data.files.clone();
            v.tabs[2] = s.data.dvds.clone()
        }
        s.views[slot] = v.clone();
        (v, s.data.fav_remember, s.data.fav_relative)
    });
    let Some((view, rem, rel)) = data else { return };
    unsafe {
        *remember = rem.into();
        *relative = rel.into();
        *can_relative = 0;
        *revision = view.revision
    }
    let cb = visit.unwrap();
    for (tab, rows) in view.tabs.iter().enumerate() {
        for row in rows {
            vis(
                ctx,
                cb,
                tab as i32,
                &displayed(row, mode),
                &row.path,
                &stamp(row),
            )
        }
    }
    if mode == 0 || mode == 2 {
        if let Some(path) = current.filter(|p| store::allowed(p)) {
            vis(ctx, cb, 3, &path, "", "")
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canopy_library_change(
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
) -> i32 {
    if count > 10000
        || n > count
        || revision == 0
        || (count > 0 && rows.is_null())
        || (n > 0 && indices.is_null())
    {
        return 0;
    }
    let input = if count == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(rows, count) }
    };
    let selected = if n == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(indices, n) }
    };
    if !store::selection_valid(selected,count) { return 0; }
    let name = unsafe { text(name) }.unwrap_or_default();
    let path = unsafe { text(path) }.unwrap_or_default();
    let (current, timing, loading) = crate::with_player(|p| {
        let loading = p.transport.state().load == 1;
        let current = if p.transport.state().load == 2 {
            p.playlist.path().map(str::to_owned)
        } else {
            None
        };
        let timing = if op == 6 && flag1 != 0 && current.as_deref() == Some(p.source.as_str()) {
            let now = p.now();
            p.transport.tick(now);
            p.sync_transport();
            (p.transport.state().load == 2).then(|| p.timeline())
        } else {
            None
        };
        (current, timing, loading)
    });
    let keep = crate::settings::get("bKeepHistory", 1) != 0;
    let limit = crate::settings::get("iRecentFilesNumber", 20).max(0);
    enum ResultAction {
        Failed,
        Done,
        Play(String, i64),
    }
    let result = access(|s| {
        let Some(view) = s.views.iter().find(|v| v.revision == revision).cloned() else {
            return ResultAction::Failed;
        };
        if !store::action(op, tab, count, n, view.mode) {
            return ResultAction::Failed;
        }
        if op == 6 {
            if !store::mutation_allowed(6,&name,&path,flag2!=0,current.as_deref()==Some(&path),flag1!=0,timing.is_some()) {
                return ResultAction::Failed;
            }
            let old = s.data.clone();
            let (position, duration) = timing.unwrap_or((0, 0));
            let Some(pos) = store::favorite_position(flag1 != 0, position, duration) else {
                return ResultAction::Failed;
            };
            s.data.files.push(Row {
                title: name,
                path,
                position: pos,
            });
            s.data.fav_remember = flag1 != 0;
            s.data.fav_relative = flag2 != 0;
            return if persist(s, old) {
                ResultAction::Done
            } else {
                ResultAction::Failed
            };
        }
        let tab = tab as usize;
        let rows = group(s, tab);
        let count = if tab == 0 {
            if view.mode == 1 && loading {
                0
            } else {
                store::view_field(view.mode, keep, limit, rows.len(), 1).unwrap_or(0)
            }
        } else {
            rows.len()
        };
        let actual = &rows[..count];
        let baseline = &view.tabs[tab];
        if input.len() != actual.len() {
            return ResultAction::Failed;
        }
        for (input, row) in input.iter().zip(actual) {
            if unsafe { text(input.title) }.as_deref() != Some(displayed(row, view.mode).as_str())
                || unsafe { text(input.path) }.as_deref() != Some(row.path.as_str())
                || unsafe { text(input.position) }.as_deref() != Some(stamp(row).as_str())
            {
                return ResultAction::Failed;
            }
        }
        let present:Vec<u8>=rows.iter().map(|row| {
            u8::from(op != 3 || store::remote(&row.path) || Path::new(&row.path).exists())
        }).collect();
        let Some(plan)=store::change_plan(rows,baseline,count,selected,&present,op,tab as i32,view.mode,flag1!=0) else {
            return ResultAction::Failed;
        };
        if op == 0 {
            let r = &actual[selected[0]];
            let Some(start) = store::play_start(tab as i32, r.position) else {
                return ResultAction::Failed;
            };
            return ResultAction::Play(r.path.clone(), start);
        }
        let old = s.data.clone();
        let items = group_mut(s, tab);
        match op {
            1 | 2 | 3 | 5 => {
                let mut old:Vec<_>=std::mem::take(items).into_iter().map(Some).collect();
                *items=plan.into_iter().map(|i|old[i].take().expect("Blood library permutation")).collect();
            }
            4 => {
                if !store::mutation_allowed(4,&name,&path,false,false,false,false) {
                    return ResultAction::Failed;
                }
                items[selected[0]].title = name;
                items[selected[0]].path = path;
            }
            _ => return ResultAction::Failed,
        }
        if persist(s, old) {
            ResultAction::Done
        } else {
            ResultAction::Failed
        }
    });
    match result {
        Some(ResultAction::Done) => 1,
        Some(ResultAction::Play(path, pos)) => crate::with_player(|p| {
            if p.transport.state().load == 1 || !p.playlist.open(&[path]) {
                return 0;
            }
            i32::from(p.load_current(pos))
        }),
        _ => 0,
    }
}
type TextVisitor = unsafe extern "C" fn(*mut c_void, *const u16, usize);
fn send_text(ctx: *mut c_void, visit: TextVisitor, value: &str) {
    let wide = crate::wide(value);
    unsafe { visit(ctx, wide.as_ptr(), wide.len().saturating_sub(1)) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_last_folder(ctx: *mut c_void, visitor: Option<TextVisitor>) {
    if let Some(v) = visitor {
        send_text(ctx, v, &last_folder())
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_open_options(
    ctx: *mut c_void,
    visitor: Option<unsafe extern "C" fn(*mut c_void, i32, *const u16, usize)>,
) -> i32 {
    let Some(v) = visitor else { return 0 };
    let keep = crate::settings::get("bKeepHistory", 1) != 0;
    let limit = crate::settings::get("iRecentFilesNumber", 20).max(0);
    let Some((history, paste)) = access(|s| {
        let count = store::view_field(1, keep, limit, s.data.history.len(), 1).unwrap_or(0);
        (s.data.history[..count].to_vec(), s.data.paste)
    }) else {
        return 0;
    };
    for row in history {
        let path = crate::wide(&row.path);
        unsafe { v(ctx, 0, path.as_ptr(), path.len() - 1) }
    }
    i32::from(paste)
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_open_clipboard(enabled: i32) {
    let _ = access(|s| {
        let old = s.data.clone();
        s.data.paste = enabled != 0;
        persist(s, old);
    });
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_subtitle_paths(ctx: *mut c_void, visitor: Option<TextVisitor>) {
    if let Some(v) = visitor {
        send_text(ctx, v, ".;.\\subtitles;.\\*subs;.\\*sub;.\\sub *")
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_subtitle_matches(
    video: *const u16,
    profile: *const *const u16,
    count: usize,
    ctx: *mut c_void,
    visitor: Option<TextVisitor>,
) {
    let Some(v) = visitor else { return };
    let Some(video) = (unsafe { text(video) }) else {
        return;
    };
    if video.contains("://") || profile.is_null() || count == 0 || count > 256 {
        return;
    }
    let video = Path::new(&video);
    let Some(dir) = video.parent() else { return };
    let Some(stem) = video.file_stem().and_then(|x| x.to_str()) else {
        return;
    };
    let mut dirs = vec![dir.to_path_buf(), dir.join("Subs").join(stem)];
    for ptr in unsafe { std::slice::from_raw_parts(profile, count) } {
        if let Some(value) = unsafe { text(*ptr) } {
            for part in value.split(';').filter(|x| !x.is_empty()) {
                let candidate = Path::new(part);
                let resolved = if candidate.is_absolute() {
                    candidate.to_path_buf()
                } else {
                    dir.join(candidate)
                };
                if part.contains('*') {
                    let Some(pattern) = resolved.file_name().and_then(|s| s.to_str()) else {
                        continue;
                    };
                    let Some(parent) = resolved.parent() else {
                        continue;
                    };
                    if parent.to_string_lossy().contains('*') {
                        continue;
                    }
                    if let Ok(entries) = std::fs::read_dir(parent) {
                        for e in entries.flatten().take(10000) {
                            if e.path().is_dir()
                                && e.file_name()
                                    .to_str()
                                    .is_some_and(|n| store::glob(pattern, n))
                            {
                                dirs.push(e.path());
                            }
                        }
                    }
                } else {
                    dirs.push(resolved);
                }
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for e in entries.flatten().take(10000) {
            let p = e.path();
            let Some(name) = p.file_name().and_then(|x| x.to_str()) else {
                continue;
            };
            if p.is_file() && store::subtitle_match(stem, name) {
                let text = p.to_string_lossy().into_owned();
                if seen.insert(text.to_lowercase()) {
                    send_text(ctx, v, &text)
                }
            }
        }
    }
}

#[derive(Default)]
struct CopyInfo {
    name: String,
    destination: String,
    message: String,
    written: u64,
    length: u64,
    phase: i32,
}
struct CopyJob {
    source: PathBuf,
    udp: Option<(std::net::Ipv4Addr,u16)>,
    info: std::sync::Arc<Mutex<CopyInfo>>,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    command: std::sync::Arc<std::sync::atomic::AtomicU32>,
    worker: Option<std::thread::JoinHandle<()>>,
    name: Vec<u16>,
    destination: Vec<u16>,
    message: Vec<u16>,
}
#[repr(C)]
pub struct CopyStatus {
    name: *const u16,
    destination: *const u16,
    message: *const u16,
    written: u64,
    length: u64,
    phase: i32,
    index: i32,
    count: i32,
    flags: i32,
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_copy_create() -> *mut c_void {
    let source = crate::with_player(|p| p.playlist.path().map(PathBuf::from));
    let Some(source) = source else {
        crate::set_error("Open a local file or UDP stream to save a copy");
        return std::ptr::null_mut();
    };
    let text = source.to_string_lossy();
    let is_udp = text.get(..6).is_some_and(|s|s.eq_ignore_ascii_case("udp://"));
    let udp = if is_udp { copy_udp::parse(&text) } else { None };
    if (is_udp && udp.is_none()) || (!is_udp && !source.is_file()) {
        crate::set_error("Invalid UDP stream or local file");
        return std::ptr::null_mut();
    }
    let name = if udp.is_some() { "streaming_saved.ts".into() } else { source
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned() };
    let info = CopyInfo {
        name,
        ..Default::default()
    };
    Box::into_raw(Box::new(CopyJob {
        source,
        udp,
        info: std::sync::Arc::new(Mutex::new(info)),
        cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        command: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0)),
        worker: None,
        name: vec![0],
        destination: vec![0],
        message: vec![0],
    }))
    .cast()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_copy_free(job: *mut c_void) {
    if job.is_null() {
        return;
    }
    let mut j = unsafe { Box::from_raw(job.cast::<CopyJob>()) };
    j.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    j.command.store(2, std::sync::atomic::Ordering::Release);
    if let Some(h) = j.worker.take() {
        let _ = h.join();
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_copy_start(
    job: *mut c_void,
    path: *const u16,
    merge: i32,
    overwrite: i32,
) {
    use std::sync::atomic::Ordering;
    let Some(j) = (unsafe { job.cast::<CopyJob>().as_mut() }) else {
        return;
    };
    let Some(dest) = (unsafe { text(path) }) else {
        if let Ok(mut info)=j.info.lock() { info.phase=4; info.message="Select a destination file".into(); }
        return;
    };
    if let Some(h) = j.worker.take() {
        if !h.is_finished() {
            j.worker = Some(h);
            return;
        }
        let _ = h.join();
    }
    let mut info = match j.info.lock() {
        Ok(v) => v,
        Err(_) => return,
    };
    let dst = PathBuf::from(&dest);
    if dst.is_dir() {
        info.phase = 4;
        info.message = "Choose a file instead of a folder".into();
        return;
    }
    let policy = if j.udp.is_some() { copy_udp::policy(&dest,dst.exists(),overwrite,merge) } else { store::copy_policy(
        &j.source.to_string_lossy(),
        &dest,
        dst.exists(),
        overwrite,
        merge,
    ) };
    if policy == 0 {
        info.phase = 4;
        info.message = "Unsupported destination, merge, or identical source".into();
        return;
    }
    if j.udp.is_none() && dst.exists() && store::same_file(&dst, &j.source).unwrap_or(true) {
        info.phase = 4;
        info.message = "Source and destination are the same".into();
        return;
    }
    info.destination = dest;
    info.written = 0;
    info.length = if j.udp.is_some() { 0 } else { std::fs::metadata(&j.source).map(|m| m.len()).unwrap_or(0) };
    if policy == 2 {
        info.phase = 6;
        info.message = "Destination already exists".into();
        return;
    }
    info.phase = if j.udp.is_some() { copy_udp::phase(1) } else { 1 };
    info.message.clear();
    drop(info);
    j.cancel.store(false, Ordering::Relaxed);
    j.command.store(0, Ordering::Release);
    let source = j.source.clone();
    let udp = j.udp;
    let shared = j.info.clone();
    let cancel = j.cancel.clone();
    let command = j.command.clone();
    j.worker = Some(std::thread::spawn(move || {
        let result = if let Some(udp)=udp {
            let finishing_shared=shared.clone();
            copy_udp::record(udp,&dst,overwrite != 0,&command,|n|{
                if let Ok(mut s)=shared.lock() { s.written+=n; }
            },||{
                if let Ok(mut s)=finishing_shared.lock() { s.phase=copy_udp::phase(2); }
            })
        } else { store::copy_local(&source, &dst, overwrite != 0, &cancel, |n| {
            if let Ok(mut s) = shared.lock() {
                s.written += n as u64;
            }
        }) };
        if let Ok(mut s) = shared.lock() {
            match result {
                Ok(true) => {
                    s.phase = if udp.is_some() { copy_udp::phase(3) } else { 3 };
                    s.message = "Copy saved".into()
                }
                Ok(false) => {
                    s.phase = if udp.is_some() { copy_udp::phase(4) } else { 5 };
                    s.message = "Copy cancelled".into()
                }
                Err(e) => {
                    s.phase = if udp.is_some() { copy_udp::phase(5) } else { 4 };
                    s.message = e.to_string()
                }
            }
        }
    }));
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_copy_stop(job: *mut c_void, keep: i32) {
    if let Some(j) = unsafe { job.cast::<CopyJob>().as_mut() } {
        if j.udp.is_some() {
            if keep != 0 { let _=j.command.compare_exchange(0,1,std::sync::atomic::Ordering::AcqRel,std::sync::atomic::Ordering::Acquire); }
            else { j.command.store(2,std::sync::atomic::Ordering::Release); }
        } else { j.cancel.store(true, std::sync::atomic::Ordering::Relaxed); }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_copy_status(job: *mut c_void, out: *mut CopyStatus) {
    let (Some(j), Some(out)) = (unsafe { job.cast::<CopyJob>().as_mut() }, unsafe {
        out.as_mut()
    }) else {
        return;
    };
    let Ok(s) = j.info.lock() else { return };
    j.name = crate::wide(&s.name);
    j.destination = crate::wide(&s.destination);
    j.message = crate::wide(&s.message);
    *out = CopyStatus {
        name: j.name.as_ptr(),
        destination: j.destination.as_ptr(),
        message: j.message.as_ptr(),
        written: s.written,
        length: s.length,
        phase: s.phase,
        index: 0,
        count: 1,
        flags: if j.udp.is_some() {4} else {0},
    };
}
