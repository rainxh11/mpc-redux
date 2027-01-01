//! Win32 registration for individually selected shortcuts.
//! Registration is opt-in and requires a player HWND from the host.
use std::{cell::RefCell, ffi::c_void};
#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterHotKey(hwnd: *mut c_void, id: i32, modifiers: u32, vk: u32) -> i32;
    fn UnregisterHotKey(hwnd: *mut c_void, id: i32) -> i32;
}
unsafe extern "C" {
    fn redux_settings_global_modifiers(packed: i32) -> i32;
}
#[derive(Default)]
struct Registered {
    hwnd: isize,
    bindings: Vec<(i32, i32)>,
}
thread_local! {static REGISTERED:RefCell<Registered>=RefCell::new(Registered::default());}
fn clear(hwnd: isize, bindings: &[(i32, i32)]) {
    if hwnd != 0 {
        for (id, _) in bindings {
            unsafe {
                UnregisterHotKey(hwnd as *mut c_void, *id);
            }
        }
    }
}
/// Detach before destroying the player HWND, on the same thread as attach.
pub fn detach() {
    let (h, b) = REGISTERED.with(|r| {
        let mut r = r.borrow_mut();
        (std::mem::take(&mut r.hwnd), std::mem::take(&mut r.bindings))
    });
    clear(h, &b)
}
/// Reconcile registered shortcuts with the explicitly enabled selection.
pub fn refresh() -> Result<(), String> {
    let (hwnd, old) = REGISTERED.with(|r| {
        let mut r = r.borrow_mut();
        (r.hwnd, std::mem::take(&mut r.bindings))
    });
    if hwnd == 0 {
        return Ok(());
    }
    clear(hwnd, &old);
    if super::get("bGlobalShortcuts", 0) == 0 {
        return Ok(());
    }
    let requested = super::global_shortcut_keys();
    let mut registered = Vec::new();
    for (index, (command, packed)) in requested.into_iter().enumerate() {
        let mods = unsafe { redux_settings_global_modifiers(packed) };
        if mods < 0 {
            clear(hwnd, &registered);
            return Err(format!("Command {command} has no valid global shortcut"));
        }
        let id = 0x4000 + index as i32;
        if unsafe {
            RegisterHotKey(
                hwnd as *mut c_void,
                id,
                mods as u32,
                (packed & 65535) as u32,
            )
        } == 0
        {
            let reason = std::io::Error::last_os_error();
            clear(hwnd, &registered);
            return Err(format!(
                "Could not register global shortcut for command {command}: {reason}"
            ));
        }
        registered.push((id, command));
    }
    REGISTERED.with(|r| r.borrow_mut().bindings = registered);
    Ok(())
}
/// Attach to the player HWND after the user enables global shortcuts.
pub fn attach(hwnd: isize) -> Result<(), String> {
    if hwnd == 0 {
        return Err("A player window is required".into());
    }
    detach();
    REGISTERED.with(|r| r.borrow_mut().hwnd = hwnd);
    refresh()
}
/// Resolve WM_HOTKEY wParam for the attached HWND without dispatching it.
pub fn command(id: usize) -> i32 {
    REGISTERED.with(|r| {
        r.borrow()
            .bindings
            .iter()
            .find(|(key, _)| *key as usize == id)
            .map_or(0, |(_, command)| *command)
    })
}
