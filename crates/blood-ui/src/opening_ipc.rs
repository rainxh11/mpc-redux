//! Same-user, profile-scoped Windows named-pipe transport for launch arguments.
//! This module performs I/O only; switches are interpreted on the UI thread.
use std::{ffi::c_void, fs::File, io::{Read, Write}, os::windows::io::FromRawHandle, path::Path, ptr, sync::{Mutex, OnceLock, atomic::{AtomicUsize, Ordering}}, collections::VecDeque};
type Handle = *mut c_void;
const INVALID: Handle = -1isize as Handle;
const LIMIT: usize = 262_144;
const ARGS: usize = 1024;
#[link(name="kernel32")]
unsafe extern "system" {
    fn CreateMutexW(attributes: *const c_void, initial: i32, name: *const u16) -> Handle;
    fn GetLastError() -> u32;
    fn CloseHandle(h: Handle) -> i32;
    fn GetCurrentProcess() -> Handle;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn CreateNamedPipeW(name: *const u16, mode: u32, pipe_mode: u32, max: u32, out_size: u32, in_size: u32, timeout: u32, security: *const c_void) -> Handle;
    fn ConnectNamedPipe(pipe: Handle, overlapped: *mut c_void) -> i32;
    fn GetNamedPipeClientProcessId(pipe: Handle, pid: *mut u32) -> i32;
    fn GetNamedPipeServerProcessId(pipe: Handle, pid: *mut u32) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: *const c_void, creation: u32, flags: u32, template: Handle) -> Handle;
    fn WaitNamedPipeW(name: *const u16, timeout: u32) -> i32;
    fn LocalFree(h: Handle) -> Handle;
}
#[link(name="advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(process: Handle, access: u32, token: *mut Handle) -> i32;
    fn GetTokenInformation(token: Handle, class: u32, buffer: *mut c_void, size: u32, needed: *mut u32) -> i32;
    fn ConvertSidToStringSidW(sid: *const c_void, out: *mut *mut u16) -> i32;
}
struct Owned(Handle);
impl Drop for Owned { fn drop(&mut self) { unsafe { CloseHandle(self.0); } } }
fn sid(process: Handle) -> Result<String, String> { unsafe {
    let mut raw = ptr::null_mut();
    if OpenProcessToken(process, 8, &mut raw) == 0 { return Err("Cannot read process token".into()); }
    let token = Owned(raw); let mut needed = 0;
    GetTokenInformation(token.0, 1, ptr::null_mut(), 0, &mut needed);
    if needed == 0 || needed > 65536 { return Err("Cannot size process identity".into()); }
    // TOKEN_USER begins with the SID pointer; use a naturally aligned allocation.
    let mut buffer = vec![0usize; (needed as usize).div_ceil(std::mem::size_of::<usize>())];
    if GetTokenInformation(token.0, 1, buffer.as_mut_ptr().cast(), needed, &mut needed) == 0 { return Err("Cannot read process identity".into()); }
    let sid = *(buffer.as_ptr() as *const *const c_void); let mut text = ptr::null_mut();
    if sid.is_null() || ConvertSidToStringSidW(sid, &mut text) == 0 { return Err("Cannot format process identity".into()); }
    let value = crate::wide_string(text); LocalFree(text.cast()); Ok(value)
} }
fn peer_sid(pipe: Handle, client: bool) -> Result<String, String> { unsafe {
    let mut pid = 0;
    let ok = if client { GetNamedPipeClientProcessId(pipe, &mut pid) } else { GetNamedPipeServerProcessId(pipe, &mut pid) };
    if ok == 0 || pid == 0 { return Err("Cannot identify launch peer".into()); }
    let process = OpenProcess(0x1000, 0, pid); if process.is_null() { return Err("Cannot inspect launch peer".into()); }
    let owned = Owned(process); sid(owned.0)
} }
fn profile_key(profile: &Path) -> String {
    let mut h = 0xcbf29ce484222325u64;
    let normalized = std::path::absolute(profile).unwrap_or_else(|_| profile.to_path_buf());
    for byte in normalized.to_string_lossy().replace('/', "\\").to_lowercase().as_bytes() { h ^= u64::from(*byte); h = h.wrapping_mul(0x100000001b3); }
    format!("{h:016x}")
}
fn names(profile: &Path, user: &str) -> (Vec<u16>, Vec<u16>) {
    let key = profile_key(profile);
    (crate::wide(&format!("Local\\MPC-Redux-Blood-{user}-{key}")), crate::wide(&format!("\\\\.\\pipe\\MPC-Redux-Blood-{user}-{key}")))
}
fn encode(args: &[String]) -> Option<Vec<u8>> {
    if args.len() > ARGS { return None; }
    let mut bytes = Vec::new(); bytes.extend_from_slice(&(args.len() as u32).to_le_bytes());
    for arg in args {
        if arg.contains('\0') || arg.len() > 32768 { return None; }
        bytes.extend_from_slice(&(arg.len() as u32).to_le_bytes()); bytes.extend_from_slice(arg.as_bytes());
        if bytes.len() > LIMIT { return None; }
    }
    Some(bytes)
}
fn decode(bytes: &[u8]) -> Option<Vec<String>> {
    fn number(data: &[u8], at: &mut usize) -> Option<usize> { let end = at.checked_add(4)?; let v = u32::from_le_bytes(data.get(*at..end)?.try_into().ok()?) as usize; *at = end; Some(v) }
    if bytes.len() > LIMIT { return None; }
    let mut pos = 0; let count = number(bytes, &mut pos)?; if count > ARGS { return None; }
    let mut result = Vec::with_capacity(count);
    for _ in 0..count { let len = number(bytes, &mut pos)?; if len > 32768 { return None; } let end = pos.checked_add(len)?; let s = std::str::from_utf8(bytes.get(pos..end)?).ok()?; if s.contains('\0') { return None; } result.push(s.to_owned()); pos = end; }
    (pos == bytes.len()).then_some(result)
}
static PENDING: OnceLock<Mutex<VecDeque<Vec<String>>>> = OnceLock::new();
static CLIENTS: AtomicUsize = AtomicUsize::new(0);
fn receive(handle: Handle, user: &str) {
    if peer_sid(handle, true).ok().as_deref() != Some(user) { unsafe { CloseHandle(handle); } return; }
    let mut file = unsafe { File::from_raw_handle(handle) };
    let mut size = [0u8; 4];
    if file.read_exact(&mut size).is_err() { return; }
    let size = u32::from_le_bytes(size) as usize; if size > LIMIT { return; }
    let mut data = vec![0; size]; if file.read_exact(&mut data).is_err() { return; }
    let Some(args) = decode(&data) else { return; };
    let queue = PENDING.get_or_init(Default::default);
    let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
    if queue.len() >= 128 { return; }
    queue.push_back(args); drop(queue); let _ = file.write_all(&[1]);
}
fn listen(pipe_name: Vec<u16>, user: String, first: Handle) {
    // The named pipe is created before the mutex holder reports readiness.
    let mut pipe = first;
    loop { unsafe {
        if ConnectNamedPipe(pipe, ptr::null_mut()) != 0 || GetLastError() == 535 {
            if CLIENTS.fetch_add(1, Ordering::AcqRel) < 16 {
                let raw = pipe as usize; let user = user.clone();
                std::thread::spawn(move || { receive(raw as Handle, &user); CLIENTS.fetch_sub(1, Ordering::AcqRel); });
            } else { CLIENTS.fetch_sub(1, Ordering::AcqRel); CloseHandle(pipe); }
        } else { CloseHandle(pipe); }
        pipe = CreateNamedPipeW(pipe_name.as_ptr(), 3, 8, 16, LIMIT as u32, LIMIT as u32, 0, ptr::null());
        if pipe == INVALID { break; }
    } }
}
/// Returns true when a previous instance accepted the arguments. On false the
/// caller owns the instance for its process lifetime. `isolated` bypasses IPC.
pub(super) fn initialize(profile: &Path, isolated: bool, args: &[String], valid: bool) -> Result<bool, String> {
    if isolated { return Ok(false); }
    let user = sid(unsafe { GetCurrentProcess() })?; let (mutex_name, pipe_name) = names(profile, &user);
    let mutex = unsafe { CreateMutexW(ptr::null(), 0, mutex_name.as_ptr()) };
    if mutex.is_null() { return Err("Cannot create instance mutex".into()); }
    let mutex = Owned(mutex); let existing = unsafe { GetLastError() } == 183;
    if existing {
        if !valid { return Err("Unsupported forwarded launch argument".into()); }
        let bytes = encode(args).ok_or("Invalid launch arguments")?;
        if unsafe { WaitNamedPipeW(pipe_name.as_ptr(), 3000) } == 0 { return Err("The existing player is unavailable".into()); }
        let raw = unsafe { CreateFileW(pipe_name.as_ptr(), 0xc0000000, 0, ptr::null(), 3, 0, ptr::null_mut()) };
        if raw == INVALID { return Err("Cannot connect to existing player".into()); }
        if peer_sid(raw, false).ok().as_deref() != Some(user.as_str()) { unsafe { CloseHandle(raw); } return Err("Launch peer belongs to another user".into()); }
        let mut file = unsafe { File::from_raw_handle(raw) };
        file.write_all(&(bytes.len() as u32).to_le_bytes()).and_then(|_| file.write_all(&bytes)).map_err(|e| e.to_string())?;
        let mut ack = [0]; file.read_exact(&mut ack).map_err(|e| e.to_string())?;
        return if ack[0] == 1 { Ok(true) } else { Err("Launch was rejected".into()) };
    }
    let raw = unsafe { CreateNamedPipeW(pipe_name.as_ptr(), 3 | 0x00080000, 8, 16, LIMIT as u32, LIMIT as u32, 0, ptr::null()) };
    if raw == INVALID { return Err("Cannot create launch pipe".into()); }
    std::mem::forget(mutex); let raw = raw as usize;
    std::thread::spawn(move || listen(pipe_name, user, raw as Handle));
    Ok(false)
}
pub(super) fn take() -> Option<Vec<String>> { PENDING.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner()).pop_front() }
#[cfg(test)] mod tests {
    use super::*;
    static IPC_TEST: Mutex<()> = Mutex::new(());
    #[test] fn frame_rejects_corruption_and_roundtrips_unicode() {
        let args = vec!["/sub".into(), "C:\\字幕.srt".into(), "C:\\映画.mkv".into()];
        let data = encode(&args).unwrap(); assert_eq!(decode(&data), Some(args));
        assert!(decode(&data[..data.len()-1]).is_none()); let mut extra=data.clone(); extra.push(0); assert!(decode(&extra).is_none());
        assert!(encode(&["bad\0path".into()]).is_none());
    }
    #[test] fn real_local_pipe_forwards_to_own_user_and_respects_isolation() {
        let _guard = IPC_TEST.lock().unwrap();
        let profile = std::env::temp_dir().join(format!("blood-opening-ipc-{}", std::process::id()));
        let args = vec!["/sub".to_owned(), "字幕.srt".to_owned(), "影片.mkv".to_owned()];
        assert_eq!(initialize(&profile, true, &args, true), Ok(false));
        assert_eq!(initialize(&profile, false, &[], true), Ok(false));
        assert_eq!(initialize(&profile, false, &args, true), Ok(true));
        assert_eq!(take(), Some(args));
        assert_eq!(take(), None);
    }
    #[test] fn child_forward() {
        if let Some(profile) = std::env::var_os("BLOOD_OPENING_CHILD_PROFILE") {
            if std::env::var_os("BLOOD_OPENING_CHILD_NEW").is_some() {
                let args = vec!["-new".to_owned(), "C:\\fresh.mkv".to_owned()];
                let parsed = super::super::parse_launch(args.clone());
                assert!(parsed.new_instance && parsed.valid);
                assert_eq!(initialize(Path::new(&profile), parsed.new_instance, &args, parsed.valid), Ok(false));
                return;
            }
            let args = vec!["/monitor", "2", "/close", "/dub", "C:\\音声.ac3", "/sub", "C:\\字幕.srt", "/start", "1250", "/add", "/play", "C:\\映像.mkv", "file:///D:/More%20media/二.m3u", "https://example.test/playlist.m3u8?x=a%20b"].into_iter().map(str::to_owned).collect::<Vec<_>>();
            let valid = super::super::valid_forward(&args);
            assert!(valid);
            assert_eq!(initialize(Path::new(&profile), false, &args, valid), Ok(true));
        }
    }
    #[test] fn separate_process_forwards_and_rejects_unknown_switch() {
        let _guard = IPC_TEST.lock().unwrap();
        let profile = std::env::temp_dir().join(format!("blood-opening-cross-{}", std::process::id()));
        assert_eq!(initialize(&profile, false, &[], true), Ok(false));
        assert!(initialize(&profile, false, &["/shutdown".into()], false).is_err());
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "opening::ipc::tests::child_forward", "--nocapture"])
            .env("BLOOD_OPENING_CHILD_PROFILE", &profile).status().unwrap();
        assert!(status.success());
        let launch = super::super::parse_launch(take().expect("received launch"));
        assert!(launch.valid && launch.close);
        assert_eq!(launch.start, 12_500_000); assert_eq!(launch.flags, 2); assert_eq!(launch.mode, 2);
        assert_eq!(launch.paths[0], ["C:\\映像.mkv", "D:\\More media\\二.m3u", "https://example.test/playlist.m3u8?x=a%20b"]);
        assert_eq!(launch.paths[1], ["C:\\音声.ac3"]);
        assert_eq!(launch.paths[2], ["C:\\字幕.srt"]);
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "opening::ipc::tests::child_forward", "--nocapture"])
            .env("BLOOD_OPENING_CHILD_PROFILE", &profile).env("BLOOD_OPENING_CHILD_NEW", "1").status().unwrap();
        assert!(status.success()); assert!(take().is_none());
    }
    #[test] fn profile_names_are_separate() {
        assert_ne!(names(Path::new("C:\\one"), "S-1-5-1"), names(Path::new("C:\\two"), "S-1-5-1"));
        assert_ne!(names(Path::new("C:\\one"), "S-1-5-1"), names(Path::new("C:\\one"), "S-1-5-2"));
    }
}









