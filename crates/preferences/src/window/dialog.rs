use super::*;

/// Open a centered tool window with its requested client size on the target display.
pub fn open_dialog<V: Render + 'static>(
    cx: &mut App,
    options: WindowOptions,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> Task<anyhow::Result<WindowHandle<V>>> {
    #[cfg(all(windows, not(test)))]
    let bounds = options.window_bounds;
    let open = cx.open_window(options, move |window, cx| {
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
    });
    cx.spawn(async move |cx| {
        let handle = open.await?;
        #[cfg(all(windows, not(test)))]
        handle.update(cx, |_, window, _| {
            if let Some(hwnd) = native_handle(window) {
                use windows_sys::Win32::UI::WindowsAndMessaging::GW_OWNER;
                use windows_sys::Win32::UI::WindowsAndMessaging::GetWindow;
                // The builder established ownership before GPUI finished
                // creating the HWND. Reconcile its z-order afterward too.
                let owner = unsafe { GetWindow(hwnd as _, GW_OWNER) };
                if !owner.is_null() {
                    unsafe { keep_above(owner, hwnd as _) };
                }
            }
        })?;
        Ok(handle)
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

impl Settings {
    fn dialog_target<'a>(
        &self,
        id: &str,
        confirm: bool,
        data: &'a Snapshot,
    ) -> Option<&'a Setting> {
        let row = data.options.iter().find(|s| s.id == id)?;
        if row.value != (Value::Action { confirm })
            || row.unavailable.is_some()
            || data.disabled_reason(row).is_some()
        {
            return None;
        }
        match &self.mode {
            Mode::Browse if !confirm => Some(row),
            Mode::Confirm(selected) if confirm && selected.as_ref() == row => Some(row),
            _ => None,
        }
    }

    pub(super) fn open_action(
        &mut self,
        id: &str,
        confirm: bool,
        open: fn(&str, isize) -> Result<(), String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dialog_pending {
            return;
        }
        let Some(row) = self
            .dialog_target(id, confirm, self.store.read(cx).snapshot())
            .cloned()
        else {
            return;
        };
        if id == "catalog.av.audio_properties" {
            let settings = &self.store.read(cx).snapshot().options;
            // The native renderer catalog always places the built-in device first.
            if settings
                .iter()
                .any(|s| s.id == "catalog.av.audio_renderer" && s.value == Value::Choice(0))
            {
                if let Some(control) = settings.iter().find(|s| s.id == "catalog.av.mar_device") {
                    let section = groups::topic(control).to_owned();
                    self.navigate(Page::Audio, window, cx);
                    self.section = Some(section);
                } else {
                    self.error = Some("MPC Audio Renderer settings are unavailable.".into());
                    cx.notify();
                }
                return;
            }
        }
        self.dialog_pending = true;
        cx.spawn_in(window, async move |weak, cx| {
            let Some(view) = weak.upgrade() else {
                return;
            };
            // A refresh or cancellation may have run between click and dispatch.
            let Ok(Some(owner)) = cx.update(|w, cx| {
                view.update(cx, |this, cx| {
                    let data = this.store.read(cx).snapshot();
                    if this.dialog_target(&row.id, confirm, data) != Some(&row) {
                        this.dialog_pending = false;
                        return None;
                    }
                    let Some(owner) = native_handle(w) else {
                        this.dialog_pending = false;
                        this.error = Some("Could not get the Settings window handle.".into());
                        cx.notify();
                        return None;
                    };
                    Some(owner)
                })
            }) else {
                return;
            };
            // Property pages and file dialogs pump nested focus and paint events.
            // Keep the UI apartment but release every GPUI borrow first.
            let result = open(&row.id, owner);
            let _ = cx.update(|w, cx| {
                view.update(cx, |this, cx| {
                    this.dialog_pending = false;
                    this.store.update(cx, |store, cx| {
                        if let Some(reload) = &store.reload {
                            store.replace(reload(), cx);
                        }
                    });
                    match result {
                        Ok(()) if confirm => this.cancel(w, cx),
                        Ok(()) => this.error = None,
                        Err(error) => this.error = Some(error),
                    }
                    cx.notify();
                })
            });
        })
        .detach();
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

#[cfg(any(test, not(windows)))]
fn native_handle(_: &Window) -> Option<isize> {
    // Headless GPUI windows have no HWND. Only test providers accept zero.
    cfg!(test).then_some(0)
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

#[cfg(all(test, debug_assertions))]
mod action_tests {
    use super::{Change, Mode, Page, Setting, Settings, Snapshot, Store, Value};
    use crate::appearance::{click, option, show_store};
    use gpui::{Context, VisualTestContext, Window};
    use std::cell::RefCell;

    const BROWSE: &str = "catalog.network.dvd.browse";
    const PROPERTIES: &str = "catalog.formats.external.1234567890abcdef.1.properties";
    const DEPLOY: &str = "catalog.network.web.deploy";

    thread_local! {
        static CALLS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    fn open(id: &str, owner: isize) -> Result<(), String> {
        assert_eq!(owner, 0); // Headless test window
        CALLS.with_borrow_mut(|calls| calls.push(id.into()));
        if id == PROPERTIES {
            return Err("Properties unavailable".into());
        }
        Ok(())
    }

    fn action(id: &str, label: &str, confirm: bool) -> Setting {
        Setting {
            id: id.into(),
            ..option(Page::Playback, "DVD", label, Value::Action { confirm })
        }
    }

    #[test]
    fn dialog_actions_route_buttons_and_browse_icons_and_refresh_after_completion() {
        let data = Snapshot {
            options: vec![
                option(Page::Playback, "DVD", "DVD path", Value::Text("old".into())),
                action(BROWSE, "Browse for DVD path", false),
                action(PROPERTIES, "Filter properties", false),
                action(DEPLOY, "Deploy web interface", true),
                action("catalog.other", "Other action", false),
            ],
            ..Default::default()
        };
        let (_dir, store, mut cx) = show_store(|path| {
            let mut refreshed = data.clone();
            refreshed.options[0].value = Value::Text("new".into());
            Store::new(path, data, |change, _| {
                assert!(matches!(change, Change::Set { id, .. } if id == "catalog.other"));
                Err("Ordinary handler".into())
            })
            .with_dialog_action(|id| matches!(id, BROWSE | PROPERTIES | DEPLOY), open)
            .with_reload(move || refreshed.clone())
        });
        click(&mut cx, "Playback");
        click(&mut cx, "Browse for DVD path");
        cx.run_until_parked();
        assert_eq!(CALLS.take(), [BROWSE]);
        assert_eq!(
            cx.update(|_, cx| store.read(cx).snapshot.options[0].value.clone()),
            Value::Text("new".into())
        );
        click(&mut cx, "Filter properties");
        cx.run_until_parked();
        assert_eq!(CALLS.take(), [PROPERTIES]);
        let error = |cx: &mut VisualTestContext| {
            cx.update(|w, cx| {
                w.root::<Settings>()
                    .flatten()
                    .unwrap()
                    .read(cx)
                    .error
                    .clone()
            })
        };
        assert_eq!(error(&mut cx).as_deref(), Some("Properties unavailable"));
        click(&mut cx, "Other action");
        assert_eq!(error(&mut cx).as_deref(), Some("Ordinary handler"));
        click(&mut cx, "Deploy web interface");
        click(&mut cx, "Cancel");
        click(&mut cx, "Deploy web interface");
        assert!(CALLS.take().is_empty());
        click(&mut cx, "Confirm");
        cx.run_until_parked();
        assert_eq!(CALLS.take(), [DEPLOY]);
        assert!(error(&mut cx).is_none());
        assert!(
            cx.update(
                |w, cx| w.root::<Settings>().flatten().unwrap().read(cx).mode == Mode::Browse
            )
        );
    }

    #[test]
    fn dialog_actions_route_builtin_audio_to_its_gpui_section_only() {
        const PROPS: &str = "catalog.av.audio_properties";
        let data = Snapshot {
            options: vec![
                Setting {
                    id: "catalog.av.audio_renderer".into(),
                    choices: vec!["MPC Audio Renderer".into(), "External".into()],
                    ..option(Page::Audio, "Audio", "Audio renderer", Value::Choice(0))
                },
                Setting {
                    id: PROPS.into(),
                    ..option(
                        Page::Audio,
                        "Audio",
                        "Audio renderer properties",
                        Value::Action { confirm: false },
                    )
                },
                Setting {
                    id: "catalog.av.mar_device".into(),
                    choices: vec!["Default".into()],
                    ..option(
                        Page::Audio,
                        "Audio › MPC Audio Renderer",
                        "Sound device",
                        Value::Choice(0),
                    )
                },
            ],
            ..Default::default()
        };
        let (_dir, store, mut cx) = show_store(|path| {
            Store::new(path, data, |_, _| panic!("unexpected direct dispatch"))
                .with_dialog_action(|id| id == PROPS, open)
        });
        click(&mut cx, "Audio");
        click(&mut cx, "Audio renderer properties");
        cx.run_until_parked();
        assert!(CALLS.take().is_empty());
        cx.update(|w, cx| {
            let settings = w.root::<Settings>().flatten().unwrap();
            assert_eq!(
                settings.read(cx).section.as_deref(),
                Some("MPC Audio Renderer")
            );
            store.update(cx, |s, _| s.snapshot.options[0].value = Value::Choice(1));
            settings.update(cx, |this, cx| this.navigate(Page::Audio, w, cx));
        });
        click(&mut cx, "Audio renderer properties");
        cx.run_until_parked();
        assert_eq!(CALLS.take(), [PROPS]);
    }

    #[test]
    fn dialog_actions_recheck_rows_and_ignore_duplicate_or_unconfirmed_dispatch() {
        let data = Snapshot {
            options: vec![
                action(BROWSE, "Browse", false),
                action(DEPLOY, "Deploy", true),
            ],
            ..Default::default()
        };
        let (_dir, store, mut cx) = show_store(|path| {
            Store::new(path, data, |_, _| panic!("unexpected direct dispatch"))
                .with_dialog_action(|_| true, open)
        });
        let dispatch = |cx: &mut VisualTestContext, disable: bool| {
            cx.update(|w, cx| {
                w.root::<Settings>()
                    .flatten()
                    .unwrap()
                    .update(cx, |this, cx| {
                        assert!(!this.dialog_pending);
                        let send = |this: &mut Settings,
                                    id: &str,
                                    confirm,
                                    w: &mut Window,
                                    cx: &mut Context<Settings>| {
                            this.send(
                                Change::Set {
                                    id: id.into(),
                                    value: Value::Action { confirm },
                                },
                                w,
                                cx,
                            )
                        };
                        send(this, DEPLOY, true, w, cx);
                        send(this, DEPLOY, false, w, cx);
                        send(this, "removed", false, w, cx);
                        assert!(!this.dialog_pending);
                        send(this, BROWSE, false, w, cx);
                        send(this, BROWSE, false, w, cx);
                        assert!(this.dialog_pending);
                        assert!(CALLS.take().is_empty());
                    });
                if disable {
                    store.update(cx, |s, _| {
                        s.snapshot.options[0].unavailable = Some("Busy".into())
                    });
                }
            });
            cx.run_until_parked();
        };
        dispatch(&mut cx, true);
        assert!(CALLS.take().is_empty());
        store.update(&mut cx, |s, _| s.snapshot.options[0].unavailable = None);
        dispatch(&mut cx, false);
        assert_eq!(CALLS.take(), [BROWSE]);
    }
}
