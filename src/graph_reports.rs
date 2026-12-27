//! Failed pin diagnostics outlive the graph that produced them. Only the
//! player's UI tick takes reports or creates and activates an owned GPUI window.
use super::{Store, Theme, panels::icon, properties::button};
use crate::backend::label;
use gpui::{prelude::*, *};
use mpc_typography::{Type, Typeset};
use std::{ffi::c_void, ops::Range};

struct Pin {
    name: SharedString,
    text: SharedString,
    types: usize,
}

unsafe extern "C" {
    fn mpc_take_graph_reports(
        ctx: *mut c_void,
        visit: unsafe extern "C" fn(*mut c_void, *const u16, *const u16, usize),
    );
}

pub(super) fn poll(store: &Entity<Store>, player: &Window, cx: &mut App) -> anyhow::Result<()> {
    unsafe extern "C" fn receive(
        ctx: *mut c_void,
        name: *const u16,
        text: *const u16,
        types: usize,
    ) {
        // SAFETY: the native visitor lends both terminated strings for the
        // duration of this call. Only owned strings reach the window.
        unsafe {
            (*ctx.cast::<Vec<Pin>>()).push(Pin {
                name: label(name).into(),
                text: label(text).into(),
                types,
            });
        }
    }
    let mut pins = Vec::<Pin>::new();
    // SAFETY: the synchronous visitor never retains the vector pointer.
    unsafe { mpc_take_graph_reports((&raw mut pins).cast(), receive) };
    if pins.is_empty() {
        return Ok(());
    }
    let owner = Store::dialog_owner(player).capture(cx);
    if let Some(handle) = cx.windows().iter().find_map(|w| w.downcast::<Reports>()) {
        handle.update(cx, |this, w, cx| {
            owner.attach(w, cx);
            this.pins = pins;
            this.sidebar = ScrollHandle::new();
            this.select(0, w, cx);
            w.activate_window();
        })?;
        return Ok(());
    }
    let min = size(px(520.), px(340.));
    let mut initial = size(px(850.), px(560.));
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
            title: Some("Failed pins".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    let store = store.clone();
    mpc_preferences::open_dialog(cx, options, move |w, cx| {
        owner.attach(w, cx);
        cx.new(|cx| {
            cx.observe(&store, |_, _, cx| cx.notify()).detach();
            let focus = cx.focus_handle();
            w.focus(&focus, cx);
            Reports {
                pins,
                store,
                focus,
                index: 0,
                sidebar: ScrollHandle::new(),
                body: ScrollHandle::new(),
                anchor: 0,
                caret: 0,
                dragging: false,
                copied: false,
            }
        })
    })
    .detach_and_log_err(cx);
    Ok(())
}

struct Reports {
    pins: Vec<Pin>,
    store: Entity<Store>,
    focus: FocusHandle,
    index: usize,
    sidebar: ScrollHandle,
    body: ScrollHandle,
    anchor: usize,
    caret: usize,
    dragging: bool,
    copied: bool,
}

impl Reports {
    fn select(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.index = index;
        self.sidebar.scroll_to_item(index);
        self.body = ScrollHandle::new();
        self.anchor = 0;
        self.caret = 0;
        self.dragging = false;
        self.copied = false;
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    fn copy(&mut self, all: bool, cx: &mut Context<Self>) {
        let text = if all {
            self.pins
                .iter()
                .map(|pin| pin.text.as_str())
                .collect::<String>()
        } else {
            let text = &self.pins[self.index].text;
            let range = self.selection();
            if range.is_empty() {
                text.to_string()
            } else {
                text[range].to_owned()
            }
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied = true;
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        match key {
            "escape" => w.remove_window(),
            "enter" if self.focus.is_focused(w) => w.remove_window(),
            "tab" if mods.shift => w.focus_prev(cx),
            "tab" => w.focus_next(cx),
            "c" if mods.control => self.copy(false, cx),
            "a" if mods.control => {
                self.anchor = 0;
                self.caret = self.pins[self.index].text.len();
                self.copied = false;
                cx.notify();
            }
            "up" | "down" if self.pins.len() > 1 => {
                let index = if key == "up" {
                    self.index.saturating_sub(1)
                } else {
                    (self.index + 1).min(self.pins.len() - 1)
                };
                if index != self.index {
                    self.select(index, w, cx);
                }
            }
            "pageup" | "pagedown" | "home" | "end" | "up" | "down" => {
                let step = (self.body.bounds().size.height - px(18.)).max(px(18.));
                let max = self.body.max_offset().y;
                let y = self.body.offset().y;
                let target = match key {
                    "home" => px(0.),
                    "end" => -max,
                    "pageup" => y + step,
                    "pagedown" => y - step,
                    "up" => y + px(18.),
                    _ => y - px(18.),
                };
                self.body
                    .set_offset(point(px(0.), target.clamp(-max, px(0.))));
                cx.notify();
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }

    fn sidebar(&self, t: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        div()
            .id("graph-pins")
            .track_scroll(&self.sidebar)
            .overflow_y_scroll()
            .w(relative(0.29))
            .min_w(px(152.))
            .max_w(px(280.))
            .flex_none()
            .border_r_1()
            .border_color(rgb(t.edge))
            .p(px(8.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .children(self.pins.iter().enumerate().map(|(index, pin)| {
                let active = self.index == index;
                let detail = match pin.types {
                    1 => "1 media type".to_owned(),
                    n => format!("{n} media types"),
                };
                div()
                    .id(("graph-pin", index))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .py(px(9.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .role(Role::Button)
                    .aria_selected(active)
                    .aria_label(format!("{} · {} · {detail}", index + 1, pin.name))
                    .when(active, |d| {
                        d.bg(rgb(t.accent).opacity(0.16)).text_color(rgb(t.accent))
                    })
                    .when(!active, |d| d.hover(|s| s.bg(rgb(t.raised))))
                    .child(
                        div()
                            .typeset(Type::Navigation)
                            .truncate()
                            .text_ellipsis_middle()
                            .child(pin.name.clone()),
                    )
                    .child(
                        div()
                            .typeset(Type::Help)
                            .text_color(rgb(t.muted))
                            .child(detail),
                    )
                    .on_click(cx.listener(move |this, _, w, cx| this.select(index, w, cx)))
            }))
    }

    fn report(&self, t: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let selected = self.selection();
        let text = StyledText::new(self.pins[self.index].text.clone()).with_highlights(
            (!selected.is_empty()).then_some((
                selected,
                HighlightStyle {
                    background_color: Some(rgb(t.accent).opacity(0.32).into()),
                    ..Default::default()
                },
            )),
        );
        let layout = text.layout().clone();
        let index = move |position| layout.index_for_position(position).unwrap_or_else(|i| i);
        let down = index.clone();
        div()
            .id("graph-report")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .track_scroll(&self.body)
            .overflow_y_scroll()
            .bg(rgb(t.base))
            .px(px(18.))
            .py(px(14.))
            .cursor_text()
            .typeset(Type::ChapterTime)
            .whitespace_normal()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, w, cx| {
                    w.focus(&this.focus, cx);
                    let text = &this.pins[this.index].text;
                    let at = text.floor_char_boundary(down(e.position));
                    if e.click_count >= 2 {
                        this.anchor = text[..at].rfind('\n').map_or(0, |p| p + 1);
                        this.caret = text[at..].find('\n').map_or(text.len(), |p| at + p);
                    } else {
                        if !e.modifiers.shift {
                            this.anchor = at;
                        }
                        this.caret = at;
                    }
                    this.dragging = true;
                    this.copied = false;
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                if !e.dragging() {
                    this.dragging = false;
                }
                if this.dragging {
                    this.caret = this.pins[this.index]
                        .text
                        .floor_char_boundary(index(e.position));
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging = false),
            )
            .child(text)
    }
}

impl Render for Reports {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.store.read(cx).theme();
        let count = self.pins.len();
        let (label, image) = if w.is_maximized() {
            ("Restore", "restore")
        } else {
            ("Maximize", "maximize")
        };
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(48.))
            .pl(px(18.))
            .pr(px(8.))
            .gap(px(9.))
            .child(icon("warning", t.accent, 19.))
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .window_control_area(WindowControlArea::Drag)
                    .typeset(Type::WindowTitle)
                    .child("Failed pins"),
            )
            .child(
                button("graph-zoom", label, t)
                    .child(icon(image, t.text, 16.))
                    .on_click(|_, w, _| w.zoom_window()),
            )
            .child(
                button("graph-close", "Close failed pins", t)
                    .hover(|s| s.bg(rgb(0xb42336)))
                    .child(icon("close", t.text, 17.))
                    .on_click(|_, w, _| w.remove_window()),
            );
        let content = div()
            .flex()
            .flex_1()
            .min_h_0()
            .border_t_1()
            .border_b_1()
            .border_color(rgb(t.edge))
            .when(count > 1, |d| d.child(self.sidebar(t, cx)))
            .child(self.report(t, cx));
        let status = if self.copied {
            "Copied to clipboard".to_owned()
        } else {
            format!("Pin {} of {count}", self.index + 1)
        };
        let copy = if self.selection().is_empty() {
            "Copy report"
        } else {
            "Copy selection"
        };
        let footer = div()
            .flex()
            .flex_none()
            .items_center()
            .px(px(14.))
            .py(px(10.))
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .typeset(Type::Help)
                    .text_color(rgb(t.muted))
                    .child(status),
            )
            .when(count > 1, |d| {
                d.child(
                    button("graph-copy-all", "Copy all pins", t)
                        .child("Copy all pins")
                        .on_click(cx.listener(|this, _, _, cx| this.copy(true, cx))),
                )
            })
            .child(
                button("graph-copy", copy, t)
                    .bg(rgb(t.raised))
                    .child(copy)
                    .on_click(cx.listener(|this, _, _, cx| this.copy(false, cx))),
            )
            .child(
                button("graph-done", "Close", t)
                    .bg(rgb(t.accent))
                    .text_color(rgb(t.on_accent))
                    .hover(|s| s.bg(rgb(t.accent).opacity(0.88)))
                    .child("Close")
                    .on_click(|_, w, _| w.remove_window()),
            );
        let warning = div()
            .flex_none()
            .px(px(18.))
            .pb(px(14.))
            .whitespace_normal()
            .child("The player could not connect these pins to a filter. A required codec or filter may be missing.");
        div()
            .id("failed-pins")
            .size_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .typeset(Type::Label)
            .text_color(rgb(t.text))
            .bg(rgb(t.panel))
            .child(header)
            .child(warning)
            .child(content)
            .child(footer)
    }
}
