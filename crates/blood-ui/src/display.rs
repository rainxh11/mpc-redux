//! Fullscreen refresh matching. This module must run on the window thread.
use std::{cell::{Cell, RefCell}, mem, ptr};
use windows_sys::Win32::{
    Foundation::HWND,
    Graphics::Gdi::{ChangeDisplaySettingsExW, EnumDisplayDevicesW, EnumDisplaySettingsW,
        GetMonitorInfoW, MonitorFromWindow, CDS_FULLSCREEN, CDS_TEST, DEVMODEW,
        DISPLAY_DEVICEW, DISPLAY_DEVICE_ACTIVE, DISPLAY_DEVICE_MIRRORING_DRIVER, DISP_CHANGE_SUCCESSFUL, ENUM_CURRENT_SETTINGS,
        DM_BITSPERPEL, DM_PELSWIDTH, DM_PELSHEIGHT, DM_DISPLAYFREQUENCY, DM_DISPLAYORIENTATION,
        MONITOR_DEFAULTTONEAREST, MONITORINFOEXW},
    UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, IsIconic,
        IsWindow, IsWindowVisible},
};
unsafe extern "C" {
    fn redux_display_score(num: u32, den: u32, hz: u32) -> i64;
    fn redux_display_geometry(a: *const u32, alen: usize, b: *const u32, blen: usize) -> i32;
    fn redux_display_prefer(score: i64, hz: u32, best: i64, best_hz: u32, current_hz: u32) -> i32;
    fn redux_display_mode_eligible(fields: u32, needed: u32, geometry: i32) -> i32;
    fn redux_display_should_switch(current_hz: u32, selected_hz: u32) -> i32;
    fn redux_display_can_restore(disabled: i32, same_identity: i32) -> i32;
    fn redux_display_keep_saved(saved: i32, restored: i32) -> i32;
    fn redux_display_actions(eligible: i32, fullscreen: i32, previous: i32, requested: i32, enabled: i32, saved: i32, same_display: i32) -> i32;
}

#[derive(Clone)]
struct Saved { name: [u16; 32], id: Vec<u16>, mode: DEVMODEW }
#[derive(Default)]
struct State { fullscreen: bool, pending: bool, saved: Option<Saved> }
thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    static BUSY: Cell<bool> = const { Cell::new(false) };
}
struct Busy;
impl Drop for Busy { fn drop(&mut self) { BUSY.with(|b| b.set(false)); } }
fn enter() -> Option<Busy> { BUSY.with(|b| if b.replace(true) { None } else { Some(Busy) }) }
fn disabled() -> bool { std::env::var_os("MPC_TEST_SECONDARY").is_some() }
fn terminated(a: &[u16]) -> &[u16] { &a[..a.iter().position(|&c| c == 0).unwrap_or(a.len())] }
fn monitor(hwnd: HWND) -> Option<([u16; 32], Vec<u16>)> {
    let h = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    if h.is_null() { return None; }
    let mut m = MONITORINFOEXW::default();
    m.monitorInfo.cbSize = mem::size_of::<MONITORINFOEXW>() as u32;
    if unsafe { GetMonitorInfoW(h, &mut m.monitorInfo) } == 0 || terminated(&m.szDevice).is_empty() { return None; }
    identity(m.szDevice).map(|id| (m.szDevice,id))
}
fn identity(name: [u16;32]) -> Option<Vec<u16>> {
    let mut found = None;
    for index in 0..64 {
        let mut d = DISPLAY_DEVICEW::default();
        d.cb = mem::size_of::<DISPLAY_DEVICEW>() as u32;
        if unsafe { EnumDisplayDevicesW(name.as_ptr(), index, &mut d, 0) } == 0 { break; }
        if d.StateFlags & DISPLAY_DEVICE_ACTIVE == 0 || d.StateFlags & DISPLAY_DEVICE_MIRRORING_DRIVER != 0 { continue; }
        let id = terminated(&d.DeviceID);
        if id.is_empty() || found.is_some() { return None; }
        found = Some(id.to_vec());
    }
    found
}
fn current(name: &[u16;32]) -> Option<DEVMODEW> {
    let mut m = DEVMODEW::default();
    m.dmSize = mem::size_of::<DEVMODEW>() as u16;
    let needed = DM_BITSPERPEL | DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY | DM_DISPLAYORIENTATION;
    if unsafe { EnumDisplaySettingsW(name.as_ptr(), ENUM_CURRENT_SETTINGS, &mut m) } == 0 ||
        m.dmFields & needed != needed || m.dmDriverExtra != 0 { return None; }
    Some(m)
}
fn focused(hwnd: HWND) -> bool {
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_null() { return false; }
    let current_thread = unsafe { GetWindowThreadProcessId(hwnd, ptr::null_mut()) };
    current_thread != 0 && unsafe { GetWindowThreadProcessId(fg, ptr::null_mut()) } == current_thread
}
fn geometry(mode: &DEVMODEW) -> [u32; 5] {
    [mode.dmPelsWidth, mode.dmPelsHeight, mode.dmBitsPerPel, unsafe {
        mode.Anonymous1.Anonymous2.dmDisplayOrientation
    }, unsafe { mode.Anonymous2.dmDisplayFlags }]
}
fn same_geometry(a: &DEVMODEW, b: &DEVMODEW) -> bool {
    let a=geometry(a); let b=geometry(b);
    unsafe { redux_display_geometry(a.as_ptr(), a.len(), b.as_ptr(), b.len()) != 0 }
}
fn fps() -> Option<(u32,u32)> {
    crate::with_player(|p| {
        let m = p.metadata.as_ref()?;
        if m.width == 0 || m.height == 0 { return None; }
        m.frame_rate.filter(|&(n,d)| n > 0 && d > 0)
    })
}
fn select_mode(original: &DEVMODEW, rate: (u32,u32), candidates: impl IntoIterator<Item=DEVMODEW>) -> Option<DEVMODEW> {
    let mut best: Option<(i64, DEVMODEW)> = None;
    for m in candidates {
        let needed = DM_BITSPERPEL | DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY | DM_DISPLAYORIENTATION;
        if unsafe { redux_display_mode_eligible(m.dmFields,needed,same_geometry(original,&m).into()) } == 0 { continue; }
        let score = unsafe { redux_display_score(rate.0,rate.1,m.dmDisplayFrequency) };
        let (best_score,best_hz)=best.as_ref().map_or((-1,0),|(s,old)|(*s,old.dmDisplayFrequency));
        if unsafe { redux_display_prefer(score,m.dmDisplayFrequency,best_score,best_hz,original.dmDisplayFrequency) } != 0 {
            best=Some((score,m));
        }
    }
    let (_, candidate) = best?;
    if unsafe { redux_display_should_switch(original.dmDisplayFrequency,candidate.dmDisplayFrequency) } == 0 { return None; }
    let mut result = *original;
    result.dmDisplayFrequency = candidate.dmDisplayFrequency;
    Some(result)
}
fn choose(name: &[u16;32], original: &DEVMODEW, rate: (u32,u32)) -> Option<DEVMODEW> {
    let candidates=(0..4096u32).map_while(|index| {
        let mut m=DEVMODEW::default();
        m.dmSize=mem::size_of::<DEVMODEW>() as u16;
        (unsafe { EnumDisplaySettingsW(name.as_ptr(),index,&mut m) } != 0).then_some(m)
    });
    select_mode(original,rate,candidates)
}
fn change(name: &[u16;32], mode: &DEVMODEW, test: bool) -> bool {
    if disabled() { return false; }
    let flags = if test { CDS_TEST } else { CDS_FULLSCREEN };
    unsafe { ChangeDisplaySettingsExW(name.as_ptr(), mode, ptr::null_mut(), flags, ptr::null()) == DISP_CHANGE_SUCCESSFUL }
}
fn restore(saved: &Saved) -> bool {
    if disabled() { return false; }
    // Never restore a device name which now refers to another physical display.
    let same = identity(saved.name).as_ref() == Some(&saved.id);
    if unsafe { redux_display_can_restore(0, same.into()) } == 0 { return false; }
    change(&saved.name, &saved.mode, false)
}
/// Called immediately before GPUI enters fullscreen; false cancels any previous request.
pub(super) fn prepare(requested: bool) { STATE.with(|s| s.borrow_mut().pending = requested); }
/// Called from the existing GPUI window sync, before geometry's early exits.
pub(super) fn sync(hwnd: HWND, fullscreen: bool) {
    let Some(_guard) = enter() else { return; };
    let mut state = STATE.with(|s| mem::take(&mut *s.borrow_mut()));
    let usable = unsafe { IsWindow(hwnd) != 0 && IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 };
    let enabled = crate::settings::output_value("fullscreen_refresh_match",0) != 0;
    let eligible = usable && fullscreen && focused(hwnd) && !disabled() && enabled;
    let screen = if eligible { monitor(hwnd) } else { None };
    let same_display = state.saved.as_ref().is_none_or(|s| screen.as_ref().is_some_and(|(name,id)| name == &s.name && id == &s.id));
    let entering = fullscreen && !state.fullscreen;
    let requested = if entering { mem::take(&mut state.pending) } else { false };
    let actions = unsafe { redux_display_actions(eligible as i32, fullscreen as i32, state.fullscreen as i32, requested as i32,
        enabled as i32, state.saved.is_some() as i32, same_display as i32) };
    if actions & 1 != 0 && let Some(saved) = state.saved.as_ref() {
        let restored=restore(saved);
        if unsafe { redux_display_keep_saved(1, restored.into()) } == 0 { state.saved = None; }
    }
    if entering {
        if actions & 2 != 0 {
            if let (Some((name,id)), Some(rate)) = (screen, fps()) {
                if let Some(original) = current(&name) {
                    if let Some(mode) = choose(&name, &original, rate) {
                        if change(&name, &mode, true) {
                            // Keep the original even if the actual change reports an error.
                            let saved = Saved { name, id, mode: original };
                            let _ = change(&name, &mode, false);
                            state.saved = Some(saved);
                        }
                    }
                }
            }
        }
    }
    state.fullscreen = fullscreen;
    STATE.with(|s| *s.borrow_mut() = state);
}
/// Call from the window-owning thread before the Blood runtime is torn down.
pub(crate) fn shutdown() {
    let Some(_guard) = enter() else { return; };
    let mut state = STATE.with(|s| mem::take(&mut *s.borrow_mut()));
    if let Some(saved) = state.saved.as_ref() {
        let restored=restore(saved);
        if unsafe { redux_display_keep_saved(1, restored.into()) } == 0 { state.saved = None; }
    }
    STATE.with(|s| *s.borrow_mut() = state);
}




#[cfg(test)]
#[path = "display_tests.rs"]
mod tests;
