//! Pan & Scan presets use the same ordered CSV records as the native profile.
//! Drafts stay local to the editor until Save or Save & apply.
const LIMIT: usize = 99; // ID_PANNSCAN_PRESETS_END - ID_PANNSCAN_PRESETS_START
const FIELDS: [&str; 5] = ["Name", "Position X", "Position Y", "Zoom X", "Zoom Y"];

#[derive(Clone, PartialEq, Debug)]
struct Preset([String; 5]);

impl Preset {
    fn parse(row: &str) -> Self {
        let mut fields = row.split(',');
        Self(std::array::from_fn(|_| {
            fields.next().unwrap_or_default().to_owned()
        }))
    }

    fn normalized(&self) -> Result<Self, (usize, &'static str)> {
        let mut values = self.0.clone();
        let name = values[0].trim();
        if name.is_empty() || name.contains(char::is_control) {
            return Err((0, "Enter a preset name."));
        }
        // The native editor substitutes periods for commas in labels.
        values[0] = name.replace(',', ".");
        for (index, text) in values.iter_mut().enumerate().skip(1) {
            let (bounds, message) = if index < 3 {
                (0.0..=1.0, "Position must be between 0 and 1.")
            } else {
                (0.2..=5.0, "Zoom must be between 0.2 and 5.")
            };
            let value = text
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| bounds.contains(v))
                .ok_or((index, message))?;
            *text = format!("{value:.3}");
        }
        Ok(Self(values))
    }
}

#[derive(Default)]
struct Draft {
    rows: Vec<Preset>,
    index: usize,
}

impl Draft {
    fn can_add(&self) -> bool {
        self.rows.len() < LIMIT && self.rows.last().is_none_or(|p| p.0[0] != "New")
    }

    fn add(&mut self) {
        if self.can_add() {
            self.index = self.rows.len();
            self.rows.push(Preset::parse("New,0.500,0.500,1.000,1.000"));
        }
    }

    fn delete(&mut self) {
        if self.index < self.rows.len() {
            self.rows.remove(self.index);
            self.index = self.index.min(self.rows.len().saturating_sub(1));
        }
    }

    fn move_by(&mut self, delta: isize) {
        let next = self.index.saturating_add_signed(delta);
        if next < self.rows.len() {
            self.rows.swap(self.index, next);
            self.index = next;
        }
    }

    fn records(&self) -> Result<Vec<String>, (usize, usize, &'static str)> {
        self.rows
            .iter()
            .enumerate()
            .map(|(i, p)| {
                p.normalized()
                    .map(|row| row.0.join(","))
                    .map_err(|(field, msg)| (i, field, msg))
            })
            .collect()
    }
}

#[cfg(feature = "native")]
pub(super) use ui::{activate, open, presets};

#[cfg(feature = "native")]
mod ui {
    use super::super::{Backend, Input, Store, Theme, panels::icon};
    use super::{Draft, FIELDS, LIMIT, Preset};
    use gpui::{prelude::*, *};
    use mpc_typography::{Type, Typeset};
    use std::{ffi::c_void, rc::Rc};

    unsafe extern "C" {
        fn mpc_pan_scan_list(
            ctx: *mut c_void,
            receive: unsafe extern "C" fn(*mut c_void, *const u16, usize),
        ) -> i32;
        fn mpc_pan_scan_save(rows: *const *const u16, count: usize) -> i32;
        fn mpc_pan_scan_activate(index: usize) -> i32;
    }

    fn load() -> Option<Vec<Preset>> {
        unsafe extern "C" fn receive(ctx: *mut c_void, value: *const u16, len: usize) {
            // The adapter borrows each CString only for the synchronous callback.
            unsafe {
                let row = String::from_utf16_lossy(std::slice::from_raw_parts(value, len));
                (*ctx.cast::<Vec<Preset>>()).push(Preset::parse(&row));
            }
        }
        let mut rows = Vec::new();
        let ok = unsafe { mpc_pan_scan_list((&raw mut rows).cast(), receive) };
        (ok != 0).then_some(rows)
    }

    pub(crate) fn presets() -> Vec<String> {
        load()
            .unwrap_or_default()
            .into_iter()
            .map(|row| row.0[0].clone())
            .collect()
    }

    pub(crate) fn activate(index: usize) -> bool {
        unsafe { mpc_pan_scan_activate(index) != 0 }
    }

    fn save(rows: &[String]) -> bool {
        let wide: Vec<Vec<u16>> = rows
            .iter()
            .map(|s| s.encode_utf16().chain([0]).collect())
            .collect();
        let pointers: Vec<_> = wide.iter().map(|s| s.as_ptr()).collect();
        unsafe { mpc_pan_scan_save(pointers.as_ptr(), pointers.len()) != 0 }
    }

    const TITLE: &str = "Pan & Scan presets";

    pub(crate) fn open(store: Entity<Store>, engine: Rc<Backend>, player: &Window, cx: &mut App) {
        let owner = Store::dialog_owner(player).capture(cx);
        if let Some(handle) = cx.windows().iter().find_map(|w| w.downcast::<Editor>())
            && handle
                .update(cx, |_, w, cx| {
                    owner.attach(w, cx);
                    w.activate_window();
                })
                .is_ok()
        {
            return;
        }
        let min = size(px(610.), px(416.));
        let mut initial = size(px(740.), px(476.));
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
                title: Some(TITLE.into()),
                appears_transparent: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        mpc_preferences::open_dialog(cx, options, move |w, cx| {
            owner.attach(w, cx);
            cx.new(|cx| Editor::new(store, engine, w, cx))
        })
        .detach_and_log_err(cx);
    }

    struct Editor {
        store: Entity<Store>,
        _engine: Rc<Backend>,
        focus: FocusHandle,
        scroll: ScrollHandle,
        draft: Draft,
        inputs: [Entity<Input>; 5],
        loaded: bool,
        error: Option<&'static str>,
    }

    #[derive(Clone, Copy)]
    enum Action {
        Add,
        Delete,
        Move(isize),
        Select(usize),
        Set,
        Save(bool),
        Cancel,
    }

    impl Editor {
        fn new(
            store: Entity<Store>,
            engine: Rc<Backend>,
            w: &mut Window,
            cx: &mut Context<Self>,
        ) -> Self {
            let rows = load();
            let loaded = rows.is_some();
            let theme = store.read(cx).theme().clone();
            let mut editor = Self {
                store: store.clone(),
                _engine: engine,
                focus: cx.focus_handle().tab_stop(true),
                scroll: ScrollHandle::new(),
                draft: Draft {
                    rows: rows.unwrap_or_default(),
                    index: 0,
                },
                inputs: FIELDS.map(|name| {
                    cx.new(|cx| {
                        let mut input = Input::new(cx);
                        input.set_placeholder(name, cx);
                        input.set_theme(&theme, cx);
                        input
                    })
                }),
                loaded,
                error: (!loaded).then_some("Could not read the preset list."),
            };
            cx.observe(&store, |this, store, cx| {
                let t = store.read(cx).theme().clone();
                for input in &this.inputs {
                    input.update(cx, |input, cx| input.set_theme(&t, cx));
                }
                cx.notify();
            })
            .detach();
            editor.show_row(w, cx);
            editor
        }

        fn show_row(&mut self, w: &mut Window, cx: &mut Context<Self>) {
            if let Some(row) = self.draft.rows.get(self.draft.index) {
                for (input, text) in self.inputs.iter().zip(&row.0) {
                    input.update(cx, |i, cx| i.reset(text.clone(), cx));
                }
                self.scroll.scroll_to_item(self.draft.index);
            }
            w.focus(&self.focus, cx);
        }

        fn action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
            if matches!(action, Action::Cancel) {
                w.remove_window();
                return;
            }
            if !self.loaded {
                return;
            }
            self.error = None;
            cx.notify();
            // Keep partial edits when navigating, including invalid input. Save
            // will take the user to the first field that needs attention.
            if let Some(row) = self.draft.rows.get_mut(self.draft.index) {
                row.0 = self.inputs.each_ref().map(|i| i.read(cx).content.clone());
            }
            match action {
                Action::Add => self.draft.add(),
                Action::Delete => self.draft.delete(),
                Action::Move(delta) => self.draft.move_by(delta),
                Action::Select(index) => {
                    if index >= self.draft.rows.len() {
                        return;
                    }
                    self.draft.index = index;
                }
                Action::Set => {
                    let Some(row) = self.draft.rows.get_mut(self.draft.index) else {
                        return;
                    };
                    match row.normalized() {
                        Ok(updated) => *row = updated,
                        Err((field, message)) => {
                            self.error = Some(message);
                            w.focus(&self.inputs[field].read(cx).focus.clone(), cx);
                            return;
                        }
                    }
                }
                Action::Save(apply) => {
                    match self.draft.records() {
                        Err((i, field, message)) => {
                            self.draft.index = i;
                            self.show_row(w, cx);
                            self.error = Some(message);
                            w.focus(&self.inputs[field].read(cx).focus.clone(), cx);
                        }
                        Ok(rows) if !save(&rows) => {
                            self.error = Some("Could not save the presets.")
                        }
                        Ok(_) if apply && !activate(self.draft.index) => {
                            self.error = Some("Saved. Open a video to apply the preset.");
                        }
                        Ok(_) => w.remove_window(),
                    }
                    return;
                }
                Action::Cancel => unreachable!(),
            }
            self.show_row(w, cx);
            if matches!(action, Action::Add) {
                w.focus(&self.inputs[0].read(cx).focus.clone(), cx);
            }
        }

        fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
            let ctrl = e.keystroke.modifiers.control;
            let list = self.focus.is_focused(w);
            let index = self.draft.index;
            let key = e.keystroke.key.as_str();
            let action = match key {
                "escape" => Action::Cancel,
                "tab" => {
                    if e.keystroke.modifiers.shift {
                        w.focus_prev(cx)
                    } else {
                        w.focus_next(cx)
                    }
                    w.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                "n" if ctrl && self.draft.can_add() && !e.is_held => Action::Add,
                "s" if ctrl => Action::Save(false),
                "enter" if ctrl && !self.draft.rows.is_empty() => Action::Save(true),
                "enter" if list => Action::Save(false),
                "enter" if self.inputs.iter().any(|i| i.read(cx).focus.is_focused(w)) => {
                    Action::Set
                }
                "delete" if list && !e.is_held => Action::Delete,
                "up" | "down" if list && ctrl => Action::Move(if key == "up" { -1 } else { 1 }),
                "up" if list => Action::Select(index.saturating_sub(1)),
                "down" if list => Action::Select(index + 1),
                "home" if list => Action::Select(0),
                "end" if list => Action::Select(self.draft.rows.len().saturating_sub(1)),
                _ => return,
            };
            w.prevent_default();
            cx.stop_propagation();
            self.action(action, w, cx);
        }
    }

    fn row() -> Div {
        div().flex().items_center()
    }
    fn column() -> Div {
        div().flex().flex_col()
    }
    fn help(text: &'static str, t: &Theme) -> Div {
        div()
            .typeset(Type::Help)
            .text_color(rgb(t.muted))
            .child(text)
    }

    fn button(
        label: &'static str,
        action: Action,
        enabled: bool,
        t: &Theme,
        cx: &Context<Editor>,
    ) -> Stateful<Div> {
        let primary = matches!(action, Action::Save(false));
        row()
            .id(label)
            .role(Role::Button)
            .aria_label(label)
            .h(px(34.))
            .justify_center()
            .gap(px(5.))
            .px(px(9.))
            .rounded(px(8.))
            .typeset(Type::Button)
            .border_2()
            .border_color(transparent_black())
            .when(primary, |b| {
                b.bg(rgb(t.accent)).text_color(rgb(t.on_accent))
            })
            .when(!primary, |b| b.bg(rgb(t.raised)))
            .when(enabled, |b| {
                let ink = if primary { t.on_accent } else { t.text };
                let fill = if primary { t.accent } else { t.raised };
                b.tab_index(0)
                    .cursor_pointer()
                    .focus_visible(|s| {
                        s.border_color(rgb(if primary { t.on_accent } else { t.accent }))
                    })
                    .hover(|s| s.bg(rgb(fill).blend(rgb(ink).opacity(0.09))))
                    .active(|s| s.bg(rgb(fill).blend(rgb(ink).opacity(0.15))))
                    .on_click(cx.listener(move |this, _, w, cx| this.action(action, w, cx)))
            })
            .when(!enabled, |b| b.opacity(0.45).cursor_not_allowed())
            .when(matches!(action, Action::Add), |b| {
                b.child(icon("plus", t.text, 15.))
            })
            .child(label)
    }

    impl Editor {
        fn sidebar(&self, t: &Theme, cx: &Context<Self>) -> Div {
            let selected = self.draft.index;
            let count = self.draft.rows.len();
            column()
                .flex_none()
                .w(relative(0.36))
                .min_w(px(232.))
                .max_w(px(330.))
                .bg(rgb(t.base))
                .p(px(12.))
                .gap(px(10.))
                .border_r_1()
                .border_color(rgb(t.edge))
                .child(
                    row()
                        .justify_between()
                        .child(
                            div()
                                .typeset(Type::GroupHeading)
                                .child(format!("Presets ({count})")),
                        )
                        .child(button(
                            "New",
                            Action::Add,
                            self.loaded && self.draft.can_add(),
                            t,
                            cx,
                        )),
                )
                .child(
                    div()
                        .id("presets")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .children(self.draft.rows.iter().enumerate().map(|(i, preset)| {
                            let active = i == selected;
                            let name = if preset.0[0].is_empty() {
                                "Untitled".to_owned()
                            } else {
                                preset.0[0].clone()
                            };
                            row()
                                .id(("preset", i))
                                .h(px(40.))
                                .px(px(10.))
                                .gap(px(6.))
                                .rounded(px(8.))
                                .role(Role::Button)
                                .aria_label(name.clone())
                                .aria_selected(active)
                                .cursor_pointer()
                                .when(active, |b| {
                                    b.bg(rgb(t.accent).opacity(0.16)).text_color(rgb(t.accent))
                                })
                                .when(!active, |b| b.hover(|s| s.bg(rgb(t.text).opacity(0.09))))
                                .child(div().flex_1().min_w_0().truncate().child(name))
                                .when(active, |b| b.child(icon("check", t.accent, 16.)))
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.action(Action::Select(i), w, cx)
                                }))
                        })),
                )
                .child(
                    row()
                        .gap(px(6.))
                        .justify_between()
                        .child(button("Up", Action::Move(-1), selected > 0, t, cx))
                        .child(button("Down", Action::Move(1), selected + 1 < count, t, cx))
                        .child(button("Delete", Action::Delete, count > 0, t, cx)),
                )
        }

        fn form(&self, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
            let body = column().flex_1().min_w_0();
            if self.draft.rows.is_empty() {
                return body
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .child(icon("position", t.accent, 30.))
                    .child(div().typeset(Type::GroupHeading).child("No presets"))
                    .when(self.loaded, |d| {
                        d.child(help("Choose New to add a preset.", t))
                            .child(help("An empty list restores defaults on restart.", t))
                    });
            }

            let field = |index: usize| {
                let input = &self.inputs[index];
                let focus = input.read(cx).focus.clone();
                let focused = focus.is_focused(w);
                column()
                    .flex_1()
                    .min_w_0()
                    .gap(px(5.))
                    .child(div().typeset(Type::Button).child(FIELDS[index]))
                    .child(
                        row()
                            .id(("preset-field", index))
                            .cursor_text()
                            .on_mouse_down(MouseButton::Left, move |_, w, cx| w.focus(&focus, cx))
                            .h(px(34.))
                            .px(px(10.))
                            .bg(rgb(t.raised))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(rgb(if focused { t.accent } else { t.edge }))
                            .child(div().flex_1().min_w_0().h(px(20.)).child(input.clone())),
                    )
            };
            let pair = |start, hint| {
                column()
                    .gap(px(5.))
                    .flex_none()
                    .child(
                        row()
                            .gap(px(14.))
                            .child(field(start))
                            .child(field(start + 1)),
                    )
                    .child(help(hint, t))
            };
            body.child(
                column()
                    .id("preset-fields")
                    .overflow_y_scroll()
                    .flex_1()
                    .min_h_0()
                    .p(px(20.))
                    .gap(px(16.))
                    .child(field(0).flex_none())
                    .child(pair(1, "Use 0 to 1. The center is 0.5 on each axis."))
                    .child(pair(3, "Use 0.2 to 5. Original size is 1 on each axis."))
                    .child(
                        row()
                            .flex_none()
                            .gap(px(10.))
                            .child(button("Set", Action::Set, true, t, cx))
                            .child(help("Update the draft in the list.", t)),
                    ),
            )
        }
    }

    impl Render for Editor {
        fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let t = self.store.read(cx).theme();
            let header = row()
                .flex_none()
                .h(px(48.))
                .px(px(14.))
                .gap(px(10.))
                .border_b_1()
                .border_color(rgb(t.edge))
                .child(icon("position", t.accent, 20.))
                .child(
                    row()
                        .h_full()
                        .flex_1()
                        .window_control_area(WindowControlArea::Drag)
                        .typeset(Type::WindowTitle)
                        .child(TITLE),
                )
                .child(
                    row()
                        .id("close-presets")
                        .role(Role::Button)
                        .aria_label("Close presets")
                        .cursor_pointer()
                        .size(px(34.))
                        .justify_center()
                        .rounded(px(8.))
                        .hover(|s| s.bg(rgb(0xb42336)))
                        .child(icon("close", t.text, 16.))
                        .on_click(cx.listener(|this, _, w, cx| this.action(Action::Cancel, w, cx))),
                );
            let footer = row()
                .flex_none()
                .min_h(px(60.))
                .px(px(14.))
                .py(px(8.))
                .gap(px(8.))
                .border_t_1()
                .border_color(rgb(t.edge))
                .child(
                    row()
                        .flex_1()
                        .min_w_0()
                        .gap(px(6.))
                        .when_some(self.error, |d, message| {
                            d.child(icon("warning", t.accent, 16.))
                                .child(div().flex_1().typeset(Type::Help).child(message))
                        })
                        .when(
                            self.error.is_none() && self.draft.rows.len() == LIMIT,
                            |d| d.child(help("Preset limit reached.", t)),
                        ),
                )
                .child(button("Cancel", Action::Cancel, true, t, cx))
                .child(button(
                    "Save & apply",
                    Action::Save(true),
                    !self.draft.rows.is_empty(),
                    t,
                    cx,
                ))
                .child(button("Save", Action::Save(false), self.loaded, t, cx));
            column()
                .id("pan-scan")
                .track_focus(&self.focus)
                .capture_key_down(cx.listener(Self::key))
                .size_full()
                .overflow_hidden()
                .typeset(Type::Label)
                .text_color(rgb(t.text))
                .bg(rgb(t.panel))
                .child(header)
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_h_0()
                        .child(self.sidebar(t, cx))
                        .child(self.form(t, w, cx)),
                )
                .child(footer)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_round_trip_preserves_order_and_native_precision() {
        let mut draft = Draft::default();
        draft.add();
        draft.rows[0].0 = ["16,9 — 宽屏", "0", "1", "0.2", "5"].map(str::to_owned);
        draft.add();
        draft.rows[1].0[3] = "1.3333333".into();
        assert_eq!(
            draft.records().unwrap(),
            [
                "16.9 — 宽屏,0.000,1.000,0.200,5.000",
                "New,0.500,0.500,1.333,1.000"
            ]
        );
    }

    #[test]
    fn reports_invalid_row_and_field_before_saving_anything() {
        let valid = Preset::parse("Centered,0.5,0.5,1,1");
        let mut draft = Draft {
            rows: vec![valid.clone(), valid.clone()],
            index: 0,
        };
        for (field, value) in [
            (0, " "),
            (0, "a\0b"),
            (1, "NaN"),
            (1, "-0.1"),
            (2, "1.1"),
            (3, "0.19"),
            (4, "5.1"),
            (4, "inf"),
            (3, ""),
        ] {
            draft.rows[1] = valid.clone();
            draft.rows[1].0[field] = value.into();
            let (i, bad, _) = draft.records().unwrap_err();
            assert_eq!((i, FIELDS[bad]), (1, FIELDS[field]));
        }
    }

    #[test]
    fn move_and_delete_keep_selection_in_bounds() {
        let mut draft = Draft::default();
        draft.add();
        draft.add();
        assert_eq!(draft.rows.len(), 1);
        draft.rows[0].0[0] = "A".into();
        draft.add();
        draft.move_by(1);
        assert_eq!(draft.index, 1);
        draft.move_by(-1);
        assert_eq!(draft.rows[0].0[0], "New");
        draft.move_by(-1);
        assert_eq!(draft.index, 0);
        draft.move_by(1);
        draft.delete();
        assert_eq!(draft.index, 0);
        assert_eq!(draft.rows[0].0[0], "A");
        draft.delete();
        draft.delete();
        assert!(draft.records().unwrap().is_empty());
        for _ in 0..LIMIT {
            draft.add();
            draft.rows[draft.index].0[0] = "Preset".into();
        }
        draft.add();
        assert_eq!(draft.rows.len(), LIMIT);
    }
}
