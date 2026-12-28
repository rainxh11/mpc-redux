//! Active DirectShow graph. The native snapshot is confined to the player
//! apartment. GPUI only holds owned copies of its descriptions and values.
use super::{APP_NAME, Input, Store, Theme, panels::icon};
use crate::backend::label;
use gpui::{prelude::*, *};
use mpc_preferences::switch_row;
use mpc_typography::{Type, Typeset};
use std::ffi::c_void;

#[repr(C)]
#[derive(Default)]
struct FilterInfo {
    name: *const u16,
    clsid: *const u16,
    family: *const u16,
    owned: i32,
    properties: i32,
}

#[repr(C)]
#[derive(Default)]
struct RowInfo {
    id: *const u16,
    group: *const u16,
    name: *const u16,
    help: *const u16,
    disabled: *const u16,
    value: *const u16,
    factory: *const u16,
    kind: i32,
    count: i32,
}

unsafe extern "C" {
    fn mpc_active_open() -> i32;
    fn mpc_active_filter(index: i32, out: *mut FilterInfo) -> i32;
    fn mpc_active_select(index: i32) -> i32;
    fn mpc_active_row(index: i32, out: *mut RowInfo) -> i32;
    fn mpc_active_choice(row: i32, choice: i32) -> *const u16;
    fn mpc_active_set(id: *const u16, value: *const u16) -> i32;
    fn mpc_active_pins(
        index: i32,
        context: *mut c_void,
        visit: unsafe extern "C" fn(*mut c_void, *const u16, i32, *const u16, *const u16),
    ) -> i32;
    fn mpc_active_external_properties(index: i32, owner: isize) -> i32;
    fn mpc_active_error() -> *const u16;
    fn mpc_active_close();
}

struct Filter {
    name: String,
    clsid: String,
    family: String,
    vendor_pages: bool,
}

struct Pin {
    name: String,
    input: bool,
    peer: String,
    media: String,
}

impl Pin {
    fn direction(&self) -> &'static str {
        if self.input { "Input" } else { "Output" }
    }
    fn connection(&self) -> &str {
        if self.peer.is_empty() {
            "Not connected"
        } else {
            &self.peer
        }
    }
    fn report(&self) -> String {
        format!(
            "{} · {}\r\n{}\r\n{}",
            self.direction(),
            self.name,
            self.connection(),
            self.media
        )
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Kind {
    Toggle,
    Number,
    Choice,
    Text,
    Decimal,
    Button,
    Confirm,
}

struct Control {
    id: String,
    group: String,
    name: String,
    help: String,
    disabled: String,
    value: String,
    factory: String,
    kind: Kind,
    choices: Vec<String>,
}

impl Control {
    fn display(&self) -> &str {
        match self.kind {
            Kind::Choice => self
                .value
                .parse::<usize>()
                .ok()
                .and_then(|n| self.choices.get(n))
                .map_or("Unavailable", String::as_str),
            Kind::Button | Kind::Confirm => "Run",
            _ if self.value.is_empty() => "Edit",
            _ => &self.value,
        }
    }
    fn matches(&self, query: &str) -> bool {
        query.is_empty()
            || [&self.name[..], &self.group, &self.help, self.display()]
                .iter()
                .any(|value| value.to_lowercase().contains(query))
    }
}

fn last_error() -> String {
    // SAFETY: the native snapshot retains its error until the next call.
    let message = unsafe { label(mpc_active_error()) };
    if message.is_empty() {
        "The filter is unavailable. Refresh the graph and try again.".into()
    } else {
        message
    }
}

fn graph() -> Result<Vec<Filter>, String> {
    // SAFETY: copy all borrowed UTF-16 strings before the next snapshot.
    unsafe {
        let count = mpc_active_open();
        if count < 0 {
            return Err(last_error());
        }
        (0..count)
            .map(|i| {
                let mut raw = FilterInfo::default();
                if mpc_active_filter(i, &mut raw) == 0 {
                    return Err(last_error());
                }
                Ok(Filter {
                    name: label(raw.name),
                    clsid: label(raw.clsid),
                    family: label(raw.family),
                    vendor_pages: raw.owned == 0 && raw.properties != 0,
                })
            })
            .collect()
    }
}

fn controls(filter: usize) -> Result<Vec<Control>, String> {
    // SAFETY: selection validates the snapshot's graph identity. The catalog
    // remains valid until another selection, mutation or close on this STA.
    unsafe {
        let count = mpc_active_select(filter as i32);
        if count < 0 {
            return Err(last_error());
        }
        (0..count)
            .map(|i| {
                let mut info = RowInfo::default();
                if mpc_active_row(i, &mut info) == 0 {
                    return Err(last_error());
                }
                let kind = match info.kind {
                    0 => Kind::Toggle,
                    1 => Kind::Number,
                    2 => Kind::Choice,
                    3 => Kind::Text,
                    4 => Kind::Decimal,
                    5 => Kind::Button,
                    6 => Kind::Confirm,
                    _ => return Err("Unsupported filter setting.".into()),
                };
                let group = label(info.group);
                Ok(Control {
                    id: label(info.id),
                    name: label(info.name),
                    help: label(info.help),
                    disabled: label(info.disabled),
                    group: group.rsplit(" › ").next().unwrap_or_default().to_owned(),
                    value: label(info.value),
                    factory: label(info.factory),
                    kind,
                    choices: (0..info.count)
                        .map(|j| label(mpc_active_choice(i, j)))
                        .collect(),
                })
            })
            .collect()
    }
}

fn pins(filter: usize) -> Result<Vec<Pin>, String> {
    unsafe extern "C" fn visit(
        ctx: *mut c_void,
        name: *const u16,
        direction: i32,
        peer: *const u16,
        media: *const u16,
    ) {
        // SAFETY: this synchronous visitor receives the stack borrow below.
        // Media descriptions may be temporary and must be copied here.
        unsafe {
            (*ctx.cast::<Vec<Pin>>()).push(Pin {
                name: label(name),
                input: direction == 0,
                peer: label(peer),
                media: label(media).replace('\r', ""),
            });
        }
    }
    let mut pins = Vec::<Pin>::new();
    if unsafe { mpc_active_pins(filter as i32, std::ptr::from_mut(&mut pins).cast(), visit) } == 0 {
        Err(last_error())
    } else {
        Ok(pins)
    }
}

fn write(id: &str, value: &str) -> Result<(), String> {
    if id.contains('\0') || value.contains('\0') {
        return Err("Remove the null character before applying this value.".into());
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    // SAFETY: both terminated buffers live through the synchronous call.
    if unsafe { mpc_active_set(wide(id).as_ptr(), wide(value).as_ptr()) } == 0 {
        Err(last_error())
    } else {
        Ok(())
    }
}

// Only one manager may own the native catalog, even when several commands
// arrive before GPUI has constructed the first window.
#[derive(Default)]
struct Opening {
    pending: bool,
    target: Option<usize>,
}
impl Global for Opening {}

pub(super) fn open(
    store: Entity<Store>,
    player: &Window,
    cx: &mut App,
    filter: Option<usize>,
) -> anyhow::Result<()> {
    let owner = Store::dialog_owner(player).capture(cx);
    if let Some(handle) = cx.windows().iter().find_map(|w| w.downcast::<Manager>()) {
        handle.update(cx, |this, w, cx| {
            owner.attach(w, cx);
            this.refresh(filter, w, cx);
            w.activate_window();
        })?;
        return Ok(());
    }
    let opening = cx.default_global::<Opening>();
    opening.target = filter;
    if std::mem::replace(&mut opening.pending, true) {
        return Ok(());
    }
    let options = WindowOptions {
        display_id: owner.display_id,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            owner.display_id,
            size(px(910.), px(620.)),
            cx,
        ))),
        window_min_size: Some(size(px(650.), px(420.))),
        titlebar: Some(TitlebarOptions {
            title: Some("Active filters".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    let task = mpc_preferences::open_dialog(cx, options, move |w, cx| {
        owner.attach(w, cx);
        let index = cx.default_global::<Opening>().target.take();
        cx.new(|cx| Manager::new(store, index, w, cx))
    });
    cx.spawn(async move |cx| {
        let result = task.await;
        cx.update(|cx| cx.default_global::<Opening>().pending = false);
        result.map(|_| ())
    })
    .detach_and_log_err(cx);
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Pane {
    Settings,
    Pins,
    Edit(usize),
    Pin(usize),
}

struct Manager {
    store: Entity<Store>,
    focus: FocusHandle,
    value: Entity<Input>,
    query: Entity<Input>,
    filters: Vec<Filter>,
    selected: usize,
    rows: Vec<Control>,
    pins: Vec<Pin>,
    pane: Pane,
    list_scroll: UniformListScrollHandle,
    body: ScrollHandle,
    detail: ScrollHandle,
    error: Option<String>,
    copied: bool,
}

impl Manager {
    fn new(
        store: Entity<Store>,
        filter: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let value = cx.new(Input::new);
        let query = cx.new(Input::new);
        let theme = store.read(cx).theme().clone();
        value.update(cx, |i, cx| i.set_theme(&theme, cx));
        query.update(cx, |i, cx| {
            i.set_theme(&theme, cx);
            i.set_placeholder("Search settings", cx);
        });
        cx.observe(&store, |this, store, cx| {
            let theme = store.read(cx).theme().clone();
            for field in [&this.value, &this.query] {
                field.update(cx, |i, cx| i.set_theme(&theme, cx));
            }
            cx.notify();
        })
        .detach();
        cx.observe(&query, |this, _, cx| {
            this.body.set_offset(Point::default());
            cx.notify();
        })
        .detach();
        cx.on_release(|_, _| {
            // SAFETY: the manager owns one native snapshot on the UI thread.
            unsafe {
                mpc_active_close();
            }
        })
        .detach();
        let mut this = Self {
            store,
            focus: cx.focus_handle(),
            value,
            query,
            filters: Vec::new(),
            selected: 0,
            rows: Vec::new(),
            pins: Vec::new(),
            pane: Pane::Settings,
            list_scroll: UniformListScrollHandle::new(),
            body: ScrollHandle::new(),
            detail: ScrollHandle::new(),
            error: None,
            copied: false,
        };
        this.refresh(filter, w, cx);
        this
    }

    fn refresh(&mut self, target: Option<usize>, w: &mut Window, cx: &mut Context<Self>) {
        let old = self.filters.get(self.selected);
        let snapshot = graph();
        let selected = snapshot.as_ref().ok().and_then(|filters| {
            if let Some(index) = target {
                return (index < filters.len()).then_some(index);
            }
            old.and_then(|old| {
                filters
                    .iter()
                    .position(|f| f.name == old.name && f.clsid == old.clsid)
            })
            .or_else(|| {
                filters.iter().position(|f| {
                    !matches!(f.family.as_str(), "External filter" | "Built-in filter")
                })
            })
        });
        match snapshot {
            Ok(filters) => {
                self.filters = filters;
                self.select(selected.unwrap_or(0), w, cx);
                if target.is_some() && selected.is_none() {
                    self.error = Some("The requested filter is no longer in the graph.".into());
                }
            }
            Err(message) => {
                self.filters.clear();
                self.rows.clear();
                self.pins.clear();
                self.error = Some(message);
                self.pane = Pane::Settings;
                w.focus(&self.focus, cx);
            }
        }
        cx.notify();
    }

    fn select(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        self.copied = false;
        self.rows.clear();
        self.pins.clear();
        self.pane = Pane::Settings;
        self.selected = index;
        self.body = ScrollHandle::new();
        self.query.update(cx, |i, cx| i.reset(String::new(), cx));
        if let Some(filter) = self.filters.get(index) {
            self.list_scroll
                .scroll_to_item(index, ScrollStrategy::Nearest);
            match controls(index) {
                Ok(rows) => {
                    self.rows = rows;
                    if self.rows.is_empty() && !filter.vendor_pages {
                        self.show_pins();
                    }
                }
                Err(message) => self.error = Some(message),
            }
        }
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn show_pins(&mut self) {
        self.pane = Pane::Pins;
        self.body = ScrollHandle::new();
        match pins(self.selected) {
            Ok(data) => self.pins = data,
            Err(message) => {
                self.pins.clear();
                self.error = Some(message);
            }
        }
    }

    fn tab(&mut self, show_pins: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        self.copied = false;
        if show_pins {
            self.show_pins();
        } else {
            self.pane = Pane::Settings;
            self.body = ScrollHandle::new();
            match controls(self.selected) {
                Ok(rows) => self.rows = rows,
                Err(message) => {
                    self.rows.clear();
                    self.error = Some(message);
                }
            }
        }
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.pane = match self.pane {
            Pane::Pin(_) => Pane::Pins,
            _ => Pane::Settings,
        };
        self.error = None;
        self.copied = false;
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn edit(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(index) else {
            return;
        };
        if !row.disabled.is_empty() {
            return;
        }
        match row.kind {
            Kind::Toggle => {
                let next = if row.value == "1" { "0" } else { "1" };
                self.apply(index, next, w, cx);
                return;
            }
            Kind::Button => {
                self.apply(index, "", w, cx);
                return;
            }
            Kind::Choice | Kind::Confirm => w.focus(&self.focus, cx),
            _ => {
                self.value.update(cx, |field, cx| {
                    field.set_placeholder(row.name.clone(), cx);
                    field.reset(row.value.clone(), cx);
                });
                w.focus(&self.value.read(cx).focus.clone(), cx);
            }
        }
        self.pane = Pane::Edit(index);
        self.detail = ScrollHandle::new();
        self.error = None;
        cx.notify();
    }

    fn submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Pane::Edit(i) = self.pane else {
            return;
        };
        let mut value = self.value.read(cx).content.clone();
        match self.rows[i].kind {
            Kind::Confirm => value.clear(),
            Kind::Text => {}
            Kind::Number | Kind::Decimal => value = value.trim().to_owned(),
            _ => return,
        }
        self.apply(i, &value, w, cx);
    }

    fn apply(&mut self, i: usize, value: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(i) else {
            return;
        };
        if !row.disabled.is_empty() {
            return;
        }
        if let Err(message) = write(&row.id, value) {
            self.error = Some(message);
            cx.notify();
            return;
        }
        self.back(w, cx);
        // A toggle can change the availability and value of several controls.
        match controls(self.selected) {
            Ok(rows) => self.rows = rows,
            Err(message) => {
                self.rows.clear();
                self.error = Some(message);
            }
        }
    }

    fn vendor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self
            .filters
            .get(self.selected)
            .is_some_and(|f| f.vendor_pages)
        {
            return;
        }
        // Call the provider after ending the GPUI update. The vendor dialog
        // may run a nested message loop, including focus and repaint events.
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let Ok(RawWindowHandle::Win32(handle)) =
            HasWindowHandle::window_handle(w).map(|h| h.as_raw())
        else {
            self.error = Some("Could not get the Active filters window handle.".into());
            cx.notify();
            return;
        };
        let owner = handle.hwnd.get();
        let index = self.selected;
        let filter = &self.filters[index];
        let identity = (filter.clsid.clone(), filter.name.clone());
        cx.spawn_in(w, async move |weak, cx| {
            let Some(view) = weak.upgrade() else {
                return;
            };
            if !cx
                .update(|_, cx| {
                    let this = view.read(cx);
                    this.selected == index
                        && this.filters.get(index).is_some_and(|filter| {
                            filter.vendor_pages
                                && filter.clsid == identity.0
                                && filter.name == identity.1
                        })
                })
                .unwrap_or(false)
            {
                return;
            }
            // SAFETY: on the player apartment, the bridge revalidates graph membership
            // and retains the selected filter until the provider returns.
            let error = (unsafe { mpc_active_external_properties(index as i32, owner) } == 0)
                .then(last_error);
            let _ = cx.update(|w, cx| {
                view.update(cx, |this, cx| {
                    if let Some(message) = error {
                        this.error = Some(message);
                        cx.notify();
                    } else {
                        this.refresh(None, w, cx);
                    }
                })
            });
        })
        .detach();
    }

    fn filter_list(&self) -> String {
        let names = self
            .filters
            .iter()
            .map(|f| format!("  - {}", f.name))
            .collect::<Vec<_>>()
            .join("\r\n");
        format!("{APP_NAME}\r\nFilters currently loaded:\r\n{names}")
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let text = match self.pane {
            Pane::Pin(i) => self.pins[i].report(),
            Pane::Pins => self
                .pins
                .iter()
                .map(Pin::report)
                .collect::<Vec<_>>()
                .join("\r\n\r\n"),
            _ => self.filter_list(),
        };
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.copied = true;
            cx.notify();
        }
    }

    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.key.as_str();
        let ctrl = e.keystroke.modifiers.control;
        let search = self.query.read(cx).focus.is_focused(w);
        let typing = self.value.read(cx).focus.is_focused(w);
        match key {
            "escape" if matches!(self.pane, Pane::Edit(_) | Pane::Pin(_)) => self.back(w, cx),
            "escape" if search => {
                self.query.update(cx, |i, cx| i.reset(String::new(), cx));
                w.focus(&self.focus, cx);
            }
            "escape" => w.remove_window(),
            "tab" if ctrl && !self.filters.is_empty() => {
                self.tab(!matches!(self.pane, Pane::Pins | Pane::Pin(_)), w, cx)
            }
            "tab" if e.keystroke.modifiers.shift => w.focus_prev(cx),
            "tab" => w.focus_next(cx),
            "enter" if typing && !e.is_held => self.submit(w, cx),
            "r" if ctrl && !e.is_held => self.refresh(None, w, cx),
            "f" if ctrl && self.pane == Pane::Settings && !self.rows.is_empty() => {
                w.focus(&self.query.read(cx).focus.clone(), cx)
            }
            _ if typing || search || self.filters.is_empty() => return,
            "c" if ctrl => self.copy(cx),
            "up" | "down" | "home" | "end" if matches!(self.pane, Pane::Settings | Pane::Pins) => {
                let last = self.filters.len() - 1;
                let i = match key {
                    "up" => self.selected.saturating_sub(1),
                    "down" => (self.selected + 1).min(last),
                    "home" => 0,
                    _ => last,
                };
                self.select(i, w, cx);
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }

    fn sidebar(&self, t: &Theme, cx: &Context<Self>) -> Div {
        let list = uniform_list(
            "filters",
            self.filters.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                let t = this.store.read(cx).theme();
                range
                    .map(|i| {
                        let filter = &this.filters[i];
                        let selected = this.selected == i;
                        let family = filter.family.to_lowercase();
                        let glyph = if family.contains("audio") {
                            "waveform"
                        } else if family.contains("video") {
                            "video"
                        } else if family.contains("splitter") {
                            "tracks"
                        } else {
                            "chip"
                        };
                        div().h(px(64.)).px(px(8.)).py(px(2.)).child(
                            row()
                                .id(("filter", i))
                                .size_full()
                                .gap(px(9.))
                                .px(px(10.))
                                .cursor_pointer()
                                .role(Role::Button)
                                .aria_label(filter.name.clone())
                                .aria_selected(selected)
                                .rounded(px(8.))
                                .when(selected, |d| d.bg(rgb(t.accent).opacity(0.16)))
                                .when(!selected, |d| d.hover(|s| s.bg(rgb(t.raised))))
                                .child(icon(glyph, if selected { t.accent } else { t.muted }, 18.))
                                .child(
                                    column()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(px(2.))
                                        .child(
                                            div()
                                                .typeset(Type::Navigation)
                                                .truncate()
                                                .child(filter.name.clone()),
                                        )
                                        .child(help(filter.family.clone(), t).truncate()),
                                )
                                .on_click(cx.listener(move |this, _, w, cx| this.select(i, w, cx))),
                        )
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.list_scroll)
        .flex_1()
        .min_h_0();
        column()
            .bg(rgb(t.base))
            .w(relative(0.31))
            .min_w(px(198.))
            .max_w(px(340.))
            .flex_none()
            .border_r_1()
            .border_color(rgb(t.edge))
            .py(px(10.))
            .gap(px(8.))
            .child(
                help(format!("Loaded filters · {}", self.filters.len()), t)
                    .px(px(16.))
                    .py(px(4.)),
            )
            .child(list)
    }

    fn control(&self, index: usize, r: &Control, t: &Theme, cx: &Context<Self>) -> Div {
        let disabled = !r.disabled.is_empty();
        let action = matches!(r.kind, Kind::Button | Kind::Confirm);
        let mut caption = column()
            .gap(px(2.))
            .min_w_0()
            .flex_1()
            .child(r.name.clone())
            .when(!r.help.is_empty(), |d| d.child(help(r.help.clone(), t)));
        if disabled {
            caption = caption.child(help(r.disabled.clone(), t));
        }
        let mut line = row()
            .gap(px(6.))
            .pr(px(8.))
            .flex_none()
            .min_h(px(46.))
            .border_b_1()
            .border_color(rgb(t.text).opacity(0.11));
        if r.kind == Kind::Toggle {
            let reduce = self.store.read(cx).appearance().reduce_motion || cx.reduce_motion();
            line = line.child(
                switch_row(
                    ("toggle", index),
                    r.name.clone(),
                    caption,
                    r.value == "1",
                    disabled,
                    reduce,
                    t,
                )
                .flex_1()
                .min_w_0()
                .when(!disabled, |d| {
                    d.on_click(cx.listener(move |this, _, w, cx| this.edit(index, w, cx)))
                }),
            );
        } else {
            line = line.pl(px(12.)).py(px(6.)).child(caption).child(
                button(("option", index), r.name.clone(), t)
                    .bg(rgb(t.raised))
                    .max_w(relative(0.49))
                    .aria_value(r.display().to_owned())
                    .text_color(rgb(t.accent))
                    .child(div().truncate().min_w_0().child(r.display().to_owned()))
                    .when(!action, |d| {
                        d.child(icon(
                            if r.kind == Kind::Choice {
                                "chevron-right"
                            } else {
                                "edit"
                            },
                            t.muted,
                            14.,
                        ))
                    })
                    .when(disabled, |d| d.opacity(0.45).cursor_not_allowed())
                    .when(!disabled, |d| {
                        d.on_click(cx.listener(move |this, _, w, cx| this.edit(index, w, cx)))
                    }),
            );
        }
        if !action && !disabled && r.value != r.factory {
            line = line.child(
                button(("reset", index), format!("Reset {}", r.name), t)
                    .w(px(32.))
                    .px(px(0.))
                    .flex_none()
                    .child(icon("reset", t.muted, 15.))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        let value = this.rows[index].factory.clone();
                        this.apply(index, &value, w, cx);
                    })),
            );
        }
        line
    }

    fn settings(&self, t: &Theme, cx: &Context<Self>) -> Div {
        let filter = &self.filters[self.selected];
        let mut body = column().flex_none().gap(px(14.));
        if filter.vendor_pages {
            body = body.child(
                column()
                    .gap(px(8.))
                    .items_start()
                    .child(help(
                        "This filter provides its own configuration window.",
                        t,
                    ))
                    .child(
                        button("vendor", "Open filter properties", t)
                            .bg(rgb(t.accent).opacity(0.16))
                            .child(icon("properties", t.accent, 16.))
                            .child("Open filter properties")
                            .on_click(cx.listener(|this, _, w, cx| this.vendor(w, cx))),
                    ),
            );
        }
        let query = self.query.read(cx).content.trim().to_lowercase();
        let mut groups: Vec<(&str, Vec<Div>)> = Vec::new();
        for (index, setting) in self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.matches(&query))
        {
            let label = if setting.group.is_empty() {
                "Settings"
            } else {
                &setting.group
            };
            let control = self.control(index, setting, t, cx);
            if let Some((_, controls)) = groups.last_mut().filter(|(name, _)| *name == label) {
                controls.push(control);
            } else {
                groups.push((label, vec![control]));
            }
        }
        if groups.is_empty() && !filter.vendor_pages {
            let hint = if query.is_empty() {
                "This filter exposes no editable settings. Select Pins to inspect its connections."
            } else {
                "No matching settings."
            };
            body = body.child(help(hint, t));
        }
        body.children(groups.into_iter().map(|(name, controls)| {
            column()
                .flex_none()
                .bg(rgb(t.raised).opacity(0.38))
                .rounded(px(10.))
                .child(
                    div()
                        .typeset(Type::GroupHeading)
                        .px(px(12.))
                        .py(px(9.))
                        .child(name.to_owned()),
                )
                .children(controls)
        }))
    }

    fn edit_view(&self, index: usize, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        let r = &self.rows[index];
        let mut view = column()
            .flex_none()
            .gap(px(12.))
            .child(div().typeset(Type::GroupHeading).child(r.name.clone()))
            .when(!r.help.is_empty(), |d| d.child(help(r.help.clone(), t)));
        if r.kind == Kind::Choice {
            return view.children(r.choices.iter().enumerate().map(|(i, choice)| {
                let checked = r.value == i.to_string();
                button(("choice", i), choice.clone(), t)
                    .justify_between()
                    .aria_selected(checked)
                    .when(checked, |d| d.bg(rgb(t.accent).opacity(0.16)))
                    .child(div().flex_1().child(choice.clone()))
                    .when(checked, |d| d.child(icon("check", t.accent, 16.)))
                    .on_click(
                        cx.listener(move |this, _, w, cx| this.apply(index, &i.to_string(), w, cx)),
                    )
            }));
        }
        if r.kind == Kind::Confirm {
            view = view.child(help("Apply this action to the active filter?", t));
        } else {
            view = view.child(field(&self.value, false, t, w, cx));
        }
        view.child(
            row()
                .justify_end()
                .gap(px(8.))
                .child(
                    button("cancel", "Cancel", t)
                        .child("Cancel")
                        .on_click(cx.listener(|this, _, w, cx| this.back(w, cx))),
                )
                .child(
                    button("apply", "Apply", t)
                        .text_color(rgb(t.accent))
                        .bg(rgb(t.accent).opacity(0.16))
                        .child("Apply")
                        .on_click(cx.listener(|this, _, w, cx| this.submit(w, cx))),
                ),
        )
    }

    fn pin_list(&self, t: &Theme, cx: &Context<Self>) -> Div {
        column()
            .flex_none()
            .gap(px(8.))
            .when(self.pins.is_empty(), |d| {
                d.child(help("No pins available for this filter.", t))
            })
            .children(self.pins.iter().enumerate().map(|(i, p)| {
                button(("pin", i), format!("{} {}", p.direction(), p.name), t)
                    .bg(rgb(t.raised).opacity(0.55))
                    .min_h(px(62.))
                    .gap(px(10.))
                    .child(icon(
                        if p.input { "arrow-down" } else { "arrow-up" },
                        t.accent,
                        16.,
                    ))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(format!(
                                "{} · {}",
                                p.direction(),
                                p.name
                            )))
                            .child(help(p.connection().to_owned(), t).truncate()),
                    )
                    .child(icon("chevron-right", t.muted, 16.))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.pane = Pane::Pin(i);
                        this.copied = false;
                        this.detail = ScrollHandle::new();
                        w.focus(&this.focus, cx);
                        cx.notify();
                    }))
            }))
    }

    fn panel(&self, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        let current = &self.filters[self.selected];
        let detail = matches!(self.pane, Pane::Pin(_) | Pane::Edit(_));
        let mut panel = column()
            .min_h_0()
            .min_w_0()
            .flex_1()
            .px(px(18.))
            .pt(px(14.))
            .gap(px(10.))
            .child(
                column()
                    .gap(px(3.))
                    .flex_none()
                    .child(div().typeset(Type::WindowTitle).child(current.name.clone()))
                    .child(help(current.clsid.clone(), t).truncate()),
            );
        let mut bar = row().gap(px(8.)).flex_none();
        if detail {
            bar = bar.child(
                button("back", "Back", t)
                    .child(icon("chevron-left", t.text, 16.))
                    .child("Back")
                    .on_click(cx.listener(|this, _, w, cx| this.back(w, cx))),
            );
        } else {
            bar = bar.children([("Settings", false), ("Pins", true)].into_iter().map(
                |(name, is_pin)| {
                    let active = (self.pane == Pane::Pins) == is_pin;
                    button(name, name, t)
                        .aria_selected(active)
                        .child(name)
                        .when(active, |d| {
                            d.text_color(rgb(t.accent)).bg(rgb(t.accent).opacity(0.16))
                        })
                        .on_click(cx.listener(move |this, _, w, cx| this.tab(is_pin, w, cx)))
                },
            ));
            if self.pane == Pane::Settings && !self.rows.is_empty() {
                bar = bar.child(field(&self.query, true, t, w, cx).flex_1());
            }
        }
        let content = match self.pane {
            Pane::Settings => self.settings(t, cx),
            Pane::Edit(i) => self.edit_view(i, t, w, cx),
            Pane::Pins => self.pin_list(t, cx),
            Pane::Pin(i) => {
                let pin = &self.pins[i];
                column()
                    .flex_none()
                    .gap(px(8.))
                    .child(div().typeset(Type::GroupHeading).child(format!(
                        "{} · {}",
                        pin.direction(),
                        pin.name
                    )))
                    .child(help(pin.connection().to_owned(), t))
                    .child(
                        div()
                            .typeset(Type::ChapterTime)
                            .whitespace_normal()
                            .p(px(12.))
                            .bg(rgb(t.base))
                            .rounded(px(8.))
                            .child(if pin.media.is_empty() {
                                "No media type reported.".to_owned()
                            } else {
                                pin.media.clone()
                            }),
                    )
            }
        };
        panel = panel.child(bar);
        panel.child(
            column()
                .id("filter-details")
                .min_h_0()
                .flex_1()
                .pb(px(16.))
                .overflow_y_scroll()
                .track_scroll(if detail { &self.detail } else { &self.body })
                .child(content),
        )
    }
}

fn row() -> Div {
    div().flex().items_center()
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
fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, t: &Theme) -> Stateful<Div> {
    row()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .tab_index(0)
        .typeset(Type::Button)
        .justify_center()
        .min_h(px(36.))
        .px(px(10.))
        .gap(px(6.))
        .rounded(px(8.))
        .cursor_pointer()
        .border_2()
        .border_color(transparent_black())
        .focus_visible(|s| s.border_color(rgb(t.accent)))
        .hover(|s| s.bg(rgb(t.text).opacity(0.09)))
        .active(|s| s.bg(rgb(t.text).opacity(0.15)))
}
fn field(input: &Entity<Input>, search: bool, t: &Theme, w: &Window, cx: &App) -> Div {
    row()
        .h(px(36.))
        .min_w_0()
        .px(px(10.))
        .gap(px(7.))
        .bg(rgb(t.raised))
        .rounded(px(8.))
        .border_1()
        .border_color(rgb(if input.read(cx).focus.is_focused(w) {
            t.accent
        } else {
            t.edge
        }))
        .when(search, |d| d.child(icon("search", t.muted, 16.)))
        .child(div().h(px(20.)).flex_1().min_w_0().child(input.clone()))
}

impl Render for Manager {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.store.read(cx).theme();
        let copy = match self.pane {
            _ if self.copied => "Copied",
            Pane::Pin(_) => "Copy pin",
            Pane::Pins => "Copy pins",
            _ => "Copy list",
        };
        let can_copy = if self.pane == Pane::Pins {
            !self.pins.is_empty()
        } else {
            !self.filters.is_empty()
        };
        let header = row()
            .h(px(52.))
            .flex_none()
            .px(px(10.))
            .gap(px(6.))
            .border_b_1()
            .border_color(rgb(t.edge))
            .child(
                row()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag)
                    .gap(px(10.))
                    .pl(px(8.))
                    .child(icon("chip", t.accent, 20.))
                    .child(div().typeset(Type::WindowTitle).child("Active filters")),
            )
            .when(can_copy, |d| {
                d.child(
                    button("copy", copy, t)
                        .child(icon(
                            if self.copied { "check" } else { "layers" },
                            t.accent,
                            16.,
                        ))
                        .child(copy)
                        .on_click(cx.listener(|this, _, _, cx| this.copy(cx))),
                )
            })
            .when(matches!(self.pane, Pane::Pin(_) | Pane::Pins), |d| {
                d.child(
                    button("copy-graph", "Copy filter list", t)
                        .child("Copy list")
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(this.filter_list()));
                            this.copied = false;
                            cx.notify();
                        })),
                )
            })
            .child(
                button("refresh", "Refresh filters", t)
                    .child(icon("replay", t.text, 16.))
                    .child("Refresh")
                    .on_click(cx.listener(|this, _, w, cx| this.refresh(None, w, cx))),
            )
            .child(
                button("close", "Close active filters", t)
                    .w(px(40.))
                    .child(icon("close", t.text, 17.))
                    .on_click(|_, w, _| w.remove_window()),
            );
        column()
            .id("active-filters")
            .on_mouse_up(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, w, cx| {
                    if this.pane != Pane::Settings {
                        cx.stop_propagation();
                        this.back(w, cx);
                    }
                }),
            )
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .size_full()
            .overflow_hidden()
            .bg(rgb(t.panel))
            .text_color(rgb(t.text))
            .typeset(Type::Label)
            .child(header)
            .when_some(self.error.as_ref(), |d, message| {
                d.child(
                    row()
                        .flex_none()
                        .px(px(16.))
                        .py(px(6.))
                        .gap(px(10.))
                        .bg(rgb(t.raised))
                        .child(icon("warning", t.accent, 16.))
                        .child(div().flex_1().child(message.clone()))
                        .child(button("dismiss", "Dismiss", t).child("Dismiss").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.error = None;
                                cx.notify();
                            }),
                        )),
                )
            })
            .when(self.filters.is_empty(), |d| {
                d.child(
                    column()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .gap(px(10.))
                        .child(icon("chip", t.accent, 28.))
                        .child(div().typeset(Type::WindowTitle).child("No active filters"))
                        .child(help(
                            "Open media in the player, then refresh this window.",
                            t,
                        )),
                )
            })
            .when(!self.filters.is_empty(), |d| {
                d.child(
                    row()
                        .flex_1()
                        .min_h_0()
                        .items_stretch()
                        .child(self.sidebar(t, cx))
                        .child(self.panel(t, w, cx)),
                )
            })
    }
}
