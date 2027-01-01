//! Standalone alerts for native calls, including failures before player startup.
//! The launcher runs one alert per process so no nested GPUI loop is needed.
use crate::{APP_NAME, assets::Assets};
use gpui::{prelude::*, *};
#[cfg(test)]
use mpc_preferences::THEMES;
use mpc_preferences::{Appearance, Theme};
use mpc_typography::{Type, Typeset};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{cell::Cell, path::PathBuf, rc::Rc, sync::Mutex};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint, MonitorFromWindow},
    UI::WindowsAndMessaging::{
        GA_ROOT, GW_OWNER, GWL_EXSTYLE, GWLP_HWNDPARENT, GetAncestor, GetWindow, GetWindowLongPtrW,
        HWND_TOP, HWND_TOPMOST, IDABORT, IDCANCEL, IDCONTINUE, IDIGNORE, IDNO, IDOK, IDRETRY,
        IDTRYAGAIN, IDYES, IsWindow, MB_ABORTRETRYIGNORE, MB_CANCELTRYCONTINUE, MB_DEFMASK,
        MB_ICONERROR, MB_ICONMASK, MB_ICONWARNING, MB_OKCANCEL, MB_RETRYCANCEL, MB_SYSTEMMODAL,
        MB_TOPMOST, MB_TYPEMASK, MB_YESNO, MB_YESNOCANCEL, SWP_NOMOVE, SWP_NOOWNERZORDER,
        SWP_NOSIZE, SetWindowLongPtrW, SetWindowPos, WS_EX_TOPMOST,
    },
};

struct Choices {
    ids: &'static [i32],
    default: usize,
    dismiss: i32,
}

impl Choices {
    fn new(flags: u32) -> Self {
        let (ids, dismiss): (&[i32], i32) = match flags & MB_TYPEMASK {
            MB_OKCANCEL => (&[IDOK, IDCANCEL], IDCANCEL),
            MB_YESNO => (&[IDYES, IDNO], IDNO),
            MB_YESNOCANCEL => (&[IDYES, IDNO, IDCANCEL], IDCANCEL),
            MB_RETRYCANCEL => (&[IDRETRY, IDCANCEL], IDCANCEL),
            MB_ABORTRETRYIGNORE => (&[IDABORT, IDRETRY, IDIGNORE], IDABORT),
            MB_CANCELTRYCONTINUE => (&[IDCANCEL, IDTRYAGAIN, IDCONTINUE], IDCANCEL),
            _ => (&[IDOK], IDOK),
        };
        let index = ((flags & MB_DEFMASK) >> 8) as usize;
        Self {
            ids,
            default: if index < ids.len() { index } else { 0 },
            dismiss,
        }
    }
}

fn label(id: i32) -> &'static str {
    match id {
        IDYES => "Yes",
        IDNO => "No",
        IDCANCEL => "Cancel",
        IDRETRY => "Retry",
        IDABORT => "Abort",
        IDIGNORE => "Ignore",
        IDTRYAGAIN => "Try again",
        IDCONTINUE => "Continue",
        _ => "OK",
    }
}

// Keep this layout in sync with AlertColors in native/alerts.cpp. Only the
// resolved RGB colors travel to the child, never the theme's strings.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlertColors {
    base: u32,
    panel: u32,
    raised: u32,
    text: u32,
    accent: u32,
    on_accent: u32,
    edge: u32,
}

impl From<&Theme> for AlertColors {
    fn from(t: &Theme) -> Self {
        Self {
            base: t.base,
            panel: t.panel,
            raised: t.raised,
            text: t.text,
            accent: t.accent,
            on_accent: t.on_accent,
            edge: t.edge,
        }
    }
}

static COLORS: Mutex<Option<AlertColors>> = Mutex::new(None);

#[cfg(feature = "native")]
pub fn set_theme(theme: &Theme) {
    let colors = AlertColors::from(theme);
    *COLORS.lock().unwrap_or_else(|e| e.into_inner()) = Some(colors);
    #[cfg(not(feature = "blood-backend"))]
    unsafe extern "C" {
        fn canopy_crash_colors(colors: *const AlertColors);
    }
    #[cfg(not(feature = "blood-backend"))]
    unsafe { canopy_crash_colors(&colors) };
}

/// Snapshot the player's colors on the calling thread, including graph workers.
///
/// # Safety
/// A non-null output must point to writable storage for one AlertColors.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canopy_alert_colors(out: *mut AlertColors) -> i32 {
    let snapshot = *COLORS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(colors) = snapshot
        && !out.is_null()
    {
        // SAFETY: The native launcher supplies storage in its writable mapping.
        unsafe { out.write(colors) };
        return 1;
    }
    0
}

fn saved_appearance() -> Option<serde_json::Value> {
    // Read the persisted palette and color mode. There may be no engine or profile yet.
    if let Some(path) = mpc_preferences::config::config_path() {
        return match mpc_preferences::config::read(&path, "preferences") {
            Ok(Some(value)) => Some(value),
            Ok(None) => std::fs::read(mpc_preferences::config::legacy_path("appearance.json"))
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok()),
            Err(_) => None,
        };
    }
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .and_then(|dir| std::fs::read(dir.join(APP_NAME).join("appearance.json")).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
}

fn theme(
    parent: Option<AlertColors>,
    system: gpui::WindowAppearance,
    saved: impl FnOnce() -> Option<serde_json::Value>,
) -> AlertColors {
    if let Some(colors) = parent {
        return colors;
    }
    let prefs: Appearance = saved()
        .and_then(|mut p| serde_json::from_value(p["appearance"].take()).ok())
        .unwrap_or_default();
    Theme::palette(&prefs.palette, prefs.color_mode.is_light(system)).into()
}

fn root(owner: usize) -> HWND {
    // A startup error may have no parent, or the original HWND may be gone.
    unsafe { GetAncestor(owner as HWND, GA_ROOT) }
}

fn attach(w: &Window, owner: usize, flags: u32) {
    let Ok(handle) = HasWindowHandle::window_handle(w) else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let dialog = handle.hwnd.get() as HWND;
    let player = root(owner);
    let mut pinned = flags & (MB_TOPMOST | MB_SYSTEMMODAL) != 0;
    // The launcher manages modal input and pumps the owner's messages. Only
    // establish the top-level ownership relation here, never WS_CHILD.
    unsafe {
        if !player.is_null() && player != dialog && IsWindow(player) != 0 {
            let frame = GetWindow(player, GW_OWNER);
            let topmost = |h| GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
            pinned |= topmost(player) || (!frame.is_null() && topmost(frame));
            SetWindowLongPtrW(dialog, GWLP_HWNDPARENT, player as isize);
        }
        SetWindowPos(
            dialog,
            if pinned { HWND_TOPMOST } else { HWND_TOP },
            0,
            0,
            0,
            0,
            SWP_NOSIZE | SWP_NOMOVE | SWP_NOOWNERZORDER,
        );
    }
}

fn options(
    owner: usize,
    display_point: Option<(i32, i32)>,
    title: &str,
    message: &str,
    cx: &App,
) -> WindowOptions {
    let parent = root(owner);
    let display = if let Some((x, y)) = display_point {
        let monitor = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) };
        cx.find_display(DisplayId::new(monitor as u64))
    } else if parent.is_null() {
        None
    } else {
        // The Windows GPUI backend uses HMONITOR for its display identifier.
        let monitor = unsafe { MonitorFromWindow(parent, MONITOR_DEFAULTTONEAREST) };
        cx.find_display(DisplayId::new(monitor as u64))
    }
    .or_else(|| cx.primary_display());
    let id = display.as_ref().map(|d| d.id());
    let lines = message
        .lines()
        .map(|line| line.chars().count().div_ceil(58).max(1))
        .take(18)
        .sum::<usize>()
        .clamp(2, 18);
    let minimum = size(px(380.), px(190.));
    let mut initial = size(
        px(if lines > 7 { 620. } else { 496. }),
        px(158. + 20. * lines as f32),
    );
    if let Some(display) = display {
        let available = display.visible_bounds().size;
        initial.width = initial
            .width
            .min((available.width - px(24.)).max(minimum.width));
        initial.height = initial
            .height
            .min((available.height - px(24.)).max(minimum.height));
    }
    WindowOptions {
        display_id: id,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(id, initial, cx))),
        window_min_size: Some(minimum),
        is_minimizable: false,
        titlebar: Some(TitlebarOptions {
            title: Some(title.to_owned().into()),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    }
}

struct Alert {
    title: SharedString,
    message: SharedString,
    theme: AlertColors,
    warning: bool,
    choices: Choices,
    focus: Vec<FocusHandle>,
    scroll: ScrollHandle,
    result: Rc<Cell<i32>>,
}

impl Alert {
    fn answer(&self, id: i32, w: &mut Window) {
        self.result.set(id);
        w.remove_window();
    }

    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let mods = e.keystroke.modifiers;
        let key = e.keystroke.key.as_str();
        let selected = self
            .focus
            .iter()
            .position(|h| h.is_focused(w))
            .unwrap_or(self.choices.default);
        let ids = self.choices.ids;
        match key {
            "c" if mods.control => {
                cx.write_to_clipboard(ClipboardItem::new_string(format!(
                    "{}\r\n\r\n{}",
                    self.title, self.message
                )));
            }
            "home" | "end" | "up" | "down" | "pageup" | "pagedown" => {
                let page = (self.scroll.bounds().size.height - px(20.)).max(px(20.));
                let bottom = -self.scroll.max_offset().y;
                let y = self.scroll.offset().y;
                let next = match key {
                    "home" => px(0.),
                    "end" => bottom,
                    "up" => y + px(20.),
                    "down" => y - px(20.),
                    "pageup" => y + page,
                    _ => y - page,
                };
                self.scroll
                    .set_offset(point(px(0.), next.clamp(bottom, px(0.))));
            }
            "tab" | "left" | "right" => {
                let previous = key == "left" || (key == "tab" && mods.shift);
                let delta = if previous { ids.len() - 1 } else { 1 };
                w.focus(&self.focus[(selected + delta) % ids.len()], cx);
            }
            _ if mods.control || mods.platform || e.is_held => return,
            "escape" => self.answer(self.choices.dismiss, w),
            "enter" | "space" => self.answer(ids[selected], w),
            _ => {
                // Ctrl+C is handled above. Use an explicit mnemonic for
                // Continue since Cancel also starts with C.
                let Some(&id) = ids.iter().find(|&&id| {
                    let mnemonic = if id == IDCONTINUE {
                        "o"
                    } else {
                        &label(id)[..1]
                    };
                    key.eq_ignore_ascii_case(mnemonic)
                }) else {
                    return;
                };
                self.answer(id, w);
            }
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }
}

fn icon(name: &'static str, color: u32, size: f32) -> impl IntoElement {
    svg()
        .path(format!("icons/{name}.svg"))
        .size(px(size))
        .flex_shrink_0()
        .text_color(rgb(color))
}

impl Render for Alert {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let mut actions = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_end()
            .gap(px(8.))
            .px(px(16.))
            .py(px(12.))
            .bg(rgb(t.base))
            .border_t_1()
            .border_color(rgb(t.edge));
        for (i, &id) in self.choices.ids.iter().enumerate() {
            let default = i == self.choices.default;
            let button = div()
                .id(("response", i))
                .role(Role::Button)
                .aria_label(label(id))
                .track_focus(&self.focus[i])
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .h(px(36.))
                .min_w(px(86.))
                .px(px(12.))
                .rounded(px(8.))
                .border_2()
                .border_color(transparent_black())
                .typeset(Type::Button)
                .child(label(id))
                .when(default, |s| {
                    s.bg(rgb(t.accent))
                        .text_color(rgb(t.on_accent))
                        .hover(|s| s.bg(rgb(t.accent).opacity(0.87)))
                        .focus(|s| s.border_color(rgb(t.text)))
                })
                .when(!default, |s| {
                    s.bg(rgb(t.raised))
                        .hover(|s| s.bg(rgb(t.text).opacity(0.15)))
                        .focus(|s| s.border_color(rgb(t.accent)))
                })
                .on_click(cx.listener(move |this, _, w, _| this.answer(id, w)));
            actions = actions.child(button);
        }
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .pl(px(18.))
            .pr(px(8.))
            .h(px(50.))
            .child(icon(
                if self.warning { "warning" } else { "about" },
                t.accent,
                20.,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag)
                    .child(
                        div()
                            .typeset(Type::WindowTitle)
                            .truncate()
                            .child(self.title.clone()),
                    ),
            )
            .child(
                div()
                    .id("dismiss-alert")
                    .role(Role::Button)
                    .aria_label("Close")
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(34.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(0xb42336)))
                    .child(icon("close", t.text, 16.))
                    .on_click(cx.listener(|this, _, w, _| this.answer(this.choices.dismiss, w))),
            );
        div()
            .id("canopy-alert")
            .role(Role::AlertDialog)
            .aria_label(self.title.clone())
            .aria_description(self.message.clone())
            .capture_key_down(cx.listener(Self::key))
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .typeset(Type::Label)
            .text_color(rgb(t.text))
            .bg(rgb(t.panel))
            .child(header)
            .child(
                div()
                    .id("alert-message")
                    .role(Role::Label)
                    .aria_value(self.message.clone())
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .px(px(20.))
                    .pt(px(6.))
                    .pb(px(16.))
                    .child(self.message.clone()),
            )
            .child(actions)
    }
}

fn show(
    owner: usize,
    display_point: Option<(i32, i32)>,
    title: String,
    message: String,
    flags: u32,
    colors: Option<AlertColors>,
) -> i32 {
    let choices = Choices::new(flags);
    // A system close, owner teardown or failed window creation must never
    // accidentally grant confirmation or retry an operation.
    let answer = Rc::new(Cell::new(choices.dismiss));
    let result = answer.clone();
    gpui_platform::application()
        .with_assets(Assets)
        .run(move |cx| {
            mpc_typography::fonts::register(cx);
            let theme = theme(colors, cx.window_appearance(), saved_appearance);
            let options = options(owner, display_point, &title, &message, cx);
            cx.on_window_closed(|cx, _| cx.quit()).detach();
            let open = mpc_preferences::open_dialog(cx, options, move |w, cx| {
                attach(w, owner, flags);
                let focus = choices
                    .ids
                    .iter()
                    .map(|_| cx.focus_handle().tab_stop(true))
                    .collect::<Vec<_>>();
                w.focus(&focus[choices.default], cx);
                cx.new(|_| Alert {
                    title: title.into(),
                    message: message.into(),
                    theme,
                    warning: matches!(flags & MB_ICONMASK, MB_ICONERROR | MB_ICONWARNING),
                    choices,
                    focus,
                    scroll: ScrollHandle::new(),
                    result,
                })
            });
            cx.spawn(async move |cx| {
                let opened = open.await;
                cx.update(|cx| {
                    match opened {
                        Ok(handle) => {
                            cx.activate(true);
                            let _ = handle.update(cx, |_, window, _| {
                                window.activate_window();
                                // Apply ownership and z-order after GPUI finishes
                                // creating and activating the native window.
                                attach(window, owner, flags);
                            });
                        }
                        Err(_) => cx.quit(),
                    }
                });
            })
            .detach();
        });
    answer.get()
}

unsafe fn copy_text(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0;
    // SAFETY: The launcher's UTF-16 strings are terminated and valid for this call.
    unsafe {
        while *ptr.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
    }
}

/// Run a single alert on the main thread of the alert process.
///
/// # Safety
/// Non-null title and message pointers must address readable, NUL-terminated
/// UTF-16 strings. A non-null colors pointer must address one readable AlertColors.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canopy_alert(
    owner: usize,
    title: *const u16,
    message: *const u16,
    flags: u32,
    colors: *const AlertColors,
) -> i32 {
    std::panic::catch_unwind(|| {
        let mut title = unsafe { copy_text(title) };
        if title.trim().is_empty() {
            title = APP_NAME.to_owned();
        }
        let message = unsafe { copy_text(message) }
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        // SAFETY: Copy from the launcher's read-only mapping before entering GPUI.
        let colors = unsafe { colors.as_ref().copied() };
        show(owner, None, title, message, flags, colors)
    })
    .unwrap_or_else(|_| Choices::new(flags).dismiss)
}

/// Display a crash result in the prestarted helper, without an owner window.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canopy_crash_alert(
    message: *const u16,
    has_display: i32,
    x: i32,
    y: i32,
    colors: *const AlertColors,
) -> i32 {
    std::panic::catch_unwind(|| {
        const PREFIX: &str = "MPC-REDUX terminated unexpectedly.\nCrash dump: ";
        const ISSUE_URL: &str = "https://github.com/rainxh11/mpc-redux/issues";
        let result = unsafe { copy_text(message) };
        let dump = result.strip_prefix(PREFIX);
        let message = if dump.is_some() {
            format!("{result}\n\nOpen the dump folder and the MPC-REDUX issue page?\n{ISSUE_URL}")
        } else {
            format!("{result}\n\nTo report this issue, visit:\n{ISSUE_URL}")
        };
        let colors = unsafe { colors.as_ref().copied() };
        let answer = show(
            0,
            (has_display != 0).then_some((x, y)),
            "MPC-REDUX crash report".into(),
            message,
            if dump.is_some() {
                MB_YESNO
            } else {
                windows_sys::Win32::UI::WindowsAndMessaging::MB_OK
            } | MB_ICONERROR
                | MB_TOPMOST,
            colors,
        );
        if answer == IDYES
            && let Some(dump) = dump
        {
            use std::{ffi::OsStr, os::windows::ffi::OsStrExt, path::Path};
            use windows_sys::Win32::UI::{
                Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL,
            };
            let wide = |s: &OsStr| s.encode_wide().chain(Some(0)).collect::<Vec<_>>();
            let open = wide(OsStr::new("open"));
            let issue = wide(OsStr::new(ISSUE_URL));
            unsafe {
                ShellExecuteW(
                    std::ptr::null_mut(),
                    open.as_ptr(),
                    issue.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    SW_SHOWNORMAL,
                )
            };
            let path = Path::new(dump);
            if path.is_absolute()
                && path.is_file()
                && path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("dmp"))
                && let Some(folder) = path.parent()
            {
                let folder = wide(folder.as_os_str());
                unsafe {
                    ShellExecuteW(
                        std::ptr::null_mut(),
                        open.as_ptr(),
                        folder.as_ptr(),
                        std::ptr::null(),
                        std::ptr::null(),
                        SW_SHOWNORMAL,
                    )
                };
            }
        }
        answer
    })
    .unwrap_or(IDCANCEL)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_DEFBUTTON2, MB_DEFBUTTON3, MB_OK};

    #[test]
    fn shared_snapshot_carries_effective_colors_without_reading_preferences() {
        assert_eq!(std::mem::size_of::<AlertColors>(), 28);
        let current = Theme {
            base: 0,
            panel: 0x111111,
            raised: 0x222222,
            text: 0xeeeeee,
            accent: 0x123456,
            on_accent: 0xffffff,
            edge: 0x555555,
            ..THEMES[0].clone()
        };
        let copied = AlertColors::from(&current);
        let colors = theme(Some(copied), gpui::WindowAppearance::Dark, || {
            panic!("unexpected profile lookup")
        });
        assert_eq!(
            colors,
            AlertColors {
                base: 0,
                panel: 0x111111,
                raised: 0x222222,
                text: 0xeeeeee,
                accent: 0x123456,
                on_accent: 0xffffff,
                edge: 0x555555,
            }
        );
    }

    #[test]
    fn startup_alerts_use_the_saved_palette_then_canopy() {
        let from_palette = |id: &str| {
            theme(None, gpui::WindowAppearance::Dark, || {
                Some(serde_json::json!({"appearance": {"palette": id}}))
            })
        };
        let bundled = |id: &str| AlertColors::from(THEMES.iter().find(|t| t.id == id).unwrap());
        assert_eq!(from_palette("ember"), bundled("ember"));
        assert_eq!(from_palette("unknown"), bundled("canopy"));
        assert_eq!(
            theme(None, gpui::WindowAppearance::Dark, || None),
            bundled("canopy")
        );
    }

    #[test]
    fn respects_default_button_and_does_not_confirm_on_close() {
        for (flags, expected, dismiss) in [
            (MB_OK, IDOK, IDOK),
            (MB_OKCANCEL, IDOK, IDCANCEL),
            (MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING, IDNO, IDNO),
            (MB_YESNOCANCEL | MB_DEFBUTTON3, IDCANCEL, IDCANCEL),
            (MB_ABORTRETRYIGNORE | MB_DEFBUTTON2, IDRETRY, IDABORT),
            (MB_RETRYCANCEL, IDRETRY, IDCANCEL),
            (MB_CANCELTRYCONTINUE | MB_DEFBUTTON3, IDCONTINUE, IDCANCEL),
        ] {
            let options = Choices::new(flags);
            assert_eq!(options.ids[options.default], expected);
            assert_eq!(options.dismiss, dismiss);
        }
    }
}
