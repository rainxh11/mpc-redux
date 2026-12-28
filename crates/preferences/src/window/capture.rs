//! Capture only inside the Settings window while a binding is armed.
//! GPUI text translation can merge number-row and keypad keys or shift OEM
//! punctuation. Keep the Windows virtual key and modifiers used by ACCEL.
#[cfg(not(test))]
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::{AtomicUsize, Ordering};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

#[derive(PartialEq)]
pub(super) struct Capture {
    hwnd: HWND,
    pub(super) slot: usize,
}

pub(super) enum State {
    Waiting,
    Key(i32),
    Lost,
}

impl Capture {
    #[cfg(not(test))]
    pub(super) fn start(window: &gpui::Window) -> Option<Self> {
        let RawWindowHandle::Win32(w) = HasWindowHandle::window_handle(window).ok()?.as_raw()
        else {
            return None;
        };
        Self::attach(w.hwnd.get() as HWND)
    }
    fn attach(hwnd: HWND) -> Option<Self> {
        // A previous capture may still be dropping or have a poll scheduled,
        // even for the same command on the same HWND.
        static NEXT_SLOT: AtomicUsize = AtomicUsize::new(1);
        let slot = NEXT_SLOT.fetch_add(1, Ordering::Relaxed);
        // SAFETY: Settings and its HWND run on this UI thread. The subclass
        // holds an integer, never a reference into the GPUI view.
        unsafe {
            (SetWindowSubclass(hwnd, Some(capture_key), slot, 0) != 0)
                .then_some(Self { hwnd, slot })
        }
    }
    pub(super) fn state(&self) -> State {
        let mut packed = 0;
        // SAFETY: the local out parameter remains valid for the synchronous call.
        if unsafe { GetWindowSubclass(self.hwnd, Some(capture_key), self.slot, &mut packed) } == 0 {
            State::Lost
        } else if packed == 0 {
            State::Waiting
        } else {
            State::Key(packed as i32)
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        // SAFETY: removing an already destroyed subclass is a no-op.
        unsafe {
            RemoveWindowSubclass(self.hwnd, Some(capture_key), self.slot);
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
                    && !matches!(
                        key,
                        VK_CONTROL
                            | VK_MENU
                            | VK_SHIFT
                            | VK_LWIN
                            | VK_RWIN
                            | VK_LSHIFT
                            | VK_RSHIFT
                            | VK_LCONTROL
                            | VK_RCONTROL
                            | VK_LMENU
                            | VK_RMENU
                    )
                {
                    let down = |vk: u16| GetKeyState(vk as i32) < 0;
                    let alt = down(VK_MENU) || (msg == WM_SYSKEYDOWN && l & (1 << 29) != 0);
                    let mods = usize::from(down(VK_SHIFT)) * 4
                        + usize::from(down(VK_CONTROL)) * 8
                        + usize::from(alt) * 16;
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null_mut;

    #[test]
    fn rearming_and_losing_focus_only_retire_the_current_capture() {
        // A message-only HWND exercises the production subclass without
        // showing a window or injecting input into the desktop.
        unsafe {
            let hwnd = CreateWindowExW(
                0,
                windows_sys::w!("STATIC"),
                std::ptr::null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                null_mut(),
                std::ptr::null(),
            );
            assert!(!hwnd.is_null());
            let old = Capture::attach(hwnd).unwrap();
            let current = Capture::attach(hwnd).unwrap();
            assert_ne!(old.slot, current.slot);
            drop(old);
            for key in [VK_CONTROL, VK_LSHIFT, VK_RMENU, VK_LWIN] {
                SendMessageW(hwnd, WM_KEYDOWN, key as usize, 1);
            }
            SendMessageW(hwnd, WM_KEYDOWN, VK_DELETE as usize, 1 << 30);
            assert!(matches!(current.state(), State::Waiting));
            SendMessageW(hwnd, WM_SYSKEYDOWN, VK_ADD as usize, 1 << 29);
            SendMessageW(hwnd, WM_KEYDOWN, VK_ESCAPE as usize, 1);
            assert!(
                matches!(current.state(), State::Key(k) if k & 0xffff == i32::from(VK_ADD) && k & (16 << 16) != 0)
            );
            SendMessageW(hwnd, WM_KILLFOCUS, 0, 0);
            assert!(matches!(current.state(), State::Lost));
            let rearmed = Capture::attach(hwnd).unwrap();
            drop(current);
            SendMessageW(hwnd, WM_KEYDOWN, VK_BACK as usize, 1);
            assert!(matches!(rearmed.state(), State::Key(k) if k & 0xffff == i32::from(VK_BACK)));
            DestroyWindow(hwnd);
            assert!(matches!(rearmed.state(), State::Lost));
        }
    }
}
