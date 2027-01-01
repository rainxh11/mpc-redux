//! Digital channel scan. MPC's graph thread owns the BDA work, and the
//! application thread copies snapshots and explicitly commits the channel list.
use super::{Backend, Input, Page, Store, Theme, panels::icon};
use gpui::{prelude::*, *};
use mpc_typography::{Type, Typeset};
use std::{ffi::c_void, rc::Rc, time::Duration};
#[cfg(feature = "blood-backend")]
#[path = "tuner_schedule_ui.rs"]
mod schedule;

#[derive(Default)]
#[repr(C)]
struct Options {
    first: i32,
    last: i32,
    bandwidth: i32,
    offset: i32,
    use_offset: i32,
    ignore_encrypted: i32,
}

#[derive(Default, Clone, Copy, PartialEq)]
#[repr(C)]
struct Status {
    ready: i32,
    state: i32,
    frequency: i32,
    progress: i32,
    strength: i32,
    quality: i32,
    count: i32,
}

const SCANNING: i32 = 1;
const STOPPING: i32 = 2;
const STOPPED: i32 = 3;
const COMPLETE: i32 = 4;
const FAILED: i32 = 5;

impl Status {
    fn read() -> Self {
        let mut status = Self::default();
        // SAFETY: The adapter fills a fixed-size snapshot on the player thread.
        unsafe { mpc_tuner_status(&mut status) };
        status
    }

    fn busy(self) -> bool {
        matches!(self.state, SCANNING | STOPPING)
    }

    fn can_save(self) -> bool {
        self.count > 0 && matches!(self.state, STOPPED | COMPLETE)
    }
}

struct Channel {
    number: i32,
    name: String,
    frequency: u32,
    encrypted: bool,
}

unsafe extern "C" {
    fn mpc_tuner_options(out: *mut Options);
    fn mpc_tuner_status(out: *mut Status);
    fn mpc_tuner_start(options: *const Options) -> i32;
    fn mpc_tuner_stop(discard: i32);
    fn mpc_tuner_save() -> i32;
    fn mpc_tuner_channels(
        context: *mut c_void,
        visit: extern "C" fn(*mut c_void, i32, *const u16, usize, u32, i32),
    );
}

fn channels() -> Vec<Channel> {
    extern "C" fn visit(
        context: *mut c_void,
        number: i32,
        name: *const u16,
        len: usize,
        frequency: u32,
        encrypted: i32,
    ) {
        // SAFETY: Synchronous callback, with the result vector uniquely
        // borrowed and the native name valid until this call returns.
        let list = unsafe { &mut *context.cast::<Vec<Channel>>() };
        let name = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(name, len) });
        list.push(Channel {
            number,
            name,
            frequency,
            encrypted: encrypted != 0,
        });
    }
    let mut result = Vec::new();
    // SAFETY: No callback or data pointer is retained by the adapter.
    unsafe { mpc_tuner_channels((&mut result as *mut Vec<Channel>).cast(), visit) };
    result
}

fn parse(
    fields: [&str; 4],
    use_offset: bool,
    ignore_encrypted: bool,
) -> Result<Options, &'static str> {
    let positive = |s: &str| s.trim().parse::<i32>().ok().filter(|&n| n > 0);
    let first = positive(fields[0]).ok_or("Enter a positive start frequency in kHz.")?;
    let last = positive(fields[1])
        .filter(|&n| n >= first)
        .ok_or("The end frequency must be at least the start frequency.")?;
    // The BDA hardware setting in MPC's profile stores whole MHz.
    let bandwidth = positive(fields[2])
        .filter(|n| n % 1000 == 0)
        .ok_or("Use a multiple of 1000 kHz for bandwidth, such as 8000.")?;
    let offset = match fields[3].trim().parse::<i32>() {
        Ok(value) => value,
        Err(_) if !use_offset => 0,
        Err(_) => return Err("Enter a whole number for the offset."),
    };
    let delta = i64::from(offset).abs();
    if use_offset && (delta >= i64::from(first) || delta + i64::from(last) > i64::from(i32::MAX)) {
        return Err("The offset moves a frequency outside the tuning range.");
    }
    Ok(Options {
        first,
        last,
        bandwidth,
        offset,
        use_offset: use_offset.into(),
        ignore_encrypted: ignore_encrypted.into(),
    })
}

pub(super) fn open(
    store: Entity<Store>,
    engine: Rc<Backend>,
    player: &Window,
    cx: &mut App,
) -> anyhow::Result<()> {
    let owner = Store::dialog_owner(player).capture(cx);
    if let Some(handle) = cx.windows().iter().find_map(|w| w.downcast::<Tuner>()) {
        handle.update(cx, |_, w, cx| {
            owner.attach(w, cx);
            w.activate_window();
        })?;
        return Ok(());
    }
    let min = size(px(560.), px(430.));
    let mut initial = size(px(720.), px(560.));
    if let Some(display) = player.display(cx).or_else(|| cx.primary_display()) {
        let area = display.visible_bounds().size;
        initial.width = initial.width.min((area.width - px(32.)).max(min.width));
        initial.height = initial.height.min((area.height - px(32.)).max(min.height));
    }
    let options = WindowOptions {
        display_id: owner.display_id,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            owner.display_id,
            initial,
            cx,
        ))),
        window_min_size: Some(min),
        titlebar: Some(TitlebarOptions {
            title: Some("Tuner scan".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    mpc_preferences::open_dialog(cx, options, move |w, cx| {
        owner.attach(w, cx);
        cx.new(|cx| Tuner::new(store, engine, w, cx))
    })
    .detach_and_log_err(cx);
    Ok(())
}

struct Tuner {
    store: Entity<Store>,
    engine: Rc<Backend>,
    focus: FocusHandle,
    fields: [Entity<Input>; 4],
    use_offset: bool,
    ignore_encrypted: bool,
    state: Status,
    channels: Vec<Channel>,
    scroll: ScrollHandle,
    error: String,
    #[cfg(feature = "blood-backend")]
    schedule: schedule::Panel,
}

impl Drop for Tuner {
    fn drop(&mut self) {
        // Also covers Alt+F4 and application shutdown. A late tuning result
        // only sees native cancellation state, never a closed GPUI window.
        unsafe { mpc_tuner_stop(1) };
    }
}

impl Tuner {
    fn new(
        store: Entity<Store>,
        engine: Rc<Backend>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        let mut config = Options::default();
        unsafe { mpc_tuner_options(&mut config) };
        let theme = store.read(cx).theme().clone();
        let fields = [config.first, config.last, config.bandwidth, config.offset].map(|value| {
            let field = cx.new(Input::new);
            field.update(cx, |input, cx| {
                input.set_theme(&theme, cx);
                input.reset(value.to_string(), cx);
            });
            field
        });
        #[cfg(feature = "blood-backend")]
        let schedule = schedule::Panel::new(&theme,cx);
        cx.observe(&store, |this, store, cx| {
            let t = store.read(cx).theme().clone();
            for field in &this.fields {
                field.update(cx, |input, cx| input.set_theme(&t, cx));
            }
            #[cfg(feature = "blood-backend")]
            this.schedule.theme(&t,cx);
            cx.notify();
        })
        .detach();
        cx.spawn_in(w, async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                if !matches!(
                    cx.update(|_, cx| weak.update(cx, |this, cx| this.poll(cx))),
                    Ok(Ok(()))
                ) {
                    break;
                }
            }
        })
        .detach();
        Self {
            store,
            engine,
            focus,
            fields,
            use_offset: config.use_offset != 0,
            ignore_encrypted: config.ignore_encrypted != 0,
            state: Status::read(),
            channels: channels(),
            scroll: ScrollHandle::new(),
            error: String::new(),
            #[cfg(feature = "blood-backend")]
            schedule,
        }
    }

    fn poll(&mut self, cx: &mut Context<Self>) {
        #[cfg(feature = "blood-backend")]
        if self.schedule.tick() { cx.notify(); }
        let state = Status::read();
        if state != self.state {
            if state.count != self.state.count {
                self.channels = channels();
            }
            if state.ready != self.state.ready {
                self.error.clear();
            }
            self.state = state;
            cx.notify();
        }
    }

    fn start_stop(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        #[cfg(feature = "blood-backend")]
        if self.schedule.open { return; }
        self.error.clear();
        if self.state.busy() {
            unsafe { mpc_tuner_stop(0) };
        } else if self.state.ready == 1 {
            let values = self
                .fields
                .each_ref()
                .map(|field| field.read(cx).content.as_str());
            match parse(values, self.use_offset, self.ignore_encrypted) {
                Err(e) => self.error = e.into(),
                Ok(options) => {
                    // The native side takes a copy before posting to the graph.
                    if unsafe { mpc_tuner_start(&options) } == 0 {
                        self.error = "The tuner could not start a scan.".into();
                    } else {
                        self.channels.clear();
                        self.scroll = ScrollHandle::new();
                        self.state = Status::default();
                        w.focus(&self.focus, cx);
                    }
                }
            }
        }
        self.poll(cx);
        cx.notify();
    }

    fn save(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.state.can_save() {
            return;
        }
        if unsafe { mpc_tuner_save() } != 0 {
            w.remove_window();
        } else {
            self.error = "Could not save channels.".into();
            cx.notify();
        }
    }

    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        let entered =
            self.focus.is_focused(w) || self.fields.iter().any(|f| f.read(cx).focus.is_focused(w));
        match key {
            "escape" => w.remove_window(),
            "tab" if mods.shift => w.focus_prev(cx),
            "tab" => w.focus_next(cx),
            "enter" if entered && !event.is_held => self.start_stop(w, cx),
            "s" if mods.control && !event.is_held => self.save(w, cx),
            "pageup" | "pagedown" | "up" | "down" => {
                let step = if key.starts_with("page") {
                    (self.scroll.bounds().size.height - px(28.)).max(px(28.))
                } else {
                    px(32.)
                };
                let y = self.scroll.offset().y + if key.ends_with("up") { step } else { -step };
                self.scroll
                    .set_offset(point(px(0.), y.clamp(-self.scroll.max_offset().y, px(0.))));
                cx.notify();
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }

    fn form(&self, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        let busy = self.state.busy();
        let fields = [
            "Start (kHz)",
            "End (kHz)",
            "Bandwidth (kHz)",
            "Offset (kHz)",
        ];
        let values = row()
            .gap(px(12.))
            .children(fields.into_iter().enumerate().map(|(i, label)| {
                let editable = !busy && (i != 3 || self.use_offset);
                let input = &self.fields[i];
                let focus = input.read(cx).focus.clone();
                let focused = focus.is_focused(w);
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(5.))
                    .when(!editable, |d| d.opacity(0.55))
                    .child(
                        div()
                            .typeset(Type::Help)
                            .text_color(rgb(t.muted))
                            .child(label),
                    )
                    .child(
                        div()
                            .id(("tuner-input", i))
                            .aria_label(label)
                            .bg(rgb(t.raised))
                            .border_1()
                            .border_color(rgb(if focused && editable {
                                t.accent
                            } else {
                                t.edge
                            }))
                            .rounded(px(7.))
                            .px(px(9.))
                            .py(px(6.))
                            .when(editable, |s| {
                                s.cursor_text()
                                    .on_mouse_down(MouseButton::Left, move |_, w, cx| {
                                        w.focus(&focus, cx)
                                    })
                                    .child(div().h(px(20.)).child(input.clone()))
                            })
                            .when(!editable, |s| {
                                s.child(div().truncate().child(input.read(cx).content.clone()))
                            }),
                    )
            }));
        let toggles = row().gap(px(12.)).children(
            [
                ("offset", "Use an offset", self.use_offset),
                (
                    "encrypted",
                    "Ignore encrypted channels",
                    self.ignore_encrypted,
                ),
            ]
            .into_iter()
            .map(|(id, label, checked)| {
                button(id, label, t, !busy)
                    .bg(transparent_black())
                    .px(px(3.))
                    .gap(px(7.))
                    .aria_selected(checked)
                    .child(
                        div()
                            .size(px(17.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(rgb(if checked { t.accent } else { t.muted }))
                            .when(checked, |s| {
                                s.bg(rgb(t.accent)).child(icon("check", t.on_accent, 15.))
                            }),
                    )
                    .child(label)
                    .when(!busy, |s| {
                        s.on_click(cx.listener(move |this, _, w, cx| {
                            if id == "offset" {
                                this.use_offset = !this.use_offset;
                            } else {
                                this.ignore_encrypted = !this.ignore_encrypted;
                            }
                            this.error.clear();
                            w.focus(&this.focus, cx);
                            cx.notify();
                        }))
                    })
            }),
        );
        div()
            .flex()
            .flex_none()
            .flex_col()
            .pt(px(12.))
            .pb(px(6.))
            .px(px(18.))
            .gap(px(5.))
            .child(values)
            .child(toggles)
    }

    fn results(&self, t: &Theme, cx: &Context<Self>) -> Div {
        let table_row =
            |number: String, name: String, frequency: String, encryption: &'static str| {
                row()
                    .h(px(32.))
                    .px(px(18.))
                    .gap(px(12.))
                    .child(div().w(px(50.)).child(number))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .child(div().w(px(124.)).text_right().child(frequency))
                    .child(div().w(px(102.)).text_right().child(encryption))
            };
        let mut results = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(rgb(t.base))
            .border_t_1()
            .border_b_1()
            .border_color(rgb(t.edge))
            .child(
                table_row(
                    "No.".into(),
                    "Channel".into(),
                    "Frequency (kHz)".into(),
                    "Encrypted",
                )
                .bg(rgb(t.raised))
                .typeset(Type::Help)
                .text_color(rgb(t.muted)),
            );
        if self.channels.is_empty() {
            let waiting = self.state.ready != 1 && !self.state.busy();
            let message = match self.state.state {
                SCANNING => "Searching for channels…",
                STOPPING => "Stopping scan…",
                FAILED => "The tuner could not read a signal.",
                STOPPED | COMPLETE if !waiting => {
                    "No channels found. Try a different frequency range."
                }
                _ => match self.state.ready {
                    1 => "Choose a frequency range and start the scan.",
                    2 => "Select a digital tuner in Device settings.",
                    3 => "Waiting for the device…",
                    _ => "Open a digital TV tuner to scan for channels.",
                },
            };
            results = results.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(10.))
                    .text_color(rgb(t.muted))
                    .child(message)
                    .when(waiting && self.state.ready != 3, |s| {
                        s.child(
                            row()
                                .gap(px(8.))
                                .child(
                                    button("devices", "Device settings", t, true)
                                        .child("Device settings")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            let snapshot = this.engine.settings(true);
                                            this.store.update(cx, |store, cx| {
                                                store.replace(snapshot, cx)
                                            });
                                            if let Err(e) = Store::dialog_owner(w).open_settings(
                                                this.store.clone(),
                                                Some(Page::Devices),
                                                cx,
                                            ) {
                                                this.error = e.to_string();
                                                cx.notify();
                                            }
                                        })),
                                )
                                .when(self.state.ready == 0, |s| {
                                    s.child(
                                        button("open-device", "Open device", t, true)
                                            .bg(rgb(t.accent))
                                            .text_color(rgb(t.on_accent))
                                            .child("Open device")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if Status::read().ready == 0 {
                                                    this.engine.command(802);
                                                    this.poll(cx);
                                                    if this.state.ready == 0 {
                                                        this.error = this.engine.status();
                                                        cx.notify();
                                                    }
                                                }
                                            })),
                                    )
                                }),
                        )
                    }),
            );
        } else {
            results = results.child(
                div()
                    .id("tuner-results")
                    .track_scroll(&self.scroll)
                    .overflow_y_scroll()
                    .flex_1()
                    .min_h_0()
                    .children(self.channels.iter().enumerate().map(|(index, channel)| {
                        let number = if channel.number > 0 {
                            channel.number.to_string()
                        } else {
                            index.to_string()
                        };
                        table_row(
                            number,
                            channel.name.clone(),
                            channel.frequency.to_string(),
                            if channel.encrypted { "Yes" } else { "No" },
                        )
                        .border_b_1()
                        .border_color(rgb(t.edge).opacity(0.45))
                    })),
            );
        }
        results
    }
}

fn row() -> Div {
    div().flex().flex_none().items_center()
}

fn button(id: &'static str, label: &'static str, t: &Theme, enabled: bool) -> Stateful<Div> {
    row()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .justify_center()
        .typeset(Type::Button)
        .rounded(px(8.))
        .h(px(36.))
        .px(px(12.))
        .bg(rgb(t.raised))
        .border_2()
        .border_color(transparent_black())
        .when(enabled, |s| {
            s.tab_index(0)
                .cursor_pointer()
                .hover(|s| s.opacity(0.84))
                .focus_visible(|s| s.border_color(rgb(t.accent)))
        })
        .when(!enabled, |s| s.opacity(0.5).cursor_not_allowed())
}

fn meter(label: &'static str, value: i32, t: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(px(6.))
        .child(
            row()
                .justify_between()
                .typeset(Type::Help)
                .child(div().text_color(rgb(t.muted)).child(label))
                .child(div().typeset(Type::Percentage).child(format!("{value}%"))),
        )
        .child(
            div()
                .w_full()
                .h(px(4.))
                .bg(rgb(t.edge))
                .rounded(px(2.))
                .child(
                    div()
                        .h_full()
                        .rounded(px(2.))
                        .w(relative(value as f32 / 100.))
                        .bg(rgb(t.accent)),
                ),
        )
}

impl Render for Tuner {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.store.read(cx).theme();
        let state = self.state;
        #[cfg(feature = "blood-backend")]
        let schedule_open=self.schedule.open;
        #[cfg(not(feature = "blood-backend"))]
        let schedule_open=false;
        let start = match state.state {
            SCANNING => "Stop",
            STOPPING => "Stopping…",
            _ => "Start",
        };
        let enabled = state.state == SCANNING || (!state.busy() && state.ready == 1);
        let status = match state.state {
            SCANNING => format!("{} kHz", state.frequency),
            STOPPING => "Stopping scan…".to_owned(),
            STOPPED => "Scan stopped".to_owned(),
            COMPLETE => "Scan complete".to_owned(),
            FAILED => "Scan failed".to_owned(),
            _ => "Digital TV".to_owned(),
        };
        let header = row()
            .h(px(50.))
            .pl(px(18.))
            .pr(px(8.))
            .gap(px(10.))
            .border_b_1()
            .border_color(rgb(t.edge))
            .child(icon("network", t.accent, 19.))
            .child(div().typeset(Type::WindowTitle).child("Tuner scan"))
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(
                div()
                    .typeset(Type::Help)
                    .text_color(rgb(t.muted))
                    .child(status),
            )
            .child(
                button("close", "Close tuner scan", t, true)
                    .bg(transparent_black())
                    .hover(|s| s.bg(rgb(0xb42336)))
                    .child(icon("close", t.text, 17.))
                    .on_click(|_, w, _| w.remove_window()),
            );
        let meters = row()
            .px(px(18.))
            .pb(px(16.))
            .gap(px(20.))
            .child(meter("Progress", state.progress, t))
            .child(meter("Signal strength", state.strength, t))
            .child(meter("Signal quality", state.quality, t));
        let footer = row()
            .px(px(16.))
            .py(px(12.))
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .typeset(Type::Help)
                    .text_color(rgb(t.muted))
                    .child(format!(
                        "{} {}",
                        state.count,
                        if state.count == 1 {
                            "channel"
                        } else {
                            "channels"
                        }
                    )),
            )
            .when(!schedule_open, |row| row.child(
                button("scan", start, t, enabled)
                    .bg(rgb(t.accent))
                    .text_color(rgb(t.on_accent))
                    .child(start)
                    .when(enabled, |s| {
                        s.on_click(cx.listener(|this, _, w, cx| this.start_stop(w, cx)))
                    }),
            ))
            .when(!schedule_open, |row| row.child(
                button("save", "Save channels", t, state.can_save())
                    .child("Save channels")
                    .when(state.can_save(), |s| {
                        s.on_click(cx.listener(|this, _, w, cx| this.save(w, cx)))
                    }),
            ))
            .when(cfg!(feature = "blood-backend"), |row| {
                #[cfg(feature = "blood-backend")]
                { row.child(button("schedules",if schedule_open {"Back to scan"} else {"Schedules"},t,!state.busy())
                    .child(if schedule_open {"Back to scan"} else {"Schedules"})
                    .when(!state.busy(),|button|button.on_click(cx.listener(|this,_,_,cx|{this.schedule.open=!this.schedule.open;if this.schedule.open {this.schedule.refresh();}cx.notify();})))) }
                #[cfg(not(feature = "blood-backend"))]
                { row }
            })
            .child(
                button("cancel", "Cancel", t, true)
                    .child("Cancel")
                    .on_click(|_, w, _| w.remove_window()),
            );
        div()
            .id("tuner-scan")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .typeset(Type::Label)
            .bg(rgb(t.panel))
            .text_color(rgb(t.text))
            .child(header)
            .when(!schedule_open, |root| root.child(self.form(t, w, cx)).child(meters).child(self.results(t, cx)))
            .when(schedule_open, |root| {
                #[cfg(feature = "blood-backend")]
                { root.child(self.schedule.content(t,w,cx)) }
                #[cfg(not(feature = "blood-backend"))]
                { root }
            })
            .when(!self.error.is_empty(), |s| {
                s.child(
                    div()
                        .px(px(18.))
                        .pt(px(8.))
                        .flex_none()
                        .typeset(Type::Help)
                        .text_color(rgb(t.accent))
                        .child(self.error.clone()),
                )
            })
            .child(footer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn scan_range_accepts_single_frequency_and_rejects_bad_steps_and_offsets() {
        let options = parse(["474000", "474000", "8000", "-166"], true, true).unwrap();
        assert_eq!(options.first, options.last);
        assert_eq!((options.offset, options.ignore_encrypted), (-166, 1));
        assert!(parse(["474000", "858000", "8000", ""], false, false).is_ok());
        for fields in [
            ["0", "1", "1000", "0"],
            ["2", "1", "1000", "0"],
            ["1", "2", "0", "0"],
            ["1", "2", "1500", "0"],
            ["1", "2", "8000", "-2147483648"],
            ["1", "2147483647", "8000", "1"],
        ] {
            assert!(parse(fields, true, false).is_err());
        }
    }
}
