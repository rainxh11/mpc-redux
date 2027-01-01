//! File-backed capture, DirectShow discovery, and explicitly requested BDA tuning.
//! Device discovery does not open a capture device.
use std::{
    cell::{Cell, RefCell},
    ffi::{CStr, CString, c_char, c_void},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicI32, Ordering},
        mpsc,
    },
};
unsafe extern "C" {
    fn redux_devices_list() -> *mut c_void;
    fn redux_devices_list_count(list: *const c_void) -> i32;
    fn redux_devices_list_name(list: *const c_void, i: i32) -> *const c_char;
    fn redux_devices_list_description(list: *const c_void, i: i32) -> *const c_char;
    fn redux_devices_list_kind(list: *const c_void, i: i32) -> i32;
    fn redux_devices_list_free(list: *mut c_void);
    fn redux_devices_capture(
        source: *const c_char,
        destination: *const c_char,
        cancel: *const i32,
        error: *mut c_char,
        error_size: usize,
    ) -> i32;
    fn redux_devices_remux(
        source: *const c_char,
        destination: *const c_char,
        cancel: *const i32,
        error: *mut c_char,
        error_size: usize,
    ) -> i32;
    fn redux_devices_tuner_valid(
        first: i32,
        last: i32,
        bandwidth: i32,
        offset: i32,
        use_offset: i32,
    ) -> i32;
    fn redux_devices_tuner_frequency(
        first: i32,
        last: i32,
        bandwidth: i32,
        offset: i32,
        use_offset: i32,
        index: u64,
    ) -> i32;
    fn redux_devices_channel_equal(a: *const i32, a_len: usize, b: *const i32, b_len: usize)
    -> i32;
    fn redux_devices_record_transition(state: i32, start: i32, can: i32) -> i32;
    fn redux_devices_capture_change(index:i32,choice:i32,recording:i32,device:i32)->i32;
    fn redux_devices_schedule_valid(start: i64, end: i64, now: i64) -> i32;
}
#[derive(Debug, Clone)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub video: bool,
    pub audio: bool,
}
/// Enumerates DirectShow endpoints. The FFmpeg device-list API does not open
/// or start an input stream. Identifiers stay in memory and are not logged.
pub fn enumerate() -> Result<Vec<Device>, String> {
    let list = unsafe { redux_devices_list() };
    if list.is_null() {
        return Err("DirectShow input discovery is unavailable".into());
    }
    struct List(*mut c_void);
    impl Drop for List {
        fn drop(&mut self) {
            unsafe { redux_devices_list_free(self.0) }
        }
    }
    let list = List(list);
    let count = unsafe { redux_devices_list_count(list.0) };
    let mut devices = Vec::new();
    for i in 0..count {
        let convert = |p: *const c_char| {
            if p.is_null() {
                String::new()
            } else {
                unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
            }
        };
        let id = convert(unsafe { redux_devices_list_name(list.0, i) });
        let name = convert(unsafe { redux_devices_list_description(list.0, i) });
        let kind = unsafe { redux_devices_list_kind(list.0, i) };
        devices.push(Device {
            id,
            name,
            video: kind & 1 != 0,
            audio: kind & 2 != 0,
        });
    }
    Ok(devices)
}
#[derive(Clone)]
struct FileSource {
    device: bool,
    input: PathBuf,
    output: PathBuf,
}
// One process-wide reservation covers manual and scheduled recording workers.
static CAPTURE_RESERVED:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
struct CaptureLease;
fn reserve_capture()->Result<CaptureLease,String> {
    CAPTURE_RESERVED.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire).map_err(|_|"Another recording is in progress".to_string())?;
    Ok(CaptureLease)
}
impl Drop for CaptureLease {fn drop(&mut self) {CAPTURE_RESERVED.store(false,Ordering::Release)}}
struct Job {
    cancel: Arc<AtomicI32>,
    result: mpsc::Receiver<Result<(), String>>,
}
#[derive(Default)]
struct Capture {
    source: Option<FileSource>,
    job: Option<Job>,
    last_error: Option<String>,
}
thread_local! {static CAPTURE:RefCell<Capture>=RefCell::new(Capture::default());}
#[cfg(test)]
#[path = "capture_controls_tests.rs"]
mod capture_controls_tests;
const CONTAINERS:[(&str,&str);5]=[("Matroska (.mkv)","mkv"),("MP4 (.mp4)","mp4"),("AVI (.avi)","avi"),("MPEG transport stream (.ts)","ts"),("WAVE (.wav)","wav")];
fn output_available(output:&Path)->bool {
    output.to_str().is_some() && output.file_name().is_some() && output.extension().is_some()
        && output.parent().is_some_and(Path::is_dir)
        && matches!(std::fs::symlink_metadata(output),Err(e) if e.kind()==std::io::ErrorKind::NotFound)
}
fn refresh(c: &mut Capture) {
    if let Some(j) = &c.job {
        match j.result.try_recv() {
            Ok(result) => {
                c.last_error = result.err();
                c.job = None
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                c.last_error = Some("Recording worker stopped unexpectedly".into());
                c.job = None
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
}
/// Select explicit local files; never opens a hardware device. The destination
/// must not exist. Files are not opened until recording starts.
pub fn select_file_capture(input: &Path, output: &Path) -> Result<(), String> {
    if !input.is_file() {
        return Err("Input media file does not exist".into());
    }
    if !output_available(output) {
        return Err("Choose a new output file in an existing directory".into());
    }
    if input.to_str().is_none() || output.to_str().is_none() {
        return Err("Media paths must be valid Unicode".into());
    }
    CAPTURE.with(|c| {
        let mut c = c.borrow_mut();
        refresh(&mut c);
        if c.job.is_some() {
            return Err("Recording is in progress".into());
        }
        c.source = Some(FileSource {
            device: false,
            input: input.to_owned(),
            output: output.to_owned(),
        });
        c.last_error = None;
        Ok(())
    })
}
/// Select a discovered DirectShow endpoint without activating it. The device
/// is opened only after the caller explicitly starts capture. Kind is video or audio.
pub fn select_device_capture(id: &str, video: bool, output: &Path) -> Result<(), String> {
    if id.is_empty() || id.contains(['\0', '\r', '\n', ':']) {
        return Err("Invalid device identifier".into());
    }
    let devices = enumerate()?;
    let matches = devices
        .iter()
        .filter(|d| d.id == id && if video { d.video } else { d.audio })
        .count();
    if matches != 1 {
        return Err(if matches == 0 {
            "The requested capture device is not available"
        } else {
            "Multiple capture devices have this name; selection is ambiguous"
        }
        .into());
    }
    if !output_available(output) {
        return Err("Choose a new output file in an existing directory".into());
    }
    let input = PathBuf::from(format!("{}={id}", if video { "video" } else { "audio" }));
    CAPTURE.with(|c| {
        let mut c = c.borrow_mut();
        refresh(&mut c);
        if c.job.is_some() {
            return Err("Recording is in progress".into());
        }
        c.source = Some(FileSource {
            device: true,
            input,
            output: output.to_owned(),
        });
        c.last_error = None;
        Ok(())
    })
}
pub fn clear_file_capture() -> Result<(), String> {
    CAPTURE.with(|c| {
        let mut c = c.borrow_mut();
        refresh(&mut c);
        if c.job.is_some() {
            return Err("Recording is in progress".into());
        }
        c.source = None;
        Ok(())
    })
}
fn temporary_path(output: &Path) -> Result<PathBuf, String> {
    let parent = output.parent().ok_or("Missing output directory")?;
    let extension = output
        .extension()
        .and_then(|s| s.to_str())
        .ok_or("Missing output extension")?;
    for n in 0..1000 {
        let candidate = parent.join(format!(
            ".blood-capture-{}-{n}.{extension}",
            std::process::id()
        ));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(_) => return Ok(candidate),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("Could not allocate a temporary capture file".into())
}
fn remux_file(source: FileSource, cancel: Arc<AtomicI32>) -> Result<(), String> {
    if !source.device && !source.input.is_file() {
        return Err("Input media file is no longer available".into());
    }
    if !output_available(&source.output) {
        return Err("Output file already exists".into());
    }
    let temp = temporary_path(&source.output)?;
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let guard = Cleanup(temp.clone());
    let input = CString::new(source.input.to_string_lossy().as_bytes())
        .map_err(|_| "Invalid input path")?;
    let output =
        CString::new(temp.to_string_lossy().as_bytes()).map_err(|_| "Invalid output path")?;
    let mut error = [0i8; 512];
    let result = unsafe {
        if source.device {
            redux_devices_capture(
                input.as_ptr(),
                output.as_ptr(),
                cancel.as_ptr(),
                error.as_mut_ptr(),
                error.len(),
            )
        } else {
            redux_devices_remux(
                input.as_ptr(),
                output.as_ptr(),
                cancel.as_ptr(),
                error.as_mut_ptr(),
                error.len(),
            )
        }
    };
    if result != 1 {
        let msg = unsafe { CStr::from_ptr(error.as_ptr()) }.to_string_lossy();
        return Err(if result == -1 {
            "Recording stopped before any media was written".into()
        } else if msg.is_empty() {
            "Could not record media".into()
        } else {
            msg.into_owned()
        });
    }
    // Hard-link publication is atomic and refuses an existing destination.
    std::fs::hard_link(&temp, &source.output)
        .map_err(|e| format!("Could not publish recording: {e}"))?;
    drop(guard);
    Ok(())
}
fn start_capture() -> Result<(), String> {
    CAPTURE.with(|cell| {
        let mut c = cell.borrow_mut();
        refresh(&mut c);
        if c.job.is_some() {
            return Err("Already recording".into());
        }
        let source = c
            .source
            .clone()
            .ok_or("Select a source and destination first")?;
        let lease=reserve_capture()?;
        let cancel = Arc::new(AtomicI32::new(0));
        let flag = cancel.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _lease=lease;
            let _ = tx.send(remux_file(source, flag));
        });
        c.last_error = None;
        c.job = Some(Job { cancel, result: rx });
        Ok(())
    })
}
/// Request a graceful stop and wait briefly for the recording trailer.
/// Returns an error on timeout; the worker continues owning its temporary file.
pub fn shutdown_capture() -> Result<(), String> {
    let job = CAPTURE.with(|c| c.borrow_mut().job.take());
    let Some(job) = job else { return Ok(()) };
    job.cancel.store(1, Ordering::Relaxed);
    match job.result.recv_timeout(std::time::Duration::from_secs(5)) {
        Ok(result) => {
            CAPTURE.with(|c| c.borrow_mut().last_error = result.as_ref().err().cloned());
            result
        }
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            CAPTURE.with(|c| c.borrow_mut().job = Some(job));
            Err("Recording did not stop within five seconds".into())
        }
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
            Err("Recording worker stopped unexpectedly".into())
        }
    }
}
#[repr(C)]
pub struct CaptureInfo {
    label: *const c_char,
    kind: i32,
    tab: i32,
    enabled: i32,
    selected: i32,
    count: i32,
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_capture_state(can: *mut i32) -> i32 {
    CAPTURE.with(|cell| {
        let mut c = cell.borrow_mut();
        refresh(&mut c);
        let status = if c.job.is_some() {
            3
        } else if c.source.is_some() {
            2
        } else {
            0
        };
        if !can.is_null() {
            unsafe {
                *can = i32::from(
                    c.job.is_some()
                        || c.source
                            .as_ref()
                            .is_some_and(|s| output_available(&s.output) && (s.device || s.input.is_file())),
                )
            }
        }
        status
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_capture_read(
    index: i32,
    choice: i32,
    info: *mut CaptureInfo,
    out: *mut u16,
    capacity: i32,
) -> i32 {
    if info.is_null() || out.is_null() || capacity <= 0 {
        return 0;
    }
    CAPTURE.with(|cell| {
        let mut c = cell.borrow_mut();
        refresh(&mut c);
        let Some(src) = &c.source else { return 0 };
        let selected=src.output.extension().and_then(|s|s.to_str()).and_then(|ext|CONTAINERS.iter().position(|(_,e)|e.eq_ignore_ascii_case(ext))).map_or(-1,|i|i as i32);
        let (label, kind, tab, enabled, count, selected, text) = match index {
            0 => (
                if src.device {
                    c"Device input".as_ptr()
                } else {
                    c"File input".as_ptr()
                },
                if src.device {0}else{4},
                0,
                !src.device && c.job.is_none(),
                if src.device {1}else{0},
                if src.device {0}else{-1},
                src.input.to_string_lossy().into_owned(),
            ),
            1 => (
                c"Output file".as_ptr(),
                4,
                3,
                c.job.is_none(),
                0,
                -1,
                src.output.to_string_lossy().into_owned(),
            ),
            2 => {
                if choice>=CONTAINERS.len() as i32 {return 0}
                let item=if choice<0 {selected}else{choice};
                (c"Container".as_ptr(),0,3,c.job.is_none(),CONTAINERS.len() as i32,selected,
                    usize::try_from(item).ok().and_then(|i|CONTAINERS.get(i)).map_or("Unknown extension",|v|v.0).to_owned())
            },
            _ => return 0,
        };
        if choice < -1 || (index!=2 && choice > 0) {
            return 0;
        }
        unsafe {
            *info = CaptureInfo {
                label,
                kind,
                tab,
                enabled: i32::from(enabled),
                selected,
                count,
            };
            crate::write_wide(&text, out, capacity as usize);
        }
        1
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_capture_change(index: i32, choice: i32, text: *const u16) -> i32 {
    let result=CAPTURE.with(|cell| {
        let mut c=cell.borrow_mut();refresh(&mut c);
        let recording=c.job.is_some();let device=c.source.as_ref().ok_or("Select a capture source first")?.device;
        if unsafe{redux_devices_capture_change(index,choice,i32::from(recording),i32::from(device))}!=1 {return Err("Capture control is unavailable")}
        let source=c.source.as_mut().ok_or("Select a capture source first")?;
        if index==2 {
            let (_,extension)=CONTAINERS.get(choice as usize).ok_or("Invalid container")?;
            let mut output=source.output.clone();output.set_extension(extension);
            if !output_available(&output) {return Err("Choose a new output file in an existing directory")}
            source.output=output;
        } else {
            if text.is_null() {return Err("Choose a file")}
            let mut len=0usize;
            unsafe {while len<32768 && *text.add(len)!=0 {len+=1}}
            if len==0 || len==32768 {return Err("Invalid file path")}
            let path=PathBuf::from(String::from_utf16(unsafe{std::slice::from_raw_parts(text,len)}).map_err(|_|"Invalid file path")?);
            if index==0 {
                if !path.is_file() || path.to_str().is_none() {return Err("Input media file does not exist")}
                source.input=path;
                source.device=false;
            } else {
                if !output_available(&path) {return Err("Choose a new output file in an existing directory")}
                source.output=path;
            }
        }
        c.last_error=None;Ok(())
    });
    match result {Ok(())=>1,Err(e)=>{crate::set_error(e);0}}
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_capture_record(start: i32) -> i32 {
    if start != 0 {
        let mut allowed = 0;
        let state = unsafe { mpc_capture_state(&mut allowed) };
        if unsafe { redux_devices_record_transition(state, start, allowed) } < 0 {
            return 0;
        }
        match start_capture() {
            Ok(()) => 1,
            Err(e) => {
                crate::set_error(&e);
                0
            }
        }
    } else {
        CAPTURE.with(|cell| {
            let mut c = cell.borrow_mut();
            refresh(&mut c);
            if let Some(job) = &c.job {
                job.cancel.store(1, Ordering::Relaxed);
                1
            } else {
                0
            }
        })
    }
}
/// Returns None while running, or the most recent completed result. Empty
/// means successful completion. The host should call this from its event loop.
pub fn capture_status() -> Option<Result<(), String>> {
    CAPTURE.with(|cell| {
        let mut c = cell.borrow_mut();
        refresh(&mut c);
        if c.job.is_some() {
            None
        } else {
            Some(c.last_error.clone().map_or(Ok(()), Err))
        }
    })
}
#[path = "tuner_bda.rs"]
pub mod tuner_bda;
#[path = "tuner_plan.rs"]
mod tuner_plan;
#[path = "tuner_sink.rs"]
mod tuner_sink;
#[path = "tuner_graph.rs"]
pub mod tuner_graph;
#[path = "tuner_live.rs"]
mod tuner_live;
pub use tuner_live::{is_broadcast,open_broadcast,open_broadcast_with_updates,BroadcastUpdates,BroadcastUpdate};
pub fn revoke_broadcast(path:&str) { tuner_live::revoke(path); }
#[cfg(test)]
#[path = "tuner_scan_tests.rs"]
mod tuner_scan_tests;
#[cfg(test)]
#[path = "tuner_schedule_tests.rs"]
mod tuner_schedule_tests;
#[cfg(test)]
#[path = "tuner_live_tests.rs"]
mod tuner_live_tests;
#[repr(C)]
#[derive(Clone, Copy)]
pub struct TunerOptions {
    first: i32,
    last: i32,
    bandwidth: i32,
    offset: i32,
    use_offset: i32,
    ignore_encrypted: i32,
}
impl Default for TunerOptions {
    fn default() -> Self {
        Self {
            first: 474000,
            last: 858000,
            bandwidth: 8000,
            offset: 166,
            use_offset: 0,
            ignore_encrypted: 0,
        }
    }
}
#[repr(C)]
#[derive(Default)]
pub struct TunerStatus {
    ready: i32,
    state: i32,
    frequency: i32,
    progress: i32,
    strength: i32,
    quality: i32,
    count: i32,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChannelKey {
    pref: i32,
    frequency: u32,
    service: u32,
    transport: u32,
    network: u32,
}
#[derive(Clone)]
struct Channel {
    key: ChannelKey,
    number: i32,
    radio: bool,
    encrypted: bool,
    name: String,
    source: PathBuf,
    audio: Vec<crate::dvb::Stream>,
    events: Vec<crate::dvb::Event>,
    verified: bool,
}
#[derive(Default)]
struct Navigation {
    options: TunerOptions,
    pending: Vec<Channel>,
    saved: Vec<Channel>,
    visible: bool,
    hidden: bool,
    navigation_pending: i64,
    navigation_last: i64,
    current: i32,
    scan_state: i32,
    scan_job: Option<TunerJob>,
    scan_generation: u64,
    scan_frequency: i32,
    scan_progress: i32,
    scan_error: Option<String>,
    broadcast_active: Option<(String,ChannelKey)>,
}
#[cfg(not(test))]
fn device_profile_dir() -> PathBuf {
    crate::profile_dir()
}
#[cfg(test)]
fn device_profile_dir() -> PathBuf {
    std::env::var_os("BLOOD_DEVICES_TEST")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::current_dir()
                .expect("working directory")
                .join(".cache/blood-devices")
                .join(format!("test-{}", std::process::id()))
        })
}
fn channel_file() -> PathBuf {
    device_profile_dir().join("blood-channels-v1.tsv")
}
#[path = "devices_channels.rs"]
mod devices_channels;
#[cfg(test)]
#[path = "channel_catalog_tests.rs"]
mod channel_catalog_tests;
fn safe_field(s: &str) -> bool { devices_channels::safe(s) }
fn parse_channels(text: &str) -> Result<Vec<Channel>, String> { parse_channels_internal(text,false) }
fn parse_channels_internal(text:&str,allow_broadcast:bool)->Result<Vec<Channel>,String> {devices_channels::parse(text,allow_broadcast)}
fn parse_broadcast_audio(text:&str)->Result<Vec<crate::dvb::Stream>,String> {devices_channels::audio(text)}
fn broadcast_audio_text(tracks:&[crate::dvb::Stream])->Result<String,String> {
    if tracks.is_empty() {return Ok("-".into());}
    let text=tracks.iter().map(|t|format!("{},{},{}",t.pid,t.stream_type,t.language.as_deref().unwrap_or("-"))).collect::<Vec<_>>().join(";");
    parse_broadcast_audio(&text)?;Ok(text)
}
fn save_channels(channels: &[Channel]) -> Result<(), String> {
    let file = channel_file();
    match std::fs::read_to_string(&file) {
        Ok(existing) => { parse_channels_internal(&existing,true).map_err(|e|format!("Existing channels were preserved: {e}"))?; },
        Err(e) if e.kind()==std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(format!("Existing channels were preserved: {e}")),
    }
    let parent = file.parent().ok_or("Invalid profile path")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let mut text = String::from(
        "# pref frequency service transport network number radio encrypted name source [audio]\n",
    );
    for c in channels {
        let p = c.source.to_str().ok_or("Invalid Unicode path")?;
        if !safe_field(&c.name) || !safe_field(p) {
            return Err("Invalid channel fields".into());
        }
        let audio=if let Some(spec)=tuner_live::Broadcast::parse(p) {
            if spec.frequency!=c.key.frequency || u32::from(spec.service)!=c.key.service || u32::from(spec.transport)!=c.key.transport || u32::from(spec.network)!=c.key.network { return Err("Invalid broadcast identity".into()); }
            format!("\t{}",broadcast_audio_text(&c.audio)?)
        } else { String::new() };
        text.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}{}\n",
            c.key.pref,
            c.key.frequency,
            c.key.service,
            c.key.transport,
            c.key.network,
            c.number,
            c.radio as i32,
            c.encrypted as i32,
            c.name,
            p,
            audio
        ));
    }
    let temp = file.with_extension(format!("tmp-{}", std::process::id()));
    let result = (|| {
        use std::io::Write;
        let mut f = std::fs::File::create(&temp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&temp, &file)
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(temp);
        return Err(e.to_string());
    }
    Ok(())
}
fn navigation_init() -> Navigation {
    let mut saved = std::fs::read_to_string(channel_file())
        .ok()
        .and_then(|s| parse_channels_internal(&s,true).ok())
        .unwrap_or_default();
    let mut cache = std::collections::HashMap::new();
    for c in &mut saved {
        if tuner_live::Broadcast::parse(&c.source.to_string_lossy()).is_some() { continue; }
        let catalogue = cache.entry(c.source.clone()).or_insert_with(|| c.source.to_str().and_then(crate::dvb::catalogue));
        if let Some(service) = catalogue.as_ref().and_then(|cat| matching_service(cat, c.key)) {
            c.verified = true;
            c.audio = service.audio.clone();
            c.events = service.events.clone();
        }
    }
    Navigation {
        saved,
        current: -1,
        hidden: navigation_visibility::read(&device_profile_dir()),
        ..Navigation::default()
    }
}
#[path = "navigation_visibility.rs"]
mod navigation_visibility;
thread_local! {
    static NAV:RefCell<Navigation>=RefCell::new(navigation_init());
    // Avoid initializing the navigation catalogue in the frequent input drain.
    static NAV_TRACKED:Cell<bool>=const {Cell::new(false)};
}
/// Scan an explicit local transport stream. This does not access a tuner.
/// The returned flag indicates that the DVB reader encountered its bounded limit.
#[derive(Debug)]
pub struct LocalScan { pub count: usize, pub bytes_scanned: u64, pub truncated: bool }
pub fn scan_local_catalogue(path: &Path, ignore_encrypted: bool) -> Result<LocalScan, String> {
    tuner_poll();
    if NAV.with(|n|n.borrow().scan_job.is_some()) { return Err("A tuner scan is running".into()); }
    let absolute = if path.is_absolute() { path.to_owned() } else { std::env::current_dir().map_err(|e| e.to_string())?.join(path) };
    let text = absolute.to_str().ok_or("The source path must be Unicode")?;
    if !safe_field(text) { return Err("Invalid source path".into()); }
    let catalogue = crate::dvb::catalogue(text).ok_or("The source is not a readable local MPEG transport stream")?;
    let mut channels = Vec::new();
    for service in &catalogue.services {
        if ignore_encrypted && service.encrypted { continue; }
        if service.pmt_pid.is_none() { continue; }
        let pref = i32::try_from(channels.len() + 1).map_err(|_| "Too many services")?;
        let name = if safe_field(&service.name) { service.name.clone() } else { format!("Service {}", service.id) };
        channels.push(Channel {
            key: ChannelKey { pref, frequency: 0, service: service.id.into(), transport: service.transport_stream_id.into(), network: service.original_network_id.unwrap_or(0).into() },
            number: pref,
            radio: matches!(service.service_type, Some(2 | 10)),
            encrypted: service.encrypted,
            name,
            source: absolute.clone(),
            audio: service.audio.clone(),
            events: service.events.clone(),
            verified: true,
        });
    }
    let result = LocalScan { count: channels.len(), bytes_scanned: catalogue.bytes_scanned, truncated: catalogue.truncated };
    NAV.with(|n| { let mut n=n.borrow_mut(); n.pending=channels; n.scan_state=4; });
    Ok(result)
}
fn matching_service(cat: &crate::dvb::Catalogue, key: ChannelKey) -> Option<&crate::dvb::Service> {
    cat.services.get(devices_channels::service(cat,key)?)
}
fn current_catalogue(c: &Channel) -> Option<crate::dvb::Catalogue> {
    let cat = crate::dvb::catalogue(c.source.to_str()?)?;
    matching_service(&cat, c.key)?;
    Some(cat)
}
/// Import a UTF-8 TSV of explicitly supplied local-file services; this is not a
/// hardware scan. Call `commit_imported_channels` to replace saved services.
pub fn import_channels(path: &Path) -> Result<usize, String> {
    tuner_poll();
    if NAV.with(|n|n.borrow().scan_job.is_some()) { return Err("A tuner scan is running".into()); }
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let channels = parse_channels(&text)?;
    let count = channels.len();
    NAV.with(|n| { let mut n = n.borrow_mut(); n.pending = channels; n.scan_state = 4; });
    Ok(count)
}
pub fn commit_imported_channels() -> Result<(), String> {
    tuner_poll();
    if NAV.with(|n|n.borrow().scan_job.is_some()) { return Err("A tuner scan is running".into()); }
    let channels = NAV.with(|n| n.borrow().pending.clone());
    if channels.is_empty() {
        return Err("There are no imported channels to save".into());
    }
    save_channels(&channels)?;
    NAV.with(|n| {
        let mut n = n.borrow_mut();
        n.saved = channels;
        n.current = -1;
        n.broadcast_active = None
    });
    Ok(())
}
struct TunerJob { cancel: std::sync::Arc<std::sync::atomic::AtomicBool>, messages: std::sync::mpsc::Receiver<TunerMessage>, discard:bool }
enum TunerMessage { Frequency(i32,i32), Found(i32,crate::dvb::Catalogue), Done(Result<bool,String>) }
#[path = "tuner_scan_policy.rs"]
mod tuner_scan_policy;
fn tuner_poll() {
    let mut messages=Vec::new();
    let (generation,disconnected)=NAV.with(|n| {
        let n=n.borrow();
        if let Some(job)=&n.scan_job {
            loop { match job.messages.try_recv() {
                Ok(item)=>messages.push(item),
                Err(std::sync::mpsc::TryRecvError::Empty)=>return (n.scan_generation,false),
                Err(std::sync::mpsc::TryRecvError::Disconnected)=>return (n.scan_generation,true),
            } }
        }
        (n.scan_generation,false)
    });
    for item in messages {
        let kind=match &item {TunerMessage::Frequency(..)=>0,TunerMessage::Found(..)=>1,TunerMessage::Done(..)=>2};
        let accepted=NAV.with(|n| {let n=n.borrow();let job=n.scan_job.as_ref();
            tuner_scan_policy::message(generation,n.scan_generation,job.is_some(),n.scan_state,
                job.is_some_and(|j|j.cancel.load(std::sync::atomic::Ordering::Acquire)),job.is_some_and(|j|j.discard),kind)});
        if !accepted {continue}
        match item {
            TunerMessage::Frequency(frequency,progress) => NAV.with(|n| { let mut n=n.borrow_mut(); if tuner_scan_policy::frequency(n.options,frequency,progress,n.scan_progress) {n.scan_frequency=frequency;n.scan_progress=progress;} }),
            TunerMessage::Found(frequency,cat) => NAV.with(|n| {
                let mut n=n.borrow_mut();
                if !tuner_scan_policy::frequency(n.options,frequency,n.scan_progress,n.scan_progress) {return}
                let ignore=n.options.ignore_encrypted!=0;
                for service in cat.services {
                    let mode=tuner_scan_policy::candidate(&n.pending,frequency,&service,ignore);
                    if mode==0 {continue}
                    let number=(n.pending.len()+1) as i32;
                    let Some(spec)=tuner_live::Broadcast::new(frequency as u32,n.options.bandwidth as u32,service.id.into(),service.transport_stream_id.into(),service.original_network_id.unwrap_or(0).into()) else {continue};
                    n.pending.push(Channel { key:ChannelKey { pref:number,frequency:frequency as u32,service:service.id.into(),transport:service.transport_stream_id.into(),network:service.original_network_id.unwrap_or(0).into() }, number, radio:mode==2, encrypted:service.encrypted, name:if safe_field(&service.name) { service.name } else { format!("Service {}",service.id) }, source:PathBuf::from(spec.stored()), audio:service.audio, events:service.events, verified:true });
                }
            }),
            TunerMessage::Done(result) => NAV.with(|n| { let mut n=n.borrow_mut(); let requested=n.scan_job.as_ref().is_some_and(|j|j.cancel.load(std::sync::atomic::Ordering::Acquire)); let discarded=n.scan_job.as_ref().is_some_and(|j|j.discard); n.scan_job=None;let cancelled=requested || matches!(&result,Ok(true));n.scan_state=tuner_scan_policy::completion(cancelled,discarded,result.is_err());if discarded {n.pending.clear();n.scan_frequency=0;n.scan_progress=0;n.scan_error=None;} else if n.scan_state==4 {n.scan_progress=100;} else if n.scan_state==5 {n.scan_error=result.err();} }),
        }
    }
    if disconnected { NAV.with(|n| { let mut n=n.borrow_mut(); if n.scan_generation!=generation {return} if let Some(job)=n.scan_job.take() {n.scan_state=tuner_scan_policy::completion(job.cancel.load(std::sync::atomic::Ordering::Acquire),job.discard,true);if n.scan_state==0 {n.pending.clear();n.scan_frequency=0;n.scan_progress=0;n.scan_error=None;} else if n.scan_state==5 {n.scan_error=Some("Tuner worker stopped unexpectedly".into());} else {n.scan_error=None;} } }); }
}
struct TunerTemp(PathBuf);
impl Drop for TunerTemp { fn drop(&mut self) { let _=std::fs::remove_file(&self.0); } }
fn tuner_worker(plan:tuner_plan::Plan, profile:PathBuf, cancel:std::sync::Arc<std::sync::atomic::AtomicBool>, tx:std::sync::mpsc::Sender<TunerMessage>) {
    use std::{io::Write,sync::atomic::Ordering,time::{Duration,Instant}};
    let result=(|| -> Result<bool,String> {
        if cancel.load(Ordering::Acquire) { return Ok(true); }
        let mut graph=tuner_graph::Graph::open(32*1024*1024)?;
        std::fs::create_dir_all(&profile).map_err(|e|e.to_string())?;
        for index in 0..plan.len() {
            if cancel.load(Ordering::Acquire) { return Ok(true); }
            let frequency=plan.frequency(index).ok_or("Invalid tuner plan")?;
            let _=tx.send(TunerMessage::Frequency(frequency,tuner_plan::progress(index,plan.len()).unwrap_or(0)));
            graph.start(frequency as u32,plan.bandwidth as u32)?;
            let deadline=Instant::now()+Duration::from_secs(2);
            while Instant::now()<deadline && !cancel.load(Ordering::Acquire) { std::thread::sleep(Duration::from_millis(50)); }
            let (bytes,truncated)=graph.stop()?;
            if truncated { return Err("BDA transport sample exceeded its 32 MiB limit".into()); }
            if cancel.load(Ordering::Acquire) { return Ok(true); }
            if bytes.len()<188*3 { continue; }
            let name=format!("blood-bda-{}-{}-{}.ts",std::process::id(),index,std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
            let path=profile.join(name);
            let mut file=std::fs::OpenOptions::new().write(true).create_new(true).open(&path).map_err(|e|e.to_string())?;
            let cleanup_guard=TunerTemp(path.clone());
            let written=file.write_all(&bytes);drop(file);
            let cat=if written.is_ok() { path.to_str().and_then(crate::dvb::catalogue) } else { None };
            let cleanup=std::fs::remove_file(&path);
            written.map_err(|e|e.to_string())?;cleanup.map_err(|e|e.to_string())?;
            drop(cleanup_guard);
            let cat=cat.ok_or("BDA produced an unsupported or invalid transport stream")?;
            let _=tx.send(TunerMessage::Found(frequency,cat));
        }
        Ok(false)
    })();
    let _=tx.send(TunerMessage::Done(result));
}
/// Return the validated kHz scan plan without operating any tuner.
pub fn scan_frequency(
    first: i32,
    last: i32,
    bandwidth: i32,
    offset: i32,
    use_offset: bool,
    index: u64,
) -> Option<i32> {
    let v = unsafe {
        redux_devices_tuner_frequency(first, last, bandwidth, offset, use_offset as i32, index)
    };
    (v >= 0).then_some(v)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_tuner_options(out: *mut TunerOptions) {
    if !out.is_null() {
        unsafe { *out = NAV.with(|n| n.borrow().options) }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_tuner_status(out: *mut TunerStatus) {
    tuner_poll();
    if !out.is_null() {
        let (count, scan_state, frequency, progress, error) = NAV.with(|n| { let n=n.borrow(); (n.pending.len() as i32,n.scan_state,n.scan_frequency,n.scan_progress,n.scan_error.clone()) });
        if let Some(error)=error { crate::set_error(&error); }
        unsafe { *out=TunerStatus { ready:1,state:scan_state,frequency,progress,count,..TunerStatus::default() }; }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_tuner_start(options: *const TunerOptions) -> i32 {
    if options.is_null() {
        return 0;
    }
    let o = unsafe { *options };
    let plan = tuner_plan::Plan { first:o.first, last:o.last, bandwidth:o.bandwidth, offset:o.offset, use_offset:o.use_offset != 0 };
    if plan.is_empty() {
        crate::set_error("Invalid tuner frequency range");
        return 0;
    }
    tuner_poll();
    if NAV.with(|n| n.borrow().scan_job.is_some()) { crate::set_error("A tuner scan is already running"); return 0; }
    let Some(generation)=NAV.with(|n|tuner_scan_policy::generation(n.borrow().scan_generation)) else {crate::set_error("Tuner scan generation exhausted");return 0};
    let Some(next_state)=NAV.with(|n|tuner_plan::transition(n.borrow().scan_state,0)) else {crate::set_error("Tuner scan state is unavailable");return 0};
    if cfg!(test) { crate::set_error("Hardware tuner scanning is disabled in unit tests"); return 0; }
    let cancel=std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let worker_cancel=cancel.clone();
    let (tx,rx)=std::sync::mpsc::channel();
    let profile=crate::profile_dir().join("bda-scan");
    if std::thread::Builder::new().name("blood-bda-scan".into()).spawn(move || tuner_worker(plan,profile,worker_cancel,tx)).is_err() { crate::set_error("Could not start the tuner worker"); return 0; }
    NAV.with(|n| { let mut n=n.borrow_mut(); n.pending.clear();n.options=o;n.scan_generation=generation;n.scan_state=next_state;n.scan_frequency=0;n.scan_progress=0;n.scan_error=None;n.scan_job=Some(TunerJob { cancel,messages:rx,discard:false }); });
    1
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_tuner_stop(discard:i32) {
    tuner_poll();
    NAV.with(|n| { let mut n=n.borrow_mut(); if let Some(job)=&mut n.scan_job { job.cancel.store(true,std::sync::atomic::Ordering::Release); job.discard|=discard!=0; if discard!=0 { n.pending.clear(); } n.scan_state=2; } else if discard!=0 { n.pending.clear();n.scan_state=0; } });
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_tuner_save() -> i32 {
    match commit_imported_channels() {
        Ok(()) => 1,
        Err(e) => {
            crate::set_error(&e);
            0
        }
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_tuner_channels(
    context: *mut c_void,
    visit: Option<extern "C" fn(*mut c_void, i32, *const u16, usize, u32, i32)>,
) {
    tuner_poll();
    let Some(visit) = visit else { return };
    let channels = NAV.with(|n| n.borrow().pending.clone());
    for c in channels {
        let name = crate::wide(&c.name);
        visit(
            context,
            c.number,
            name.as_ptr(),
            name.len() - 1,
            c.key.frequency,
            c.encrypted as i32,
        );
    }
}
#[repr(C)]
pub struct Reception {
    ready: i32,
    scanning: i32,
    progress: i32,
    current: i32,
    signal: i32,
    strength: i32,
    quality: i32,
}
#[repr(C)]
struct RawAudio {
    language: *const u16,
    pid: u32,
    codec: i32,
}
#[repr(C)]
pub struct RawStation {
    key: ChannelKey,
    name: *const u16,
    number: i32,
    radio: i32,
    encrypted: i32,
    guide: i32,
    selected: i32,
    count: i32,
    tracks: *const RawAudio,
}
fn equal(a: ChannelKey, b: ChannelKey) -> bool {
    let a = [
        a.pref,
        a.frequency as i32,
        a.service as i32,
        a.transport as i32,
        a.network as i32,
    ];
    let b = [
        b.pref,
        b.frequency as i32,
        b.service as i32,
        b.transport as i32,
        b.network as i32,
    ];
    unsafe { redux_devices_channel_equal(a.as_ptr(), a.len(), b.as_ptr(), b.len()) != 0 }
}
// Outer Option means this is the verified active broadcast; inner None means
// no current live SI is available (including a reported discontinuity).
fn live_broadcast_snapshot(channel:&Channel,binding:&Option<(String,ChannelKey)>,active:&Option<(String,u16,Option<u16>)>)->Option<Option<crate::dvb_live::Snapshot>> {
    let spec=tuner_live::Broadcast::parse(&channel.source.to_string_lossy())?;
    if spec.frequency!=channel.key.frequency || u32::from(spec.service)!=channel.key.service || u32::from(spec.transport)!=channel.key.transport || u32::from(spec.network)!=channel.key.network {return None;}
    let (path,id,_)=active.as_ref()?;
    let (bound,key)=binding.as_ref()?;
    if path!=bound || *id!=spec.service || !equal(*key,channel.key) {return None;}
    let identity=crate::dvb_live::Identity {service_id:spec.service,transport_stream_id:spec.transport,original_network_id:spec.network};
    Some(tuner_live::current_snapshot(path,identity))
}
fn live_audio_current(channel:&Channel,binding:&Option<(String,ChannelKey)>,active:&Option<(String,u16,Option<u16>)>)->bool {
    let Some(spec)=tuner_live::Broadcast::parse(&channel.source.to_string_lossy()) else{return true};
    let Some((bound,key))=binding.as_ref().filter(|(_,key)|equal(*key,channel.key)) else{return true};
    let Some((path,id,_))=active.as_ref().filter(|(path,id,_)|path==bound && *id==spec.service) else{return true};
    let _=(key,id);
    tuner_live::audio_catalogue_current(path,crate::dvb_live::Identity {service_id:spec.service,transport_stream_id:spec.transport,original_network_id:spec.network})
}
fn live_guide_fields(snapshot:&crate::dvb_live::Snapshot)->Option<[String;5]> {
    if snapshot.now.is_none() && snapshot.next.is_none() {return None;}
    let (name,start,duration,summary)=if let Some(now)=&snapshot.now {
        let seconds=u64::try_from(now.end_utc.checked_sub(now.start_utc)?).ok()?;
        (now.title.clone(),guide_time(now.start_utc),format!("{} min",seconds.div_ceil(60)),now.description.clone())
    } else {(String::new(),String::new(),String::new(),String::new())};
    let next=snapshot.next.as_ref().map_or_else(String::new,|event|format!("{} — {}",guide_time(event.start_utc),event.title));
    Some([name,start,duration,summary,next])
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_navigation_read(
    out: *mut Reception,
    context: *mut c_void,
    visit: Option<extern "C" fn(*mut c_void, *const RawStation)>,
) {
    let (channels,broadcast_active) = NAV.with(|n| {let n=n.borrow();(n.saved.clone(),n.broadcast_active.clone())});
    let active = crate::host::active_service();
    let rows:Vec<i64>=channels.iter().flat_map(|c| {
        let (service,path)=active.as_ref().map_or((false,false),|(path,id,_)|(
            c.key.service==u32::from(*id),
            c.source.to_str()==Some(path.as_str()) || broadcast_active.as_ref().is_some_and(|(p,k)|p==path && equal(*k,c.key))));
        [i64::from(c.key.pref),i64::from(service),i64::from(path)]
    }).collect();
    let current=devices_channels::current(&rows);
    if !out.is_null() {
        unsafe {
            *out = Reception {
                ready: if channels.iter().any(|c| c.verified) { 1 } else { 2 },
                scanning: 0,
                progress: 0,
                current,
                signal: -1,
                strength: 0,
                quality: 0,
            };
        }
    }
    let Some(visit) = visit else { return };
    for c in channels {
        let live=live_broadcast_snapshot(&c,&broadcast_active,&active);
        let label=live.as_ref().and_then(Option::as_ref).and_then(|s|s.station.as_ref()).map(|s|s.name.as_str()).filter(|s|!s.is_empty()).unwrap_or(&c.name);
        let name = crate::wide(label);
        let guide=match &live {Some(Some(snapshot))=>snapshot.now.is_some() || snapshot.next.is_some(),Some(None)=>false,None=>!c.events.is_empty()};
        let audio=if live_audio_current(&c,&broadcast_active,&active) {c.audio.as_slice()}else{&[]};
        let languages: Vec<Vec<u16>> = audio.iter().map(|a| crate::wide(a.language.as_deref().unwrap_or("Unknown"))).collect();
        let tracks: Vec<RawAudio> = audio.iter().zip(&languages).map(|(a, language)| RawAudio { language: language.as_ptr(), pid: u32::from(a.pid), codec: i32::from(a.stream_type) }).collect();
        let selected = active.as_ref().filter(|(path, id, _)| (c.source.to_str()==Some(path.as_str()) || broadcast_active.as_ref().is_some_and(|(p,k)|p==path && equal(*k,c.key))) && c.key.service==u32::from(*id)).and_then(|(_, _, pid)| *pid).and_then(|pid| devices_channels::audio_find(audio,pid)).map_or(-1, |i| i as i32);
        let station = RawStation {
            key: c.key,
            name: name.as_ptr(),
            number: c.number,
            radio: c.radio as i32,
            encrypted: c.encrypted as i32,
            guide: i32::from(guide),
            selected,
            count: tracks.len() as i32,
            tracks: tracks.as_ptr(),
        };
        visit(context, &station)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_navigation_tune(key: *const ChannelKey) -> i32 {
    if key.is_null() {
        return 0;
    }
    let key = unsafe { *key };
    let channel = NAV.with(|n| devices_channels::find(&n.borrow().saved,key).and_then(|i|n.borrow().saved.get(i).cloned()));
    let Some(channel) = channel else { return 0 };
    if let Some(spec)=tuner_live::Broadcast::parse(&channel.source.to_string_lossy()) {
        tuner_poll();
        if NAV.with(|n|n.borrow().scan_job.is_some()) {crate::set_error("Stop the tuner scan before playing a channel");return 0;}
        if channel.encrypted {crate::set_error("Encrypted services cannot be played");return 0;}
        let path=match tuner_live::issue(spec) {Ok(path)=>path,Err(error)=>{crate::set_error(&error);return 0;}};
        if !crate::host::open_broadcast_service(&path,spec.service,None) {tuner_live::revoke(&path);return 0;}
        NAV.with(|n|n.borrow_mut().broadcast_active=Some((path,key)));
        NAV_TRACKED.set(true);
        return 1;
    }
    let Some(cat) = current_catalogue(&channel) else { crate::set_error("The local service is no longer available"); return 0; };
    let Some(service) = matching_service(&cat, key) else { return 0 };
    if service.encrypted { crate::set_error("Encrypted services cannot be played"); return 0; }
    let Some(path) = channel.source.to_str() else { return 0 };
    let accepted=crate::host::open_service(path, service.id, None);
    if accepted {NAV.with(|n|n.borrow_mut().broadcast_active=None);}
    i32::from(accepted)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_navigation_audio(key: *const ChannelKey, index: i32, pid: u32) -> i32 {
    if key.is_null() { return 0; }
    let key=unsafe { *key };
    let channel=NAV.with(|n| devices_channels::find(&n.borrow().saved,key).and_then(|i|n.borrow().saved.get(i).cloned()));
    let Some(channel)=channel else { return 0 };
    if let Some(spec)=tuner_live::Broadcast::parse(&channel.source.to_string_lossy()) {
        let Some(i)=devices_channels::audio_match(&channel.audio,index,pid) else {return 0};
        let Some(track)=channel.audio.get(i) else {return 0};
        let path=NAV.with(|n|n.borrow().broadcast_active.as_ref().filter(|(_,k)|equal(*k,key)).map(|(p,_)|p.clone()));
        let Some(path)=path else {return 0};
        if !matches!(crate::host::active_service(),Some((ref active,id,_)) if active==&path && id==spec.service) {return 0;}
        if !tuner_live::audio_catalogue_current(&path,crate::dvb_live::Identity {service_id:spec.service,transport_stream_id:spec.transport,original_network_id:spec.network}) {return 0;}
        return i32::from(crate::host::select_service_audio(&path,spec.service,track.pid));
    }
    let Some(cat)=current_catalogue(&channel) else { return 0 };
    let Some(service)=matching_service(&cat,key) else { return 0 };
    let Some(i)=devices_channels::audio_match(&service.audio,index,pid) else {return 0};
    let Some(track)=service.audio.get(i) else {return 0};
    let Some(path)=channel.source.to_str() else { return 0 };
    if !matches!(crate::host::active_service(), Some((ref active, id, _)) if active==path && id==service.id) { return 0; }
    i32::from(crate::host::select_service_audio(path, service.id, track.pid))
}
unsafe extern "C" { fn redux_devices_guide_phase(start: i64, duration: u32, now: i64) -> i32; }
#[repr(C)]
struct GuideSystemTime { year:u16, month:u16, day_of_week:u16, day:u16, hour:u16, minute:u16, second:u16, millis:u16 }
#[repr(C)]
struct GuideFileTime { low:u32, high:u32 }
unsafe extern "system" { fn FileTimeToSystemTime(file: *const GuideFileTime, system: *mut GuideSystemTime) -> i32; }
fn guide_time(timestamp:i64) -> String {
    let ticks = timestamp.checked_add(11_644_473_600).and_then(|s| u64::try_from(s).ok()).and_then(|s| s.checked_mul(10_000_000));
    let Some(ticks)=ticks else { return format!("{timestamp} UTC seconds") };
    let file=GuideFileTime { low:ticks as u32, high:(ticks >> 32) as u32 };
    let mut t=GuideSystemTime { year:0,month:0,day_of_week:0,day:0,hour:0,minute:0,second:0,millis:0 };
    if unsafe { FileTimeToSystemTime(&file,&mut t) } == 0 { return format!("{timestamp} UTC seconds"); }
    format!("{:04}-{:02}-{:02} {:02}:{:02} UTC",t.year,t.month,t.day,t.hour,t.minute)
}
fn guide_events(events:&[crate::dvb::Event], now:i64) -> (Option<&crate::dvb::Event>,Option<&crate::dvb::Event>) {
    let mut current=None;
    let mut next=None;
    for event in events {
        match unsafe { redux_devices_guide_phase(event.start_utc,event.duration_seconds,now) } {
            1 if current.is_none_or(|c: &crate::dvb::Event| event.start_utc > c.start_utc) => current=Some(event),
            2 if next.is_none_or(|n: &crate::dvb::Event| event.start_utc < n.start_utc) => next=Some(event),
            _ => (),
        }
    }
    (current,next)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_navigation_guide(key: *const ChannelKey, context:*mut c_void, visit:Option<extern "C" fn(*mut c_void,*const u16,*const u16,*const u16,*const u16,*const u16)>) -> i32 {
    if key.is_null() { return 0; }
    let Some(visit)=visit else { return 0 };
    let key=unsafe { *key };
    let (channel,binding)=NAV.with(|n| {let n=n.borrow();(devices_channels::find(&n.saved,key).and_then(|i|n.saved.get(i).cloned()),n.broadcast_active.clone())});
    let Some(channel)=channel else { return 0 };
    let active=crate::host::active_service();
    if let Some(live)=live_broadcast_snapshot(&channel,&binding,&active) {
        let Some(values)=live.as_ref().and_then(live_guide_fields) else {return 0};
        let wide=values.map(|s|crate::wide(&s));
        visit(context,wide[0].as_ptr(),wide[1].as_ptr(),wide[2].as_ptr(),wide[3].as_ptr(),wide[4].as_ptr());
        return 1;
    }
    let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0,|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
    let (current,next)=guide_events(&channel.events,now);
    if current.is_none() && next.is_none() { return 0; }
    let values=[current.map_or("".into(),|e| e.name.clone()),current.map_or("".into(),|e| guide_time(e.start_utc)),current.map_or("".into(),|e| format!("{} min",e.duration_seconds.div_ceil(60))),current.map_or("".into(),|e| e.description.clone()),next.map_or("".into(),|e| format!("{} — {}",guide_time(e.start_utc),e.name))];
    let wide=values.map(|s| crate::wide(&s));
    visit(context,wide[0].as_ptr(),wide[1].as_ptr(),wide[2].as_ptr(),wide[3].as_ptr(),wide[4].as_ptr());
    1
}

unsafe extern "C" {
    fn redux_navigation_eligible(load:i64,capture:i32,digital:i32,bound:i32,hidden:i32)->i32;
    fn redux_navigation_emit(eligible:i32,visible:i32,generation:i64,last:i64)->i32;
    fn redux_navigation_pending(eligible:i32,generation:i64,pending:i64)->i32;
}
const NAVIGATION_DEVICE_COMMAND:i32 = 0x10018;
// The live binding is installed only after a one-use tuner opener accepted the
// request. The active program and transport verify that opening actually finished.
fn navigation_status() -> (i64,i32) {
    let (generation,load,capture,source)=crate::with_player(|p| (p.transport.state().generation,p.transport.state().load,p.is_live_capture() as i32,p.source.clone()));
    let active=if load==2 {crate::host::active_service()} else {None};
    let (digital,bound,hidden)=NAV.with(|n| {
        let n=n.borrow();
        let Some((path,key))=n.broadcast_active.as_ref() else {return (0,0,n.hidden as i32)};
        let channel=devices_channels::find(&n.saved,*key).and_then(|i|n.saved.get(i));
        let spec=channel.and_then(|c|tuner_live::Broadcast::parse(&c.source.to_string_lossy()));
        let digital=spec.is_some_and(|spec| channel.is_some_and(|c| c.verified && !c.encrypted && spec.frequency==key.frequency && u32::from(spec.service)==key.service && u32::from(spec.transport)==key.transport && u32::from(spec.network)==key.network));
        let bound=path==&source && active.as_ref().is_some_and(|(active,id,_)| active==path && u32::from(*id)==key.service);
        (digital as i32,bound as i32,n.hidden as i32)
    });
    (generation,unsafe { redux_navigation_eligible(load,capture,digital,bound,hidden) })
}
/// Called on the frontend's existing command drain. This only inspects current
/// in-memory state and never opens a device or pumps the player.
pub(crate) fn navigation_poll() {
    if !NAV_TRACKED.get() {return;}
    let (generation,eligible)=navigation_status();
    let (purge,emit)=NAV.with(|n| {
        let mut n=n.borrow_mut();
        let current=unsafe { redux_navigation_pending(eligible,generation,n.navigation_pending) } != 0;
        let purge=!current;
        if purge {n.navigation_pending=0;}
        let emit=unsafe { redux_navigation_emit(eligible,n.visible as i32,generation,n.navigation_last) } != 0;
        if emit {n.navigation_pending=generation;n.navigation_last=generation;}
        (purge,emit)
    });
    if purge || emit {
        crate::with_player(|p| {
            if purge {p.queued.retain(|id|*id != NAVIGATION_DEVICE_COMMAND);}
            if emit {p.queued.push_back(NAVIGATION_DEVICE_COMMAND);}
        });
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_navigation_visible(visible: i32) {
    let hidden=visible==0;
    NAV.with(|n| {let mut n=n.borrow_mut();n.visible=!hidden;n.hidden=hidden;n.navigation_pending=0;});
    if let Err(e)=navigation_visibility::write(&device_profile_dir(),hidden) {
        crate::set_error(&format!("Could not save navigation preference: {e}"));
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_navigation_auto_show() -> i32 {
    if !NAV_TRACKED.get() {return 0;}
    let (generation,eligible)=navigation_status();
    NAV.with(|n| unsafe { redux_navigation_pending(eligible,generation,n.borrow().navigation_pending) })
}
#[path = "tuner_schedule_store.rs"]
mod tuner_schedule_store;
pub use tuner_schedule_store::{Schedule,add_schedule,schedules,poll_schedules};
#[cfg(test)]
use tuner_schedule_store::{load_schedules,schedule_file};
#[path = "tuner_schedule_coordinator.rs"]
mod tuner_schedule_coordinator;
#[cfg(test)]
#[path = "tuner_schedule_coordinator_tests.rs"]
mod tuner_schedule_coordinator_tests;
#[path = "tuner_schedule_ui.rs"]
mod tuner_schedule_ui;
#[cfg(test)]
#[path = "tuner_schedule_ui_tests.rs"]
mod tuner_schedule_ui_tests;

#[cfg(test)]
#[path = "devices_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "navigation_tests.rs"]
mod navigation_tests;
