use super::*;

impl Settings {
    fn send(&mut self, change: Change, window: &mut Window, cx: &mut Context<Self>) {
        let result = self.store.update(cx, |s, cx| s.apply(change, cx));
        match result {
            Ok(()) if self.mode != Mode::Browse => self.cancel(window, cx),
            Ok(()) => self.error = None,
            Err(message) => self.error = Some(message),
        }
        cx.notify();
    }

    pub(super) fn bind(
        &mut self,
        id: String,
        key: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let clear = self.store.read(cx).snapshot().conflicts(&id, &key);
        let confirmed = matches!(&self.mode, Mode::Conflict { id: i, key: k, clear: c } if *i == id && *k == key && *c == clear);
        if clear.is_empty() || confirmed {
            // Leave capture even if the backend rejects a shortcut.
            if matches!(self.mode, Mode::Capture(_)) {
                self.cancel(window, cx);
            }
            self.send(Change::Bind { id, key, clear }, window, cx);
        } else {
            self.mode = Mode::Conflict { id, key, clear };
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    pub(super) fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Mode::Edit(id) = &self.mode else { return };
        let Some(setting) = self
            .store
            .read(cx)
            .snapshot()
            .options
            .iter()
            .find(|s| s.id == *id)
        else {
            return;
        };
        match setting.value.parse(&self.value.read(cx).content) {
            Ok(value) => self.send(
                Change::Set {
                    id: id.clone(),
                    value,
                },
                window,
                cx,
            ),
            Err(message) => {
                self.error = Some(message);
                cx.notify();
            }
        }
    }

    fn field(
        &self,
        input: &Entity<Input>,
        label: &str,
        t: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let focus = input.read(cx).focus.clone();
        row()
            .id("input-frame")
            .flex_none()
            .h(px(34.))
            .px(px(10.))
            .gap(px(8.))
            .bg(rgb(t.raised))
            .rounded(px(6.))
            .border_1()
            .border_color(rgb(t.edge))
            .debug_selector(|| label.to_owned())
            .focusable()
            .tab_stop(false)
            .on_mouse_down(MouseButton::Left, move |_, w, cx| w.focus(&focus, cx))
            .in_focus(|d| d.border_color(rgb(t.accent)))
            .aria_label(label.to_owned())
    }

    pub(super) fn search(&self, t: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let hint = format!("Search {}", self.page.name().to_lowercase());
        let empty = self.query.read(cx).content.is_empty();
        self.field(&self.query, &hint, t, cx)
            .child(icon("search", 16., t.muted))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h(px(20.))
                    .when(empty, |d| {
                        d.child(
                            div()
                                .absolute()
                                .left(px(2.))
                                .text_color(rgb(t.muted))
                                .child(hint),
                        )
                    })
                    .child(self.query.clone()),
            )
            .when(!empty, |d| {
                d.child(
                    button("clear", "Clear search", t)
                        .size(px(26.))
                        .child(icon("close", 14., t.muted))
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.query.update(cx, |q, cx| q.reset(String::new(), cx));
                            w.focus(&this.query.read(cx).focus.clone(), cx);
                        })),
                )
            })
    }

    fn detail(&self, t: &Theme, data: &Snapshot, cx: &Context<Self>) -> Div {
        let mut detail = column().gap(px(12.)).flex_none();
        match &self.mode {
            Mode::Edit(id) | Mode::Choices(id) => {
                if let Some(s) = data.options.iter().find(|s| &s.id == id) {
                    detail = detail.child(section(&s.label));
                    if !s.description.is_empty() {
                        detail = detail.child(support(&s.description, t));
                    }
                    if matches!(self.mode, Mode::Edit(_)) {
                        detail = detail
                            .child(
                                self.field(&self.value, &s.label, t, cx)
                                    .child(div().w_full().h(px(20.)).child(self.value.clone())),
                            )
                            .child(
                                primary("Save", t)
                                    .on_click(cx.listener(|this, _, w, cx| this.submit(w, cx))),
                            );
                    } else {
                        detail = detail.children(data.choices(s).iter().enumerate().map(
                            |(i, choice)| {
                                let id = s.id.clone();
                                let selected = s.value == Value::Choice(i);
                                let used = data.collision(&id, &Value::Choice(i));
                                let label = used.map_or_else(
                                    || choice.clone(),
                                    |other| format!("{choice} · {other}"),
                                );
                                selection(("choice", i), &label, selected, t).on_click(cx.listener(
                                    move |this, _, w, cx| {
                                        this.send(
                                            Change::Set {
                                                id: id.clone(),
                                                value: Value::Choice(i),
                                            },
                                            w,
                                            cx,
                                        )
                                    },
                                ))
                            },
                        ));
                    }
                }
            }
            Mode::Capture(id) => {
                if let Some(s) = data.shortcuts.iter().find(|s| &s.id == id) {
                    detail = detail
                        .child(section(&s.label))
                        .child(
                            row()
                                .justify_center()
                                .h(px(88.))
                                .rounded(px(8.))
                                .border_2()
                                .border_color(rgb(t.accent))
                                .text_color(rgb(t.accent))
                                .child("Press a shortcut"),
                        )
                        .child(support(
                            "Press Backspace or Delete to clear the binding. Escape cancels.",
                            t,
                        ));
                }
            }
            Mode::Conflict { id, key, clear } => {
                let names = data
                    .shortcuts
                    .iter()
                    .filter(|s| clear.contains(&s.id))
                    .map(|s| s.label.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                let target = data
                    .shortcuts
                    .iter()
                    .find(|s| s.id == *id)
                    .map_or("", |s| s.label.as_str());
                let (id, key) = (id.clone(), key.clone());
                detail = detail
                    .child(
                        row()
                            .gap(px(8.))
                            .child(icon("warning", 18., t.text))
                            .child(section("Shortcut in use")),
                    )
                    .child(format!(
                        "Remove {} from {names} and assign it to {target}?",
                        shortcut_label(&key)
                    ))
                    .child(primary("Reassign shortcut", t).on_click(cx.listener(
                        move |this, _, w, cx| this.bind(id.clone(), key.clone(), w, cx),
                    )));
            }
            Mode::Browse => {}
        }
        detail.child(
            button("cancel", "Cancel", t)
                .h(px(36.))
                .border_1()
                .border_color(rgb(t.edge))
                .child("Cancel")
                .on_click(cx.listener(|this, _, w, cx| this.cancel(w, cx))),
        )
    }

    fn setting(
        &self,
        i: usize,
        s: &Setting,
        data: &Snapshot,
        t: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let choices = data.choices(s);
        let disabled =
            s.unavailable.is_some() || (matches!(s.value, Value::Choice(_)) && choices.is_empty());
        let id = s.id.clone();
        let reset_visible = !disabled && s.value != s.default;
        let caption = column()
            .gap(px(2.))
            .child(s.label.clone())
            .when(!s.description.is_empty(), |d| {
                d.child(support(&s.description, t))
            })
            .when_some(data.collision(&s.id, &s.value), |d, other| {
                d.child(support(&format!("Also assigned to {other}"), t))
            })
            .when_some(s.unavailable.as_deref(), |d, reason| {
                d.child(support(reason, t))
            });
        let setting = row().id(("setting", i)).flex_none();
        let setting = match &s.value {
            Value::Bool(on) => {
                let next = !on;
                let toggle = gpuikit::switch_row(
                    ("switch", i),
                    s.label.clone(),
                    caption,
                    *on,
                    disabled,
                    self.store.read(cx).appearance().reduce_motion || cx.reduce_motion(),
                    t,
                )
                .flex_1()
                .min_w_0()
                // Reserve Reset's width inside the click target until it appears.
                .when(!reset_visible, |d| d.pr(px(40.)))
                .when(!disabled, |d| {
                    d.on_click(cx.listener(move |this, _, w, cx| {
                        this.send(
                            Change::Set {
                                id: id.clone(),
                                value: Value::Bool(next),
                            },
                            w,
                            cx,
                        );
                    }))
                });
                setting.child(toggle)
            }
            value => {
                let (label, choice) = match value {
                    Value::Int(n) => (n.to_string(), false),
                    Value::Float(n) => (n.to_string(), false),
                    Value::Text(text) => (text.clone(), false),
                    Value::Choice(index) => (
                        choices
                            .get(*index)
                            .cloned()
                            .unwrap_or_else(|| "Unavailable".into()),
                        true,
                    ),
                    Value::Bool(_) => unreachable!(),
                };
                let display = if label.is_empty() { "Empty" } else { &label };
                let control = button(("value", i), format!("{} · {display}", s.label), t)
                    .h(px(34.))
                    .px(px(8.))
                    .gap(px(6.))
                    .rounded(px(6.))
                    .min_w(px(64.))
                    .max_w(relative(0.44))
                    .bg(rgb(t.raised))
                    .border_1()
                    .border_color(rgb(t.edge))
                    .child(div().min_w_0().truncate().child(display.to_owned()))
                    .when(choice, |d| d.child(icon("chevron-down", 14., t.muted)))
                    .when(disabled, |d| {
                        d.opacity(0.45).tab_stop(false).cursor_not_allowed()
                    })
                    .when(!disabled, |d| {
                        d.on_click(cx.listener(move |this, _, w, cx| {
                            this.error = None;
                            if choice {
                                this.mode = Mode::Choices(id.clone());
                                w.focus(&this.focus, cx);
                            } else {
                                this.mode = Mode::Edit(id.clone());
                                this.value.update(cx, |v, cx| v.reset(label.clone(), cx));
                                w.focus(&this.value.read(cx).focus.clone(), cx);
                            }
                            cx.notify();
                        }))
                    });
                setting
                    .min_h(px(48.))
                    .pl(px(12.))
                    .py(px(6.))
                    .when(!reset_visible, |d| d.pr(px(30.)))
                    .child(caption.flex_1().min_w_0().mr(px(8.)))
                    .child(control)
            }
        };
        let id = s.id.clone();
        let default = s.default.clone();
        setting.when(reset_visible, |d| {
            d.child(
                reset(i, &s.label, t).on_click(cx.listener(move |this, _, w, cx| {
                    this.send(
                        Change::Set {
                            id: id.clone(),
                            value: default.clone(),
                        },
                        w,
                        cx,
                    );
                })),
            )
        })
    }

    pub(super) fn editor(&self, t: &Theme, data: &Snapshot, cx: &Context<Self>) -> Vec<AnyElement> {
        if self.mode != Mode::Browse {
            return vec![self.detail(t, data, cx).into_any_element()];
        }
        let query = self.query.read(cx).content.trim().to_lowercase();
        let matches = |text: &str| query.is_empty() || text.to_lowercase().contains(&query);
        let mut rows = Vec::new();
        if self.page == Page::Advanced && matches("All player options") {
            rows.push(
                button("native-options", "All player options", t)
                    .h(px(42.))
                    .px(px(12.))
                    .gap(px(8.))
                    .flex_none()
                    .bg(rgb(t.raised))
                    .child(icon("advanced", 18., t.accent))
                    .child("All player options")
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.send(Change::OriginalOptions, w, cx);
                        if this.error.is_none() {
                            w.remove_window();
                        }
                    }))
                    .into_any_element(),
            );
        }
        let kind = match self.page {
            Page::Audio => Some(TrackKind::Audio),
            Page::Subtitles => Some(TrackKind::Subtitle),
            _ => None,
        };
        if let Some(kind) = kind {
            let mut tracks = data
                .tracks
                .iter()
                .enumerate()
                .filter(|(_, track)| track.kind == kind && matches(&track.label))
                .peekable();
            if tracks.peek().is_some() {
                rows.push(group_heading("Track", t).into_any_element());
                for (i, track) in tracks {
                    let id = track.id;
                    rows.push(
                        selection(("track", i), &track.label, track.selected, t)
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.send(Change::SelectTrack { kind, id }, w, cx)
                            }))
                            .into_any_element(),
                    );
                }
            } else if query.is_empty() {
                rows.push(
                    support("No tracks available for the current media.", t).into_any_element(),
                );
            }
        }
        if self.page == Page::Chapters {
            let hours = data.chapters.iter().any(|c| c.start_ms >= 3_600_000);
            for (i, chapter) in data.chapters.iter().enumerate() {
                let ms = chapter.start_ms;
                let time = timestamp(ms, hours);
                let name = if chapter.title.is_empty() {
                    format!("Chapter {}", i + 1)
                } else {
                    chapter.title.clone()
                };
                if !matches(&name) && !matches(&time) {
                    continue;
                }
                rows.push(
                    button(("chapter", i), format!("Seek to {name} at {time}"), t)
                        .min_h(px(44.))
                        .flex_none()
                        .gap(px(12.))
                        .px(px(8.))
                        .justify_start()
                        .child(
                            div()
                                .typeset(Type::ChapterTime)
                                .text_color(rgb(t.accent))
                                .child(time),
                        )
                        .child(div().flex_1().child(name))
                        .on_click(
                            cx.listener(move |this, _, w, cx| this.send(Change::Seek(ms), w, cx)),
                        )
                        .into_any_element(),
                );
            }
        }
        if self.page == Page::Hotkeys && self.input_group == "WinLIRC" && query.is_empty() {
            rows.push(support("Assign a remote command or use the player command ID. Set the repeat interval to 0 to act only on the first press.",t).into_any_element());
        }
        if self.page == Page::Hotkeys && self.input_group == "Keyboard" {
            for (i, s) in data.shortcuts.iter().enumerate() {
                let name = shortcut_label(&s.key);
                if !matches(&s.id) && !matches(&s.label) && !matches(&s.key) && !matches(&name) {
                    continue;
                }
                let id = s.id.clone();
                let target = id.clone();
                let default = s.default.clone();
                rows.push(
                    row()
                        .min_h(px(44.))
                        .flex_none()
                        .gap(px(8.))
                        .border_b_1()
                        .border_color(divider(t))
                        .child(
                            column()
                                .flex_1()
                                .min_w_0()
                                .child(s.label.clone())
                                .child(support(&format!("ID {}", s.id), t)),
                        )
                        .when(s.id == "831", |d| d.child(support("Enter · Reserved", t)))
                        .when(s.id != "831", |d| {
                            d.child(
                                button(("bind", i), format!("Change {} · {name}", s.label), t)
                                    .min_h(px(34.))
                                    .max_w(relative(0.52))
                                    .px(px(10.))
                                    .bg(rgb(t.raised))
                                    .text_color(rgb(t.accent))
                                    .child(name)
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        this.start_capture(id.clone(), w, cx);
                                    })),
                            )
                        })
                        .when(s.key != s.default, |d| {
                            d.child(reset(i, &s.label, t).on_click(cx.listener(
                                move |this, _, w, cx| {
                                    this.bind(target.clone(), default.clone(), w, cx)
                                },
                            )))
                        })
                        .into_any_element(),
                );
            }
        }
        let mut groups: Vec<(&str, Vec<AnyElement>)> = Vec::new();
        for (i, s) in data.options.iter().enumerate().filter(|(_, s)| {
            s.page == self.page && (self.page != Page::Hotkeys || s.group == self.input_group)
        }) {
            let selected = match &s.value {
                Value::Choice(i) => data.choices(s).get(*i).map_or("", String::as_str),
                Value::Text(alias) => alias,
                _ => "",
            };
            let group_name = groups::section_for(s);
            if !matches(group_name)
                && !matches(selected)
                && ![&s.group, &s.label, &s.description, &s.id]
                    .into_iter()
                    .any(|v| matches(v))
            {
                continue;
            }
            let element = self.setting(i, s, data, t, cx).into_any_element();
            if let Some((_, group)) = groups.iter_mut().find(|(name, _)| *name == group_name) {
                group.push(element);
            } else {
                groups.push((group_name, vec![element]));
            }
        }
        for (group, controls) in groups {
            rows.push(
                group_panel(group, t)
                    .when(!rows.is_empty(), |d| d.mt(px(12.)))
                    .children(controls)
                    .into_any_element(),
            );
        }
        if rows.is_empty() {
            let text = if !query.is_empty() {
                "No matches. Try a different search."
            } else if self.page == Page::Chapters {
                "No chapters available for the current media."
            } else {
                "No settings available in this section."
            };
            rows.push(support(text, t).into_any_element());
        }
        rows
    }
}

fn section(label: &str) -> Div {
    div()
        .flex_none()
        .typeset(Type::GroupHeading)
        .child(label.to_owned())
}
pub(super) fn support(label: &str, t: &Theme) -> Div {
    div()
        .typeset(Type::Help)
        .text_color(rgb(t.muted))
        .child(label.to_owned())
}
fn reset(i: usize, label: &str, t: &Theme) -> Stateful<Div> {
    button(("reset", i), format!("Reset {label}"), t)
        .size(px(30.))
        .flex_none()
        .child(icon("reset", 16., t.muted))
}
fn primary(label: &'static str, t: &Theme) -> Stateful<Div> {
    button_base("confirm", label, t)
        .h(px(36.))
        .bg(rgb(t.accent))
        .text_color(rgb(t.on_accent))
        .child(label)
        .hover(|s| s.bg(rgb(t.accent).opacity(0.88)))
        .active(|s| s.bg(rgb(t.accent).opacity(0.82)))
}
fn selection(id: impl Into<ElementId>, label: &str, selected: bool, t: &Theme) -> Stateful<Div> {
    button(id, label.to_owned(), t)
        .aria_selected(selected)
        .min_h(px(44.))
        .flex_none()
        .gap(px(10.))
        .px(px(10.))
        .when(selected, |d| d.bg(rgb(t.accent).opacity(0.16)))
        .child(div().flex_1().child(label.to_owned()))
        .when(selected, |d| d.child(icon("check", 16., t.accent)))
}
fn shortcut_label(key: &str) -> String {
    if key.is_empty() {
        return "Unbound".into();
    }
    let mut rest = key;
    let mut display = String::new();
    for (prefix, label) in [
        ("fn-", "Fn+"),
        ("ctrl-", "Ctrl+"),
        ("alt-", "Alt+"),
        ("win-", "Win+"),
        ("shift-", "Shift+"),
    ] {
        if let Some(suffix) = rest.strip_prefix(prefix) {
            rest = suffix;
            display.push_str(label);
        }
    }
    display + &rest.to_uppercase()
}
pub(crate) fn timestamp(ms: u64, hours: bool) -> String {
    mpc_typography::clock(ms, if hours { 3_600_000 } else { 0 })
}
