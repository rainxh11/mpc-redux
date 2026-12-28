//! One GPUI help view for both early command-line startup and the running player.
//! Startup has no playback frame, graph, preference catalog or player window.
use super::{APP_NAME, Assets, Input, Store, Theme, panels::icon};
use gpui::{prelude::*, *};
use mpc_typography::{Type, Typeset};
use std::{cell::Cell, ffi::c_void, path::PathBuf, rc::Rc};

const TITLE: &str = "Command line switches";

unsafe extern "C" {
    fn mpc_command_help(
        ctx: *mut c_void,
        visit: unsafe extern "C" fn(*mut c_void, *const u16, usize),
    ) -> i32;
}

struct Entry {
    syntax: String,
    description: String,
}

struct Reference {
    usage: String,
    entries: Vec<Entry>,
}

impl Reference {
    fn load() -> Self {
        unsafe extern "C" fn visit(ctx: *mut c_void, data: *const u16, len: usize) {
            // The resource is borrowed only until this callback returns.
            unsafe {
                let line = String::from_utf16_lossy(std::slice::from_raw_parts(data, len));
                (*ctx.cast::<Vec<String>>()).push(line);
            }
        }
        let mut lines = Vec::<String>::new();
        let ok = unsafe { mpc_command_help((&raw mut lines).cast(), visit) };
        if ok == 0 {
            lines.clear();
        }
        let mut lines = lines.into_iter();
        let usage = lines.next().unwrap_or_default();
        let entries = lines
            .filter_map(|s| {
                let (syntax, description) = s.split_once('\t')?;
                Some(Entry {
                    syntax: syntax.to_owned(),
                    // The old resource uses hard breaks to fit a fixed-width edit box.
                    description: description.split_whitespace().collect::<Vec<_>>().join(" "),
                })
            })
            .collect();
        Self { usage, entries }
    }

    fn text(&self) -> String {
        let width = self
            .entries
            .iter()
            .map(|e| e.syntax.len())
            .max()
            .unwrap_or(0);
        let mut out = format!("{}\r\n\r\n", self.usage);
        for entry in &self.entries {
            out.push_str(&format!(
                "{:width$}  {}\r\n",
                entry.syntax, entry.description
            ));
        }
        out
    }
}

/// Called once by CMPlayerCApp::InitInstance only on the early help path.
///
/// # Safety
/// The UTF-16 diagnostic must be readable for `length` units on entry. It is
/// copied before entering the GPUI loop.
#[cfg_attr(not(test), unsafe(no_mangle))]
#[cfg_attr(test, allow(dead_code))]
pub unsafe extern "C" fn canopy_start_help(
    warning: *const u16,
    length: usize,
    monitor: usize,
) -> i32 {
    std::panic::catch_unwind(|| {
        let warning = if length == 0 || warning.is_null() {
            String::new()
        } else {
            String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(warning, length) })
        };
        let status = Rc::new(Cell::new(1));
        let result = status.clone();
        gpui_platform::application()
            .with_assets(Assets)
            .run(move |cx| {
                mpc_typography::fonts::register(cx);
                // Read the appearance profile without constructing Backend or attaching to MFC.
                let path = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
                    .join(APP_NAME)
                    .join("appearance.json");
                let store = cx.new(|_| Store::new(path, Default::default(), |_, _| Ok(())));
                let display = cx
                    .find_display(DisplayId::new(monitor as u64))
                    .map(|d| d.id());
                show(store, None, warning, Some((result, display)), cx);
            });
        status.get()
    })
    .unwrap_or(1)
}

pub(super) fn open(store: Entity<Store>, player: &Window, cx: &mut App) {
    show(store, Some(player), String::new(), None, cx);
}

fn show(
    store: Entity<Store>,
    player: Option<&Window>,
    warning: String,
    startup: Option<(Rc<Cell<i32>>, Option<DisplayId>)>,
    cx: &mut App,
) {
    let owner = player.map(|w| Store::dialog_owner(w).capture(cx));
    if let Some(handle) = cx.windows().iter().find_map(|w| w.downcast::<Help>())
        && handle
            .update(cx, |_, w, cx| {
                if let Some(owner) = owner {
                    owner.attach(w, cx);
                }
                w.activate_window();
            })
            .is_ok()
    {
        return;
    }
    let display_id = owner
        .and_then(|o| o.display_id)
        .or_else(|| startup.as_ref().and_then(|(_, display)| *display));
    let min = size(px(480.), px(364.));
    let mut initial = size(px(864.), px(614.));
    if let Some(display) = display_id
        .and_then(|id| cx.find_display(id))
        .or_else(|| cx.primary_display())
    {
        let area = display.visible_bounds().size;
        initial.width = initial.width.min((area.width - px(32.)).max(min.width));
        initial.height = initial.height.min((area.height - px(32.)).max(min.height));
    }
    let options = WindowOptions {
        display_id,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            display_id, initial, cx,
        ))),
        window_min_size: Some(min),
        titlebar: Some(TitlebarOptions {
            title: Some(format!("{APP_NAME} · {TITLE}").into()),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    let window = mpc_preferences::open_dialog(cx, options, move |w, cx| {
        if let Some(owner) = owner {
            owner.attach(w, cx);
        } else {
            Store::follow_system(&store, w, cx);
        }
        cx.new(|cx| Help::new(store, warning, w, cx))
    });
    if let Some((status, _)) = startup {
        cx.spawn(async move |cx| {
            let result = window.await;
            cx.update(|cx| {
                let Ok(handle) = result else {
                    cx.quit();
                    return;
                };
                status.set(0);
                cx.on_window_closed(move |cx, id| {
                    if id == handle.window_id() {
                        cx.quit();
                    }
                })
                .detach();
                cx.activate(true);
            });
        })
        .detach();
    } else {
        window.detach_and_log_err(cx);
    }
}

struct Help {
    store: Entity<Store>,
    focus: FocusHandle,
    search: Entity<Input>,
    reference: Reference,
    warning: String,
    matches: Vec<usize>,
    selected: usize,
    scroll: ScrollHandle,
    copied: bool,
}

impl Help {
    fn new(store: Entity<Store>, warning: String, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let reference = Reference::load();
        let focus = cx.focus_handle().tab_stop(true);
        w.focus(&focus, cx);
        let search = cx.new(Input::new);
        let theme = store.read(cx).theme().clone();
        search.update(cx, |input, cx| {
            input.set_theme(&theme, cx);
            input.set_placeholder("Search switches and descriptions", cx);
        });
        cx.observe(&store, |this, store, cx| {
            let theme = store.read(cx).theme().clone();
            this.search.update(cx, |i, cx| i.set_theme(&theme, cx));
            cx.notify();
        })
        .detach();
        cx.observe(&search, |this, search, cx| {
            let query = search.read(cx).content.trim().to_lowercase();
            this.matches = this
                .reference
                .entries
                .iter()
                .enumerate()
                .filter_map(|(i, e)| {
                    (e.syntax.to_lowercase().contains(&query)
                        || e.description.to_lowercase().contains(&query))
                    .then_some(i)
                })
                .collect();
            this.select(0, cx);
        })
        .detach();
        Self {
            store,
            focus,
            search,
            warning,
            matches: (0..reference.entries.len()).collect(),
            reference,
            selected: 0,
            scroll: ScrollHandle::new(),
            copied: false,
        }
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        self.selected = index.min(self.matches.len().saturating_sub(1));
        if !self.matches.is_empty() {
            self.scroll.scroll_to_item(self.selected);
        }
        self.copied = false;
        cx.notify();
    }

    fn copy(&mut self, all: bool, cx: &mut Context<Self>) {
        let text = if all {
            self.reference.text()
        } else if let Some(&i) = self.matches.get(self.selected) {
            self.reference.entries[i].syntax.clone()
        } else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied = true;
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let mods = event.keystroke.modifiers;
        let searching = self.search.read(cx).focus.is_focused(w);
        match event.keystroke.key.as_str() {
            "escape" if !self.search.read(cx).content.is_empty() => {
                self.search.update(cx, |i, cx| i.reset(String::new(), cx))
            }
            "escape" => w.remove_window(),
            "tab" if mods.shift => w.focus_prev(cx),
            "tab" => w.focus_next(cx),
            "f" if mods.control => w.focus(&self.search.read(cx).focus.clone(), cx),
            "c" if mods.control && (!searching || mods.shift) => self.copy(mods.shift, cx),
            "up" => self.select(self.selected.saturating_sub(1), cx),
            "down" => self.select(self.selected + 1, cx),
            "pageup" => self.select(self.selected.saturating_sub(8), cx),
            "pagedown" => self.select(self.selected + 8, cx),
            "home" if !searching => self.select(0, cx),
            "end" if !searching => self.select(self.matches.len(), cx),
            "enter" if searching => w.focus(&self.focus, cx),
            "enter" if self.focus.is_focused(w) => w.remove_window(),
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }
}

fn row() -> Div {
    div().flex().items_center()
}

fn button(label: &'static str, t: &Theme) -> Stateful<Div> {
    row()
        .id(label)
        .role(Role::Button)
        .aria_label(label)
        .h(px(34.))
        .px(px(10.))
        .justify_center()
        .rounded(px(8.))
        .border_2()
        .border_color(transparent_black())
        .typeset(Type::Button)
        .tab_index(0)
        .cursor_pointer()
        .focus_visible(|s| s.border_color(rgb(t.accent)))
        .hover(|s| s.bg(rgb(t.text).opacity(0.09)))
        .active(|s| s.bg(rgb(t.text).opacity(0.15)))
}

impl Render for Help {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.store.read(cx).theme();
        let focus = self.search.read(cx).focus.clone();
        let compact = w.viewport_size().width < px(640.);
        let header = row()
            .h(px(48.))
            .flex_none()
            .px(px(14.))
            .gap(px(10.))
            .border_b_1()
            .border_color(rgb(t.edge))
            .child(icon("keyboard", t.accent, 20.))
            .child(
                row()
                    .flex_1()
                    .h_full()
                    .typeset(Type::WindowTitle)
                    .window_control_area(WindowControlArea::Drag)
                    .child(TITLE),
            )
            .child(
                button("Close help", t)
                    .w(px(36.))
                    .hover(|s| s.bg(rgb(0xb42336)))
                    .child(icon("close", t.text, 16.))
                    .on_click(|_, w, _| w.remove_window()),
            );
        let tools = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(12.))
            .py(px(14.))
            .px(px(18.))
            .when(!self.warning.is_empty(), |d| {
                d.child(
                    row()
                        .gap(px(10.))
                        .p(px(10.))
                        .rounded(px(8.))
                        .bg(rgb(t.raised))
                        .child(icon("warning", t.accent, 18.))
                        .child(
                            div()
                                .id("command-diagnostic")
                                .flex_1()
                                .min_w_0()
                                .max_h(px(78.))
                                .overflow_y_scroll()
                                .overflow_x_scroll()
                                .typeset(Type::Help)
                                .child(self.warning.clone()),
                        ),
                )
            })
            .child(
                div()
                    .typeset(Type::ChapterTime)
                    .text_color(rgb(t.accent))
                    .whitespace_normal()
                    .child(self.reference.usage.clone()),
            )
            .child(
                row()
                    .gap(px(12.))
                    .child(
                        row()
                            .id("command-search")
                            .flex_1()
                            .min_w_0()
                            .h(px(34.))
                            .rounded(px(8.))
                            .bg(rgb(t.raised))
                            .border_1()
                            .border_color(rgb(if focus.is_focused(w) {
                                t.accent
                            } else {
                                t.edge
                            }))
                            .cursor_text()
                            .px(px(10.))
                            .gap(px(8.))
                            .on_mouse_down(MouseButton::Left, move |_, w, cx| w.focus(&focus, cx))
                            .child(icon("search", t.muted, 16.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(20.))
                                    .child(self.search.clone()),
                            ),
                    )
                    .child(
                        div()
                            .typeset(Type::Help)
                            .text_color(rgb(t.muted))
                            .child(format!(
                                "{} of {}",
                                self.matches.len(),
                                self.reference.entries.len()
                            )),
                    ),
            );
        let list = div()
            .id("command-reference")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .bg(rgb(t.base))
            .px(px(12.))
            .border_t_1()
            .border_b_1()
            .border_color(rgb(t.edge))
            .when(self.matches.is_empty(), |d| {
                d.child(div().p(px(20.)).text_color(rgb(t.muted)).child(
                    if self.reference.entries.is_empty() {
                        "Could not load the command reference."
                    } else {
                        "No matching switches."
                    },
                ))
            })
            .children(self.matches.iter().enumerate().map(|(index, &i)| {
                let entry = &self.reference.entries[i];
                let selected = self.selected == index;
                div()
                    .id(("switch", index))
                    .flex()
                    .min_h(px(40.))
                    .px(px(10.))
                    .py(px(9.))
                    .gap(px(if compact { 4. } else { 16. }))
                    .rounded(px(8.))
                    .when(compact, |d| d.flex_col())
                    .when(!compact, |d| d.items_center())
                    .role(Role::Button)
                    .aria_selected(selected)
                    .aria_label(format!("{}  {}", entry.syntax, entry.description))
                    .cursor_pointer()
                    .when(selected, |d| d.bg(rgb(t.accent).opacity(0.15)))
                    .when(!selected, |d| d.hover(|s| s.bg(rgb(t.text).opacity(0.09))))
                    .child(
                        div()
                            .typeset(Type::ChapterTime)
                            .text_color(rgb(t.accent))
                            .when(!compact, |d| d.w(px(218.)).flex_none())
                            .child(entry.syntax.clone()),
                    )
                    .child(
                        div()
                            .whitespace_normal()
                            .when(!compact, |d| d.flex_1().min_w_0())
                            .child(entry.description.clone()),
                    )
                    .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                        w.focus(&this.focus, cx);
                        this.select(index, cx);
                        if e.click_count() == 2 {
                            this.copy(false, cx);
                        }
                    }))
            }));
        let footer = row()
            .flex_none()
            .h(px(56.))
            .px(px(14.))
            .gap(px(6.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .typeset(Type::Help)
                    .text_color(rgb(t.muted))
                    .child(if self.copied {
                        "Copied"
                    } else if compact {
                        "Ctrl+F to find"
                    } else {
                        "Ctrl+F to find · Ctrl+C to copy a switch"
                    }),
            )
            .when(!self.matches.is_empty(), |d| {
                d.child(
                    button("Copy switch", t)
                        .child("Copy switch")
                        .on_click(cx.listener(|this, _, _, cx| this.copy(false, cx))),
                )
            })
            .when(!self.reference.entries.is_empty(), |d| {
                d.child(
                    button("Copy all", t)
                        .child("Copy all")
                        .on_click(cx.listener(|this, _, _, cx| this.copy(true, cx))),
                )
            })
            .child(
                button("Close", t)
                    .child("Close")
                    .px(px(18.))
                    .bg(rgb(t.accent))
                    .text_color(rgb(t.on_accent))
                    .focus_visible(|s| s.border_color(rgb(t.on_accent)))
                    .hover(|s| s.bg(rgb(t.accent).opacity(0.9)))
                    .on_click(|_, w, _| w.remove_window()),
            );
        div()
            .id("command-help")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .typeset(Type::Label)
            .bg(rgb(t.panel))
            .text_color(rgb(t.text))
            .child(header)
            .child(tools)
            .child(list)
            .child(footer)
    }
}
