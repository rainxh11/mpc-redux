use super::{Backend, Input, Store, Theme, panels::icon};
use gpui::{prelude::*, *};
use mpc_typography::{Type, Typeset};
use std::{
    ffi::{CStr, c_char},
    rc::Rc,
    time::Duration,
};

// Native control metadata is copied on the GPUI/MFC thread. The only borrowed
// pointer is the static English label in native/capture.cpp.
#[repr(C)]
#[derive(Default)]
struct Info {
    label: *const c_char,
    kind: i32,
    tab: i32,
    enabled: i32,
    selected: i32,
    count: i32,
}
unsafe extern "C" {
    fn mpc_capture_state(can_record: *mut i32) -> i32;
    fn mpc_capture_read(
        index: i32,
        choice: i32,
        info: *mut Info,
        text: *mut u16,
        capacity: i32,
    ) -> i32;
    fn mpc_capture_change(index: i32, choice: i32, text: *const u16) -> i32;
    fn mpc_capture_record(start: i32) -> i32;
}
const CLOSED: i32 = 0;
const BUSY: i32 = 1;
const READY: i32 = 2;
const RECORDING: i32 = 3;
const UNSUPPORTED: i32 = 4;
const CHOICE: i32 = 0;
const CHECK: i32 = 1;
const INTEGER: i32 = 2;
const RATE: i32 = 3;
const DESTINATION: i32 = 4;

fn state() -> (i32, bool) {
    let mut enabled = 0;
    let status = unsafe { mpc_capture_state(&mut enabled) };
    (status, enabled != 0)
}
struct Field {
    index: i32,
    info: Info,
    label: &'static str,
    value: String,
}
fn read(index: i32, choice: i32) -> Option<Field> {
    let mut info = Info::default();
    let mut buf = [0u16; 1024];
    if unsafe { mpc_capture_read(index, choice, &mut info, buf.as_mut_ptr(), buf.len() as i32) }
        == 0
    {
        return None;
    }
    let label = unsafe { CStr::from_ptr(info.label) }.to_str().ok()?;
    let value = if info.kind == CHECK {
        match info.selected {
            1 => "On",
            2 => "Capture pin when idle",
            _ => "Off",
        }
        .into()
    } else {
        String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())])
    };
    Some(Field {
        index,
        info,
        label,
        value,
    })
}

pub(super) fn toggle(store: Entity<Store>, engine: Rc<Backend>, player: &Window, cx: &mut App) {
    if let Some(h) = cx.windows().iter().find_map(|w| w.downcast::<Capture>())
        && h.update(cx, |_, w, _| w.remove_window()).is_ok()
    {
        return;
    }
    let owner = Store::dialog_owner(player).capture(cx);
    let mut initial = size(px(540.), px(608.));
    if let Some(display) = owner
        .display_id
        .and_then(|id| cx.find_display(id))
        .or_else(|| cx.primary_display())
    {
        let available = display.visible_bounds().size;
        initial.width = initial.width.min((available.width - px(32.)).max(px(420.)));
        initial.height = initial
            .height
            .min((available.height - px(32.)).max(px(360.)));
    }
    let options = WindowOptions {
        display_id: owner.display_id,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            owner.display_id,
            initial,
            cx,
        ))),
        window_min_size: Some(size(px(420.), px(360.))),
        titlebar: Some(TitlebarOptions {
            title: Some("Capture".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    mpc_preferences::open_dialog(cx, options, move |w, cx| {
        owner.attach(w, cx);
        cx.new(|cx| {
            let focus = cx.focus_handle();
            w.focus(&focus, cx);
            let input = cx.new(Input::new);
            let t = store.read(cx).theme().clone();
            input.update(cx, |i, cx| i.set_theme(&t, cx));
            cx.observe(&store, |this: &mut Capture, s, cx| {
                let t = s.read(cx).theme().clone();
                this.input.update(cx, |i, cx| i.set_theme(&t, cx));
                cx.notify();
            })
            .detach();
            // Loading and MPC-BE's low-space stop can finish outside the dialog.
            cx.spawn_in(w, async move |weak, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(300))
                        .await;
                    if !matches!(
                        cx.update(|_, cx| weak.update(cx, |this, cx| this.sync(cx))),
                        Ok(Ok(()))
                    ) {
                        break;
                    }
                }
            })
            .detach();
            Capture {
                store,
                engine,
                focus,
                input,
                status: state(),
                tab: 0,
                editor: None,
                message: String::new(),
                opening: false,
                #[cfg(feature = "blood-backend")]
                blood: BloodCapture::current(),
            }
        })
    })
    .detach_and_log_err(cx);
}

struct Capture {
    store: Entity<Store>,
    engine: Rc<Backend>,
    focus: FocusHandle,
    input: Entity<Input>,
    status: (i32, bool),
    tab: i32,
    editor: Option<Field>,
    message: String,
    opening: bool,
    #[cfg(feature = "blood-backend")]
    blood: BloodCapture,
}
impl Capture {
    fn sync(&mut self, cx: &mut Context<Self>) {
        let next = state();
        #[cfg(feature = "blood-backend")]
        let was_recording = self.status.0 == RECORDING;
        if self.status != next {
            self.status = next;
            self.editor = None;
            self.message.clear();
            cx.notify();
        }
        #[cfg(feature = "blood-backend")]
        if was_recording && next.0 != RECORDING {
            if let Some(error) = mpc_blood_ui::capture_ui::status_error() {
                if self.message != error { self.message = error; cx.notify(); }
            }
        }
        if self.opening && next.0 != BUSY {
            self.opening = false;
            if next.0 == CLOSED {
                self.message = self.engine.status();
                if self.message.trim().is_empty() {
                    self.message =
                        "Could not open this device. Check the device and its permissions.".into();
                }
            }
            cx.notify();
        }
    }
    fn back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.editor = None;
        self.message.clear();
        w.focus(&self.focus, cx);
        cx.notify();
    }
    fn change(
        &mut self,
        index: i32,
        choice: i32,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let value: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let ok = unsafe { mpc_capture_change(index, choice, value.as_ptr()) } != 0;
        self.back(w, cx);
        self.sync(cx);
        if !ok {
            self.message = "This control is no longer available.".into();
        }
    }
    fn edit(&mut self, index: i32, w: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = read(index, -1) else { return };
        if field.info.enabled == 0 {
            return;
        }
        self.message.clear();
        match field.info.kind {
            CHOICE => w.focus(&self.focus, cx),
            INTEGER | RATE => {
                self.input
                    .update(cx, |i, cx| i.reset(field.value.clone(), cx));
                w.focus(&self.input.read(cx).focus.clone(), cx);
            }
            _ => return self.change(index, -1, "", w, cx),
        }
        self.editor = Some(field);
        cx.notify();
    }
    fn apply(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = &self.editor else { return };
        let text = self.input.read(cx).content.trim().to_owned();
        let valid = match field.info.kind {
            RATE => text
                .parse::<f32>()
                .is_ok_and(|n| (0.0001..=10_000_000.).contains(&n)),
            INTEGER => text
                .parse::<i32>()
                .is_ok_and(|n| n >= 0 && (field.info.tab != 0 || n > 0)),
            _ => return,
        };
        if valid {
            self.change(field.index, -1, &text, w, cx);
        } else {
            self.message = if field.info.kind == RATE {
                "Enter a frame rate from 0.0001 to 10000000."
            } else if field.info.tab == 0 {
                "Enter a positive whole number."
            } else {
                "Enter zero or a positive whole number."
            }
            .into();
            cx.notify();
        }
    }
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.unparse(OperatingSystem::Windows);
        let toggle = self
            .store
            .read(cx)
            .snapshot()
            .shortcuts
            .iter()
            .any(|s| s.id == "825" && s.key == key);
        match e.keystroke.key.as_str() {
            _ if toggle && !e.is_held => w.remove_window(),
            "escape" if self.editor.is_some() => self.back(w, cx),
            "escape" => w.remove_window(),
            "tab" if e.keystroke.modifiers.shift => w.focus_prev(cx),
            "tab" => w.focus_next(cx),
            "enter" if self.input.read(cx).focus.is_focused(w) => self.apply(w, cx),
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }
    fn idle(&self, t: &Theme, cx: &Context<Self>) -> Div {
        let (title, desc) = match self.status.0 {
            BUSY => ("Please wait", "The player is changing sources."),
            UNSUPPORTED => (
                "Recording unavailable",
                "This source has no analog capture controls. Choose an analog input in device settings.",
            ),
            CLOSED => (
                "No capture device open",
                "Opening a device replaces the current playlist and starts a preview. Recording starts only when you choose Record.",
            ),
            _ => (
                "Capture unavailable",
                "The capture controls could not be loaded.",
            ),
        };
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .flex_1()
            .min_h_0()
            .px(px(28.))
            .gap(px(12.))
            .child(icon("capture", t.accent, 34.))
            .child(div().typeset(Type::PageHeading).child(title))
            .child(
                div()
                    .text_center()
                    .text_color(rgb(t.muted))
                    .max_w(px(380.))
                    .child(desc),
            )
            .when(matches!(self.status.0, CLOSED | UNSUPPORTED), |s| {
                s.child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .mt(px(6.))
                        .child(
                            button("devices", "Device settings", t, true)
                                .child("Device settings")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    let snap = this.engine.settings(true);
                                    this.store.update(cx, |s, cx| s.replace(snap, cx));
                                    if let Err(error) = Store::dialog_owner(w).open_settings(
                                        this.store.clone(),
                                        Some(super::Page::Devices),
                                        cx,
                                    ) {
                                        this.message = error.to_string();
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            button("open", "Open device", t, true)
                                .bg(rgb(t.accent))
                                .text_color(rgb(t.on_accent))
                                .child("Open device")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if matches!(state().0, CLOSED | UNSUPPORTED) {
                                        this.message.clear();
                                        this.opening = true;
                                        this.engine.command(802);
                                        this.sync(cx);
                                    }
                                })),
                        ),
                )
            })
    }
    fn controls(&self, t: &Theme, cx: &Context<Self>) -> Div {
        let tabs = div()
            .flex()
            .flex_none()
            .gap(px(4.))
            .px(px(12.))
            .py(px(10.))
            .children(
                ["Input", "Video", "Audio", "File"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, label)| {
                        let selected = self.tab == i as i32;
                        button(label, label, t, true)
                            .flex_1()
                            .aria_selected(selected)
                            .when(selected, |s| {
                                s.bg(rgb(t.accent).opacity(0.15)).text_color(rgb(t.accent))
                            })
                            .child(label)
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.tab = i as i32;
                                this.back(w, cx)
                            }))
                    }),
            );
        let rows = div()
            .id(("capture-fields", self.tab as usize))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(14.))
            .pb(px(8.))
            .children(
                (0..)
                    .map_while(|i| read(i, -1))
                    .filter(|f| f.info.tab == self.tab)
                    .map(|f| {
                        let enabled = f.info.enabled != 0 && self.status.0 == READY;
                        let idx = f.index;
                        let image = match f.info.kind {
                            DESTINATION => "folder",
                            CHOICE => "chevron-down",
                            _ => "chevron-right",
                        };
                        let value = if f.value.is_empty() {
                            if f.info.kind == DESTINATION {
                                "Choose a file".to_owned()
                            } else {
                                "—".to_owned()
                            }
                        } else {
                            f.value
                        };
                        let highlight = f.info.kind == CHECK && f.info.selected > 0;
                        button(
                            ("field", idx as usize),
                            format!("{} · {value}", f.label),
                            t,
                            enabled,
                        )
                        .h(px(40.))
                        .mt(px(4.))
                        .w_full()
                        .justify_start()
                        .gap(px(8.))
                        .child(div().flex_none().child(f.label))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_ellipsis_middle()
                                .text_right()
                                .text_color(rgb(if highlight { t.accent } else { t.muted }))
                                .child(value),
                        )
                        .when(enabled, |s| {
                            s.child(icon(image, t.muted, 15.))
                                .on_click(cx.listener(move |this, _, w, cx| this.edit(idx, w, cx)))
                        })
                    }),
            );
        let recording = self.status.0 == RECORDING;
        let label = if recording {
            "Stop recording"
        } else {
            "Record"
        };
        let enabled = self.status.1;
        let hint = if recording {
            "Recording continues if you close this window."
        } else if enabled {
            "Ready to record"
        } else {
            "Choose a file and enable a recording track."
        };
        let record_button = button("record", label, t, enabled)
            .bg(rgb(t.accent))
            .text_color(rgb(t.on_accent))
            .gap(px(7.))
            .when(recording, |s| {
                s.child(div().size(px(11.)).rounded(px(2.)).bg(rgb(t.on_accent)))
            })
            .when(!recording, |s| s.child(icon("capture", t.on_accent, 18.)))
            .child(label)
            .when(enabled, |s| {
                s.on_click(cx.listener(move |this, _, _, cx| {
                    let ok = unsafe { mpc_capture_record(i32::from(!recording)) } != 0;
                    this.sync(cx);
                    if !ok {
                        this.message = "Check the capture device and output file.".into();
                    }
                    cx.notify();
                }))
            });
        let footer = div()
            .flex()
            .items_center()
            .flex_none()
            .p(px(14.))
            .gap(px(12.))
            .border_t_1()
            .border_color(rgb(t.edge))
            .child(
                div()
                    .flex_1()
                    .typeset(Type::Help)
                    .text_color(rgb(t.muted))
                    .child(hint),
            )
            .child(record_button);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(tabs)
            .child(rows)
            .child(footer)
    }
    fn editor(&self, f: &Field, t: &Theme, cx: &Context<Self>) -> Div {
        let idx = f.index;
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .flex_col()
            .p(px(16.))
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        button("back", "Back", t, true)
                            .child(icon("chevron-left", t.text, 16.))
                            .on_click(cx.listener(|this, _, w, cx| this.back(w, cx))),
                    )
                    .child(div().typeset(Type::GroupHeading).child(f.label)),
            );
        if f.info.kind == CHOICE {
            body.child(
                div()
                    .id(("choices", idx as usize))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children((0..f.info.count).filter_map(|choice| {
                        let item = read(idx, choice)?;
                        let selected = choice == f.info.selected;
                        Some(
                            button(("option", choice as usize), item.value.clone(), t, true)
                                .w_full()
                                .mt(px(4.))
                                .justify_start()
                                .aria_selected(selected)
                                .child(div().flex_1().truncate().child(item.value))
                                .when(selected, |s| s.child(icon("check", t.accent, 16.)))
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.change(idx, choice, "", w, cx)
                                })),
                        )
                    })),
            )
        } else {
            body.child(
                div()
                    .p(px(10.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgb(t.accent))
                    .bg(rgb(t.raised))
                    .child(div().h(px(20.)).child(self.input.clone())),
            )
            .child(
                div().flex().justify_end().child(
                    button("apply", "Apply", t, true)
                        .bg(rgb(t.accent))
                        .text_color(rgb(t.on_accent))
                        .child("Apply")
                        .on_click(cx.listener(|this, _, w, cx| this.apply(w, cx))),
                ),
            )
        }
    }
}
fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    t: &Theme,
    enabled: bool,
) -> Stateful<Div> {
    div()
        .id(id.into())
        .role(Role::Button)
        .aria_label(label)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(36.))
        .px(px(12.))
        .rounded(px(8.))
        .bg(rgb(t.raised))
        .typeset(Type::Button)
        .border_2()
        .border_color(transparent_black())
        .when(enabled, |s| {
            s.cursor_pointer()
                .tab_index(0)
                .focus_visible(|s| s.border_color(rgb(t.accent)))
                .hover(|s| s.opacity(0.85))
        })
        .when(!enabled, |s| s.opacity(0.48))
}
impl Render for Capture {
    fn render(&mut self, _w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.store.read(cx).theme();
        use mpc_preferences::WindowBack as _;
        div()
            .id("capture-dialog")
            .on_window_back(
                cx.listener(|this, _, w, cx| {
                    if this.editor.is_some() {
                        cx.stop_propagation();
                        this.back(w, cx);
                    }
                }),
            )
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .bg(rgb(t.panel))
            .typeset(Type::Label)
            .text_color(rgb(t.text))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(52.))
                    .pl(px(18.))
                    .pr(px(8.))
                    .gap(px(10.))
                    .border_b_1()
                    .border_color(rgb(t.edge))
                    .child(icon("capture", t.accent, 20.))
                    .child(div().typeset(Type::WindowTitle).child("Capture"))
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .window_control_area(WindowControlArea::Drag),
                    )
                    .child(
                        button("close", "Close capture", t, true)
                            .w(px(42.))
                            .hover(|s| s.bg(rgb(0xb42336)))
                            .child(icon("close", t.text, 17.))
                            .on_click(|_, w, _| w.remove_window()),
                    ),
            )
            .child(if cfg!(feature = "blood-backend") {
                #[cfg(feature = "blood-backend")]
                { self.blood_controls(t, cx) }
                #[cfg(not(feature = "blood-backend"))]
                { self.idle(t, cx) }
            } else if let Some(f) = &self.editor {
                self.editor(f, t, cx)
            } else if matches!(self.status.0, READY | RECORDING) {
                self.controls(t, cx)
            } else {
                self.idle(t, cx)
            })
            .when(!self.message.is_empty(), |s| {
                s.child(
                    div()
                        .flex_none()
                        .px(px(18.))
                        .py(px(12.))
                        .typeset(Type::Help)
                        .text_color(rgb(t.accent))
                        .child(self.message.clone()),
                )
            })
    }
}

#[cfg(feature = "blood-backend")]
#[derive(Default)]
struct BloodCapture {
    selection: mpc_blood_ui::capture_ui::Selection,
    devices: Vec<(String, String, bool)>,
    picking: bool,
}

#[cfg(feature = "blood-backend")]
impl BloodCapture {
    fn current() -> Self {
        use mpc_blood_ui::capture_ui::Source;
        let mut this = Self::default();
        if let (Some(input), Some(output)) = (read(0, -1), read(1, -1)) {
            let source = if input.label == "Device input" && input.value.starts_with("video=") {
                let id = &input.value[6..];
                Source::Device { id: id.into(), video: true }
            } else if input.label == "Device input" && input.value.starts_with("audio=") {
                let id = &input.value[6..];
                Source::Device { id: id.into(), video: false }
            } else {
                Source::File(input.value.into())
            };
            this.selection.source = Some(source);
            this.selection.destination = Some(output.value.into());
        }
        this
    }
}

#[cfg(feature = "blood-backend")]
#[repr(C)]
struct BloodFileType { label: *const u16, pattern: *const u16 }
#[cfg(feature = "blood-backend")]
unsafe extern "C" {
    fn mpc_pick_paths(owner: isize, title: *const u16, initial: *const u16, history: i32, multiple: i32, types: *const BloodFileType, count: u32, context: *mut std::ffi::c_void, visit: extern "C" fn(*mut std::ffi::c_void, *const u16, usize)) -> i32;
    fn mpc_copy_pick(owner: isize, name: *const u16, tracks: i32, context: *mut std::ffi::c_void, visit: unsafe extern "C" fn(*mut std::ffi::c_void, *const u16)) -> i32;
}

#[cfg(feature = "blood-backend")]
fn blood_pick(owner: isize, save: bool) -> Result<Option<std::path::PathBuf>, String> {
    use std::{ffi::c_void, os::windows::ffi::OsStringExt, path::PathBuf};
    extern "C" fn receive(ctx: *mut c_void, path: *const u16, len: usize) {
        unsafe { *ctx.cast::<Vec<u16>>() = std::slice::from_raw_parts(path, len).to_vec(); }
    }
    unsafe extern "C" fn receive_save(ctx: *mut c_void, path: *const u16) {
        let mut len = 0;
        unsafe { while *path.add(len) != 0 { len += 1; } }
        receive(ctx, path, len);
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut path = Vec::<u16>::new();
    let result = unsafe {
        if save {
            mpc_copy_pick(owner, wide("capture.mkv").as_ptr(), 1, (&raw mut path).cast(), receive_save)
        } else {
            let label = wide("All files"); let pattern = wide("*.*");
            let filter = BloodFileType { label: label.as_ptr(), pattern: pattern.as_ptr() };
            mpc_pick_paths(owner, wide("Choose input file").as_ptr(), std::ptr::null(), 0, 0, &filter, 1, (&raw mut path).cast(), receive)
        }
    };
    match result {
        0 => Ok(None),
        1 if !path.is_empty() => Ok(Some(PathBuf::from(std::ffi::OsString::from_wide(&path)))),
        _ => Err("The file picker could not open.".into()),
    }
}

#[cfg(feature = "blood-backend")]
impl Capture {
    fn blood_apply(&mut self, cx: &mut Context<Self>) {
        let result = self.blood.selection.apply(state().0 == RECORDING);
        self.sync(cx);
        match result {
            Ok(_) => self.message.clear(),
            Err(error) => self.message = error,
        }
        cx.notify();
    }
    fn blood_pick(&mut self, w: &Window, cx: &mut Context<Self>, save: bool) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if self.blood.picking || state().0 == RECORDING { return; }
        let Ok(RawWindowHandle::Win32(hwnd)) = HasWindowHandle::window_handle(w).map(|h| h.as_raw()) else {
            self.message = "The player window is unavailable.".into(); cx.notify(); return;
        };
        let owner = hwnd.hwnd.get();
        let Ok(dialog) = std::thread::Builder::new().spawn(move || blood_pick(owner, save)) else {
            self.message = "Could not start the file picker.".into(); cx.notify(); return;
        };
        self.blood.picking = true; cx.notify();
        cx.spawn(async move |weak, cx| {
            while !dialog.is_finished() { cx.background_executor().timer(Duration::from_millis(50)).await; }
            let result = dialog.join().unwrap_or_else(|_| Err("The file picker closed unexpectedly.".into()));
            let _ = weak.update(cx, |this, cx| {
                this.blood.picking = false;
                match result {
                    Ok(Some(path)) => {
                        if state().0 == RECORDING {this.message="Recording is in progress.".into();cx.notify();return;}
                        if state().0 == READY {
                            use std::os::windows::ffi::OsStrExt;
                            let wide:Vec<u16>=path.as_os_str().encode_wide().chain([0]).collect();
                            if unsafe {mpc_capture_change(if save {1}else{0},-1,wide.as_ptr())} != 0 {
                                this.blood.selection=BloodCapture::current().selection;
                                this.message.clear();this.sync(cx);
                            } else {let error=this.engine.status();this.message=if error.is_empty(){"Could not change capture file.".into()}else{error};}
                        } else {
                            if save { this.blood.selection.destination = Some(path); }
                            else { this.blood.selection.source = Some(mpc_blood_ui::capture_ui::Source::File(path)); }
                            this.blood_apply(cx);
                        }
                    }
                    Ok(None) => (),
                    Err(error) => this.message = error,
                }
                cx.notify();
            });
        }).detach();
    }
    fn blood_controls(&self, t: &Theme, cx: &Context<Self>) -> Div {
        use mpc_blood_ui::capture_ui::Source;
        let recording = self.status.0 == RECORDING;
        let enabled = !recording && !self.blood.picking;
        let source = match &self.blood.selection.source {
            Some(Source::File(path)) => path.display().to_string(),
            Some(Source::Device { id, video }) => format!("{}: {id}", if *video { "Video" } else { "Audio" }),
            None => "Choose a device or input file".into(),
        };
        let destination = self.blood.selection.destination.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "Choose a new output file".into());
        let status = if recording { "Recording" } else if self.status.0 == READY && self.status.1 { "Ready" } else if self.status.0 == READY { "Choose a new destination or available source" } else { "Choose a source and destination" };
        let tabs=div().flex().gap(px(4.)).children(["Input","Video","Audio","File"].into_iter().enumerate().map(|(i,label)| {
            let selected=self.tab==i as i32;
            button(("blood-tab",i),label,t,true).flex_1().when(selected,|s|s.bg(rgb(t.accent).opacity(0.15)).text_color(rgb(t.accent)))
                .child(label).on_click(cx.listener(move |this,_,_,cx|{this.tab=i as i32;cx.notify();}))
        }));
        let content=match self.tab {
            0=>div().flex().flex_col().gap(px(8.))
                .child(div().text_color(rgb(t.muted)).child(format!("Source: {source}")))
                .child(div().flex().gap(px(8.))
                    .child(button("input-file", "Choose input file", t, enabled).child("Choose input file").when(enabled, |s| s.on_click(cx.listener(|this, _, w, cx| this.blood_pick(w, cx, false)))))
                    .child(button("devices", "Find devices", t, enabled).child("Find devices").when(enabled, |s| s.on_click(cx.listener(|this, _, _, cx| {
                        match mpc_blood_ui::capture_ui::Selection::devices() { Ok(devices) => { this.blood.devices = devices; this.message = if this.blood.devices.is_empty() { "No capture devices found.".into() } else { String::new() }; }, Err(e) => this.message = e }
                        cx.notify();
                    })))))
                .child(div().id("blood-capture-devices").children(self.blood.devices.iter().enumerate().map(|(i,(id,name,video))| {
                    let (id,video)=(id.clone(),*video);
                    button(("blood-device",i),format!("Select {name}"),t,enabled).w_full().mt(px(4.)).child(format!("{}: {name}",if video {"Video"}else{"Audio"})).when(enabled,|s|s.on_click(cx.listener(move |this,_,_,cx| {
                        this.blood.selection.source=Some(Source::Device{id:id.clone(),video});this.blood_apply(cx);
                    })))
                }))),
            3=>{
                let container=read(2,-1);
                div().flex().flex_col().gap(px(8.))
                    .child(div().text_color(rgb(t.muted)).child(format!("Destination: {destination}")))
                    .child(button("output-file", "Choose destination", t, enabled).child("Choose destination").when(enabled, |s| s.on_click(cx.listener(|this, _, w, cx| this.blood_pick(w, cx, true)))))
                    .children(container.into_iter().flat_map(|field| (0..field.info.count).filter_map(move |i|read(2,i)).map(move |choice| {
                        let index=choice.info.selected;let n=choice.value.clone();
                        (index,n)
                    }).enumerate()).map(|(i,(selected,name))| {
                        let active=selected==i as i32;
                        button(("blood-container",i),format!("Container: {name}"),t,enabled).when(active,|s|s.bg(rgb(t.accent).opacity(0.15)).text_color(rgb(t.accent)))
                            .child(name).when(enabled,|s|s.on_click(cx.listener(move |this,_,_,cx| {
                                if unsafe{mpc_capture_change(2,i as i32,std::ptr::null())}!=0 {this.blood.selection=BloodCapture::current().selection;this.message.clear();this.sync(cx);}
                                else {let error=this.engine.status();this.message=if error.is_empty(){"Could not change container.".into()}else{error};}cx.notify();
                            })))
                    }))
            },
            _=>div().child("Streams are copied from the selected source; encoding and preview settings are not available."),
        };
        div().flex().flex_col().flex_1().min_h_0().p(px(14.)).gap(px(8.))
            .child(div().child(format!("Status: {status}")))
            .child(tabs)
            .child(div().id("blood-capture-content").flex_1().min_h_0().overflow_y_scroll().child(content))
            .child(button("record-blood", if recording { "Stop recording" } else { "Record" }, t, self.status.1 && !self.blood.picking)
                .child(if recording { "Stop recording" } else { "Record" })
                .when(self.status.1 && !self.blood.picking, |s| s.on_click(cx.listener(move |this, _, _, cx| {
                    if unsafe { mpc_capture_record(i32::from(!recording)) } == 0 { this.message = "Could not change recording state. Check the source and output file.".into(); }
                    this.sync(cx); cx.notify();
                }))))
    }
}
