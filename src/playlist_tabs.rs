//! Manage MPC-BE playlist and Explorer tabs by stable ID. The native bar
//! retains the playlist objects, playback state and profile filenames.
use super::{Input, Store, Theme, panels::icon};
use gpui::{prelude::*, *};
use mpc_typography::{Type, Typeset};
use std::ffi::c_void;

const TITLE: &str = "Playlist tabs";
const SELECT: u32 = 0x10009;
const NEW_LIST: u32 = 0x1000a;
const NEW_EXPLORER: u32 = 0x1000b;
const RENAME: u32 = 0x1000c;
const DELETE: u32 = 0x1000d;
const UP: u32 = 0x1000e;
const DOWN: u32 = 0x1000f;

unsafe extern "C" {
    fn mpc_playlist_tabs(
        context: *mut c_void,
        visit: unsafe extern "C" fn(*mut c_void, u32, u32, usize, *const u16),
    ) -> i32;
    fn mpc_playlist_tab_change(action: u32, id: u32, name: *const u16) -> i32;
    fn mpc_playlist_navigate(id: u32) -> i32;
}

pub(super) fn navigate(id: u32) -> bool {
    unsafe { mpc_playlist_navigate(id) != 0 }
}

struct Tab {
    id: u32,
    name: String,
    explorer: bool,
    count: usize,
}

#[derive(Default)]
struct Tabs {
    rows: Vec<Tab>,
    active: usize,
    playlist: String,
    explorer: String,
}

impl Tabs {
    fn load() -> Self {
        unsafe extern "C" fn visit(
            context: *mut c_void,
            id: u32,
            flags: u32,
            count: usize,
            name: *const u16,
        ) {
            // Names are borrowed only for this synchronous callback.
            let tabs = unsafe { &mut *context.cast::<Tabs>() };
            let name = unsafe { crate::backend::label(name) };
            match flags {
                NEW_LIST => tabs.playlist = name,
                NEW_EXPLORER => tabs.explorer = name,
                _ => {
                    if flags & 1 != 0 {
                        tabs.active = tabs.rows.len();
                    }
                    tabs.rows.push(Tab {
                        id,
                        name,
                        explorer: flags & 2 != 0,
                        count,
                    });
                }
            }
        }
        let mut tabs = Self::default();
        if unsafe { mpc_playlist_tabs((&raw mut tabs).cast(), visit) } == 0 {
            return Self::default();
        }
        tabs
    }

    fn enabled(&self, action: u32) -> bool {
        match action {
            NEW_LIST | NEW_EXPLORER => !self.rows.is_empty(),
            RENAME | DELETE => self.active > 0,
            UP => self.active > 1,
            DOWN => self.active > 0 && self.active + 1 < self.rows.len(),
            _ => false,
        }
    }
}

pub(super) fn open(command: u32, store: Entity<Store>, player: &Window, cx: &mut App) {
    let owner = Store::dialog_owner(player).capture(cx);
    if let Some(handle) = cx.windows().iter().find_map(|w| w.downcast::<Manager>())
        && handle
            .update(cx, |this, w, cx| {
                owner.attach(w, cx);
                if this.mode == SELECT || command != SELECT {
                    this.reload(w, cx);
                    this.start(command, w, cx);
                }
                w.activate_window();
            })
            .is_ok()
    {
        return;
    }
    let options = WindowOptions {
        display_id: owner.display_id,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            owner.display_id,
            size(px(640.), px(428.)),
            cx,
        ))),
        window_min_size: Some(size(px(520.), px(306.))),
        titlebar: Some(TitlebarOptions {
            title: Some(TITLE.into()),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    mpc_preferences::open_dialog(cx, options, move |w, cx| {
        owner.attach(w, cx);
        cx.new(|cx| Manager::new(store, command, w, cx))
    })
    .detach_and_log_err(cx);
}

struct Manager {
    store: Entity<Store>,
    focus: FocusHandle,
    name: Entity<Input>,
    tabs: Tabs,
    mode: u32,
    scroll: ScrollHandle,
    error: Option<&'static str>,
}

impl Manager {
    fn new(store: Entity<Store>, command: u32, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(Input::new);
        let theme = store.read(cx).theme().clone();
        name.update(cx, |field, cx| {
            field.set_theme(&theme, cx);
            field.set_placeholder("Tab name", cx);
        });
        cx.observe(&store, |this, store, cx| {
            let theme = store.read(cx).theme().clone();
            this.name.update(cx, |f, cx| f.set_theme(&theme, cx));
            cx.notify();
        })
        .detach();
        cx.observe_window_activation(w, |this, w, cx| {
            if w.is_window_active() && this.mode == SELECT {
                this.reload(w, cx);
            }
        })
        .detach();
        let mut this = Self {
            store,
            name,
            focus: cx.focus_handle().tab_stop(true),
            tabs: Tabs::default(),
            mode: SELECT,
            scroll: ScrollHandle::new(),
            error: None,
        };
        this.reload(w, cx);
        this.start(command, w, cx);
        this
    }

    fn reload(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.tabs = Tabs::load();
        self.mode = SELECT;
        self.error = None;
        if !self.tabs.rows.is_empty() {
            self.scroll.scroll_to_item(self.tabs.active);
        }
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn start(&mut self, action: u32, w: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.enabled(action) {
            return;
        }
        let tab = &self.tabs.rows[self.tabs.active];
        let initial = match action {
            UP | DOWN => {
                self.change(action, tab.id, "", w, cx);
                return;
            }
            NEW_LIST => self.tabs.playlist.clone(),
            NEW_EXPLORER => self.tabs.explorer.clone(),
            RENAME => tab.name.clone(),
            DELETE => String::new(),
            _ => return,
        };
        self.mode = action;
        self.error = None;
        if action == DELETE {
            w.focus(&self.focus, cx);
        } else {
            self.name.update(cx, |i, cx| i.reset(initial, cx));
            w.focus(&self.name.read(cx).focus.clone(), cx);
        }
        cx.notify();
    }

    fn change(&mut self, action: u32, id: u32, name: &str, w: &mut Window, cx: &mut Context<Self>) {
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let result = unsafe { mpc_playlist_tab_change(action, id, name.as_ptr()) };
        self.reload(w, cx);
        self.error = match result {
            1 => None,
            -1 => Some("The active playlist changed. Select a tab and try again."),
            _ => Some("Could not update the playlist tabs."),
        };
    }

    fn submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.rows.get(self.tabs.active) else {
            return;
        };
        let name = if self.mode == DELETE {
            String::new()
        } else {
            let value = self.name.read(cx).content.trim().to_owned();
            if value.is_empty() || value.contains(char::is_control) || value.contains([';', '|']) {
                self.error = Some("Enter a name without semicolons or vertical bars.");
                w.focus(&self.name.read(cx).focus.clone(), cx);
                cx.notify();
                return;
            }
            value
        };
        self.change(self.mode, tab.id, &name, w, cx);
    }

    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let mods = e.keystroke.modifiers;
        let key = e.keystroke.key.as_str();
        match key {
            "tab" if mods.shift => w.focus_prev(cx),
            "tab" => w.focus_next(cx),
            "escape" if self.mode == SELECT => w.remove_window(),
            "escape" => self.reload(w, cx),
            "enter" if self.name.read(cx).focus.is_focused(w) && !e.is_held => self.submit(w, cx),
            _ if self.mode != SELECT => return,
            "n" if mods.control => {
                self.start(if mods.shift { NEW_EXPLORER } else { NEW_LIST }, w, cx)
            }
            "f2" => self.start(RENAME, w, cx),
            "delete" if !e.is_held => self.start(DELETE, w, cx),
            "up" | "down" if mods.control => self.start(if key == "up" { UP } else { DOWN }, w, cx),
            "up" | "down" | "home" | "end" => {
                let next = match key {
                    "up" => self.tabs.active.saturating_sub(1),
                    "down" => self.tabs.active + 1,
                    "home" => 0,
                    _ => self.tabs.rows.len().saturating_sub(1),
                };
                if let Some(tab) = self.tabs.rows.get(next) {
                    self.change(SELECT, tab.id, "", w, cx);
                }
            }
            "enter" if self.focus.is_focused(w) && !e.is_held => w.remove_window(),
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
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
fn button(label: &'static str, enabled: bool, t: &Theme) -> Stateful<Div> {
    row()
        .id(label)
        .role(Role::Button)
        .aria_label(label)
        .typeset(Type::Button)
        .h(px(34.))
        .px(px(10.))
        .gap(px(6.))
        .rounded(px(8.))
        .bg(rgb(t.raised))
        .border_2()
        .border_color(transparent_black())
        .when(enabled, |b| {
            b.tab_index(0)
                .cursor_pointer()
                .focus_visible(|s| s.border_color(rgb(t.accent)))
                .hover(|s| s.bg(rgb(t.text).opacity(0.09)))
                .active(|s| s.bg(rgb(t.text).opacity(0.15)))
        })
        .when(!enabled, |b| b.opacity(0.45).cursor_not_allowed())
}

impl Manager {
    fn command(
        &self,
        action: u32,
        label: &'static str,
        t: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let enabled = self.tabs.enabled(action);
        button(label, enabled, t)
            .when(action == NEW_LIST, |b| b.child(icon("plus", t.text, 16.)))
            .when(action == NEW_EXPLORER, |b| {
                b.child(icon("folder", t.text, 16.))
            })
            .child(label)
            .when(enabled, |b| {
                b.on_click(cx.listener(move |this, _, w, cx| this.start(action, w, cx)))
            })
    }

    fn list(&self, t: &Theme, cx: &Context<Self>) -> Div {
        column()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id("tab-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .p(px(12.))
                    .bg(rgb(t.base))
                    .when(self.tabs.rows.is_empty(), |d| {
                        d.child(help("No playlist tabs available.", t))
                    })
                    .children(self.tabs.rows.iter().enumerate().map(|(i, tab)| {
                        let id = tab.id;
                        let active = i == self.tabs.active;
                        let kind = if tab.explorer { "Explorer" } else { "Playlist" };
                        let count = format!(
                            "{} {}",
                            tab.count,
                            if tab.count == 1 { "item" } else { "items" }
                        );
                        row()
                            .id(("tab", id as usize))
                            .h(px(46.))
                            .gap(px(10.))
                            .px(px(12.))
                            .rounded(px(8.))
                            .role(Role::Button)
                            .aria_selected(active)
                            .aria_label(format!("{} · {kind} · {count}", tab.name))
                            .cursor_pointer()
                            .when(active, |b| {
                                b.bg(rgb(t.accent).opacity(0.16)).text_color(rgb(t.accent))
                            })
                            .when(!active, |b| b.hover(|s| s.bg(rgb(t.text).opacity(0.09))))
                            .child(icon(
                                if tab.explorer { "folder" } else { "playlist" },
                                if active { t.accent } else { t.muted },
                                18.,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .typeset(Type::Button)
                                    .child(tab.name.clone()),
                            )
                            .child(help(kind, t).w(px(82.)))
                            .child(help(count, t).w(px(90.)))
                            .child(
                                div()
                                    .w(px(16.))
                                    .when(active, |d| d.child(icon("check", t.accent, 16.))),
                            )
                            .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                                this.change(SELECT, id, "", w, cx);
                                if e.click_count() == 2 && this.error.is_none() {
                                    w.remove_window();
                                }
                            }))
                    })),
            )
            .child(
                row()
                    .h(px(58.))
                    .flex_none()
                    .px(px(12.))
                    .gap(px(6.))
                    .border_t_1()
                    .border_color(rgb(t.edge))
                    .child(self.command(UP, "Move up", t, cx))
                    .child(self.command(DOWN, "Move down", t, cx))
                    .child(self.command(RENAME, "Rename", t, cx))
                    .child(self.command(DELETE, "Delete", t, cx))
                    .child(div().flex_1())
                    .child(
                        button("Done", true, t)
                            .child("Done")
                            .on_click(|_, w, _| w.remove_window()),
                    ),
            )
    }

    fn form(&self, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        let (title, description, accept) = match self.mode {
            NEW_LIST => (
                "New playlist",
                "Create an empty playlist after the active tab.",
                "Create",
            ),
            NEW_EXPLORER => (
                "New Explorer tab",
                "Browse drives and folders from the playlist panel.",
                "Create",
            ),
            RENAME => (
                "Rename tab",
                "The saved playlist and its contents will stay in place.",
                "Rename",
            ),
            _ => (
                "Delete this tab?",
                "This removes the saved playlist. Your media files will stay on disk.",
                "Delete tab",
            ),
        };
        let focus = self.name.read(cx).focus.clone();
        let deleting = self.mode == DELETE;
        let form = column()
            .id("edit-tab")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(24.))
            .gap(px(12.))
            .child(div().typeset(Type::GroupHeading).child(title))
            .child(help(description, t))
            .when(deleting, |d| {
                d.child(
                    div()
                        .p(px(12.))
                        .rounded(px(8.))
                        .bg(rgb(t.base))
                        .whitespace_normal()
                        .child(self.tabs.rows[self.tabs.active].name.clone()),
                )
            })
            .when(!deleting, |d| {
                d.child(
                    row()
                        .id("tab-name")
                        .h(px(36.))
                        .flex_none()
                        .cursor_text()
                        .px(px(10.))
                        .bg(rgb(t.raised))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(rgb(if focus.is_focused(w) {
                            t.accent
                        } else {
                            t.edge
                        }))
                        .on_mouse_down(MouseButton::Left, move |_, w, cx| w.focus(&focus, cx))
                        .child(div().flex_1().min_w_0().h(px(20.)).child(self.name.clone())),
                )
            });
        column().flex_1().min_h_0().child(form).child(
            row()
                .h(px(58.))
                .flex_none()
                .px(px(14.))
                .gap(px(8.))
                .justify_end()
                .border_t_1()
                .border_color(rgb(t.edge))
                .child(
                    button("Cancel", true, t)
                        .child("Cancel")
                        .on_click(cx.listener(|this, _, w, cx| this.reload(w, cx))),
                )
                .child(
                    button(accept, true, t)
                        .child(accept)
                        .px(px(16.))
                        .bg(rgb(t.accent))
                        .text_color(rgb(t.on_accent))
                        .focus_visible(|s| s.border_color(rgb(t.on_accent)))
                        .hover(|s| s.bg(rgb(t.accent).opacity(0.9)))
                        .on_click(cx.listener(|this, _, w, cx| this.submit(w, cx))),
                ),
        )
    }
}

impl Render for Manager {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.store.read(cx).theme();
        column()
            .id("playlist-tabs")
            .size_full()
            .overflow_hidden()
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .typeset(Type::Label)
            .bg(rgb(t.panel))
            .text_color(rgb(t.text))
            .child(
                row()
                    .h(px(52.))
                    .flex_none()
                    .px(px(12.))
                    .gap(px(8.))
                    .border_b_1()
                    .border_color(rgb(t.edge))
                    .child(icon("playlist", t.accent, 20.))
                    .child(
                        row()
                            .h_full()
                            .flex_1()
                            .typeset(Type::WindowTitle)
                            .window_control_area(WindowControlArea::Drag)
                            .child(TITLE),
                    )
                    .when(self.mode == SELECT, |r| {
                        r.child(self.command(NEW_LIST, "New playlist", t, cx))
                            .child(self.command(NEW_EXPLORER, "New Explorer", t, cx))
                    })
                    .child(
                        button("Close", true, t)
                            .child(icon("close", t.text, 16.))
                            .hover(|s| s.bg(rgb(0xb42336)))
                            .on_click(|_, w, _| w.remove_window()),
                    ),
            )
            .when_some(self.error, |d, msg| {
                d.child(
                    row()
                        .flex_none()
                        .px(px(16.))
                        .py(px(8.))
                        .gap(px(8.))
                        .child(icon("warning", t.accent, 16.))
                        .child(help(msg, t)),
                )
            })
            .child(if self.mode == SELECT {
                self.list(t, cx)
            } else {
                self.form(t, w, cx)
            })
    }
}
