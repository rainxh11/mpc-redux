use super::*;

pub struct PlayerDialogs<'a>(&'a Window);

/// Captured from the dispatching player, never from the active desktop window.
/// Window creation is asynchronous, so keep no borrow across the callback.
#[derive(Clone, Copy)]
pub struct DialogOwner {
    pub display_id: Option<DisplayId>,
    #[cfg(all(windows, not(test)))]
    player: AnyWindowHandle,
    #[cfg(all(windows, not(test)))]
    hwnd: Option<isize>,
}

impl Store {
    pub fn dialog_owner(player: &Window) -> PlayerDialogs<'_> {
        PlayerDialogs(player)
    }
}

impl PlayerDialogs<'_> {
    pub fn capture(self, cx: &App) -> DialogOwner {
        DialogOwner {
            display_id: self.0.display(cx).map(|display| display.id()),
            #[cfg(all(windows, not(test)))]
            player: self.0.window_handle(),
            #[cfg(all(windows, not(test)))]
            hwnd: native_handle(self.0),
        }
    }

    pub fn open_settings(
        self,
        store: Entity<Store>,
        page: Option<Page>,
        cx: &mut App,
    ) -> anyhow::Result<()> {
        let page = page.unwrap_or_else(|| store.read(cx).prefs.page);
        open_page_for(store, page, Some(self.capture(cx)), cx)
    }
}

impl DialogOwner {
    pub fn attach(self, _dialog: &Window, _cx: &App) {
        #[cfg(all(windows, not(test)))]
        if _cx.windows().contains(&self.player)
            && let (Some(player), Some(dialog)) = (self.hwnd, native_handle(_dialog))
        {
            // SAFETY: Both handles belong to live GPUI windows on this thread.
            unsafe { keep_above(player as _, dialog as _) };
        }
    }
}

#[cfg(all(windows, not(test)))]
fn native_handle(window: &Window) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

#[cfg(windows)]
unsafe fn keep_above(
    player: windows_sys::Win32::Foundation::HWND,
    dialog: windows_sys::Win32::Foundation::HWND,
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    // SAFETY: The caller supplies two live top-level windows on this UI thread.
    // GWLP_HWNDPARENT assigns an owner without changing either window's style
    // to WS_CHILD or disabling the player as GPUI's modal WindowKind::Dialog does.
    unsafe {
        if player == dialog || IsWindow(player) == 0 {
            return;
        }
        if GetWindow(dialog, GW_OWNER) != player {
            SetWindowLongPtrW(dialog, GWLP_HWNDPARENT, player as isize);
        }
        // mpc_align owns the GPUI player with the clipped MFC frame. The frame
        // can already be topmost when the player is first attached to it.
        let topmost = |hwnd| GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
        let frame = GetWindow(player, GW_OWNER);
        let after = if topmost(player) || (!frame.is_null() && topmost(frame)) {
            HWND_TOPMOST
        } else if topmost(dialog) {
            HWND_NOTOPMOST
        } else {
            HWND_TOP
        };
        SetWindowPos(
            dialog,
            after,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER | SWP_NOACTIVATE,
        );
    }
}

#[cfg(all(windows, test))]
mod tests {
    use super::keep_above;
    use std::ptr::null_mut;
    use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};

    struct HiddenWindow(HWND);

    impl HiddenWindow {
        fn new(ex_style: u32) -> Self {
            // SAFETY: Built-in class and no custom window procedure. No window
            // is shown, activated or transferred off the calling test thread.
            let hwnd = unsafe {
                CreateWindowExW(
                    ex_style,
                    windows_sys::core::w!("STATIC"),
                    null_mut(),
                    WS_OVERLAPPEDWINDOW,
                    0,
                    0,
                    100,
                    100,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            assert!(!hwnd.is_null());
            Self(hwnd)
        }
    }

    impl Drop for HiddenWindow {
        fn drop(&mut self) {
            // SAFETY: Same thread as creation. Owned windows drop first.
            unsafe {
                DestroyWindow(self.0);
            }
        }
    }

    #[test]
    fn owned_dialog_follows_player_z_order_and_reactivation() {
        let frame = HiddenWindow::new(WS_EX_TOPMOST);
        let player = HiddenWindow::new(0);
        let dialog = HiddenWindow::new(0);
        // SAFETY: These are live hidden windows created on this test thread.
        unsafe {
            let topmost = |hwnd| GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
            let change = |after| {
                assert_ne!(
                    SetWindowPos(
                        frame.0,
                        after,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE
                    ),
                    0
                )
            };
            assert!(topmost(frame.0));
            SetWindowLongPtrW(player.0, GWLP_HWNDPARENT, frame.0 as isize);
            keep_above(player.0, dialog.0);
            assert_eq!(GetWindow(dialog.0, GW_OWNER), player.0);
            assert_eq!(GetWindow(player.0, GW_OWNER), frame.0);
            assert!(topmost(dialog.0));
            change(HWND_NOTOPMOST);
            assert!(!topmost(dialog.0));
            keep_above(player.0, dialog.0);
            assert!(!topmost(dialog.0));
            change(HWND_TOPMOST);
            assert!(topmost(dialog.0));
            assert_eq!(GetWindow(dialog.0, GW_OWNER), player.0);
            let sibling = HiddenWindow::new(0);
            keep_above(player.0, sibling.0);
            assert_eq!(GetWindow(sibling.0, GW_OWNER), player.0);
            assert!(topmost(sibling.0));
            keep_above(player.0, dialog.0);
            assert_eq!(GetWindow(dialog.0, GW_OWNER), player.0);
            change(HWND_NOTOPMOST);
            assert!(!topmost(dialog.0) && !topmost(sibling.0));
        }
    }
}
