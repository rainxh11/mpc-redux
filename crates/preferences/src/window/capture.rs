//! Capture only inside the Settings window while a binding is armed.
//! GPUI text translation can merge number-row and keypad keys or shift OEM
//! punctuation. Keep the Windows virtual key and modifiers used by ACCEL.
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

pub(super) struct Capture(HWND);
const SLOT: usize = 1;

impl Capture {
    pub(super) fn start(window: &gpui::Window) -> Option<Self> {
        let RawWindowHandle::Win32(w) = HasWindowHandle::window_handle(window).ok()?.as_raw()
        else {
            return None;
        };
        let hwnd = w.hwnd.get() as HWND;
        // SAFETY: Settings and its HWND run on this UI thread. The subclass
        // holds an integer, never a reference into the GPUI view.
        unsafe { (SetWindowSubclass(hwnd, Some(capture_key), SLOT, 0) != 0).then_some(Self(hwnd)) }
    }
    pub(super) fn key(&self) -> Option<i32> {
        let mut packed = 0;
        // SAFETY: the local out parameter remains valid for the synchronous call.
        unsafe {
            GetWindowSubclass(self.0, Some(capture_key), SLOT, &mut packed);
        }
        (packed != 0).then_some(packed as i32)
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        // SAFETY: removing an already destroyed subclass is a no-op.
        unsafe {
            RemoveWindowSubclass(self.0, Some(capture_key), SLOT);
        }
    }
}

unsafe extern "system" fn capture_key(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    packed: usize,
) -> LRESULT {
    // SAFETY: comctl32 invokes this procedure synchronously on the window thread.
    unsafe {
        match msg {
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let key = w as u16;
                if packed == 0
                    && l & (1 << 30) == 0
                    && !matches!(key, VK_CONTROL | VK_MENU | VK_SHIFT | VK_LWIN | VK_RWIN)
                {
                    let down = |vk: u16| GetKeyState(vk as i32) < 0;
                    let mods = usize::from(down(VK_SHIFT)) * 4
                        + usize::from(down(VK_CONTROL)) * 8
                        + usize::from(down(VK_MENU)) * 16;
                    SetWindowSubclass(hwnd, Some(capture_key), id, w | (mods << 16));
                }
                return 0;
            }
            WM_CHAR | WM_SYSCHAR => return 0,
            WM_NCDESTROY | WM_KILLFOCUS => {
                RemoveWindowSubclass(hwnd, Some(capture_key), id);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}
