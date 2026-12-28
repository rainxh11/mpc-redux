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
}
impl Capture {
    fn sync(&mut self, cx: &mut Context<Self>) {
        let next = state();
        if self.status != next {
            self.status = next;
            self.editor = None;
            self.message.clear();
            cx.notify();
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
        div()
            .id("capture-dialog")
            .on_mouse_up(
                MouseButton::Navigate(NavigationDirection::Back),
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
            .child(if let Some(f) = &self.editor {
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
