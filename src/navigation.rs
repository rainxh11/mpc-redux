//! Saved digital TV and radio services. The navigation window never starts a
//! graph or changes its frequency until the user explicitly requests it.
use super::{Backend, Input, Page, Store, Theme, panels::icon, tuner};
use crate::backend::label;
use gpui::{prelude::*, *};
use mpc_typography::{Type, Typeset};
use std::{ffi::c_void, rc::Rc, time::Duration};

#[repr(C)]
#[derive(Default, Clone, Copy, PartialEq, Debug)]
struct ChannelKey {
    pref: i32,
    frequency: u32,
    service: u32,
    transport: u32,
    network: u32,
}

#[repr(C)]
#[derive(Default, PartialEq)]
struct Reception {
    ready: i32,
    scanning: i32,
    progress: i32,
    current: i32,
    signal: i32,
    strength: i32,
    quality: i32,
}

impl Reception {
    fn live(&self) -> bool {
        self.ready == 1 && self.scanning == 0
    }

    fn description(&self) -> String {
        if self.scanning != 0 {
            return format!("Scanning frequencies   ·   {}%", self.progress);
        }
        match self.ready {
            0 => {
                "Open the digital tuner to watch or listen. This replaces current playback.".into()
            }
            2 => "Choose a digital tuner in device settings to play saved channels.".into(),
            1 if self.signal == -1 => "Digital tuner connected".into(),
            1 => {
                let state = match self.signal {
                    2 => "Signal locked",
                    1 => "Acquiring signal",
                    _ => "No signal",
                };
                let strength = self.strength;
                let unit = if (0..=100).contains(&strength) {
                    "%"
                } else {
                    ""
                };
                format!(
                    "{state}    ·    Strength {strength}{unit}    ·    Quality {}%",
                    self.quality
                )
            }
            _ => "Waiting for playback to finish switching…".into(),
        }
    }
}

#[repr(C)]
struct RawAudio {
    language: *const u16,
    pid: u32,
    codec: i32,
}

#[repr(C)]
struct RawStation {
    key: ChannelKey,
    name: *const u16,
    number: i32,
    radio: i32,
    encrypted: i32,
    guide: i32,
    selected: i32,
    count: i32,
    tracks: *const RawAudio,
}

type GuideCallback =
    extern "C" fn(*mut c_void, *const u16, *const u16, *const u16, *const u16, *const u16);

unsafe extern "C" {
    fn mpc_navigation_visible(visible: i32);
    fn mpc_navigation_auto_show() -> i32;
    fn mpc_navigation_read(
        out: *mut Reception,
        context: *mut c_void,
        visit: extern "C" fn(*mut c_void, *const RawStation),
    );
    fn mpc_navigation_tune(key: *const ChannelKey) -> i32;
    fn mpc_navigation_audio(key: *const ChannelKey, index: i32, pid: u32) -> i32;
    fn mpc_navigation_guide(
        key: *const ChannelKey,
        context: *mut c_void,
        visit: GuideCallback,
    ) -> i32;
}

#[derive(Default, PartialEq)]
struct Station {
    key: ChannelKey,
    name: String,
    number: i32,
    radio: bool,
    encrypted: bool,
    guide: bool,
    selected: i32,
    tracks: Vec<(u32, String)>,
}

#[derive(Default, PartialEq)]
struct Snapshot {
    status: Reception,
    stations: Vec<Station>,
}

impl Snapshot {
    fn read() -> Self {
        extern "C" fn visit(context: *mut c_void, station: *const RawStation) {
            // Native names and track arrays are valid only during this callback.
            let (stations, s) = unsafe { (&mut *context.cast::<Vec<Station>>(), &*station) };
            let tracks = unsafe { std::slice::from_raw_parts(s.tracks, s.count as usize) };
            let name = unsafe { label(s.name) };
            stations.push(Station {
                key: s.key,
                name: if name.is_empty() {
                    format!("Service {}", s.key.service)
                } else {
                    name
                },
                number: if s.number > 0 {
                    s.number
                } else {
                    s.key.pref.saturating_add(1)
                },
                radio: s.radio != 0,
                encrypted: s.encrypted != 0,
                guide: s.guide != 0,
                selected: s.selected,
                tracks: tracks
                    .iter()
                    .enumerate()
                    .map(|(i, track)| {
                        let mut name = unsafe { label(track.language) };
                        if name.is_empty() {
                            name = format!("Audio {}", i + 1);
                        }
                        name.push_str(match track.codec {
                            2 => "   ·   MPEG",
                            3 => "   ·   AC-3",
                            4 => "   ·   E-AC-3",
                            _ => "",
                        });
                        (track.pid, name)
                    })
                    .collect(),
            });
        }
        let mut result = Self::default();
        // Both output borrows end synchronously before returning to GPUI.
        unsafe {
            mpc_navigation_read(
                &mut result.status,
                (&mut result.stations as *mut Vec<Station>).cast(),
                visit,
            )
        };
        result
    }

    fn current(&self) -> Option<&Station> {
        self.stations
            .iter()
            .find(|s| s.key.pref == self.status.current)
    }

    fn filter(&self, radio: bool, query: &str) -> Vec<usize> {
        let query = query.trim().to_lowercase();
        self.stations
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                (s.radio == radio
                    && (query.is_empty()
                        || s.name.to_lowercase().contains(&query)
                        || s.number.to_string().starts_with(&query)
                        || s.key.frequency.to_string().contains(&query)))
                .then_some(i)
            })
            .collect()
    }
}

enum View {
    Channels,
    Audio,
    Guide([String; 5]),
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Request {
    Toggle,
    Device,
}

#[derive(Default)]
enum Opening {
    #[default]
    Idle,
    Pending(Request),
    Cancelled,
}
impl Global for Opening {}

impl Opening {
    // Only the first request starts a GPUI task. A manual toggle can still
    // cancel it while a batch of native commands is being drained.
    fn begin(&mut self, request: Request) -> bool {
        match (&*self, request) {
            (Self::Idle, _) => {
                *self = Self::Pending(request);
                return true;
            }
            (Self::Pending(_), Request::Toggle) => *self = Self::Cancelled,
            (Self::Cancelled, Request::Toggle) => *self = Self::Pending(Request::Toggle),
            (_, Request::Device) => {}
        }
        false
    }

    fn finish(&mut self, device_enabled: bool) -> bool {
        match std::mem::take(self) {
            Self::Pending(Request::Toggle) => true,
            Self::Pending(Request::Device) => device_enabled,
            _ => false,
        }
    }
}

pub(super) fn open(
    request: Request,
    store: Entity<Store>,
    engine: Rc<Backend>,
    player: &Window,
    cx: &mut App,
) -> anyhow::Result<()> {
    if request == Request::Device && unsafe { mpc_navigation_auto_show() } == 0 {
        return Ok(());
    }
    if let Some(window) = cx.windows().iter().find_map(|w| w.downcast::<Navigation>()) {
        window.update(cx, |this, w, cx| match request {
            Request::Toggle => w.remove_window(),
            Request::Device => this.poll(cx),
        })?;
        return Ok(());
    }
    let opening = cx.default_global::<Opening>();
    if !opening.begin(request) {
        if matches!(opening, Opening::Cancelled) {
            unsafe { mpc_navigation_visible(0) };
        }
        return Ok(());
    }
    let owner = Store::dialog_owner(player).capture(cx);
    let min = size(px(444.), px(386.));
    let mut initial = size(px(516.), px(608.));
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
            title: Some("Channels".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    let task = mpc_preferences::open_dialog(cx, options, move |w, cx| {
        owner.attach(w, cx);
        cx.new(|cx| Navigation::new(store, engine, w, cx))
    });
    cx.spawn(async move |cx| {
        if let Err(e) = task.await {
            cx.update(|cx| *cx.default_global::<Opening>() = Opening::Idle);
            return Err(e);
        }
        Ok(())
    })
    .detach_and_log_err(cx);
    Ok(())
}

struct Navigation {
    _closed: Option<Subscription>,
    store: Entity<Store>,
    engine: Rc<Backend>,
    focus: FocusHandle,
    search: Entity<Input>,
    data: Snapshot,
    radio: bool,
    rows: Vec<usize>,
    scroll: UniformListScrollHandle,
    view: View,
    error: String,
}

impl Navigation {
    fn new(
        store: Entity<Store>,
        engine: Rc<Backend>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        let search = cx.new(Input::new);
        let theme = store.read(cx).theme().clone();
        search.update(cx, |input, cx| {
            input.set_theme(&theme, cx);
            input.set_placeholder("Find a channel", cx);
        });
        cx.observe(&store, |this, store, cx| {
            let theme = store.read(cx).theme().clone();
            this.search
                .update(cx, |input, cx| input.set_theme(&theme, cx));
            cx.notify();
        })
        .detach();
        cx.observe(&search, |this, _, cx| {
            this.refilter(cx);
            cx.notify();
        })
        .detach();
        cx.spawn_in(w, async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(1000))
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
        // Only an explicit close should disable future device auto-show.
        // GPUI also drops open tool windows during application shutdown.
        let closed = if cx
            .default_global::<Opening>()
            .finish(unsafe { mpc_navigation_auto_show() != 0 })
        {
            unsafe { mpc_navigation_visible(1) };
            let id = w.window_handle().window_id();
            Some(cx.on_window_closed(move |_, closed| {
                if closed == id {
                    unsafe { mpc_navigation_visible(0) };
                }
            }))
        } else {
            w.remove_window();
            None
        };
        let data = Snapshot::read();
        let radio = data.current().map_or_else(
            || !data.stations.is_empty() && data.stations.iter().all(|s| s.radio),
            |s| s.radio,
        );
        let mut this = Self {
            _closed: closed,
            store,
            engine,
            focus,
            search,
            data,
            radio,
            rows: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            view: View::Channels,
            error: String::new(),
        };
        this.refilter(cx);
        this
    }

    fn refilter(&mut self, cx: &App) {
        self.rows = self.data.filter(self.radio, &self.search.read(cx).content);
        self.scroll = UniformListScrollHandle::new();
        if let Some(i) = self
            .rows
            .iter()
            .position(|&n| self.data.stations[n].key.pref == self.data.status.current)
        {
            self.scroll.scroll_to_item(i, ScrollStrategy::Nearest);
        }
    }

    fn poll(&mut self, cx: &mut Context<Self>) {
        let data = Snapshot::read();
        if data == self.data {
            return;
        }
        let new_channel = data.current().map(|s| s.key) != self.data.current().map(|s| s.key);
        let refresh = new_channel || data.stations != self.data.stations;
        if new_channel || !data.status.live() {
            self.view = View::Channels;
        }
        if new_channel && let Some(active) = data.current() {
            self.radio = active.radio;
        }
        if data.status.ready != self.data.status.ready
            || data.status.scanning != self.data.status.scanning
        {
            self.error.clear();
        }
        self.data = data;
        if refresh {
            self.refilter(cx);
        }
        cx.notify();
    }

    fn back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.view = View::Channels;
        self.error.clear();
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn tune(&mut self, key: ChannelKey, w: &mut Window, cx: &mut Context<Self>) {
        self.back(w, cx);
        if unsafe { mpc_navigation_tune(&key) } == 0 {
            self.error = "Could not tune this channel. Check the signal or scan again.".into();
        }
        self.poll(cx);
    }

    fn guide(&mut self, key: ChannelKey, w: &mut Window, cx: &mut Context<Self>) {
        extern "C" fn receive(
            context: *mut c_void,
            now: *const u16,
            start: *const u16,
            duration: *const u16,
            summary: *const u16,
            next: *const u16,
        ) {
            // The strings belong to a temporary PresentFollowing on the C++ stack.
            unsafe {
                *context.cast::<[String; 5]>() =
                    [now, start, duration, summary, next].map(|ptr| label(ptr))
            };
        }
        self.back(w, cx);
        let mut info: [String; 5] = Default::default();
        if unsafe { mpc_navigation_guide(&key, (&mut info as *mut [String; 5]).cast(), receive) }
            == 0
        {
            self.error = "The broadcaster has no program information available right now.".into();
        } else {
            self.view = View::Guide(info);
        }
    }

    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.unparse(OperatingSystem::Windows);
        let toggle = self
            .store
            .read(cx)
            .snapshot()
            .shortcuts
            .iter()
            .any(|s| s.id == "1009" && s.key == key);
        let browsing = matches!(self.view, View::Channels);
        let search = self.search.read(cx).focus.clone();
        match event.keystroke.key.as_str() {
            _ if toggle && !event.is_held => w.remove_window(),
            "escape" if !browsing => self.back(w, cx),
            "escape" if !self.search.read(cx).content.is_empty() => {
                self.search.update(cx, |s, cx| s.reset(String::new(), cx))
            }
            "escape" => w.remove_window(),
            "tab" if event.keystroke.modifiers.shift => w.focus_prev(cx),
            "tab" => w.focus_next(cx),
            "f" if browsing && event.keystroke.modifiers.control => w.focus(&search, cx),
            "enter"
                if browsing
                    && search.is_focused(w)
                    && self.data.status.live()
                    && !event.is_held =>
            {
                if let Some(&n) = self.rows.first() {
                    self.tune(self.data.stations[n].key, w, cx);
                }
            }
            "up" | "down"
                if browsing
                    && self.data.status.live()
                    && !self.rows.is_empty()
                    && !event.is_held =>
            {
                let current = self
                    .rows
                    .iter()
                    .position(|&n| self.data.stations[n].key.pref == self.data.status.current);
                let last = self.rows.len() - 1;
                let index = if event.keystroke.key == "up" {
                    current.map_or(last, |i| i.saturating_sub(1))
                } else {
                    current.map_or(0, |i| (i + 1).min(last))
                };
                if current != Some(index) {
                    self.tune(self.data.stations[self.rows[index]].key, w, cx);
                }
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }

    fn station(&self, i: usize, t: &Theme, cx: &Context<Self>) -> Div {
        let station = &self.data.stations[self.rows[i]];
        let key = station.key;
        let current = key.pref == self.data.status.current;
        let live = self.data.status.live();
        row().h(px(48.)).w_full().px(px(8.)).child(
            row()
                .id(("channel", i))
                .role(Role::Button)
                .aria_label(station.name.clone())
                .aria_selected(current)
                .w_full()
                .h(px(44.))
                .px(px(10.))
                .gap(px(10.))
                .rounded(px(8.))
                .when(current, |s| s.bg(rgb(t.accent).opacity(0.12)))
                .when(live, |s| {
                    s.cursor_pointer()
                        .hover(|d| d.bg(rgb(t.raised)))
                        .on_click(cx.listener(move |this, _, w, cx| this.tune(key, w, cx)))
                })
                .child(
                    div()
                        .w(px(44.))
                        .typeset(Type::ChapterTime)
                        .text_color(rgb(if current { t.accent } else { t.muted }))
                        .child(station.number.to_string()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .typeset(Type::Navigation)
                        .child(station.name.clone()),
                )
                .when(station.encrypted, |s| s.child(help("Encrypted", t)))
                .child(
                    div()
                        .typeset(Type::ChapterTime)
                        .text_color(rgb(t.muted))
                        .child(format!("{} kHz", key.frequency)),
                )
                .child(div().size(px(16.)).when(current, |d| {
                    d.child(icon(if live { "waveform" } else { "check" }, t.accent, 16.))
                })),
        )
    }

    fn browse(&self, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        let focus = self.search.read(cx).focus.clone();
        let focused = focus.is_focused(w);
        let tabs =
            [(false, "TV", "video"), (true, "Radio", "waveform")].map(|(radio, title, symbol)| {
                let active = self.radio == radio;
                let count = self
                    .data
                    .stations
                    .iter()
                    .filter(|s| s.radio == radio)
                    .count();
                button(title, t, true)
                    .aria_selected(active)
                    .gap(px(6.))
                    .px(px(9.))
                    .when(active, |d| {
                        d.bg(rgb(t.accent).opacity(0.14)).text_color(rgb(t.accent))
                    })
                    .when(!active, |d| d.bg(transparent_black()))
                    .child(icon(symbol, if active { t.accent } else { t.muted }, 16.))
                    .child(title)
                    .child(div().typeset(Type::ChapterTime).child(count.to_string()))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.radio = radio;
                        this.refilter(cx);
                        this.back(w, cx);
                    }))
            });
        let search = row()
            .id("find-channel")
            .aria_label("Find a channel")
            .flex_1()
            .min_w_0()
            .h(px(34.))
            .gap(px(7.))
            .px(px(9.))
            .rounded(px(7.))
            .bg(rgb(t.raised))
            .border_1()
            .border_color(rgb(if focused { t.accent } else { t.edge }))
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, w, cx| w.focus(&focus, cx))
            .child(icon("search", t.muted, 15.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(20.))
                    .child(self.search.clone()),
            );
        let empty = if !self.search.read(cx).content.trim().is_empty() {
            "No channels match this search."
        } else if self.radio {
            "No radio stations saved."
        } else {
            "No TV channels saved."
        };
        let list = uniform_list(
            "channels",
            self.rows.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                let theme = this.store.read(cx).theme();
                range.map(|i| this.station(i, theme, cx)).collect()
            }),
        )
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0();
        column()
            .flex_1()
            .min_h_0()
            .child(
                row()
                    .gap(px(6.))
                    .px(px(14.))
                    .h(px(58.))
                    .children(tabs)
                    .child(search),
            )
            .child(
                column()
                    .flex_1()
                    .min_h_0()
                    .py(px(6.))
                    .bg(rgb(t.base))
                    .border_t_1()
                    .border_b_1()
                    .border_color(rgb(t.edge))
                    .when(!self.rows.is_empty(), |s| s.child(list))
                    .when(self.rows.is_empty(), |s| {
                        s.items_center()
                            .justify_center()
                            .gap(px(8.))
                            .child(icon(
                                if self.radio { "waveform" } else { "video" },
                                t.muted,
                                24.,
                            ))
                            .child(help(empty, t))
                            .when(self.data.stations.is_empty(), |s| {
                                s.child(help("Use Scan to find local broadcasts.", t))
                            })
                    }),
            )
    }

    fn detail(&self, t: &Theme, cx: &Context<Self>) -> Div {
        let mut content = column()
            .id("channel-details")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .bg(rgb(t.base))
            .p(px(16.))
            .gap(px(10.));
        if let Some(s) = self.data.current() {
            let key = s.key;
            match &self.view {
                View::Audio => {
                    content =
                        content.children(s.tracks.iter().enumerate().map(|(i, (pid, title))| {
                            let selected = i as i32 == s.selected;
                            let pid = *pid;
                            row()
                                .id(("audio-track", i))
                                .tab_index(0)
                                .role(Role::Button)
                                .aria_selected(selected)
                                .aria_label(title.clone())
                                .rounded(px(8.))
                                .px(px(12.))
                                .gap(px(9.))
                                .h(px(42.))
                                .bg(rgb(t.panel))
                                .cursor_pointer()
                                .hover(|d| d.bg(rgb(t.raised)))
                                .border_1()
                                .border_color(transparent_black())
                                .focus_visible(|d| d.border_color(rgb(t.accent)))
                                .child(
                                    div()
                                        .size(px(16.))
                                        .when(selected, |d| d.child(icon("check", t.accent, 16.))),
                                )
                                .child(div().flex_1().min_w_0().truncate().child(title.clone()))
                                .child(help(format!("PID {pid}"), t))
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    if unsafe { mpc_navigation_audio(&key, i as i32, pid) } != 0 {
                                        this.back(w, cx);
                                    } else {
                                        this.error = "Unable to switch to this audio track.".into();
                                        cx.notify();
                                    }
                                    this.poll(cx);
                                }))
                        }));
                }
                View::Guide([now, start, duration, summary, next]) => {
                    let time = [start, duration]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .cloned()
                        .collect::<Vec<_>>()
                        .join("   ·   ");
                    content = content
                        .when(!now.is_empty(), |s| {
                            s.child(help("Now", t))
                                .child(div().typeset(Type::GroupHeading).child(now.clone()))
                        })
                        .when(!time.is_empty(), |s| s.child(help(time, t)))
                        .when(!summary.is_empty(), |s| s.child(summary.clone()))
                        .when(!next.is_empty(), |s| {
                            s.child(help("Next", t).mt(px(8.)))
                                .child(div().typeset(Type::GroupHeading).child(next.clone()))
                        });
                }
                View::Channels => {}
            }
        }
        column()
            .flex_1()
            .min_h_0()
            .child(
                row()
                    .px(px(14.))
                    .gap(px(10.))
                    .h(px(58.))
                    .child(
                        button("Back to channels", t, true)
                            .child(icon("chevron-left", t.text, 16.))
                            .child("Back")
                            .on_click(cx.listener(|this, _, w, cx| this.back(w, cx))),
                    )
                    .child(div().typeset(Type::GroupHeading).child(
                        if matches!(self.view, View::Audio) {
                            "Audio tracks"
                        } else {
                            "Program information"
                        },
                    )),
            )
            .child(content)
    }

    fn footer(&self, t: &Theme, cx: &Context<Self>) -> Div {
        let status = &self.data.status;
        let mut footer = column().flex_none().px(px(16.)).py(px(12.)).gap(px(8.));
        if status.live()
            && let Some(s) = self.data.current()
        {
            let key = s.key;
            let tracks = !s.tracks.is_empty();
            footer = footer.child(
                row()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .typeset(Type::GroupHeading)
                            .child(s.name.clone()),
                    )
                    .child(
                        button("Audio tracks", t, tracks)
                            .child(icon("volume", t.text, 16.))
                            .child("Audio")
                            .when(tracks, |d| {
                                d.on_click(cx.listener(|this, _, w, cx| {
                                    this.back(w, cx);
                                    this.view = View::Audio;
                                }))
                            }),
                    )
                    .child(
                        button("Program information", t, s.guide)
                            .child(icon("about", t.text, 16.))
                            .child("Info")
                            .when(s.guide, |d| {
                                d.on_click(
                                    cx.listener(move |this, _, w, cx| this.guide(key, w, cx)),
                                )
                            }),
                    ),
            );
        }
        footer = footer.child(help(status.description(), t));
        if status.scanning == 0 && matches!(status.ready, 0 | 2) {
            footer = footer.child(
                row()
                    .gap(px(8.))
                    .child(
                        button("Device settings", t, true)
                            .child(icon("settings", t.text, 16.))
                            .child("Device settings")
                            .on_click(cx.listener(|this, _, w, cx| {
                                let snapshot = this.engine.settings(true);
                                this.store
                                    .update(cx, |store, cx| store.replace(snapshot, cx));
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
                    .when(status.ready == 0, |d| {
                        d.child(
                            button("Open device", t, true)
                                .bg(rgb(t.accent))
                                .text_color(rgb(t.on_accent))
                                .child("Open device")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.poll(cx);
                                    if this.data.status.ready == 0 && this.data.status.scanning == 0
                                    {
                                        this.error.clear();
                                        this.engine.command(802);
                                        this.poll(cx);
                                        if this.data.status.ready == 0 {
                                            this.error = this.engine.status();
                                        }
                                        cx.notify();
                                    }
                                })),
                        )
                    }),
            );
        }
        footer.when(!self.error.is_empty(), |d| {
            d.child(help(self.error.clone(), t).text_color(rgb(t.accent)))
        })
    }
}

fn row() -> Div {
    div().flex().flex_none().items_center()
}

fn column() -> Div {
    div().flex().flex_col()
}

fn help(text: impl Into<SharedString>, t: &Theme) -> Div {
    div()
        .typeset(Type::Help)
        .text_color(rgb(t.muted))
        .child(text.into())
}

fn button(label: &'static str, t: &Theme, enabled: bool) -> Stateful<Div> {
    row()
        .id(label)
        .role(Role::Button)
        .aria_label(label)
        .justify_center()
        .typeset(Type::Button)
        .gap(px(6.))
        .h(px(34.))
        .px(px(10.))
        .bg(rgb(t.raised))
        .rounded(px(8.))
        .border_1()
        .border_color(transparent_black())
        .when(enabled, |d| {
            d.tab_index(0)
                .cursor_pointer()
                .hover(|s| s.opacity(0.84))
                .focus_visible(|s| s.border_color(rgb(t.accent)))
        })
        .when(!enabled, |d| d.opacity(0.5).cursor_not_allowed())
}

impl Render for Navigation {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.store.read(cx).theme();
        let header = row()
            .h(px(52.))
            .pl(px(16.))
            .pr(px(8.))
            .gap(px(8.))
            .border_b_1()
            .border_color(rgb(t.edge))
            .child(icon("network", t.accent, 19.))
            .child(div().typeset(Type::WindowTitle).child("Channels"))
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(
                button("Tuner scan", t, true)
                    .child(icon("search", t.text, 16.))
                    .child("Scan")
                    .on_click(cx.listener(|this, _, w, cx| {
                        if let Err(e) = tuner::open(this.store.clone(), this.engine.clone(), w, cx)
                        {
                            this.error = e.to_string();
                            cx.notify();
                        }
                    })),
            )
            .child(
                button("Close channels", t, true)
                    .bg(transparent_black())
                    .hover(|d| d.bg(rgb(0xb42336)))
                    .child(icon("close", t.text, 17.))
                    .on_click(|_, w, _| w.remove_window()),
            );
        column()
            .id("navigation")
            .on_mouse_up(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, w, cx| {
                    if !matches!(this.view, View::Channels) {
                        cx.stop_propagation();
                        this.back(w, cx);
                    }
                }),
            )
            .size_full()
            .overflow_hidden()
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .typeset(Type::Label)
            .bg(rgb(t.panel))
            .text_color(rgb(t.text))
            .child(header)
            .child(if matches!(self.view, View::Channels) {
                self.browse(t, w, cx)
            } else {
                self.detail(t, cx)
            })
            .child(self.footer(t, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn device_requests_coalesce_and_recheck_visibility_before_opening() {
        let mut opening = Opening::default();
        assert!(opening.begin(Request::Device));
        assert!(!opening.begin(Request::Device));
        assert!(!opening.finish(false));
        assert!(opening.begin(Request::Device));
        assert!(opening.finish(true));
        assert!(opening.begin(Request::Toggle));
        assert!(!opening.begin(Request::Device));
        assert!(opening.finish(false));
    }

    #[test]
    fn pending_device_show_respects_later_manual_toggles() {
        let mut opening = Opening::default();
        assert!(opening.begin(Request::Device));
        assert!(!opening.begin(Request::Toggle));
        assert!(!opening.begin(Request::Device));
        assert!(!opening.finish(true));
        assert!(opening.begin(Request::Device));
        assert!(!opening.begin(Request::Toggle));
        assert!(!opening.begin(Request::Toggle));
        assert!(opening.finish(false));
    }

    #[test]
    fn filtered_rows_keep_the_saved_service_identity() {
        let mut data = Snapshot::default();
        for (pref, radio, name) in [
            (4, false, "News"),
            (8, true, "News radio"),
            (11, false, "Cinema"),
        ] {
            data.stations.push(Station {
                key: ChannelKey {
                    pref,
                    frequency: 474000,
                    ..Default::default()
                },
                number: pref + 1,
                radio,
                name: name.into(),
                ..Default::default()
            });
        }
        data.status.current = 8;
        assert!(data.current().unwrap().radio);
        assert_eq!(data.filter(false, "474"), [0, 2]);
        assert_eq!(data.filter(true, " news "), [1]);
        assert_eq!(data.filter(false, "12"), [2]);
        let row = data.filter(false, "CINEMA")[0];
        assert_eq!(data.stations[row].key.pref, 11);
    }

    #[test]
    fn offline_or_scanning_disables_playback_actions() {
        let mut status = Reception::default();
        assert!(!status.live());
        status.ready = 1;
        assert!(status.live());
        status.scanning = 1;
        assert!(!status.live());
    }
}
