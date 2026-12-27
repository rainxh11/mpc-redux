//! Non-modal shader chain selector. The renderer previews a draft while the
//! profile retains its last committed state, even during unrelated saves.
use super::{Input, Store, Theme, panels::icon, shaders};
use gpui::{prelude::*, *};
use mpc_preferences::switch_row;
use mpc_typography::{Type, Typeset};
use std::{ffi::c_void, ptr};

const PRE: usize = 0;
const POST: usize = 1;
const POST11: usize = 2;

#[repr(C)]
struct ShaderEntry {
    stage: i32,
    label: *const u16,
    source: *const u16,
}
unsafe extern "C" {
    fn mpc_shader_chains(
        op: i32,
        items: *const ShaderEntry,
        count: usize,
        flags: i32,
        context: *mut c_void,
        receive: unsafe extern "C" fn(*mut c_void, *const u16, usize),
    ) -> i32;
}

fn native(op: i32, entries: &[ShaderEntry], flags: i32) -> Result<(i32, String), String> {
    unsafe extern "C" fn receive(ctx: *mut c_void, data: *const u16, len: usize) {
        // The bridge holds the CString for this synchronous callback.
        unsafe {
            *ctx.cast::<String>() = String::from_utf16_lossy(std::slice::from_raw_parts(data, len));
        }
    }
    let mut result = String::new();
    let status = unsafe {
        mpc_shader_chains(
            op,
            entries.as_ptr(),
            entries.len(),
            flags,
            (&raw mut result).cast(),
            receive,
        )
    };
    if status < 0 {
        Err(if result.is_empty() {
            "Shader configuration is unavailable.".into()
        } else {
            result
        })
    } else {
        Ok((status, result))
    }
}

#[derive(Clone, PartialEq)]
struct Chains {
    stages: [Vec<String>; 3],
    // MPC-BE has one post-resize switch shared by the two renderer profiles.
    enabled: [bool; 2],
}

impl Chains {
    fn read() -> anyhow::Result<(Self, i32)> {
        let (flags, text) = native(0, &[], 0).map_err(anyhow::Error::msg)?;
        let mut lists = text.split('\n');
        let stages = std::array::from_fn(|_| {
            lists
                .next()
                .unwrap_or_default()
                .split('|')
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        });
        Ok((
            Self {
                stages,
                enabled: [flags & 1 != 0, flags & 2 != 0],
            },
            flags,
        ))
    }

    fn render(&self, library: &[Vec<shaders::File>; 2], commit: bool) -> Result<i32, String> {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
        let mut owned = Vec::new();
        for (stage, names) in self.stages.iter().enumerate() {
            let dx11 = stage == POST11;
            for name in names {
                let file = library[usize::from(dx11)]
                    .iter()
                    .find(|f| f.name.eq_ignore_ascii_case(name));
                let stock = match file {
                    Some(file) if !file.local => {
                        Some(wide(&shaders::load(file, if dx11 { 11 } else { 9 })?))
                    }
                    _ => None,
                };
                owned.push((stage, wide(name), stock));
            }
        }
        // Do not retain these pointers in the bridge or beyond this call.
        let entries: Vec<_> = owned
            .iter()
            .map(|(stage, label, source)| ShaderEntry {
                stage: *stage as i32,
                label: label.as_ptr(),
                source: source.as_ref().map_or(ptr::null(), |s| s.as_ptr()),
            })
            .collect();
        let flags = i32::from(self.enabled[0]) | (i32::from(self.enabled[1]) << 1);
        native(if commit { 2 } else { 1 }, &entries, flags).map(|(dx, _)| dx)
    }
}

pub(super) fn open(store: Entity<Store>, player: &Window, cx: &mut App) -> anyhow::Result<()> {
    let owner = Store::dialog_owner(player).capture(cx);
    if let Some(handle) = cx.windows().iter().find_map(|w| w.downcast::<Selector>()) {
        handle.update(cx, |_, w, cx| {
            owner.attach(w, cx);
            w.activate_window();
        })?;
        return Ok(());
    }
    let (chains, flags) = Chains::read()?;
    let min = size(px(620.), px(440.));
    let mut initial = size(px(880.), px(610.));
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
            title: Some("Select shaders".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    mpc_preferences::open_dialog(cx, options, move |w, cx| {
        owner.attach(w, cx);
        cx.new(|cx| Selector::new(store, chains, flags, w, cx))
    })
    .detach_and_log_err(cx);
    Ok(())
}

struct Selector {
    store: Entity<Store>,
    focus: FocusHandle,
    search: Entity<Input>,
    library: [Vec<shaders::File>; 2],
    saved: Chains,
    draft: Chains,
    target: usize,
    cursor: [usize; 3],
    dx11_available: bool,
    renderer: i32,
    previewing: bool,
    error: Option<String>,
    rows: [ScrollHandle; 3],
    catalog: ScrollHandle,
}

impl Selector {
    fn new(
        store: Entity<Store>,
        chains: Chains,
        flags: i32,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        let search = cx.new(Input::new);
        let theme = store.read(cx).theme().clone();
        search.update(cx, |s, cx| {
            s.set_theme(&theme, cx);
            s.set_placeholder("Find a shader", cx);
        });
        cx.observe(&store, |this, store, cx| {
            let t = store.read(cx).theme().clone();
            this.search.update(cx, |s, cx| s.set_theme(&t, cx));
            cx.notify();
        })
        .detach();
        cx.observe(&search, |this, _, cx| {
            this.catalog.set_offset(Point::default());
            cx.notify();
        })
        .detach();
        cx.observe_window_activation(w, |this, w, cx| {
            if w.is_window_active() {
                this.library = [shaders::files(9), shaders::files(11)];
                // The player can change renderer or toggle a chain while this
                // window is in the background. Keep only actual draft edits.
                if let Ok((current, flags)) = Chains::read() {
                    for i in 0..current.enabled.len() {
                        if this.draft.enabled[i] == this.saved.enabled[i] {
                            this.draft.enabled[i] = current.enabled[i];
                        }
                    }
                    this.saved.enabled = current.enabled;
                    this.dx11_available = flags & 4 != 0;
                    if (this.renderer != flags >> 8 && flags >> 8 != 0)
                        || (!this.dx11_available && this.target == POST11)
                    {
                        this.target = if flags & 8 != 0 { POST11 } else { PRE };
                        this.catalog.set_offset(Point::default());
                    }
                    this.renderer = flags >> 8;
                }
                if this.previewing || this.draft != this.saved {
                    this.preview(cx);
                }
                cx.notify();
            }
        })
        .detach();
        // Covers Alt+F4 and owner teardown in addition to the explicit Cancel.
        cx.on_release(|this, _| this.cancel_preview()).detach();
        Self {
            store,
            focus,
            search,
            library: [shaders::files(9), shaders::files(11)],
            target: if flags & 8 != 0 { POST11 } else { PRE },
            cursor: std::array::from_fn(|i| chains.stages[i].len()),
            saved: chains.clone(),
            draft: chains,
            dx11_available: flags & 4 != 0,
            renderer: flags >> 8,
            previewing: false,
            error: None,
            rows: std::array::from_fn(|_| ScrollHandle::new()),
            catalog: ScrollHandle::new(),
        }
    }

    fn cancel_preview(&mut self) {
        if self.previewing {
            shaders::restore_chains();
            self.previewing = false;
        }
    }

    fn preview(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        if self.draft == self.saved {
            self.cancel_preview();
        } else {
            match self.draft.render(&self.library, false) {
                Ok(dx) => {
                    self.renderer = dx;
                    self.previewing = dx != 0;
                }
                Err(message) => {
                    self.cancel_preview();
                    self.error = Some(message);
                }
            }
        }
        cx.notify();
    }

    fn apply(&mut self, close: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.draft != self.saved {
            match self.draft.render(&self.library, true) {
                Ok(dx) => {
                    self.renderer = dx;
                    self.saved = self.draft.clone();
                    self.previewing = false;
                    self.error = None;
                    self.library = [shaders::files(9), shaders::files(11)];
                }
                Err(message) => {
                    self.cancel_preview();
                    self.error = Some(message);
                    cx.notify();
                    return;
                }
            }
        }
        if close {
            w.remove_window();
        } else {
            cx.notify();
        }
    }

    fn select(&mut self, stage: usize, row: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.target = stage;
        self.cursor[stage] = row.min(self.draft.stages[stage].len());
        self.rows[stage].scroll_to_item(self.cursor[stage]);
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn insert(&mut self, name: String, cx: &mut Context<Self>) {
        let stage = self.target;
        let pos = &mut self.cursor[stage];
        self.draft.stages[stage].insert(*pos, name);
        *pos += 1;
        self.rows[stage].scroll_to_item(*pos);
        self.preview(cx);
    }

    fn edit(
        &mut self,
        stage: usize,
        pos: usize,
        delta: isize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items = &mut self.draft.stages[stage];
        if pos >= items.len() {
            return;
        }
        let new = pos.saturating_add_signed(delta);
        if delta == 0 {
            items.remove(pos);
        } else if new < items.len() {
            items.swap(pos, new);
        } else {
            return;
        }
        self.select(stage, new, w, cx);
        self.preview(cx);
    }

    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers.control;
        let editing = self.search.read(cx).focus.is_focused(w);
        let stage = self.target;
        let pos = self.cursor[stage];
        match key {
            "escape" => {
                self.cancel_preview();
                w.remove_window();
            }
            "f" if ctrl => w.focus(&self.search.read(cx).focus.clone(), cx),
            "enter" if ctrl => self.apply(true, w, cx),
            "tab" if event.keystroke.modifiers.shift => w.focus_prev(cx),
            "tab" => w.focus_next(cx),
            "enter" if editing => {
                let query = self.search.read(cx).content.trim().to_lowercase();
                if let Some(item) = self.library[usize::from(stage == POST11)]
                    .iter()
                    .find(|item| item.name.to_lowercase().contains(&query))
                {
                    self.insert(item.name.clone(), cx);
                }
            }
            _ if editing => return,
            "delete" => self.edit(stage, pos, 0, w, cx),
            "up" | "down" => {
                let delta = if key == "up" { -1 } else { 1 };
                if ctrl {
                    self.edit(stage, pos, delta, w, cx);
                } else {
                    self.select(stage, pos.saturating_add_signed(delta), w, cx);
                }
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }

    fn library(&self, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        let query = self.search.read(cx);
        let filter = query.content.trim().to_lowercase();
        let mut rows = div()
            .id("shader-library")
            .track_scroll(&self.catalog)
            .overflow_y_scroll()
            .min_h_0()
            .flex_1();
        let mut matched = false;
        for (index, file) in self.library[usize::from(self.target == POST11)]
            .iter()
            .enumerate()
        {
            if !file.name.to_lowercase().contains(&filter) {
                continue;
            }
            matched = true;
            let name = file.name.clone();
            rows = rows.child(
                row()
                    .id(("add-shader", index))
                    .cursor_pointer()
                    .role(Role::Button)
                    .aria_label(format!("Add {name}"))
                    .gap(px(8.))
                    .min_h(px(38.))
                    .py(px(6.))
                    .px(px(8.))
                    .rounded(px(7.))
                    .hover(|s| s.bg(rgb(t.raised)))
                    .child(div().min_w_0().flex_1().child(name.clone()))
                    .child(icon("plus", t.accent, 16.))
                    .on_click(cx.listener(move |this, _, _, cx| this.insert(name.clone(), cx))),
            );
        }
        if !matched {
            rows = rows.child(
                div()
                    .p(px(10.))
                    .text_color(rgb(t.muted))
                    .child("No matching shaders"),
            );
        }
        let action = if self.target == PRE {
            "Add before resize"
        } else {
            "Add after resize"
        };
        column()
            .flex_none()
            .w(relative(0.34))
            .min_w(px(208.))
            .max_w(px(330.))
            .bg(rgb(t.base))
            .border_r_1()
            .border_color(rgb(t.edge))
            .p(px(12.))
            .gap(px(10.))
            .child(div().typeset(Type::GroupHeading).px(px(6.)).child(action))
            .child(
                row()
                    .flex_none()
                    .px(px(10.))
                    .gap(px(8.))
                    .h(px(36.))
                    .rounded(px(8.))
                    .bg(rgb(t.raised))
                    .border_1()
                    .border_color(rgb(if query.focus.is_focused(w) {
                        t.accent
                    } else {
                        t.edge
                    }))
                    .child(icon("search", t.muted, 16.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(px(20.))
                            .child(self.search.clone()),
                    ),
            )
            .child(rows)
    }

    fn stage(&self, stage: usize, t: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let active = self.target == stage;
        let title = if stage == PRE {
            "Before resize"
        } else {
            "After resize"
        };
        let index = usize::from(stage != PRE);
        let items = &self.draft.stages[stage];
        let enabled = self.draft.enabled[index];
        let pos = self.cursor[stage];
        let reduced = self.store.read(cx).appearance().reduce_motion;
        let toggle = switch_row(
            ("enable-stage", stage),
            format!("Enable {title}"),
            div().typeset(Type::GroupHeading).child(title),
            enabled,
            false,
            reduced,
            t,
        )
        .on_click(cx.listener(move |this, _, w, cx| {
            cx.stop_propagation();
            this.draft.enabled[index] = !this.draft.enabled[index];
            this.target = stage;
            w.focus(&this.focus, cx);
            this.preview(cx);
        }));
        let mut rows = column()
            .id(("ordered-chain", stage))
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .track_scroll(&self.rows[stage])
            .px(px(8.))
            .pb(px(8.))
            .gap(px(2.));
        for (i, name) in items.iter().enumerate() {
            let selected = active && i == pos;
            let missing = !self.library[usize::from(stage == POST11)]
                .iter()
                .any(|file| file.name.eq_ignore_ascii_case(name));
            let mut item = row()
                .id(("chain-row", stage * 100000 + i))
                .flex_none()
                .px(px(8.))
                .h(px(36.))
                .gap(px(8.))
                .role(Role::Button)
                .aria_label(name.clone())
                .aria_selected(selected)
                .cursor_pointer()
                .rounded(px(7.))
                .when(selected, |s| s.bg(rgb(t.accent).opacity(0.14)))
                .when(!selected, |s| s.hover(|s| s.bg(rgb(t.raised))))
                .child(
                    div()
                        .typeset(Type::ChapterTime)
                        .text_color(rgb(t.muted))
                        .child(format!("{:02}", i + 1)),
                )
                .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                .when(missing, |r| r.child(icon("warning", t.muted, 16.)))
                .on_click(cx.listener(move |this, _, w, cx| this.select(stage, i, w, cx)));
            if selected {
                for (image, label, delta, available) in [
                    ("arrow-up", "Move up", -1, i > 0),
                    ("arrow-down", "Move down", 1, i + 1 < items.len()),
                    ("trash", "Remove", 0, true),
                ] {
                    item = item.child(
                        row()
                            .id(image)
                            .size(px(28.))
                            .rounded(px(6.))
                            .justify_center()
                            .role(Role::Button)
                            .aria_label(label)
                            .when(!available, |b| b.opacity(0.3))
                            .when(available, |b| {
                                b.hover(|s| s.bg(rgb(t.text).opacity(0.12)))
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        cx.stop_propagation();
                                        this.edit(stage, i, delta, w, cx);
                                    }))
                            })
                            .child(icon(image, t.text, 16.)),
                    );
                }
            }
            rows = rows.child(item);
        }
        let end = items.len();
        rows = rows.child(
            row()
                .id(("append", stage))
                .flex_none()
                .min_h(px(38.))
                .px(px(8.))
                .gap(px(8.))
                .cursor_pointer()
                .rounded(px(7.))
                .text_color(rgb(if active && pos == end {
                    t.accent
                } else {
                    t.muted
                }))
                .when(active && pos == end, |s| s.bg(rgb(t.accent).opacity(0.10)))
                .hover(|s| s.bg(rgb(t.raised)))
                .child(icon("plus", t.muted, 16.))
                .child(if end == 0 {
                    "Add from the shader list"
                } else {
                    "Add at end"
                })
                .on_click(cx.listener(move |this, _, w, cx| this.select(stage, end, w, cx))),
        );
        column()
            .id(("stage", stage))
            .flex_1()
            .min_h_0()
            .rounded(px(10.))
            .border_1()
            .border_color(rgb(if active { t.accent } else { t.edge }))
            .overflow_hidden()
            .child(toggle)
            .child(rows)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, w, cx| {
                    this.target = stage;
                    w.focus(&this.focus, cx);
                    cx.notify();
                }),
            )
    }
}

fn row() -> Div {
    div().flex().items_center()
}
fn column() -> Div {
    div().flex().flex_col()
}
fn button(label: &'static str, t: &Theme) -> Stateful<Div> {
    row()
        .id(label)
        .role(Role::Button)
        .aria_label(label)
        .tab_index(0)
        .justify_center()
        .h(px(36.))
        .px(px(14.))
        .rounded(px(8.))
        .cursor_pointer()
        .border_2()
        .border_color(transparent_black())
        .focus_visible(|s| s.border_color(rgb(t.accent)))
        .typeset(Type::Button)
        .hover(|s| s.bg(rgb(t.text).opacity(0.1)))
        .child(label)
}

impl Render for Selector {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.store.read(cx).theme();
        let dx11 = self.target == POST11;
        let mut header = row()
            .flex_none()
            .h(px(52.))
            .gap(px(8.))
            .pl(px(18.))
            .pr(px(8.))
            .border_b_1()
            .border_color(rgb(t.edge))
            .child(icon("layers", t.accent, 20.))
            .child(
                row()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag)
                    .typeset(Type::WindowTitle)
                    .child("Select shaders"),
            );
        for (label, is11) in [("DX9", false), ("DX11", true)] {
            let available = !is11 || self.dx11_available;
            header = header.child(
                button(label, t)
                    .aria_selected(dx11 == is11)
                    .when(dx11 == is11, |s| {
                        s.bg(rgb(t.accent).opacity(0.16)).text_color(rgb(t.accent))
                    })
                    .when(!available, |s| s.opacity(0.4).cursor_not_allowed())
                    .when(available, |s| {
                        s.on_click(cx.listener(move |this, _, w, cx| {
                            if (this.target == POST11) != is11 {
                                this.target = if is11 { POST11 } else { PRE };
                                this.catalog.set_offset(Point::default());
                                w.focus(&this.focus, cx);
                                cx.notify();
                            }
                        }))
                    }),
            );
        }
        header = header.child(
            row()
                .id("close-selector")
                .role(Role::Button)
                .aria_label("Close without applying")
                .justify_center()
                .size(px(36.))
                .cursor_pointer()
                .rounded(px(8.))
                .hover(|s| s.bg(rgb(0xb42336)))
                .child(icon("close", t.text, 16.))
                .on_click(cx.listener(|this, _, w, _| {
                    this.cancel_preview();
                    w.remove_window();
                })),
        );
        let status = if let Some(message) = &self.error {
            message.clone()
        } else if self.renderer == 0 {
            "No compatible renderer is active.".into()
        } else if self.previewing {
            format!("Previewing the DX{} chain", self.renderer)
        } else {
            format!("Active renderer • DX{}", self.renderer)
        };
        let mut chains = column().flex_1().min_w_0().gap(px(12.)).p(px(14.));
        if dx11 {
            chains = chains.child(div().typeset(Type::Help).text_color(rgb(t.muted)).child(
                "DX11 applies shaders after resizing. The enable switch is shared with DX9.",
            ));
        } else {
            chains = chains.child(self.stage(PRE, t, cx));
        }
        chains = chains.child(self.stage(if dx11 { POST11 } else { POST }, t, cx));
        let footer = row()
            .flex_none()
            .gap(px(8.))
            .px(px(14.))
            .py(px(10.))
            .border_t_1()
            .border_color(rgb(t.edge))
            .when(self.error.is_some(), |s| {
                s.child(icon("warning", t.accent, 17.))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .typeset(Type::Help)
                    .text_color(rgb(t.muted))
                    .child(status),
            )
            .child(button("Cancel", t).on_click(cx.listener(|this, _, w, _| {
                this.cancel_preview();
                w.remove_window();
            })))
            .child(
                button("Apply", t)
                    .bg(rgb(t.raised))
                    .when(self.draft == self.saved, |s| {
                        s.opacity(0.48).cursor_not_allowed()
                    })
                    .when(self.draft != self.saved, |s| {
                        s.on_click(cx.listener(|this, _, w, cx| this.apply(false, w, cx)))
                    }),
            )
            .child(
                button("OK", t)
                    .bg(rgb(t.accent))
                    .text_color(rgb(t.on_accent))
                    .hover(|s| s.bg(rgb(t.accent).opacity(0.86)))
                    .on_click(cx.listener(|this, _, w, cx| this.apply(true, w, cx))),
            );
        column()
            .id("shader-selector")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .size_full()
            .overflow_hidden()
            .bg(rgb(t.panel))
            .text_color(rgb(t.text))
            .typeset(Type::Label)
            .child(header)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.library(t, w, cx))
                    .child(chains),
            )
            .child(footer)
    }
}
