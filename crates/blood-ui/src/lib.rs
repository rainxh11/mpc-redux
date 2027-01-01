//! Rust UI and Windows I/O adapters for the statically linked Blood backend.
#![cfg(feature = "backend")]

#[path = "../../../src/backend_abi.rs"]
mod abi;
#[cfg(test)]
mod fixtures;
mod ass_span;
mod audio;
mod audio_dither;
mod audio_tags;
mod broadcast;
mod bitstream;
mod caption_text;
mod cd_image;
pub mod capture_ui;
mod cdda;
mod cdxa;
#[cfg(test)]
mod color_convert;
mod commands;
mod compositor;
mod container;
mod decode;
mod demux_adpcm;
mod demux_adpcm_ima4;
mod demux_ape;
mod demux_asf;
mod demux_avi;
mod demux_dsd;
mod demux_dsm;
mod demux_dvr;
mod demux_flv;
mod demux_fmp4;
mod demux_legacy;
mod demux_lossless;
mod demux_mkv;
mod demux_mp4;
mod demux_mpa;
mod demux_ogg;
mod demux_pcm;
mod demux_ps;
mod demux_rawvideo;
mod demux_rm;
mod demux_surround;
mod demux_ts;
mod devices;
mod disc;
mod dvd_title_palette;
mod drive_through;
mod dvb;
mod dvb_live;
#[cfg(test)]
mod flac_reader_tests;
#[cfg(test)]
mod resampled_seek_tests;
#[cfg(test)]
mod flic_decode;
mod embedded_fonts;
mod endpoints;
mod engine;
mod filters;
mod framing;
mod frame_step;
mod host;
mod hls;
mod icy;
mod icy_station;
mod input;
mod languages;
mod library;
mod mixer;
mod mux_dsm;
mod mux_mkv;
mod mux_wave;
mod remux;
pub use remux::remux_file;

/// Explicit raw local copy. Packet remuxing uses a separate entry point.
pub fn save_stream(input: &std::path::Path, output: &std::path::Path) -> std::io::Result<u64> {
    let _runtime = BloodThread::enter().map_err(std::io::Error::other)?;
    let limits = drive_through::Limits {
        max_bytes: u64::MAX,
        max_duration: std::time::Duration::MAX,
    };
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let report = drive_through::copy_local(input, output, limits, &cancel, |_| {})?;
    if let Some(path) = report.leftover_staging {
        eprintln!("Could not remove the staging link {}", path.display());
    }
    if report.reason != drive_through::StopReason::EndOfInput {
        return Err(std::io::Error::other("Source did not reach the end"));
    }
    Ok(report.bytes)
}
mod opening;
mod pipeline;
mod playlist;
mod play_clock;
mod probe;
mod program;
mod read_cache;
mod reader_http;
mod settings;
mod shaders;
mod sidecar;
mod splitter_api;
mod splitters;
mod stills;
mod sub_archive;
mod subtitles;
mod tracks;
mod transport;
mod video;
mod vobsub;
mod window;
mod xsub;
#[cfg(feature = "presenter")]
mod surface;
#[cfg(feature = "presenter")]
pub use surface::Surface;
pub use host::{secondary_required, startup_monitor};
pub use opening::{discard_launch_mode, launch_selection, launch_group_fields};
pub use input::{ThumbnailCallback, set_thumbnail_callback};

/// Resolve /play without sources against the current playlist. Folders
/// are navigational entries, never playable selections.
pub fn current_launch_entry()->Option<u32> {
    with_player(|p| {
        let entries=p.playlist.entries();
        let playable=|id:&u32| entries.iter().any(|e|e.id==*id && !e.folder);
        p.playlist.current_id().filter(playable)
            .or_else(||p.playlist.selected_id().filter(playable))
            .or_else(||entries.iter().find(|e|!e.folder).map(|e|e.id))
    })
}

use engine::Player;
use std::{cell::RefCell, path::PathBuf};

thread_local! {
    static PLAYER: RefCell<Player> = RefCell::new(Player::default());
    static ERROR: RefCell<String> = const { RefCell::new(String::new()) };
    static PLAYLIST_LOADED: std::cell::Cell<bool> = const {std::cell::Cell::new(false)};
}

fn with_player<R>(f: impl FnOnce(&mut Player) -> R) -> R {
    PLAYER.with_borrow_mut(f)
}

// Workers can commit a matching snapshot under this lock. Never pump window
// messages, join a worker or reenter the player while holding it.
static CURRENT: std::sync::Mutex<(String, i64)> = std::sync::Mutex::new((String::new(), 0));

fn with_source<R>(f: impl FnOnce(&str, i64) -> R) -> R {
    let guard = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
    f(&guard.0, guard.1)
}

fn publish_source(source: &str, generation: i64) {
    *CURRENT.lock().unwrap_or_else(|e| e.into_inner()) = (source.to_owned(), generation);
}

fn set_error(message: &str) {
    ERROR.with_borrow_mut(|s| message.clone_into(s));
}

fn profile_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("MPC_REDUX_CONFIG_DIR").filter(|s| !s.is_empty()) {
        return PathBuf::from(dir);
    }
    if cfg!(test) {
        return std::env::temp_dir().join(format!("mpc-blood-test-{}", std::process::id()));
    }
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
        .join("MPC-REDUX-Blood")
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Caller supplies a terminated UTF-16 string valid for the duration of the call.
unsafe fn wide_string(p: *const u16) -> String {
    if p.is_null() { return String::new(); }
    let mut len = 0;
    unsafe {
        while *p.add(len) != 0 { len += 1; }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
    }
}

/// Caller lends a writable buffer of `cap` UTF-16 code units.
unsafe fn write_wide(s: &str, out: *mut u16, cap: usize) -> i32 {
    if out.is_null() || cap == 0 { return 0; }
    let buffer = unsafe { std::slice::from_raw_parts_mut(out, cap) };
    let mut used = 0;
    for c in s.chars() {
        if c == '\0' || c.len_utf16() >= cap - used { break; }
        used += c.encode_utf16(&mut buffer[used..]).len();
    }
    buffer[used] = 0;
    1
}

unsafe extern "C" {
    fn blood_thread_enter() -> i32;
    fn blood_thread_leave();
    fn blood_last_trap_code() -> i32;
}

struct BloodThread;
impl BloodThread {
    fn enter() -> Result<Self, String> {
        // The embedding API returns zero on successful thread registration.
        let code = unsafe { blood_thread_enter() };
        if code != 0 { return Err(format!("Blood thread initialization failed ({code})")); }
        Ok(Self)
    }
}
impl Drop for BloodThread {
    fn drop(&mut self) { unsafe { blood_thread_leave() }; }
}

thread_local! {
    static MAIN_RUNTIME: RefCell<Option<BloodThread>> = const { RefCell::new(None) };
}

/// Called from the single-threaded executable entry point, before GPUI starts.
pub fn initialize() -> Result<(), String> {
    if std::env::var_os("MPC_REDUX_CONFIG_DIR").is_none_or(|v| v.is_empty()) {
        // No worker or GUI threads exist yet. Keep the experimental preferences
        // and library separate from the user's regular MPC-REDUX profile.
        unsafe { std::env::set_var("MPC_REDUX_CONFIG_DIR", profile_dir()); }
    }
    MAIN_RUNTIME.with_borrow_mut(|rt| -> Result<(), String> {
        if rt.is_none() { *rt = Some(BloodThread::enter()?); }
        Ok(())
    })?;
    with_player(|_| ());
    if !settings::restore_endpoint() {
        set_error("The saved sound device is unavailable.");
    }
    settings::restore_mouse_config();
    if unsafe { blood_last_trap_code() } != 0 { return Err("Blood initialization trapped".into()); }
    Ok(())
}

/// Returns true when an existing instance has accepted the command line.
pub fn forward_launch() -> Result<bool, String> {
    // Only the parser knows which arguments are switch operands.
    let isolated = secondary_required() || std::env::var_os("MPC_REDUX_REPORT_ONLY").is_some();
    let forwarded=opening::initialize_instance(isolated)?;
    if !forwarded && std::env::var_os("MPC_REDUX_REPORT_ONLY").is_none() {
        if let Err(reason) = shaders::restore() {
            set_error(&format!("Could not load shader chains. {reason}"));
        }
        with_player(playlist::restore);
        PLAYLIST_LOADED.set(true);
    }
    Ok(forwarded)
}

pub fn shutdown() {
    input::stop_remote();
    window::shutdown_display();
    stills::shutdown();
    if let Err(message) = devices::shutdown_capture() {
        eprintln!("Capture shutdown failed: {message}");
    }
    if PLAYLIST_LOADED.replace(false) {
        if let Err(reason) = shaders::save() { eprintln!("Could not save shader chains. {reason}"); }
        with_player(|p|playlist::save(p));
    }
    with_player(Player::close);
    settings::flush();
    video::shutdown_renderer();
    shaders::shutdown_gpu();
    MAIN_RUNTIME.with_borrow_mut(Option::take);
}
