use super::*;

/// Open a centered tool window with its requested client size on the target display.
pub fn open_dialog<V: Render + 'static>(
    cx: &mut App,
    options: WindowOptions,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> Task<anyhow::Result<WindowHandle<V>>> {
    #[cfg(all(windows, not(test)))]
    let bounds = options.window_bounds;
    cx.open_window(options, move |window, cx| {
        #[cfg(all(windows, not(test)))]
        if let Some(WindowBounds::Windowed(bounds)) = bounds
            && let Some(hwnd) = native_handle(window)
        {
            // GPUI creates the HWND with CW_USEDEFAULT, then places it on the
            // chosen display. WM_DPICHANGED can rescale the initial placement
            // a second time. Reconcile once after GPUI registers the window.
            let handle = window.window_handle();
            let requested = bounds.to_device_pixels(window.scale_factor());
            cx.defer(move |cx| {
                if cx.windows().contains(&handle) {
                    restore_dialog_bounds(hwnd, requested);
                }
            });
        }
        build(window, cx)
    })
}

#[cfg(all(windows, not(test)))]
fn restore_dialog_bounds(hwnd: isize, bounds: Bounds<DevicePixels>) {
    use windows_sys::Win32::{Foundation::RECT, UI::WindowsAndMessaging::*};
    let hwnd = hwnd as _;
    let mut outer = RECT::default();
    let mut client = RECT::default();
    // SAFETY: The deferred callback checked that the original GPUI window is
    // still live on this thread. The RECT outputs are local to this call.
    unsafe {
        if IsIconic(hwnd) != 0
            || IsZoomed(hwnd) != 0
            || GetWindowRect(hwnd, &mut outer) == 0
            || GetClientRect(hwnd, &mut client) == 0
        {
            return;
        }
        let dw = bounds.size.width.0 - client.right;
        let dh = bounds.size.height.0 - client.bottom;
        if dw.abs() <= 1 && dh.abs() <= 1 {
            return;
        }
        let width = outer.right - outer.left + dw;
        let height = outer.bottom - outer.top + dh;
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            bounds.origin.x.0 - (width - bounds.size.width.0) / 2,
            bounds.origin.y.0 - (height - bounds.size.height.0) / 2,
            width,
            height,
            SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE,
        );
    }
}

pub struct PlayerDialogs<'a>(&'a Window);

/// Captured from the dispatching GPUI window, never from the active desktop window.
/// Window creation is asynchronous, so keep no borrow across the callback.
#[derive(Clone, Copy)]
pub struct DialogOwner {
    pub display_id: Option<DisplayId>,
    #[cfg(all(windows, not(test)))]
    source: AnyWindowHandle,
    #[cfg(all(windows, not(test)))]
    hwnd: Option<isize>,
}

impl Store {
    pub fn dialog_owner(source: &Window) -> PlayerDialogs<'_> {
        PlayerDialogs(source)
    }
}

impl PlayerDialogs<'_> {
    pub fn capture(self, cx: &App) -> DialogOwner {
        DialogOwner {
            display_id: self.0.display(cx).map(|display| display.id()),
            #[cfg(all(windows, not(test)))]
            source: self.0.window_handle(),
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
        if _cx.windows().contains(&self.source)
            && let (Some(source), Some(dialog)) = (self.hwnd, native_handle(_dialog))
        {
            // SAFETY: Both handles belong to live GPUI windows on this thread.
            unsafe { keep_above(source as _, dialog as _) };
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
    source: windows_sys::Win32::Foundation::HWND,
    dialog: windows_sys::Win32::Foundation::HWND,
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    // SAFETY: The caller supplies two live top-level windows on this UI thread.
    // GWLP_HWNDPARENT assigns an owner without changing either window's style
    // to WS_CHILD or disabling the player as GPUI's modal WindowKind::Dialog does.
    unsafe {
        if source == dialog || IsWindow(source) == 0 {
            return;
        }
        // Device settings can be opened from Capture. Keep both dialogs
        // directly owned by the player so closing Capture leaves Settings
        // alive. mpc_align sets APPWINDOW on the player and clears it on
        // the clipped MFC frame immediately below it in the owner chain.
        let ex_style = |hwnd| GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let owner = GetWindow(source, GW_OWNER);
        let player = if !owner.is_null() && ex_style(owner) & WS_EX_APPWINDOW != 0 {
            owner
        } else {
            source
        };
        if player == dialog {
            return;
        }
        if GetWindow(dialog, GW_OWNER) != player {
            SetWindowLongPtrW(dialog, GWLP_HWNDPARENT, player as isize);
        }
        // mpc_align owns the GPUI player with the clipped MFC frame. The frame
        // can already be topmost when the player is first attached to it.
        let topmost = |hwnd| ex_style(hwnd) & WS_EX_TOPMOST != 0;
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
        let frame = HiddenWindow::new(WS_EX_TOPMOST | WS_EX_TOOLWINDOW);
        let player = HiddenWindow::new(WS_EX_APPWINDOW);
        let dialog = HiddenWindow::new(WS_EX_APPWINDOW);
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
            let sibling = HiddenWindow::new(WS_EX_APPWINDOW);
            keep_above(player.0, sibling.0);
            assert_eq!(GetWindow(sibling.0, GW_OWNER), player.0);
            assert!(topmost(sibling.0));
            keep_above(player.0, dialog.0);
            assert_eq!(GetWindow(dialog.0, GW_OWNER), player.0);
            change(HWND_NOTOPMOST);
            assert!(!topmost(dialog.0) && !topmost(sibling.0));
            change(HWND_TOPMOST);
            assert!(topmost(dialog.0) && topmost(sibling.0));
            // Reopening Settings through another tool must not reparent it.
            keep_above(sibling.0, dialog.0);
            assert_eq!(GetWindow(dialog.0, GW_OWNER), player.0);
            drop(sibling);
            assert_ne!(IsWindow(dialog.0), 0);
            change(HWND_NOTOPMOST);
            assert!(!topmost(dialog.0));
        }
    }
}
