//! Own the GPUI window on the initiating thread. Playback snapshots never
//! invoke a frontend callback while the player is borrowed.
use crate::{Player, abi::State, settings, with_player};
pub(crate) use crate::program::{open_service, open_broadcast_service, active_service, select_service_audio};
use std::{cell::Cell, ptr, time::{SystemTime, UNIX_EPOCH}};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO},
    UI::WindowsAndMessaging::{GetWindowRect, SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER},
};

thread_local! {
    static WINDOW: Cell<HWND> = const { Cell::new(ptr::null_mut()) };
    static LAST_POLL: Cell<i64> = const { Cell::new(0) };
}

pub fn secondary_required() -> bool {
    std::env::var_os("MPC_TEST_SECONDARY").as_deref() == Some(std::ffi::OsStr::new("1"))
}

fn monitor_info(handle: HMONITOR) -> Option<MONITORINFO> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    (unsafe { GetMonitorInfoW(handle, &mut info) } != 0).then_some(info)
}

pub fn startup_monitor() -> Option<u64> {
    unsafe extern "system" fn collect(handle: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> i32 {
        // EnumDisplayMonitors calls back synchronously.
        let list = unsafe { &mut *(data as *mut Vec<HMONITOR>) };
        list.push(handle);
        1
    }
    let mut displays:Vec<HMONITOR> = Vec::new();
    unsafe { EnumDisplayMonitors(ptr::null_mut(),ptr::null(),Some(collect),(&mut displays as *mut Vec<HMONITOR>) as isize); }
    if secondary_required() {
        return displays.into_iter().find(|&m| monitor_info(m).is_some_and(|i| i.dwFlags & 1 == 0)).map(|m|m as u64);
    }
    let index = crate::opening::requested_monitor()?.checked_sub(1)?;
    displays.get(index).map(|&h| h as u64)
}

fn place_secondary(hwnd:HWND) -> bool {
    let Some(info) = startup_monitor().and_then(|id| monitor_info(id as HMONITOR)) else { return false };
    if info.dwFlags & 1 != 0 { return false; }
    let work = info.rcWork;
    let mut rect=RECT::default();
    unsafe {
        if GetWindowRect(hwnd,&mut rect) == 0 { return false; }
        let width = (rect.right-rect.left).min(work.right-work.left);
        let height = (rect.bottom-rect.top).min(work.bottom-work.top);
        if width <= 0 || height <= 0 { return false; }
        let left = work.left + (work.right-work.left-width)/2;
        let top = work.top + (work.bottom-work.top-height)/2;
        if SetWindowPos(hwnd,ptr::null_mut(),left,top,width,height,SWP_NOACTIVATE|SWP_NOZORDER) == 0
            || GetWindowRect(hwnd,&mut rect) == 0 { return false; }
    }
    let bounds = info.rcMonitor;
    rect.left >= bounds.left && rect.top >= bounds.top && rect.right <= bounds.right && rect.bottom <= bounds.bottom
}

#[unsafe(no_mangle)]
pub extern "C" fn mpc_frame_hwnd() -> HWND { WINDOW.get() }

#[unsafe(no_mangle)]
pub extern "C" fn mpc_attach(hwnd: HWND) -> i32 {
    if hwnd.is_null() || (secondary_required() && !place_secondary(hwnd)) { return 0; }
    if !crate::input::attach(hwnd) { return 0; }
    WINDOW.set(hwnd);
    1
}

// Captured per source generation; the native preview graph is created on open.
// The open hook should call preview_initialize immediately after graph creation.
#[derive(Clone, Copy)]
struct PreviewSession { generation: i64, graph: bool, visible: bool }
thread_local! { static PREVIEW_SESSION: Cell<Option<PreviewSession>> = const { Cell::new(None) }; }
unsafe extern "C" {
    fn redux_preview_available(load:i32, video:i32, graph:i32, visible:i32, live:i32, disc:i32) -> i32;
    fn redux_preview_graph(configured:i32, online:i32, remote:i32) -> i32;
}
fn remote_source(source: &str) -> bool {
    source.split_once("://").is_some_and(|(scheme, _)| !scheme.is_empty() && scheme.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.')) && !scheme.eq_ignore_ascii_case("file"))
}
pub(crate) fn preview_initialize(p: &Player) {
    let graph = unsafe { redux_preview_graph(settings::get("fSmartSeek", 0), settings::get("bSmartSeekOnline", 0), remote_source(&p.source).into()) != 0 };
    PREVIEW_SESSION.set(Some(PreviewSession { generation:p.transport.state().generation, graph, visible:graph }));
}
fn preview_session(p: &Player) -> PreviewSession {
    let generation=p.transport.state().generation;
    if PREVIEW_SESSION.get().is_none_or(|v| v.generation != generation) { preview_initialize(p); }
    PREVIEW_SESSION.get().unwrap()
}
pub(crate) fn preview_available(p: &Player) -> bool {
    let session=preview_session(p);
    let s=p.transport.state();
    unsafe { redux_preview_available((s.load==2).into(), (s.video>=0).into(), session.graph.into(), session.visible.into(), crate::devices::is_broadcast(&p.source).into(), crate::disc::active(&p.source).into()) != 0 }
}
pub(crate) fn preview_toggle(p: &Player) -> bool {
    let mut session=preview_session(p);
    let s=p.transport.state();
    let allowed=unsafe { redux_preview_available((s.load==2).into(), (s.video>=0).into(), session.graph.into(), 1, crate::devices::is_broadcast(&p.source).into(), crate::disc::active(&p.source).into()) != 0 };
    if !allowed { return false; }
    session.visible=!session.visible;
    // Keep the legacy session observer in sync for existing internal callers.
    let _ = settings::timeline::preview_toggle(true);
    PREVIEW_SESSION.set(Some(session));
    session.visible
}

fn snapshot(p: &Player) -> State {
    let s = p.transport.state();
    let loaded = s.load == 2;
    let audio_only = loaded && s.video < 0;
    let count = p.playlist.entries().len();
    let (pos,duration)=p.timeline();
    State {
        load: if s.load == 3 { 0 } else { s.load as i32 },
        play: if loaded { s.play as i32 } else { -1 },
        pos, duration, volume:s.volume as i32, muted:s.muted as i32,
        delay:p.subtitles.delay_ms(),volume_step:p.volume_step,
        launch_fullscreen:if audio_only {0} else {settings::get("fLaunchfullscreen",0)},
        exit_focus:settings::get("fExitFullScreenAtFocusLost",0),
        exit_end:settings::get("fExitFullScreenAtTheEnd",1), ended:s.ended as i32,
        show_bars:settings::get("fShowBarsWhenFullScreen",1),control_bars:p.bars,
        caption_mode:p.caption_mode,zero_hours:settings::get("bShowZeroHours",0),
        remaining_time:p.remaining.into(),show_milliseconds:p.show_ms.into(),
        resync_open:p.subtitles.resync_open().into(),
        playlist_id:p.current_id(),timeout:settings::get("nShowBarsWhenFullScreenTimeOut",0),
        title_style:settings::get("iTitleBarTextStyle",1), seek_style:settings::get("iSeekBarTextStyle",2),
        tooltip:settings::get("fUseTimeTooltip",1),tooltip_position:settings::get("nTimeTooltipPosition",0),
        preview_size:settings::get("iSmartSeekSize",15),online_preview:settings::get("bSmartSeekOnline",0),
        can_preview:preview_available(p).into(),
        hide_cursor:0,gpu_decoding:(loaded && p.hardware).into(),
        playlist_font_percent:settings::get("iPlsFontPercent",100),toolbar_size:settings::get("iToolbarSize",24),logo_revision:1,
        flybar_enabled:settings::get("fFlybar",1),flybar_pinned:p.flybar_pinned.into(),on_top:p.top,audio_only:audio_only.into(),
        dvd:(loaded && crate::disc::active(&p.source)).into(),taskbar_enabled:settings::get("fUseWin7TaskBar",1),has_playlist:(count>0).into(),
        can_skip:(loaded && (count>1 || p.metadata.as_ref().is_some_and(|m| m.chapters.len()>1))).into(),
        dvd_menu:crate::disc::in_menu().into(),can_repeat:p.can_repeat().into(),
        repeat_a_ms:p.repeat_markers().0,repeat_b_ms:p.repeat_markers().1,
    }
}

pub(crate) fn service() {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
    if LAST_POLL.replace(now) != now {
        if let Err(message) = crate::devices::poll_schedules(now) { crate::set_error(&message); }
    }
    let startup = with_player(|p| {
        p.service();
        if p.transport.state().load == 2 && (!p.attachments.is_empty() || p.restore_tracks.is_some()) {
            Some((p.current_id(),std::mem::take(&mut p.attachments),p.restore_tracks.take()))
        } else { None }
    });
    if let Some((id,paths,restore)) = startup {
        // Selecting each newly loaded caption makes the first path highest priority.
        for path in paths.into_iter().rev() {
            let path = crate::wide(&path);
            unsafe { crate::subtitles::mpc_load_subtitle(id,path.as_ptr(),ptr::null(),ptr::null()); }
        }
        if let Some((audio,subtitle))=restore {
            let token=with_player(|p| match crate::tracks::restore_selection(p,audio,subtitle) {
                Ok(result)=>result.pending_subtitle,
                Err(message)=>{crate::set_error(&format!("Could not restore the selected tracks: {message}"));None}
            });
            if let Some(token)=token && with_player(|p|crate::tracks::pending_subtitle_is_current(p,&token)) {
                let path=crate::wide(&token.path);
                if unsafe {crate::subtitles::mpc_load_subtitle(id,path.as_ptr(),ptr::null(),ptr::null())} == 1 {
                    with_player(|p|crate::tracks::finish_pending_subtitle(p,&token));
                }
            }
            with_player(|p|{
                p.track_baseline=Some((p.transport.state().audio,p.selected_external,p.subtitles.selection_generation()));
            });
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_get_snapshot(out:*mut State) -> i32 {
    if out.is_null() { return 0; }
    service();
    unsafe { out.write(with_player(|p| snapshot(p))); }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_get_error(out:*mut u16,cap:usize) -> i32 {
    crate::ERROR.with_borrow(|msg| unsafe {crate::write_wide(msg,out,cap)})
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_bar(style:i32,out:*mut u16,cap:usize) -> i32 {
    with_player(|p| {
        if p.transport.state().load != 2 { return 0; }
        let value = match style {
            1 => std::path::Path::new(&p.source).file_name().unwrap_or_default().to_string_lossy().into_owned(),
            2 => p.title(),
            3 => p.source.clone(),
            _ => String::new(),
        };
        unsafe {crate::write_wide(&value,out,cap)}
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_information(stats:i32,i:i32,out:*mut u16,cap:usize) -> i32 {
    with_player(|p| {
        let Some(m) = p.metadata.as_ref() else {return 0};
        let s = p.transport.state();
        let stream = |index:i64| m.tracks.iter().find(|t|i64::from(t.stream_index)==index)
            .map(|t|t.codec.as_str()).unwrap_or("");
        let info = if stats != 0 {
            match i {
                0 => format!("Frame rate\t{:.3} fps",p.fps()),
                1 => p.presented.as_ref().map_or_else(String::new,|f|format!("Video offset\t{} ms",f.timestamp-s.position)),
                2 => format!("Frames\t{} presented, {} dropped",p.rendered,p.dropped),
                3 => format!("PCM output\t{} frames",p.audio_frames),
                4 => format!("Decoder\t{}",if p.hardware {"D3D11VA"} else {"Software"}),
                _ => return 0,
            }
        } else {
            match i {
                0 => format!("Title\t{}",p.title()),
                1 => p.probe.as_ref().map_or_else(String::new,|header|format!("Format\t{header}")),
                2 if s.video >= 0 => format!("Video\t{} × {}  {}",m.width,m.height,stream(s.video)),
                2 => String::new(),
                3 if s.audio >= 0 => format!("Audio\t{}",stream(s.audio)),
                3 => String::new(),
                4 if s.subtitle >= 0 => format!("Subtitles\t{}",stream(s.subtitle)),
                _ => return 0,
            }
        };
        unsafe {crate::write_wide(&info.replace(['\r','\n']," "),out,cap)}
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_logo(path:*const u16,out:*mut u8,cap:usize,width:*mut u32,height:*mut u32)->i32 {
    if out.is_null() || width.is_null() || height.is_null() {return 0;}
    let decoded = if path.is_null() {
        image::load_from_memory(include_bytes!("../../../assets/logo.png"))
    } else {
        let path = unsafe {crate::wide_string(path)};
        let Ok(reader) = image::ImageReader::open(path) else {return 0};
        let mut limits = image::Limits::default();
        limits.max_image_height=Some(16384);
        limits.max_image_width=Some(16384);
        limits.max_alloc=Some(128*1024*1024);
        let Ok(mut reader) = reader.with_guessed_format() else {return 0};
        reader.limits(limits);
        reader.decode()
    };
    let Ok(image) = decoded else {return 0};
    let mut image = if image.width()>512 || image.height()>512 { image.thumbnail(512,512) } else { image }.into_rgba8();
    if image.len()>cap {return 0;}
    for p in image.pixels_mut() {p.0.swap(0,2);}
    unsafe {
        *width=image.width();
        *height=image.height();
        ptr::copy_nonoverlapping(image.as_ptr(),out,image.len());
    }
    1
}

