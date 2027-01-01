//! Input attached to the existing GPUI HWND; callbacks never borrow Player.
#[path = "input_policy.rs"]
mod policy;
#[path = "input_preview.rs"]
mod preview;
#[path = "input_raw.rs"]
mod raw;
#[path = "input_remote.rs"]
mod remote;
#[cfg(test)]
#[path = "input_dispatch_tests.rs"]
mod dispatch_tests;
pub use policy::{Config as MouseConfig, config as mouse_config, set_config as set_mouse_config};
pub use preview::{
    ThumbnailCallback, set_callback as set_thumbnail_callback, set_frame as set_thumbnail_frame,
};
pub use raw::mce_choice;
pub(crate) use remote::Session as WinLircSession;
pub use remote::{
    RemoteLine as WinLircLine, frame as winlirc_frame, parse_line as winlirc_parse_line,
    reconfigure as winlirc_reconfigure, resolve as winlirc_resolve,
};
use std::{cell::RefCell, collections::VecDeque, ffi::c_void, ptr};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::{ClientToScreen, ScreenToClient},
    UI::{
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{GetCapture, GetKeyState},
        Shell::{
            DefSubclassProc, DragAcceptFiles, DragFinish, DragQueryFileW, RemoveWindowSubclass,
            SetWindowSubclass,
        },
        WindowsAndMessaging::*,
    },
};

unsafe extern "C" {

    fn redux_input_taskbar(button: i32, mask: i32) -> i32;
    fn redux_input_scaled_anchor(anchor: i32, before: i32, after: i32) -> i32;
    fn redux_input_wheel_transition(state: *mut i32, len: usize, flags: i32, delta: i32) -> i32;
    fn redux_input_wheel_action(horizontal: i32, steps: i32) -> i32;
    fn redux_input_resize_hit(width: i32, height: i32, x: i32, y: i32, dpi: i32) -> i32;
    fn redux_input_appcommands(
        ids: *const i32,
        ids_len: usize,
        media: *const i32,
        media_len: usize,
        raw: i32,
        editing: i32,
        out: *mut i32,
        out_len: usize,
    ) -> i32;
    fn redux_input_key_step(
        key: i32,
        mods: i32,
        editing: i32,
        held: i32,
        repeat: i32,
        menu: i32,
        playlist: i32,
        explorer: i32,
        multiple: i32,
        system: i32,
        command: i32,
        out: *mut i32,
        out_len: usize,
    ) -> i32;
    fn redux_input_mouse_gate(action: i32, flags: i32, recent: i32) -> i32;
    fn redux_input_xbutton_record(button: i32, action: i32, command: i32) -> i32;
    fn redux_input_wheel_extra(command: i32, steps: i32) -> i32;
    fn redux_input_character_route(consumed: i32, menu: i32, editing: i32, command: i32) -> i32;
    fn redux_input_paste(editing: i32, playlist: i32, explorer: i32) -> i32;
    fn redux_input_modifiers(control: i32, shift: i32, alt: i32, system: i32, context: i32) -> i32;
    fn redux_input_raw_reentrant(active: *const i64, len: usize, handle: i64) -> i32;
    fn redux_input_xbutton_pair(raw: i32, button: i32) -> i32;
    fn redux_input_key_slot(scan: i32, vk: i32) -> i32;
    fn redux_input_xbutton_filter(
        commands: *const i32,
        len: usize,
        handled: i32,
        out: *mut i32,
        out_len: usize,
    ) -> i32;
    fn redux_input_press_transition(kind: i32, consumed: i32, menu: i32, change: i32,
        mark: i32, has_scan: i32, out: *mut i32, len: usize) -> i32;
    fn redux_input_remote_admission(enabled: i32, count: u64) -> i32;
    fn redux_input_queue_select(local: i32, player: i32, remote: i32) -> i32;
    fn redux_input_mode_cancel(previous: i32, next: i32) -> i32;
    fn redux_input_focus_effects(reason: i32) -> i32;
}
#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(
        key: *mut c_void,
        subkey: *const u16,
        value: *const u16,
        flags: u32,
        kind: *mut u32,
        data: *mut c_void,
        size: *mut u32,
    ) -> i32;
}

struct XButtonDispatch {
    button: i32,
    handled: i32,
    deferred: Vec<i32>,
}
struct Input {
    hwnd: HWND,
    pending: VecDeque<i32>,
    remote_pending: VecDeque<i32>,
    drops: VecDeque<Vec<Vec<u16>>>,
    editing: bool,
    menu: bool,
    playlist: bool,
    explorer: bool,
    multiple: bool,
    consumed: [bool; 768],
    menu_press: [bool; 512],
    epoch: u32,
    buttons: u32,
    taskbar_message: u32,
    mouse_message: u32,
    mouse_w: usize,
    xbutton: Option<XButtonDispatch>,
    raw_active: Vec<i64>,
    wheel_remainder: [i32; 3],
    wheel_chord: [i32; 3],
    move_button: usize,
    anchor: (i32, i32),
}
impl Default for Input {
    fn default() -> Self {
        Self {
            hwnd: ptr::null_mut(),
            pending: VecDeque::new(),
            remote_pending: VecDeque::new(),
            drops: VecDeque::new(),
            editing: false,
            menu: false,
            playlist: false,
            explorer: false,
            multiple: false,
            consumed: [false; 768],
            menu_press: [false; 512],
            epoch: 0,
            buttons: 0,
            taskbar_message: 0,
            mouse_message: 0,
            mouse_w: 0,
            xbutton: None,
            raw_active: Vec::new(),
            wheel_remainder: [0; 3],
            wheel_chord: [-1; 3],
            move_button: 0,
            anchor: (0, 0),
        }
    }
}
thread_local! { static INPUT: RefCell<Input> = RefCell::new(Input::default()); }
const SUBCLASS: usize = 0x52454455;
fn scan(l: LPARAM) -> usize {
    ((l as usize >> 16) & 511) as usize
}
fn key_slot(l: LPARAM, vk: WPARAM) -> Option<usize> {
    let slot = unsafe { redux_input_key_slot(scan(l) as i32, i32::try_from(vk).unwrap_or(-1)) };
    (slot >= 0).then_some(slot as usize)
}
fn release_key(l: LPARAM, vk: WPARAM) -> bool {
    press_transition(1, key_slot(l, vk), scan(l), 0, 0)
}
fn press_transition(kind: i32, slot: Option<usize>, index: usize, change: i32, mark: i32) -> bool {
    INPUT.with_borrow_mut(|s| {
        let mut out = [0; 3];
        let valid = unsafe { redux_input_press_transition(kind,
            slot.is_some_and(|i| s.consumed[i]) as i32, s.menu_press[index] as i32,
            change, mark, (index != 0) as i32, out.as_mut_ptr(), out.len()) };
        if valid == 0 { return false; }
        if let Some(i) = slot {
            s.consumed[i] = out[0] != 0;
        }
        s.menu_press[index] = out[1] != 0;
        out[2] != 0
    })
}
fn push(command: i32) {
    if command != 0 {
        INPUT.with_borrow_mut(|s| s.pending.push_back(command));
    }
}
fn reset_focus(s: &mut Input) {
    s.consumed.fill(false);
    s.menu_press.fill(false);
    s.wheel_remainder = [0; 3];
    s.wheel_chord = [-1; 3];
}
// Separate accumulators preserve window wheel axes and volume-control input.
fn wheel_steps(slot: usize, delta: i32, chord: i32) -> i32 {
    INPUT.with_borrow_mut(|s| {
        let mut state = [s.wheel_remainder[slot], s.wheel_chord[slot], 0];
        if unsafe { redux_input_wheel_transition(state.as_mut_ptr(), state.len(), chord, delta) }
            == 0
        {
            return 0;
        }
        s.wheel_remainder[slot] = state[0];
        s.wheel_chord[slot] = state[1];
        state[2]
    })
}
fn queue_additional(command: i32, steps: i32) {
    let extra = unsafe { redux_input_wheel_extra(command, steps) };
    for _ in 0..extra {
        push(command);
    }
}
// The public settings ABI enumerates command IDs and app-command assignments
// in the same order. Copy them before routing; no settings borrow crosses FFI.
fn settings_media_bindings() -> (Vec<i32>, Vec<i32>) {
    let mut ids = Vec::new();
    let mut media = Vec::new();
    for index in 0..4096 {
        let (mut key, mut factory) = (0, 0);
        let id =
            unsafe { crate::settings::mpc_key(index, &mut key, &mut factory, ptr::null_mut(), 0) };
        if id == 0 {
            break;
        }
        let (mut value, mut original, mut repeat) = (0, 0, 0);
        if unsafe {
            crate::settings::mpc_remote(
                index,
                &mut value,
                &mut original,
                &mut repeat,
                ptr::null_mut(),
                0,
            )
        } == 0
        {
            break;
        }
        ids.push(id);
        media.push(value);
    }
    (ids, media)
}
fn route_appcommands(ids: &[i32], media: &[i32], raw: i32, editing: bool) -> Vec<i32> {
    let mut out = vec![0; ids.len()];
    let count = unsafe {
        redux_input_appcommands(
            ids.as_ptr(),
            ids.len(),
            media.as_ptr(),
            media.len(),
            raw,
            editing as i32,
            out.as_mut_ptr(),
            out.len(),
        )
    };
    if count < 0 {
        return Vec::new();
    }
    out.truncate(count as usize);
    out
}
// Only a reentrant delivery of the identical live HRAWINPUT is suppressed.
fn begin_raw(handle: i64) -> bool {
    INPUT.with_borrow_mut(|s| {
        if unsafe { redux_input_raw_reentrant(s.raw_active.as_ptr(), s.raw_active.len(), handle) }
            != 0
        {
            return false;
        }
        s.raw_active.push(handle);
        true
    })
}
fn end_raw(handle: i64) {
    INPUT.with_borrow_mut(|s| {
        if let Some(i) = s.raw_active.iter().rposition(|h| *h == handle) {
            s.raw_active.remove(i);
        }
    });
}
// The Windows XBUTTONUP -> WM_APPCOMMAND translation is synchronous.
// Defer the matching mouse app-command until GPUI has processed that same
// X-button message, then suppress only the identical action it executed.
fn defer_xbutton(raw: i32, commands: &[i32]) -> bool {
    INPUT.with_borrow_mut(|s| {
        let Some(x) = s.xbutton.as_mut() else {
            return false;
        };
        if unsafe { redux_input_xbutton_pair(raw, x.button) } == 0 {
            return false;
        }
        x.deferred.extend_from_slice(commands);
        true
    })
}
fn record_xbutton(action: i32, command: i32) {
    INPUT.with_borrow_mut(|s| {
        if let Some(x) = s.xbutton.as_mut() {
            let handled = unsafe { redux_input_xbutton_record(x.button, action, command) };
            if handled >= 0 {
                x.handled = handled;
            }
        }
    });
}
fn flush_xbutton(x: XButtonDispatch) {
    let mut out = vec![0; x.deferred.len()];
    let n = unsafe {
        redux_input_xbutton_filter(
            x.deferred.as_ptr(),
            x.deferred.len(),
            x.handled,
            out.as_mut_ptr(),
            out.len(),
        )
    };
    if n >= 0 {
        for command in out.into_iter().take(n as usize) {
            push(command);
        }
    }
}
fn key_step(
    key: i32,
    mods: i32,
    editing: bool,
    held: bool,
    repeat: bool,
    menu: bool,
    playlist: bool,
    explorer: bool,
    multiple: bool,
    system: bool,
    command: i32,
) -> (bool, [i32; 3]) {
    let mut out = [0; 3];
    let consume = unsafe {
        redux_input_key_step(
            key,
            mods,
            editing as i32,
            held as i32,
            repeat as i32,
            menu as i32,
            playlist as i32,
            explorer as i32,
            multiple as i32,
            system as i32,
            command,
            out.as_mut_ptr(),
            out.len(),
        )
    };
    (consume != 0, out)
}
fn mods(sys: bool, l: LPARAM) -> i32 {
    unsafe {
        redux_input_modifiers(
            (GetKeyState(0x11) < 0) as i32,
            (GetKeyState(0x10) < 0) as i32,
            (GetKeyState(0x12) < 0) as i32,
            sys as i32,
            ((l & (1 << 29)) != 0) as i32,
        )
    }
}
/// Installs a subclass on the existing player window, on its owning thread.
pub fn attach(hwnd: HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }
    let ok = unsafe { SetWindowSubclass(hwnd, Some(input_proc), SUBCLASS, 0) != 0 };
    if ok {
        let message =
            unsafe { RegisterWindowMessageW(crate::wide("TaskbarButtonCreated").as_ptr()) };
        INPUT.with_borrow_mut(|s| {
            *s = Input::default();
            s.hwnd = hwnd;
            s.taskbar_message = message;
        });
        unsafe {
            DragAcceptFiles(hwnd, 1);
        }
        if let Err(error) = raw::attach(hwnd) {
            crate::set_error(&error);
        }
        if let Err(error) = crate::settings::attach_global_hotkeys(hwnd as isize) {
            crate::set_error(&error);
        }
    }
    ok
}

unsafe fn drop_files(handle: *mut c_void) {
    let count = unsafe { DragQueryFileW(handle, u32::MAX, ptr::null_mut(), 0) };
    let mut paths = Vec::new();
    for i in 0..count {
        let n = unsafe { DragQueryFileW(handle, i, ptr::null_mut(), 0) };
        if n == 0 {
            continue;
        }
        let mut path = vec![0u16; n as usize + 1];
        if unsafe { DragQueryFileW(handle, i, path.as_mut_ptr(), n + 1) } == n {
            path.truncate(n as usize);
            paths.push(path);
        }
    }
    unsafe {
        DragFinish(handle);
    }
    if !paths.is_empty() {
        INPUT.with_borrow_mut(|s| {
            s.drops.push_back(paths);
            s.pending.push_back(0x10002);
        });
    }
}

unsafe extern "system" fn input_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_DESTROY || msg == WM_NCDESTROY {
        raw::detach(hwnd);
    }
    if msg == WM_DESTROY || msg == WM_NCDESTROY {
        crate::settings::detach_global_hotkeys();
    }
    if msg == WM_NCDESTROY {
        stop_remote();
        policy::request_cancel();
        preview::set_frame(None);
        INPUT.with_borrow_mut(|s| {
            s.hwnd = ptr::null_mut();
            s.remote_pending.clear();
            s.buttons = 0;
            s.move_button = 0;
            s.consumed.fill(false);
            s.menu_press.fill(false);
        });
        unsafe {
            RemoveWindowSubclass(hwnd, Some(input_proc), id);
        }
        return unsafe { DefSubclassProc(hwnd, msg, w, l) };
    }
    if msg == WM_SETTINGCHANGE
        || msg == WM_DPICHANGED
        || INPUT.with_borrow(|s| s.taskbar_message != 0 && msg == s.taskbar_message)
    {
        INPUT.with_borrow_mut(|s| {
            s.epoch = s.epoch.wrapping_add(1);
            s.buttons = 0;
        });
    }
    if msg == WM_DWMSENDICONICTHUMBNAIL || msg == WM_DWMSENDICONICLIVEPREVIEWBITMAP {
        let live = msg == WM_DWMSENDICONICLIVEPREVIEWBITMAP;
        let (width, height) = if live {
            let mut r = RECT::default();
            unsafe { GetClientRect(hwnd, &mut r) };
            (
                (r.right - r.left).max(0) as u32,
                (r.bottom - r.top).max(0) as u32,
            )
        } else {
            (
                ((l as usize >> 16) & 0xffff) as u32,
                (l as usize & 0xffff) as u32,
            )
        };
        if preview::submit(hwnd, live, width, height) {
            return 0;
        }
    }
    if msg == WM_DROPFILES {
        unsafe {
            drop_files(w as *mut c_void);
        }
        return 0;
    }
    if msg == WM_INPUT {
        let handle = l as i64;
        let owned = begin_raw(handle);
        if owned && !INPUT.with_borrow(|s| s.editing) {
            for command in unsafe { raw::handle(l as *mut c_void) } {
                push(command);
            }
        }
        // DefSubclassProc retains the host chain and foreground input cleanup.
        let result = unsafe { DefSubclassProc(hwnd, msg, w, l) };
        if owned {
            end_raw(handle);
        }
        return result;
    }
    if msg == WM_COMMAND && ((w >> 16) & 0xffff) == 0x1800 && l == 0 {
        let command = INPUT
            .with_borrow(|s| unsafe { redux_input_taskbar((w & 0xffff) as i32, s.buttons as i32) });
        if command == 830 && unsafe { IsIconic(hwnd) } != 0 {
            unsafe {
                ShowWindow(hwnd, SW_RESTORE);
            }
        }
        push(command);
        return 0;
    }
    if msg == WM_HOTKEY {
        let command = crate::settings::global_hotkey_command(w);
        if command != 0 {
            push(command);
            return 0;
        }
    }
    if msg == WM_APPCOMMAND {
        let editing = INPUT.with_borrow(|s| s.editing);
        if !editing {
            let (ids, media) = settings_media_bindings();
            let raw = ((l as usize >> 16) & 0xffff) as i32;
            let commands = route_appcommands(&ids, &media, raw, false);
            if !commands.is_empty() {
                if !defer_xbutton(raw, &commands) {
                    for command in commands {
                        push(command);
                    }
                }
                return 1;
            }
        }
    }
    if msg == WM_PASTE {
        let (editing, playlist, explorer) =
            INPUT.with_borrow(|s| (s.editing, s.playlist, s.explorer));
        let command =
            unsafe { redux_input_paste(editing as i32, playlist as i32, explorer as i32) };
        if command >= 0 {
            push(command);
            return 0;
        }
    }
    let focus_reason = if msg == WM_KILLFOCUS { 1 } else if msg == WM_CAPTURECHANGED { 2 }
        else if msg == WM_CANCELMODE { 3 } else if msg == WM_LBUTTONUP || msg == WM_RBUTTONUP { 4 } else { 0 };
    let focus_effects = unsafe { redux_input_focus_effects(focus_reason) };
    if focus_effects & 1 != 0 {
        policy::request_cancel();
    }
    if focus_effects & 2 != 0 {
        INPUT.with_borrow_mut(|s| {
            s.move_button = 0;
            if focus_effects & 4 != 0 {
                reset_focus(s);
            }
        });
    }
    if msg == WM_MOUSEMOVE {
        let (button, anchor) = INPUT.with_borrow(|s| (s.move_button, s.anchor));
        if button != 0 && w & button != 0 {
            let mut point = POINT {
                x: (l as u16 as i16) as i32,
                y: ((l as usize >> 16) as u16 as i16) as i32,
            };
            let mut anchor = anchor;
            if unsafe { IsZoomed(hwnd) } != 0 {
                let mut before = RECT::default();
                let mut after = RECT::default();
                if unsafe { GetClientRect(hwnd, &mut before) } != 0
                    && unsafe { ClientToScreen(hwnd, &mut point) } != 0
                {
                    unsafe {
                        ShowWindow(hwnd, SW_RESTORE);
                    }
                    if unsafe { ScreenToClient(hwnd, &mut point) } != 0
                        && unsafe { GetClientRect(hwnd, &mut after) } != 0
                    {
                        anchor.0 = unsafe {
                            redux_input_scaled_anchor(
                                anchor.0,
                                before.right - before.left,
                                after.right - after.left,
                            )
                        };
                        anchor.1 = unsafe {
                            redux_input_scaled_anchor(
                                anchor.1,
                                before.bottom - before.top,
                                after.bottom - after.top,
                            )
                        };
                        INPUT.with_borrow_mut(|s| s.anchor = anchor);
                    } else {
                        return 0;
                    }
                } else {
                    return 0;
                }
            }
            let x = point.x;
            let y = point.y;
            let mut rect = RECT::default();
            if unsafe { GetWindowRect(hwnd, &mut rect) } != 0 {
                unsafe {
                    SetWindowPos(
                        hwnd,
                        ptr::null_mut(),
                        rect.left + x - anchor.0,
                        rect.top + y - anchor.1,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                    );
                }
            }
            return 0;
        } else if button != 0 {
            INPUT.with_borrow_mut(|s| s.move_button = 0);
        }
    }
    if (msg == WM_NCLBUTTONDOWN || msg == WM_NCLBUTTONDBLCLK)
        && w >= HTLEFT as usize
        && w <= HTBOTTOMRIGHT as usize
    {
        return unsafe { DefWindowProcW(hwnd, msg, w, l) };
    }
    if msg == WM_NCHITTEST
        && unsafe { IsZoomed(hwnd) } == 0
        && unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32 & WS_THICKFRAME != 0
    {
        let mut p = POINT {
            x: (l as u16 as i16) as i32,
            y: ((l as usize >> 16) as u16 as i16) as i32,
        };
        let mut r = RECT::default();
        if unsafe { ScreenToClient(hwnd, &mut p) } != 0
            && unsafe { GetClientRect(hwnd, &mut r) } != 0
            && p.x >= 0
            && p.y >= 0
            && p.x < r.right
            && p.y < r.bottom
        {
            let dpi = unsafe { GetDpiForWindow(hwnd) };
            let hit = unsafe {
                redux_input_resize_hit(
                    r.right - r.left,
                    r.bottom - r.top,
                    p.x,
                    p.y,
                    if dpi == 0 { 96 } else { dpi as i32 },
                )
            };
            if hit != 0 {
                return hit as isize;
            }
        }
    }
    if msg == WM_MOUSEWHEEL || msg == WM_MOUSEHWHEEL || msg == WM_MBUTTONUP || msg == WM_XBUTTONUP {
        let previous = INPUT.with_borrow_mut(|s| {
            let p = (s.mouse_message, s.mouse_w, s.xbutton.take());
            s.mouse_message = msg;
            s.mouse_w = w;
            if msg == WM_XBUTTONUP {
                s.xbutton = Some(XButtonDispatch {
                    button: ((w >> 16) & 0xffff) as i32,
                    handled: 0,
                    deferred: Vec::new(),
                });
            }
            p
        });
        let result = unsafe { DefSubclassProc(hwnd, msg, w, l) };
        let completed = INPUT.with_borrow_mut(|s| {
            let current = s.xbutton.take();
            s.mouse_message = previous.0;
            s.mouse_w = previous.1;
            s.xbutton = previous.2;
            current
        });
        if let Some(x) = completed {
            flush_xbutton(x);
        }
        return result;
    }
    let index = scan(l);
    if (msg == WM_KEYUP || msg == WM_SYSKEYUP) && release_key(l, w) {
        return 0;
    }
    if msg == WM_CHAR || msg == WM_SYSCHAR {
        let (consumed, menu, editing) =
            INPUT.with_borrow(|s| (s.consumed[index], s.menu_press[index], s.editing));
        let command = if !consumed && !menu && !editing {
            crate::settings::mpc_character_command(w as i32, mods(false, 0) & 16)
        } else {
            0
        };
        let route = unsafe {
            redux_input_character_route(consumed as i32, menu as i32, editing as i32, command)
        };
        if route == 2 {
            press_transition(2, Some(index), index, route, 0);
            return 0;
        }
        if route == 1 {
            press_transition(2, Some(index), index, route, 0);
            push(command);
            return 0;
        }
    }
    if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
        let (held, editing, menu, playlist, explorer, multiple) = INPUT.with_borrow(|s| {
            (
                key_slot(l, w).is_some_and(|i| s.consumed[i]),
                s.editing,
                s.menu,
                s.playlist,
                s.explorer,
                s.multiple,
            )
        });
        let repeat = (l & (1 << 30)) != 0;
        let system = msg == WM_SYSKEYDOWN;
        let m = if editing { 0 } else { mods(system, l) };
        let command = if editing {
            0
        } else {
            crate::settings::resolve_key(w as i32, m)
        };
        let (consume, out) = key_step(
            w as i32, m, editing, held, repeat, menu, playlist, explorer, multiple, system, command,
        );
        press_transition(0, key_slot(l, w), index, out[0], out[1]);
        if out[2] > 0 {
            push(out[2]);
        }
        if consume {
            return 0;
        }
    }
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}


/// Poll the single settings-owned client. Call outside any Player borrow.
pub fn poll_remote() -> i32 {
    if remote::stopped() {
        return 0;
    }
    let enabled = crate::settings::get("bWinLirc", 0) != 0;
    if !enabled {
        remote::tick(false);
        return 0;
    }
    let command = crate::settings::poll_winlirc();
    remote::tick(true);
    if command > 0 { command } else { 0 }
}
/// Stop the client and pending connection; only an explicit settings
/// reconfiguration resumes it. Call outside any Player borrow.
pub fn stop_remote() {
    remote::suspend();
    crate::settings::close_winlirc();
    INPUT.with_borrow_mut(|s| s.remote_pending.clear());
}
/// The settings-owned reconnect path re-arms a previously stopped service.
pub(crate) fn resume_remote() {
    remote::resume();
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_next_command() -> i32 {
    crate::opening::process_forwarded();
    crate::devices::navigation_poll();
    policy::poll();
    let enabled = crate::settings::get("bWinLirc", 0) != 0 && !remote::stopped();
    let admission = INPUT.with_borrow(|s| unsafe {
        redux_input_remote_admission(enabled as i32, s.remote_pending.len() as u64)
    });
    if admission >= 0 {
        if admission == 1 {
            let command = poll_remote();
            if command > 0 {
                INPUT.with_borrow_mut(|s| s.remote_pending.push_back(command));
            }
        }
    } else {
        INPUT.with_borrow_mut(|s| s.remote_pending.clear());
        if !remote::stopped() {
            remote::tick(false);
        }
    }
    let (local, remote) = INPUT.with_borrow(|s| (!s.pending.is_empty(), !s.remote_pending.is_empty()));
    let player = if local { false } else { crate::with_player(|p| !p.queued.is_empty()) };
    match unsafe { redux_input_queue_select(local as i32, player as i32, remote as i32) } {
        1 => INPUT.with_borrow_mut(|s| s.pending.pop_front()).unwrap_or(0),
        2 => crate::with_player(|p| p.queued.pop_front()).unwrap_or(0),
        3 => INPUT.with_borrow_mut(|s| s.remote_pending.pop_front()).unwrap_or(0),
        _ => 0,
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_editing(active: i32, playlist: i32, explorer: i32, multiple: i32) {
    if INPUT.with_borrow(|s| unsafe { redux_input_mode_cancel(s.editing as i32, active) }) != 0 {
        policy::request_cancel();
    }
    INPUT.with_borrow_mut(|s| {
        s.editing = active != 0;
        s.playlist = playlist != 0;
        s.explorer = explorer != 0;
        s.multiple = multiple != 0;
    });
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_menu_keys(active: i32) {
    if INPUT.with_borrow(|s| unsafe { redux_input_mode_cancel(s.menu as i32, active) }) != 0 {
        policy::request_cancel();
    }
    INPUT.with_borrow_mut(|s| s.menu = active != 0);
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_take_drop(
    context: *mut c_void,
    visitor: Option<unsafe extern "C" fn(*mut c_void, *const u16, usize)>,
) {
    let batch = INPUT.with_borrow_mut(|s| s.drops.pop_front());
    if let (Some(batch), Some(visitor)) = (batch, visitor) {
        for path in batch {
            unsafe {
                visitor(context, path.as_ptr(), path.len());
            }
        }
    }
}
/// Preserve the original Windows wheel axis while GPUI dispatches the event.
pub fn volume_wheel_delta(fallback: i32) -> i32 {
    let (message, w) = INPUT.with_borrow(|s| (s.mouse_message, s.mouse_w));
    if message == WM_MOUSEHWHEEL {
        return 0;
    }
    if message != WM_MOUSEWHEEL {
        return fallback;
    }
    let delta = (w >> 16) as u16 as i16 as i32;
    let steps = wheel_steps(2, delta, (w & 0xffff) as i32);
    if steps != 0 {
        queue_additional(if steps > 0 { 907 } else { 908 }, steps);
    }
    steps
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_mouse(mut action: i32, mut flags: i32) -> i32 {
    if unsafe { redux_input_mouse_gate(action, flags, policy::config().recent as i32) } == 0 {
        return 0;
    }
    let (message, w) = INPUT.with_borrow(|s| (s.mouse_message, s.mouse_w));
    let mut steps = 1;
    if action != 0 && action != 4 && message != 0 {
        flags = (w & 0xffff) as i32;
        if message == WM_MOUSEWHEEL || message == WM_MOUSEHWHEEL {
            let horizontal = message == WM_MOUSEHWHEEL;
            steps = wheel_steps(
                if horizontal { 1 } else { 0 },
                (w >> 16) as u16 as i16 as i32,
                flags,
            );
            action = unsafe { redux_input_wheel_action(horizontal as i32, steps) };
            if action == 0 {
                return 0;
            }
        }
    }
    let command = policy::mouse(action, flags);
    if message == WM_XBUTTONUP {
        record_xbutton(action, command);
    }
    if command != 0 {
        queue_additional(command, steps);
    }
    command
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_hold(start: i32, flags: i32) -> i32 {
    policy::hold(start, flags)
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_begin_move(x: i32, y: i32, right: i32) {
    let hwnd = INPUT.with_borrow(|s| s.hwnd);
    if !hwnd.is_null() && unsafe { GetCapture() } == hwnd {
        INPUT.with_borrow_mut(|s| {
            s.anchor = (x, y);
            s.move_button = if right != 0 { 2 } else { 1 };
        });
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_hide_cursor(hwnd: HWND) {
    unsafe {
        let mut p = POINT::default();
        if GetCapture() != hwnd
            && GetCursorPos(&mut p) != 0
            && WindowFromPoint(p) == hwnd
            && GetForegroundWindow() == hwnd
        {
            SetCursor(ptr::null_mut());
        }
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_taskbar_epoch() -> u32 {
    INPUT.with_borrow(|s| s.epoch)
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_taskbar_buttons(enabled: u32) {
    INPUT.with_borrow_mut(|s| s.buttons = enabled & 31);
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_taskbar_light() -> i32 {
    let key = crate::wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let name = crate::wide("SystemUsesLightTheme");
    let mut data = 0u32;
    let mut size = 4u32;
    let status = unsafe {
        RegGetValueW(
            0x80000001u32 as i32 as isize as *mut c_void,
            key.as_ptr(),
            name.as_ptr(),
            0x10,
            ptr::null_mut(),
            (&mut data as *mut u32).cast(),
            &mut size,
        )
    };
    (status == 0 && data != 0) as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    unsafe extern "C" {
        fn redux_input_local_key(
            key: i32,
            mods: i32,
            menu: i32,
            playlist: i32,
            explorer: i32,
            multiple: i32,
        ) -> i32;
        fn redux_input_mouse(action: i32, flags: i32) -> i32;
        fn redux_input_key_route(
            key: i32,
            mods: i32,
            editing: i32,
            held: i32,
            repeat: i32,
            menu: i32,
            playlist: i32,
            explorer: i32,
            multiple: i32,
            system: i32,
            command: i32,
        ) -> i32;
        fn redux_settings_resolve(
            ids: *const i32,
            ids_len: usize,
            keys: *const i32,
            keys_len: usize,
            key: i32,
            mods: i32,
            character: i32,
        ) -> i32;
        fn redux_settings_bind(
            ids: *const i32,
            ids_len: usize,
            keys: *mut i32,
            keys_len: usize,
            id: i32,
            packed: i32,
            clear: *const i32,
            clear_len: usize,
        ) -> i32;
    }
    #[test]
    fn raw_wheel_axis_and_delta_are_preserved() {
        INPUT.with_borrow_mut(|s| {
            *s = Input::default();
            s.mouse_message = WM_MOUSEWHEEL;
            s.mouse_w = (120usize) << 16;
        });
        assert_eq!(volume_wheel_delta(-1), 1);
        INPUT.with_borrow_mut(|s| {
            s.mouse_w = ((-120i16) as u16 as usize) << 16;
        });
        assert_eq!(volume_wheel_delta(1), -1);
        INPUT.with_borrow_mut(|s| s.mouse_message = WM_MOUSEHWHEEL);
        assert_eq!(volume_wheel_delta(1), 0);
        INPUT.with_borrow_mut(|s| s.mouse_message = 0);
        assert_eq!(volume_wheel_delta(-1), -1);
    }
    #[test]
    fn high_resolution_wheels_accumulate_and_keep_axes_separate() {
        INPUT.with_borrow_mut(|s| *s = Input::default());
        assert_eq!(wheel_steps(0, 40, 0), 0);
        assert_eq!(wheel_steps(1, 80, 0), 0);
        assert_eq!(wheel_steps(0, 80, 0), 1);
        assert_eq!(wheel_steps(1, -80, 0), 0);
        assert_eq!(wheel_steps(0, 60, 0), 0);
        assert_eq!(wheel_steps(0, 60, 8), 0); // changing chord drops its residual
        assert_eq!(wheel_steps(0, 60, 8), 1);
        assert_eq!(wheel_steps(0, -250, 8), -2);
        assert_eq!(wheel_steps(0, 10, 8), 0);
        assert_eq!(wheel_steps(0, 120, 8), 1);
    }
    #[test]
    fn multi_detent_mouse_returns_first_and_queues_remaining() {
        INPUT.with_borrow_mut(|s| {
            *s = Input::default();
            s.mouse_message = WM_MOUSEWHEEL;
            s.mouse_w = 240usize << 16;
        });
        assert_eq!(mpc_mouse(7, 0), 907);
        assert_eq!(INPUT.with_borrow_mut(|s| s.pending.pop_front()), Some(907));
        assert_eq!(INPUT.with_borrow_mut(|s| s.pending.pop_front()), None);
    }
    #[test]
    fn synthetic_mixed_wheel_and_key_events_keep_independent_state() {
        INPUT.with_borrow_mut(|s| *s = Input::default());
        let mut config = policy::Config::default();
        config.bindings[3] = [907, 111, 112, 113];
        config.bindings[5] = [201, 0, 0, 0];
        assert!(policy::set_config(config));
        let wheel = |message, delta: i16, flags: usize| {
            INPUT.with_borrow_mut(|s| {
                s.mouse_message = message;
                s.mouse_w = ((delta as u16 as usize) << 16) | flags;
            })
        };
        wheel(WM_MOUSEWHEEL, 60, 0);
        assert_eq!(mpc_mouse(7, 0), 0);
        wheel(WM_MOUSEHWHEEL, -120, 0);
        assert_eq!(mpc_mouse(9, 0), 201);
        assert_eq!(volume_wheel_delta(99), 0);
        let (consume, effects) = key_step(
            84, 16, false, false, false, false, false, false, false, true, 923,
        );
        assert!(consume);
        push(effects[2]);
        wheel(WM_MOUSEWHEEL, 60, 0);
        assert_eq!(mpc_mouse(7, 0), 907);
        wheel(WM_MOUSEWHEEL, 60, 8);
        assert_eq!(mpc_mouse(7, 0), 0);
        wheel(WM_MOUSEWHEEL, 60, 8);
        assert_eq!(mpc_mouse(7, 0), 111);
        wheel(WM_MOUSEWHEEL, 240, 0);
        assert_eq!(mpc_mouse(7, 0), 907);
        assert_eq!(
            INPUT.with_borrow_mut(|s| s.pending.drain(..).collect::<Vec<_>>()),
            vec![923, 907]
        );
        assert!(policy::set_config(policy::Config::default()));
    }
    #[test]
    fn synthetic_appcommands_resolve_every_binding_and_filter_oem() {
        let ids = [889, 890, 921, 922];
        let assigned = [14, 14, 46, 14];
        assert_eq!(
            route_appcommands(&ids, &assigned, 14, false),
            vec![889, 890, 922]
        );
        assert_eq!(
            route_appcommands(&ids, &assigned, 4096 + 14, false),
            Vec::<i32>::new()
        );
        assert_eq!(
            route_appcommands(&ids, &assigned, 4096 + 46, false),
            vec![921]
        );
        assert!(route_appcommands(&ids, &assigned, 14, true).is_empty());
        assert!(route_appcommands(&ids, &assigned[..3], 14, false).is_empty());
        INPUT.with_borrow_mut(|s| *s = Input::default());
        for command in route_appcommands(&ids, &assigned, 14, false) {
            push(command);
        }
        assert_eq!(
            INPUT.with_borrow_mut(|s| s.pending.drain(..).collect::<Vec<_>>()),
            vec![889, 890, 922]
        );
    }
    #[test]
    fn synthetic_key_and_text_routing_preserves_priority() {
        unsafe {
            assert_eq!(redux_input_key_route(13, 0, 0, 0, 1, 0, 1, 0, 1, 0, 831), 3);
            assert_eq!(redux_input_key_route(13, 0, 0, 0, 0, 1, 1, 0, 1, 0, 831), 1);
            assert_eq!(redux_input_key_route(65, 8, 0, 0, 0, 0, 1, 0, 1, 0, 900), 2);
            assert_eq!(redux_input_key_route(65, 8, 0, 0, 0, 0, 0, 0, 0, 0, 900), 4);
            assert_eq!(redux_input_character_route(1, 0, 0, 900), 2);
            assert_eq!(redux_input_character_route(0, 1, 0, 900), 0);
            assert_eq!(redux_input_paste(0, 1, 0), 0x10017);
            assert_eq!(redux_input_paste(1, 1, 0), -1);
        }
    }
    #[test]
    fn synthetic_hid_remapped_repeat_and_editor_use_real_blood_tables() {
        let ids = [889, 890];
        let mut keys = [32, 65];
        let resolve = |keys: &[i32], key: i32| unsafe {
            redux_settings_resolve(
                ids.as_ptr(),
                ids.len(),
                keys.as_ptr(),
                keys.len(),
                key,
                0,
                0,
            )
        };
        assert_eq!(resolve(&keys, 65), 890);
        let (consumed, out) = key_step(
            65,
            0,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            resolve(&keys, 65),
        );
        assert!(consumed);
        assert_eq!(out, [1, 0, 890]);
        let clear = [890];
        assert_eq!(
            unsafe {
                redux_settings_bind(
                    ids.as_ptr(),
                    ids.len(),
                    keys.as_mut_ptr(),
                    keys.len(),
                    889,
                    65,
                    clear.as_ptr(),
                    clear.len(),
                )
            },
            1
        );
        assert_eq!(resolve(&keys, 65), 889);
        let (consumed, out) = key_step(
            65,
            0,
            false,
            true,
            true,
            false,
            false,
            false,
            false,
            false,
            resolve(&keys, 65),
        );
        assert!(consumed);
        assert_eq!(out, [1, 0, 889]);
        let (consumed, out) = key_step(
            65, 0, true, true, true, false, false, false, false, false, 0,
        );
        assert!(consumed);
        assert_eq!(out, [-1, 0, 0]);
        let (consumed, out) = key_step(
            66, 0, true, false, false, false, false, false, false, false, -1,
        );
        assert!(!consumed);
        assert_eq!(out, [0, 0, 0]);
        assert_eq!(resolve(&keys, 229), 0);
    }
    #[test]
    fn synthetic_dvd_accelerators_follow_live_blood_resolution_and_route() {
        let mut ids = Vec::new();
        let mut keys = Vec::new();
        for row in include_str!("../data/settings-bindings.tsv").lines() {
            let mut fields = row.split('\t');
            let id: i32 = fields.next().unwrap().parse().unwrap();
            let key: i32 = fields.next().unwrap().parse().unwrap();
            ids.push(id);
            keys.push(key);
        }
        // Add a duplicate after the factory table to exercise conflict priority.
        ids.push(60000);
        keys.push(1048660);
        let resolve = |keys: &[i32], key: i32| unsafe {
            redux_settings_resolve(
                ids.as_ptr(),
                ids.len(),
                keys.as_ptr(),
                keys.len(),
                key,
                16,
                0,
            )
        };
        for (key, expected) in [
            (84, 923),
            (82, 924),
            (37, 929),
            (39, 930),
            (38, 931),
            (40, 932),
        ] {
            let command = resolve(&keys, key);
            assert_eq!(command, expected);
            for repeat in [false, true] {
                let (consumed, effects) = key_step(
                    key, 16, false, repeat, repeat, false, true, false, true, true, command,
                );
                assert!(consumed);
                assert_eq!(effects, [1, 0, expected]);
            }
        }
        // Explicitly clearing the earlier conflict promotes the next binding.
        let clear = [923];
        assert_eq!(
            unsafe {
                redux_settings_bind(
                    ids.as_ptr(),
                    ids.len(),
                    keys.as_mut_ptr(),
                    keys.len(),
                    60000,
                    1048660,
                    clear.as_ptr(),
                    clear.len(),
                )
            },
            1
        );
        assert_eq!(resolve(&keys, 84), 60000);
        let (consumed, effects) = key_step(
            84,
            16,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            true,
            resolve(&keys, 84),
        );
        assert!(consumed);
        assert_eq!(effects, [1, 0, 60000]);
        let (consumed, _) = key_step(
            82, 16, true, false, false, false, false, false, false, true, 0,
        );
        assert!(!consumed);
    }
    #[test]
    fn synthetic_hid_application_launch_and_mouse_guards() {
        let ids = [800, 801, 802];
        let media = [15, 16, 15];
        assert_eq!(route_appcommands(&ids, &media, 15, false), vec![800, 802]);
        assert!(route_appcommands(&ids, &media, 0x100f, false).is_empty());
        assert_eq!(route_appcommands(&ids, &media, 16, false), vec![801]);
        INPUT.with_borrow_mut(|s| *s = Input::default());
        queue_additional(907, -3);
        assert_eq!(
            INPUT.with_borrow_mut(|s| s.pending.drain(..).collect::<Vec<_>>()),
            vec![907, 907]
        );
        queue_additional(907, 275);
        assert!(INPUT.with_borrow(|s| s.pending.is_empty()));
        let mut config = policy::Config::default();
        config.recent = false;
        assert!(policy::set_config(config));
        assert_eq!(mpc_mouse(1, 0x10000), 0);
        config.recent = true;
        assert!(policy::set_config(config));
        assert_eq!(mpc_mouse(1, 0x10000), 889);
        assert!(policy::set_config(policy::Config::default()));
    }
    #[test]
    fn synthetic_xbutton_duplicate_is_filtered_after_gpui_dispatch() {
        INPUT.with_borrow_mut(|s| {
            *s = Input::default();
            s.xbutton = Some(XButtonDispatch {
                button: 1,
                handled: 0,
                deferred: Vec::new(),
            });
        });
        assert!(!defer_xbutton(0x8002, &[921]));
        assert!(!defer_xbutton(1, &[921]));
        assert!(defer_xbutton(0x8001, &[921, 900]));
        record_xbutton(5, 921);
        let completed = INPUT.with_borrow_mut(|s| s.xbutton.take()).unwrap();
        flush_xbutton(completed);
        assert_eq!(
            INPUT.with_borrow_mut(|s| s.pending.drain(..).collect::<Vec<_>>()),
            vec![900]
        );
        INPUT.with_borrow_mut(|s| {
            s.xbutton = Some(XButtonDispatch {
                button: 1,
                handled: 0,
                deferred: Vec::new(),
            })
        });
        assert!(defer_xbutton(0x8001, &[921]));
        let completed = INPUT.with_borrow_mut(|s| s.xbutton.take()).unwrap();
        flush_xbutton(completed);
        assert_eq!(INPUT.with_borrow_mut(|s| s.pending.pop_front()), Some(921));
    }
    #[test]
    fn synthetic_media_key_without_scan_owns_its_keyup() {
        INPUT.with_borrow_mut(|s| *s = Input::default());
        let vk = 0xb3usize;
        let slot = key_slot(0, vk).unwrap();
        assert_eq!(slot, 512 + vk);
        INPUT.with_borrow_mut(|s| s.consumed[slot] = true);
        assert!(release_key(0, vk));
        assert!(!release_key(0, vk));
        assert!(key_slot(0, usize::MAX).is_none());
    }
    #[test]
    fn synthetic_duplicate_raw_handles_are_filtered_only_while_active() {
        INPUT.with_borrow_mut(|s| *s = Input::default());
        assert!(begin_raw(101));
        assert!(!begin_raw(101));
        assert!(begin_raw(202));
        end_raw(202);
        assert!(!begin_raw(101));
        end_raw(101);
        assert!(begin_raw(101));
        end_raw(101);
        assert!(!begin_raw(0));
    }
    #[test]
    fn synthetic_multistep_mouse_chords_and_right_menu_use_configured_ids() {
        INPUT.with_borrow_mut(|s| *s = Input::default());
        let mut config = policy::Config::default();
        config.bindings[3] = [111, 222, 333, 444];
        assert!(policy::set_config(config));
        assert_eq!(mpc_mouse(4, 0), 949);
        INPUT.with_borrow_mut(|s| {
            s.mouse_message = WM_MOUSEWHEEL;
            s.mouse_w = (240usize << 16) | 10;
        });
        assert_eq!(mpc_mouse(7, 0), 222);
        assert_eq!(INPUT.with_borrow_mut(|s| s.pending.pop_front()), Some(222));
        assert_eq!(INPUT.with_borrow_mut(|s| s.pending.pop_front()), None);
        config.right = 1234;
        assert!(policy::set_config(config));
        assert_eq!(mpc_mouse(4, 0), 1234);
        assert!(policy::set_config(policy::Config::default()));
    }
    #[test]
    fn synthetic_invalid_shortcut_keeps_editor_and_char_events_unhandled() {
        unsafe {
            assert_eq!(redux_input_key_route(65, 0, 1, 0, 0, 0, 0, 0, 0, 0, -1), 0);
            assert_eq!(redux_input_key_route(65, 0, 0, 0, 0, 0, 0, 0, 0, 0, -1), 0);
            assert_eq!(redux_input_character_route(0, 0, 1, 999), 0);
            assert_eq!(redux_input_character_route(0, 0, 0, -1), 0);
        }
    }
    #[test]
    fn synthetic_remote_disabled_discards_queued_remote_commands() {
        INPUT.with_borrow_mut(|s| {
            *s = Input::default();
            s.remote_pending.push_back(889);
        });
        assert_eq!(mpc_next_command(), 0);
        assert!(INPUT.with_borrow(|s| s.remote_pending.is_empty()));
    }
    #[test]
    fn ordered_input_and_player_queues() {
        INPUT.with_borrow_mut(|s| *s = Input::default());
        push(11);
        push(12);
        crate::with_player(|p| p.queued.push_back(13));
        assert_eq!(mpc_next_command(), 11);
        assert_eq!(mpc_next_command(), 12);
        assert_eq!(mpc_next_command(), 13);
    }
    #[test]
    fn blood_policy_through_rust_abi() {
        unsafe {
            assert_eq!(redux_input_local_key(38, 0, 0, 1, 0, 1), 1);
            assert_eq!(redux_input_local_key(38, 0, 0, 1, 0, 0), 0);
            assert_eq!(redux_input_taskbar(10372, 2), 889);
            assert_eq!(redux_input_taskbar(10372, 0), 0);
            assert_eq!(redux_input_mouse(1, 65536), 0);
        }
    }
}
