//! Windows shell dialogs and host adapter for Blood opening policy.
use std::{collections::VecDeque, ffi::c_void, path::{Path, PathBuf}, sync::{Mutex, atomic::{AtomicBool, AtomicI32, AtomicI64, Ordering}}};
#[path = "opening_ipc.rs"] mod ipc;
use windows::{core::PCWSTR, Win32::{Foundation::{HWND, ERROR_CANCELLED}, System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED}, UI::{Shell::{FileOpenDialog, FileSaveDialog, IFileOpenDialog, IFileSaveDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH, FOS_ALLOWMULTISELECT, FOS_DONTADDTORECENT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, Common::COMDLG_FILTERSPEC}, WindowsAndMessaging::IsWindow}}};

unsafe extern "C" {
    fn redux_opening_selection(append: i32, mode: i32, sources: i64, entries: i64) -> i32;
    fn redux_opening_group_fields(sources: i64, audio: i64, subtitles: i64) -> i32;
    fn redux_opening_group_start(start: i64, append: i32) -> i64;
    fn redux_opening_file_uri_kind(arg: *const u8, len: usize) -> i32;
    fn redux_opening_file_uri(arg: *const u8, len: usize, out: *mut u8, out_len: usize) -> u64;
    fn redux_opening_path_operand(pending: i32) -> i32;
    fn redux_opening_valid(valid: i32, pending: i32) -> i32;
    fn redux_opening_apply_delay(delay: i64) -> i64;
    fn redux_opening_apply_volume(volume: i64) -> i32;
    fn redux_opening_emit_field(flags: i32, field: i32) -> i32;
    fn redux_opening_monitor(previous: i64, pending: i32, arg: *const u8, len: usize) -> i64;
    fn redux_opening_volume(previous: i64, pending: i32, arg: *const u8, len: usize) -> i64;
    fn redux_opening_dubdelay(previous: i64, pending: i32, arg: *const u8, len: usize) -> i64;
    fn redux_opening_path_kind(arg: *const u8, len: usize) -> i32;
    fn redux_opening_initial(state: *mut OpeningState);
    fn redux_opening_step(state: *mut OpeningState, arg: *const u8, len: usize) -> i32;
    fn redux_opening_tracks(arg: *const u8, len: usize) -> i32;
    fn redux_opening_profile_media(path: *const u8, len: usize, formats: *const u8, formats_len: usize) -> i32;
    fn redux_opening_profile_filter(field: i32, all: *const u8, all_len: usize, audio: *const u8, audio_len: usize, out: *mut u8, out_len: usize) -> u64;
}

type TextVisitor = extern "C" fn(*mut c_void, *const u16, usize);
type LaunchVisitor = extern "C" fn(*mut c_void, i32, *const u16, usize);
static LAUNCH_TAKEN: AtomicBool = AtomicBool::new(false);
static LAUNCH_MODE: AtomicI32 = AtomicI32::new(0);
static LAUNCH_AUDIO_DELAY: AtomicI64 = AtomicI64::new(i64::MIN);
static FORWARDED: Mutex<VecDeque<Launch>> = Mutex::new(VecDeque::new());
static INITIAL_LAUNCH: Mutex<Option<Launch>> = Mutex::new(None);

#[repr(C)]
#[derive(Default, Debug)]
struct OpeningState { flags: i32, mode: i32, close: i32, new_instance: i32, pending: i32, valid: i32, start: i64 }
impl OpeningState {
    fn new() -> Self { let mut state = Self::default(); unsafe { redux_opening_initial(&mut state); } state }
    fn step(&mut self, arg: &str) -> i32 { unsafe { redux_opening_step(self, arg.as_ptr(), arg.len()) } }
    fn valid(&self) -> bool { unsafe { redux_opening_valid(self.valid, self.pending) != 0 } }
}
fn prepare_path(state: &OpeningState, arg: String) -> Result<String, String> {
    // Values for /monitor and timestamps are not file operands.
    if unsafe { redux_opening_path_operand(state.pending) } == 0 { return Ok(arg); }
    if unsafe { redux_opening_file_uri_kind(arg.as_ptr(), arg.len()) } == 0 { return Ok(arg); }
    let mut bytes = vec![0u8; arg.len().saturating_add(2)];
    let len = unsafe { redux_opening_file_uri(arg.as_ptr(), arg.len(), bytes.as_mut_ptr(), bytes.len()) } as usize;
    if len == 0 || len > bytes.len() { return Err("Invalid or unsupported file URI".into()); }
    bytes.truncate(len);
    String::from_utf8(bytes).map_err(|_| "Invalid file URI encoding".into())
}
#[derive(Default, Debug, PartialEq)]
struct Launch { paths: [Vec<String>; 3], flags: i32, start: i64, mode: i32, close: bool, new_instance: bool, valid: bool, monitor: i64, volume: i64, delay_ms: i64 }
fn parse_launch(args: impl IntoIterator<Item = String>) -> Launch {
    let mut state = OpeningState::new();
    let mut paths: [Vec<String>; 3] = Default::default();
    let mut monitor = 0;
    let mut volume = -1;
    let mut delay_ms = i64::MIN;
    for arg in args {
        let arg = match prepare_path(&state, arg) { Ok(arg) => arg, Err(_) => { state.valid = 0; state.pending = 0; continue; } };
        monitor = unsafe { redux_opening_monitor(monitor, state.pending, arg.as_ptr(), arg.len()) };
        volume = unsafe { redux_opening_volume(volume, state.pending, arg.as_ptr(), arg.len()) };
        delay_ms = unsafe { redux_opening_dubdelay(delay_ms, state.pending, arg.as_ptr(), arg.len()) };
        let kind = state.step(&arg);
        if (1..=3).contains(&kind) { paths[(kind - 1) as usize].push(arg); }
    }
    Launch { paths, flags: state.flags, start: state.start, mode: state.mode,
        close: state.close != 0, new_instance: state.new_instance != 0, valid: state.valid(), monitor, volume, delay_ms }
}
fn read_arguments() -> Result<Vec<String>, String> {
    std::env::args_os().skip(1).map(|s| s.into_string().map_err(|_| "Command line contains invalid UTF-16".to_owned())).collect()
}
/// Called once before UI creation; `true` means this process forwarded its
/// launch and should exit. Pass `isolated = true` for tests and multi-instance.
pub fn initialize_instance(isolated: bool) -> Result<bool, String> {
    let args = normalize_args(read_arguments()?)?;
    let launch = parse_launch(args.iter().cloned());
    if !launch.valid { return Err("Invalid or unsupported command line argument".into()); }
    let forwarded = ipc::initialize(&crate::profile_dir(), isolated || launch.new_instance, &args, launch.valid)?;
    if !forwarded {
        *INITIAL_LAUNCH.lock().unwrap_or_else(|e| e.into_inner()) = Some(launch);
    }
    Ok(forwarded)
}
/// One-based requested display, respecting switch operands and the last
/// /monitor occurrence. The host retains its secondary-display guard.
pub fn requested_monitor() -> Option<usize> {
    let value = INITIAL_LAUNCH.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|l| l.monitor)
        .or_else(|| read_arguments().ok().map(|args| parse_launch(args).monitor))?;
    usize::try_from(value).ok().filter(|index| *index > 0)
}
/// Run on the player thread during its regular polling cycle, without any
/// outstanding player borrow. This queues one frontend notification per launch.
pub fn process_forwarded() {
    loop {
        if FORWARDED.lock().unwrap_or_else(|e| e.into_inner()).len() >= 128 { break; }
        let Some(args) = ipc::take() else { break };
        if !valid_forward(&args) { continue; }
        let launch = parse_launch(args);
        FORWARDED.lock().unwrap_or_else(|e| e.into_inner()).push_back(launch);
        crate::with_player(|p| p.queued.push_back(0x10014));
    }
}
#[cfg(test)]
pub fn enqueue_test_launch(args: impl IntoIterator<Item = String>) {
    FORWARDED.lock().unwrap().push_back(parse_launch(args));
}
/// Selection after `mpc_take_launch`: 0 no open, 1 replace/open, 2 append,
/// 3 append then open the first added item, 4 open the current playlist item.
/// Returns -1 for invalid values. The frontend owns playlist/UI operations.
pub fn launch_selection(append: bool, sources: usize, entries: usize) -> i32 {
    let mode = LAUNCH_MODE.load(Ordering::Acquire);
    unsafe { redux_opening_selection(append.into(), mode, i64::try_from(sources).unwrap_or(i64::MAX), i64::try_from(entries).unwrap_or(i64::MAX)) }
}
/// Track bits for a selection: bit 1 audio and bit 2 subtitles. Native
/// multi-file mode does not group companions with individual entries.
pub fn launch_group_fields(sources: usize, audio: usize, subtitles: usize) -> i32 {
    unsafe { redux_opening_group_fields(i64::try_from(sources).unwrap_or(i64::MAX), i64::try_from(audio).unwrap_or(i64::MAX), i64::try_from(subtitles).unwrap_or(i64::MAX)) }
}
/// Discard the current launch mode when no `load_current` will follow, e.g.
/// append-only or an empty/failed selection, so a later unrelated open is clean.
pub fn discard_launch_mode() { LAUNCH_MODE.store(0, Ordering::Release); LAUNCH_AUDIO_DELAY.store(i64::MIN, Ordering::Release); }
/// Consume the launch audio shift once when a source actually starts.
pub fn take_launch_audio_delay() -> Option<i32> { i32::try_from(LAUNCH_AUDIO_DELAY.swap(i64::MIN, Ordering::AcqRel)).ok() }
/// Call immediately after `mpc_take_launch`: 0 default, 1 open paused, 2 play.
pub fn take_launch_mode() -> i32 { LAUNCH_MODE.swap(0, Ordering::AcqRel) }
fn valid_forward(args: &[String]) -> bool {
    if args.len() > 1024 { return false; }
    let launch = parse_launch(args.iter().cloned());
    launch.valid && launch.paths.iter().flatten().all(|path| {
        let kind = unsafe { redux_opening_path_kind(path.as_ptr(), path.len()) };
        kind == 2 || (kind == 1 && Path::new(path).is_absolute())
    })
}
fn normalize_args(args: Vec<String>) -> Result<Vec<String>, String> {
    let mut state = OpeningState::new();
    let mut output = Vec::with_capacity(args.len());
    for arg in args {
        let arg = prepare_path(&state, arg)?;
        let kind = state.step(&arg);
        if (1..=3).contains(&kind) && unsafe { redux_opening_path_kind(arg.as_ptr(), arg.len()) } == 1 {
            let path = Path::new(&arg);
            if !path.is_absolute() {
                let full = std::path::absolute(path).map_err(|_| "Cannot resolve a relative launch path")?;
                output.push(full.into_os_string().into_string().map_err(|_| "Resolved path contains invalid UTF-16")?);
                continue;
            }
        }
        output.push(arg);
    }
    Ok(output)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_take_launch(queued: i32, context: *mut c_void, visit: LaunchVisitor, start: *mut i64) -> i32 {
    let launch = if queued != 0 {
        let Some(item) = FORWARDED.lock().unwrap_or_else(|e| e.into_inner()).pop_front() else { return -1 }; item
    } else {
        if LAUNCH_TAKEN.swap(true, Ordering::AcqRel) { return -1; }
        let snapshot = INITIAL_LAUNCH.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(launch) = snapshot { launch } else {
            let args = match read_arguments().and_then(normalize_args) {
                Ok(args) => args,
                Err(error) => { crate::set_error(&error); return -1; }
            };
            parse_launch(args)
        }
    };
    if !launch.valid { crate::set_error("Invalid or unsupported command line argument"); return -1; }
    LAUNCH_MODE.store(launch.mode, Ordering::Release);
    LAUNCH_AUDIO_DELAY.store(unsafe { redux_opening_apply_delay(launch.delay_ms) }, Ordering::Release);
    let volume = unsafe { redux_opening_apply_volume(launch.volume) };
    if volume >= 0 { crate::commands::mpc_set_volume(volume); }
    if launch.close { crate::commands::mpc_command(912); }
    if !start.is_null() { unsafe { *start = launch.start; } }
    for (field, paths) in launch.paths.iter().enumerate() {
        if unsafe { redux_opening_emit_field(launch.flags, field as i32) } == 0 { continue; }
        for path in paths { let w = crate::wide(path); visit(context, field as i32, w.as_ptr(), w.len() - 1); }
    }
    launch.flags
}

#[unsafe(no_mangle)]
pub extern "C" fn mpc_picker_options(field: i32, context: *mut c_void, visit: TextVisitor) -> i32 {
    let all = crate::settings::extensions(false).join("|");
    let audio = crate::settings::extensions(true).join("|");
    let mut bytes = vec![0u8; 32768];
    let len = unsafe { redux_opening_profile_filter(field, all.as_ptr(), all.len(), audio.as_ptr(), audio.len(), bytes.as_mut_ptr(), bytes.len()) } as usize;
    if let Some(filter) = bytes.get(..len).and_then(|s| std::str::from_utf8(s).ok()).filter(|s| !s.is_empty()) {
        let w = crate::wide(filter); visit(context, w.as_ptr(), w.len() - 1);
    }
    crate::settings::get("KeepHistory", 1)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_open_supports_tracks(path: *const u16) -> i32 {
    let path = unsafe { crate::wide_string(path) };
    unsafe { redux_opening_tracks(path.as_ptr(), path.len()) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_open_group(source: *const u16, tracks: *const *const u16, audio: usize, subtitles: usize, append: i32, start: i64) -> i32 {
    let source = unsafe { crate::wide_string(source) };
    let Some(count) = audio.checked_add(subtitles) else { return 0 };
    if source.is_empty() || count > 4096 || (count > 0 && tracks.is_null()) { return 0; }
    if unsafe { redux_opening_group_fields(1, audio as i64, subtitles as i64) } < 0 { return 0; }
    if count > 0 && unsafe { redux_opening_tracks(source.as_ptr(), source.len()) } == 0 { return 0; }
    let mut names = Vec::with_capacity(count);
    for i in 0..count { let p = unsafe { *tracks.add(i) }; if p.is_null() { return 0; } let s = unsafe { crate::wide_string(p) }; if s.is_empty() { return 0; } names.push(s); }
    let ms = unsafe { redux_opening_group_start(start, i32::from(append != 0)) };
    crate::with_player(|p| {
        if append != 0 {
            return if count == 0 { i32::from(p.playlist.append(&[source])) }
                else { i32::from(p.playlist.append_group(source, names[..audio].to_vec(), names[audio..].to_vec())) };
        }
        let opened = if count == 0 { p.playlist.open(&[source]) }
            else { p.playlist.open_group(source, names[..audio].to_vec(), names[audio..].to_vec()) };
        i32::from(opened && p.load_current(ms))
    })
}

fn folder_files(path: &Path, recursive: bool, formats: &str, output: &mut Vec<String>) -> std::io::Result<()> {
    let mut entries = std::fs::read_dir(path)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let kind = entry.file_type()?;
        if kind.is_file() { let name = entry.path().to_string_lossy().into_owned(); if unsafe { redux_opening_profile_media(name.as_ptr(), name.len(), formats.as_ptr(), formats.len()) } != 0 { output.push(name); } }
        else if recursive && kind.is_dir() && !kind.is_symlink() { folder_files(&entry.path(), true, formats, output)?; }
    }
    Ok(())
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_open_folder(source: *const u16, recursive: i32) -> i32 {
    let path = unsafe { crate::wide_string(source) };
    if !Path::new(&path).is_dir() { return -2; }
    let mut files = Vec::new();
    let formats = crate::settings::extensions(false).join("|");
    if folder_files(Path::new(&path), recursive != 0, &formats, &mut files).is_err() || files.is_empty() { return 0; }
    crate::with_player(|p| i32::from(p.playlist.open(&files) && p.load_current(-1)))
}

struct Apartment;
impl Apartment { unsafe fn enter() -> windows::core::Result<Self> { unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?; } Ok(Self) } }
impl Drop for Apartment { fn drop(&mut self) { unsafe { CoUninitialize() } } }
fn owner(hwnd: isize) -> HWND { HWND(hwnd as *mut c_void) }
fn cancelled(e: &windows::core::Error) -> bool { e.code().0 == (0x80070000u32 | ERROR_CANCELLED.0) as i32 }
unsafe fn initial_folder(value: *const u16) -> Option<IShellItem> {
    let fallback;
    let path = if value.is_null() || unsafe { *value } == 0 { fallback = crate::wide(&crate::library::last_folder()); PCWSTR(fallback.as_ptr()) } else { PCWSTR(value) };
    unsafe { SHCreateItemFromParsingName(path, None).ok() }
}
unsafe fn send_path(item: IShellItem, context: *mut c_void, visit: TextVisitor) -> windows::core::Result<()> {
    let path = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH)? };
    let mut len = 0; while unsafe { *path.0.add(len) } != 0 { len += 1; }
    visit(context, path.0, len);
    unsafe { CoTaskMemFree(Some(path.0.cast())) };
    Ok(())
}
#[repr(C)]
pub struct FileType { label: *const u16, pattern: *const u16 }
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_pick_paths(hwnd: isize, title: *const u16, initial: *const u16, history: i32, multiple: i32, types: *const FileType, count: u32, context: *mut c_void, visit: TextVisitor) -> i32 {
    let result = (|| -> windows::core::Result<i32> { unsafe {
        let _apt = Apartment::enter()?;
        if !IsWindow(Some(owner(hwnd))).as_bool() { return Ok(-1); }
        if count > 0 && types.is_null() { return Ok(-1); }
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let mut options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR;
        if history == 0 { options |= FOS_DONTADDTORECENT; }
        if count == 0 { options |= FOS_PICKFOLDERS; } else {
            options |= FOS_FILEMUSTEXIST;
            if multiple != 0 { options |= FOS_ALLOWMULTISELECT; }
            let raw = std::slice::from_raw_parts(types, count as usize);
            let filters: Vec<_> = raw.iter().map(|f| COMDLG_FILTERSPEC { pszName: PCWSTR(f.label), pszSpec: PCWSTR(f.pattern) }).collect();
            dialog.SetFileTypes(&filters)?; dialog.SetFileTypeIndex(1)?;
        }
        dialog.SetOptions(options)?;
        if let Some(folder) = initial_folder(initial) { let _ = dialog.SetFolder(&folder); }
        if !title.is_null() { dialog.SetTitle(PCWSTR(title))?; }
        if let Err(e) = dialog.Show(Some(owner(hwnd))) { return if cancelled(&e) { Ok(0) } else { Err(e) }; }
        let items = dialog.GetResults()?; let n = items.GetCount()?;
        if n == 0 { return Ok(-1); }
        for i in 0..n { send_path(items.GetItemAt(i)?, context, visit)?; }
        Ok(1)
    }})(); result.unwrap_or(-1)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_copy_pick(hwnd: isize, name: *const u16, tracks: i32, context: *mut c_void, visit: unsafe extern "C" fn(*mut c_void, *const u16)) -> i32 {
    let result = (|| -> windows::core::Result<i32> { unsafe {
        let _apt = Apartment::enter()?;
        if !IsWindow(Some(owner(hwnd))).as_bool() { return Ok(-1); }
        let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR)?;
        dialog.SetTitle(windows::core::w!("Save a copy"))?;
        if !name.is_null() { dialog.SetFileName(PCWSTR(name))?; }
        let filename = crate::wide_string(name);
        if let Some(ext) = PathBuf::from(filename).extension().and_then(|s| s.to_str()).filter(|s| !s.is_empty()) {
            let ext = ext.to_owned(); let pattern = crate::wide(&format!("*.{ext}")); let label = crate::wide(&format!("Media (*.{ext})")); let extension = crate::wide(&ext);
            let filters = [COMDLG_FILTERSPEC { pszName: PCWSTR(label.as_ptr()), pszSpec: PCWSTR(pattern.as_ptr()) }, COMDLG_FILTERSPEC { pszName: windows::core::w!("All files"), pszSpec: windows::core::w!("*.*") }];
            dialog.SetFileTypes(&filters[..if tracks > 1 { 1 } else { 2 }])?; dialog.SetDefaultExtension(PCWSTR(extension.as_ptr()))?;
        }
        if let Some(folder) = initial_folder(std::ptr::null()) { let _ = dialog.SetFolder(&folder); }
        if let Err(e) = dialog.Show(Some(owner(hwnd))) { return if cancelled(&e) { Ok(0) } else { Err(e) }; }
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        visit(context, path.0); CoTaskMemFree(Some(path.0.cast())); Ok(1)
    }})(); result.unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn delayed_audio_and_volume_are_consumed_and_validated() {
        let l = parse_launch(["", "/volume", "75tail", "/dubdelay", "C:\\音声 DELAY -250ms.ac3", "/sub", "C:\\字幕.srt", "C:\\映画.mkv"].into_iter().map(str::to_owned));
        assert!(l.valid); assert_eq!(l.volume, 75); assert_eq!(l.delay_ms, -250);
        assert_eq!(l.paths[0], ["C:\\映画.mkv"]); assert_eq!(l.paths[1], ["C:\\音声 DELAY -250ms.ac3"]);
        assert_eq!(l.paths[2], ["C:\\字幕.srt"]);
        assert_eq!(parse_launch(["/volume", "bad"].into_iter().map(str::to_owned)).volume, 0);
        assert!(!parse_launch(["/volume", "101", "C:\\movie.mkv"].into_iter().map(str::to_owned)).valid);
        assert!(!parse_launch(["/volume"].into_iter().map(str::to_owned)).valid);
        assert!(!parse_launch(["-"].into_iter().map(str::to_owned)).valid);
        assert_eq!(parse_launch(["/sub", "/volume"].into_iter().map(str::to_owned)).volume, -1);
    }
    #[test] fn delayed_audio_is_one_shot_and_discarded_with_launch() {
        extern "C" fn receive(_: *mut c_void, _: i32, _: *const u16, _: usize) {}
        let prior = LAUNCH_AUDIO_DELAY.swap(i64::MIN, Ordering::AcqRel);
        let l = parse_launch(["/dubdelay", "C:\\audio DELAY -250.ac3", "C:\\movie.mkv"].into_iter().map(str::to_owned));
        FORWARDED.lock().unwrap().push_back(l);
        assert_eq!(unsafe { mpc_take_launch(1, std::ptr::null_mut(), receive, std::ptr::null_mut()) }, 0);
        assert_eq!(take_launch_audio_delay(), Some(-250)); assert_eq!(take_launch_audio_delay(), None);
        let l = parse_launch(["/dubdelay", "C:\\audio DELAY 42.ac3", "C:\\movie.mkv"].into_iter().map(str::to_owned));
        FORWARDED.lock().unwrap().push_back(l);
        assert_eq!(unsafe { mpc_take_launch(1, std::ptr::null_mut(), receive, std::ptr::null_mut()) }, 0);
        discard_launch_mode(); assert_eq!(take_launch_audio_delay(), None);
        LAUNCH_AUDIO_DELAY.store(prior, Ordering::Release);
    }
    #[test] fn invalid_queued_launch_has_no_partial_effects() {
        extern "C" fn unexpected(_: *mut c_void, _: i32, _: *const u16, _: usize) { panic!("invalid launch callback") }
        let old_mode = LAUNCH_MODE.swap(1, Ordering::AcqRel);
        let old_delay = LAUNCH_AUDIO_DELAY.swap(25, Ordering::AcqRel);
        FORWARDED.lock().unwrap().push_back(parse_launch(["C:\\movie.mkv", "/unknown"].into_iter().map(str::to_owned)));
        let mut start = 7;
        assert_eq!(unsafe { mpc_take_launch(1, std::ptr::null_mut(), unexpected, &mut start) }, -1);
        assert_eq!(start, 7); assert_eq!(take_launch_mode(), 1); assert_eq!(take_launch_audio_delay(), Some(25));
        LAUNCH_MODE.store(old_mode, Ordering::Release); LAUNCH_AUDIO_DELAY.store(old_delay, Ordering::Release);
    }
    #[test] fn launch_zero_and_absent_delay_match_native_one_shot() {
        extern "C" fn receive(_: *mut c_void, _: i32, _: *const u16, _: usize) {}
        let absent = parse_launch(["/dubdelay", "C:\\audio.ac3"].into_iter().map(str::to_owned));
        let zero = parse_launch(["/dubdelay", "C:\\audio DELAY 0ms.ac3"].into_iter().map(str::to_owned));
        assert_eq!(absent.delay_ms, i64::MIN); assert_eq!(zero.delay_ms, 0);
        for launch in [absent, zero] {
            FORWARDED.lock().unwrap().push_back(launch);
            assert_eq!(unsafe { mpc_take_launch(1, std::ptr::null_mut(), receive, std::ptr::null_mut()) }, 0);
            assert_eq!(take_launch_audio_delay(), None);
        }
        let reset = parse_launch(["/dubdelay", "C:\\audio DELAY -250ms.ac3", "/dubdelay", "C:\\other DELAY 0ms.ac3"].into_iter().map(str::to_owned));
        assert_eq!(reset.delay_ms, 0);
        let preserved = parse_launch(["/dubdelay", "C:\\audio DELAY -250ms.ac3", "/dubdelay", "C:\\other.ac3"].into_iter().map(str::to_owned));
        assert_eq!(preserved.delay_ms, -250);
        discard_launch_mode();
    }
    #[test] fn launch_switch_operands_and_zero_start_are_not_sources() {
        let l = parse_launch(["/start", "0", "/volume", "/play", "/monitor", "/new", "/sub", "/open", "/dubdelay", "C:\\音声 DELAY 42ms.ac3", "/play", "C:\\映画.mkv"].into_iter().map(str::to_owned));
        assert!(l.valid); assert_eq!(l.start, 0); assert_eq!(l.volume, 0);
        assert_eq!(l.monitor, 0); assert!(!l.new_instance); assert_eq!(l.mode, 2);
        assert_eq!(l.paths[0], ["C:\\映画.mkv"]); assert_eq!(l.paths[1], ["C:\\音声 DELAY 42ms.ac3"]); assert_eq!(l.paths[2], ["/open"]);
        assert_eq!(l.delay_ms, 42);
        assert_eq!(unsafe { redux_opening_group_start(l.start, 0) }, 0);
        assert_eq!(unsafe { redux_opening_group_start(l.start, 1) }, -1);
        for switch in ["/start", "/startpos", "/volume", "/monitor", "/sub", "/dubdelay"] {
            assert!(!parse_launch([switch].into_iter().map(str::to_owned)).valid);
        }
    }
    #[test] fn command_line_companions_and_monitor() {
        let l = parse_launch(["/monitor", "2", "/SuB", "C:\\字幕.srt", "/dub", "C:\\audio.ac3", "/startpos", "01:02:03.500", "/fullscreen", "C:\\影片.mkv"].into_iter().map(str::to_owned));
        assert_eq!(l.paths, [vec!["C:\\影片.mkv"], vec!["C:\\audio.ac3"], vec!["C:\\字幕.srt"]]);
        assert_eq!(l.start, 37_235_000_000); assert_eq!(l.flags, 4); assert_eq!(l.monitor, 2);
    }
    #[test] fn forwarding_accepts_only_opening_switches() {
        assert!(valid_forward(&["/open".into(), "C:\\movie.mkv".into(), "/monitor".into(), "2".into()]));
        assert!(!valid_forward(&["/shutdown".into()]));
        assert!(!valid_forward(&["/sub".into()]));
        let normalized = normalize_args(vec!["missing-relative.mkv".into()]).unwrap();
        assert!(valid_forward(&normalized));
        let l = parse_launch(["/open", "C:\\a.mkv", "/play"].into_iter().map(str::to_owned));
        assert_eq!(l.mode, 1);
    }
    #[test] fn monitor_uses_last_real_switch_and_ignores_operands() {
        let launch = parse_launch(["/monitor", "1", "/sub", "/monitor", "/monitor", "2", "C:\\movie.mkv"].into_iter().map(str::to_owned));
        assert!(launch.valid); assert_eq!(launch.monitor, 2);
        assert_eq!(launch.paths[2], ["/monitor"]);
        let only_operand = parse_launch(["/sub", "/monitor", "C:\\movie.mkv"].into_iter().map(str::to_owned));
        assert_eq!(only_operand.monitor, 0);
        let mut snapshot = INITIAL_LAUNCH.lock().unwrap();
        let old = snapshot.replace(launch);
        drop(snapshot);
        assert_eq!(requested_monitor(), Some(2));
        *INITIAL_LAUNCH.lock().unwrap() = old;
    }
    #[test] fn initial_snapshot_is_consumed_once_without_stale_mode_changes() {
        extern "C" fn receive(ctx: *mut c_void, field: i32, value: *const u16, len: usize) {
            let output = unsafe { &mut *ctx.cast::<[Vec<String>; 3]>() };
            output[field as usize].push(String::from_utf16(unsafe { std::slice::from_raw_parts(value, len) }).unwrap());
        }
        let launch = parse_launch(["/monitor", "2", "/open", "/startpos", "00:01.500", "C:\\fixtures\\字幕.mkv"].into_iter().map(str::to_owned));
        let prior_snapshot = INITIAL_LAUNCH.lock().unwrap().replace(launch);
        let prior_taken = LAUNCH_TAKEN.swap(false, Ordering::AcqRel);
        let prior_mode = LAUNCH_MODE.swap(0, Ordering::AcqRel);
        assert_eq!(requested_monitor(), Some(2));
        let mut paths: [Vec<String>; 3] = Default::default();
        let mut start = -1;
        assert_eq!(unsafe { mpc_take_launch(0, (&mut paths as *mut [Vec<String>; 3]).cast(), receive, &mut start) }, 0);
        assert_eq!(paths[0], ["C:\\fixtures\\字幕.mkv"]);
        assert_eq!(start, 15_000_000);
        start = 101;
        assert_eq!(unsafe { mpc_take_launch(0, (&mut paths as *mut [Vec<String>; 3]).cast(), receive, &mut start) }, -1);
        assert_eq!(start, 101);
        assert_eq!(take_launch_mode(), 1);
        LAUNCH_TAKEN.store(prior_taken, Ordering::Release);
        LAUNCH_MODE.store(prior_mode, Ordering::Release);
        *INITIAL_LAUNCH.lock().unwrap() = prior_snapshot;
    }
    #[test] fn stale_queue_notification_does_not_change_mode_or_start() {
        extern "C" fn unexpected(_: *mut c_void, _: i32, _: *const u16, _: usize) { panic!("unexpected callback") }
        assert!(FORWARDED.lock().unwrap().is_empty());
        LAUNCH_MODE.store(1, Ordering::Release);
        let mut start = 456;
        let result = unsafe { mpc_take_launch(1, std::ptr::null_mut(), unexpected, &mut start) };
        assert_eq!(result, -1); assert_eq!(start, 456);
        assert_eq!(take_launch_mode(), 1);
    }
    #[test] fn forwarding_rejects_unresolved_local_operands() {
        assert!(!valid_forward(&["relative.mkv".into()]));
        assert!(!valid_forward(&["/sub".into(), "caption.srt".into(), "C:\\movie.mkv".into()]));
        assert!(valid_forward(&["C:\\movie.mkv".into(), "https://example.invalid/live.m3u8".into()]));
    }
    #[test] fn locked_and_missing_synthetic_inputs_are_resolved_without_probe() {
        use std::os::windows::fs::OpenOptionsExt;
        let Some(root) = std::env::var_os("BLOOD_OPENING_FIXTURE_DIR").map(PathBuf::from) else { return };
        let cwd = std::env::current_dir().unwrap();
        let relative_root = root.strip_prefix(&cwd).expect("fixture root must be inside working directory");
        std::fs::create_dir_all(&root).unwrap();
        let locked = root.join("locked-字幕.mkv");
        std::fs::write(&locked, b"synthetic").unwrap();
        let exclusive = std::fs::OpenOptions::new().read(true).share_mode(0).open(&locked).unwrap();
        assert!(std::fs::File::open(&locked).is_err());
        let rel = relative_root.join("locked-字幕.mkv");
        let missing = relative_root.join("never-created.m3u");
        let result = normalize_args(vec![rel.to_str().unwrap().into(), missing.to_str().unwrap().into(), "https://example.invalid/video".into()]).unwrap();
        assert_eq!(result[0], std::path::absolute(&rel).unwrap().to_str().unwrap());
        assert_eq!(result[1], std::path::absolute(&missing).unwrap().to_str().unwrap());
        assert_eq!(result[2], "https://example.invalid/video");
        assert!(valid_forward(&result));
        extern "C" fn receive(ctx: *mut c_void, field: i32, value: *const u16, len: usize) {
            let output = unsafe { &mut *ctx.cast::<[Vec<String>; 3]>() };
            output[field as usize].push(String::from_utf16(unsafe { std::slice::from_raw_parts(value, len) }).unwrap());
        }
        let old_snapshot = INITIAL_LAUNCH.lock().unwrap().replace(parse_launch(result.clone()));
        let old_taken = LAUNCH_TAKEN.swap(false, Ordering::AcqRel);
        let old_mode = LAUNCH_MODE.swap(0, Ordering::AcqRel);
        let mut paths: [Vec<String>; 3] = Default::default();
        let mut start = -2;
        assert_eq!(unsafe { mpc_take_launch(0, (&mut paths as *mut [Vec<String>; 3]).cast(), receive, &mut start) }, 0);
        assert_eq!(paths[0], result); assert_eq!(start, -1);
        LAUNCH_TAKEN.store(old_taken, Ordering::Release);
        LAUNCH_MODE.store(old_mode, Ordering::Release);
        *INITIAL_LAUNCH.lock().unwrap() = old_snapshot;
        drop(exclusive);
        std::fs::remove_file(locked).unwrap();
    }
    #[test] fn native_launch_switches_and_invalid_paths() {
        let l = parse_launch(["/monitor", "2", "/new", "/close", "/sub", "C:\\字幕.srt", "/dub", "C:\\音声.ac3", "/start", "123ms", "/add", "/play", "https://example.test/live.m3u8"].into_iter().map(str::to_owned));
        assert!(l.valid && l.new_instance && l.close);
        assert_eq!(l.flags, 2); assert_eq!(l.mode, 2); assert_eq!(l.start, 1_230_000);
        assert_eq!(l.paths[0], ["https://example.test/live.m3u8"]);
        assert_eq!(l.paths[1], ["C:\\音声.ac3"]); assert_eq!(l.paths[2], ["C:\\字幕.srt"]);
        assert!(!parse_launch(["/sub"].into_iter().map(str::to_owned)).valid);
        assert!(!parse_launch(["\\\\.\\PhysicalDrive0"].into_iter().map(str::to_owned)).valid);
        assert!(!parse_launch(["ftp://host/clip"].into_iter().map(str::to_owned)).valid);
        assert!(parse_launch(["-new", "C:\\a.m3u"].into_iter().map(str::to_owned)).new_instance);
    }
    #[test] fn multiple_launch_arguments_preserve_quoting_unicode_and_uri_paths() {
        // args_os already applies Windows command-line quoting; embedded spaces are data.
        let args = ["C:\\My Films\\first movie.mkv", "file:///D:/Shows/%E5%AD%97%E5%B9%95%20film.m3u", "https://example.test/live.m3u8?token=a%20b", "/sub", "file://localhost/D:/Subs/My%20Sub.srt", "/dub", "C:\\My Audio\\dub.ac3", "/monitor", "2"];
        let l = parse_launch(args.into_iter().map(str::to_owned));
        assert!(l.valid);
        assert_eq!(l.paths[0], ["C:\\My Films\\first movie.mkv", "D:\\Shows\\字幕 film.m3u", "https://example.test/live.m3u8?token=a%20b"]);
        assert_eq!(l.paths[1], ["C:\\My Audio\\dub.ac3"]);
        assert_eq!(l.paths[2], ["D:\\Subs\\My Sub.srt"]);
        assert!(!parse_launch(["file:///C:/bad%00.mkv"].into_iter().map(str::to_owned)).valid);
        assert!(!parse_launch(["file:///C:/bad%FF.mkv"].into_iter().map(str::to_owned)).valid);
    }
    #[test] fn forwarded_callback_preserves_each_multiple_path_and_track() {
        extern "C" fn receive(ctx: *mut c_void, field: i32, value: *const u16, len: usize) {
            let out = unsafe { &mut *ctx.cast::<[Vec<String>; 3]>() };
            out[field as usize].push(String::from_utf16(unsafe { std::slice::from_raw_parts(value, len) }).unwrap());
        }
        let args = ["file:///C:/Media/first%20one.mkv", "D:\\Media\\second.m3u", "/sub", "file:///D:/Sub/caption.srt", "/add"];
        let launch = parse_launch(args.into_iter().map(str::to_owned));
        FORWARDED.lock().unwrap().push_back(launch);
        let mut got: [Vec<String>; 3] = Default::default(); let mut start = 0;
        let flags = unsafe { mpc_take_launch(1, (&mut got as *mut [Vec<String>; 3]).cast(), receive, &mut start) };
        assert_eq!(flags, 2); assert_eq!(start, -1);
        assert_eq!(got[0], ["C:\\Media\\first one.mkv", "D:\\Media\\second.m3u"]);
        assert_eq!(got[2], ["D:\\Sub\\caption.srt"]);
    }
    #[test] fn repeated_launch_abi_preserves_groups_selection_and_clears_mode() {
        extern "C" fn receive(ctx: *mut c_void, field: i32, value: *const u16, len: usize) {
            let out = unsafe { &mut *ctx.cast::<[Vec<String>; 3]>() };
            out[field as usize].push(String::from_utf16(unsafe { std::slice::from_raw_parts(value, len) }).unwrap());
        }
        let cases: [(&[&str], i32, i64, i32); 3] = [
            (&["/open", "/play", "/dub", "C:\\音声.ac3", "/sub", "C:\\字幕.srt", "/start", "1234", "C:\\映画.mkv"], 0, 12_340_000, 1),
            (&["/add", "C:\\追加.mkv"], 2, -1, 2),
            (&["/add", "/play", "C:\\別.mkv"], 2, -1, 3),
        ];
        for (index, (args, expected_flags, expected_start, expected_selection)) in cases.into_iter().enumerate() {
            let launch = parse_launch(args.iter().map(|s| (*s).to_owned()));
            assert!(launch.valid);
            FORWARDED.lock().unwrap().push_back(launch);
            let mut got: [Vec<String>; 3] = Default::default();
            let mut start = 0;
            let flags = unsafe { mpc_take_launch(1, (&mut got as *mut [Vec<String>; 3]).cast(), receive, &mut start) };
            assert_eq!(flags, expected_flags); assert_eq!(start, expected_start);
            assert_eq!(launch_selection(flags & 2 != 0, got[0].len(), 1), expected_selection);
            if index == 0 {
                assert_eq!(got[1], ["C:\\音声.ac3"]); assert_eq!(got[2], ["C:\\字幕.srt"]);
                assert_eq!(launch_group_fields(got[0].len(), got[1].len(), got[2].len()), 3);
                assert_eq!(take_launch_mode(), 1); // /open wins over /play
            } else if index == 1 {
                discard_launch_mode(); assert_eq!(take_launch_mode(), 0);
            } else { assert_eq!(take_launch_mode(), 2); }
        }
    }
    #[test] fn selection_and_group_policy_match_native_branch_cases() {
        // Differential reference is the ordinary file branch of
        // CMainFrame::HandleCmdLine and CPlayerPlaylistBar::Append.
        for append in [false, true] { for mode in 0..=2 { for sources in 0..=3 { for entries in 0..=3 {
            let expected = if sources == 0 { if mode != 0 && entries > 0 { 4 } else { 0 } }
                else if !append { 1 } else if mode != 0 || entries == 0 { 3 } else { 2 };
            let actual = unsafe { redux_opening_selection(append.into(), mode, sources, entries) };
            assert_eq!(actual, expected, "append={append} mode={mode} sources={sources} entries={entries}");
        } } } }
        for sources in 1..=3 { for audio in 0..=2 { for subtitles in 0..=2 {
            let expected = if sources == 1 { i32::from(audio != 0) | (i32::from(subtitles != 0) << 1) } else { 0 };
            assert_eq!(unsafe { redux_opening_group_fields(sources, audio, subtitles) }, expected);
        } } }
        assert_eq!(unsafe { redux_opening_group_start(12_345_678, 0) }, 1234);
        assert_eq!(unsafe { redux_opening_group_start(12_345_678, 1) }, -1);
    }
    #[test] fn recursive_folder_avoids_unrequested_children() {
        let base = std::env::var_os("BLOOD_OPENING_FIXTURE_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let root = base.join(format!("blood-opening-{}", std::process::id()));
        std::fs::create_dir_all(root.join("nested")).unwrap();
        std::fs::write(root.join("a.mkv"), b"a").unwrap(); std::fs::write(root.join("nested").join("b.mkv"), b"b").unwrap(); std::fs::write(root.join("notes.txt"), b"ignored").unwrap();
        let mut paths = Vec::new(); folder_files(&root, false, "mkv", &mut paths).unwrap(); assert_eq!(paths.len(), 1);
        paths.clear(); folder_files(&root, true, "mkv", &mut paths).unwrap(); assert_eq!(paths.len(), 2);
        std::fs::remove_dir_all(root).unwrap();
    }
}

















