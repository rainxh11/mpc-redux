use super::*;
use search::{Filter, Hit};

impl Settings {
    pub(super) fn send(&mut self, change: Change, window: &mut Window, cx: &mut Context<Self>) {
        if let Change::Set {
            id,
            value: Value::Action { confirm },
        } = &change
            && let Some(dialog) = self.store.read(cx).dialog_action
            && (dialog.handles)(id)
        {
            self.open_action(id, *confirm, dialog.open, window, cx);
            return;
        }
        let reset_style = matches!(change, Change::ResetSubtitleStyle);
        let result = self.store.update(cx, |s, cx| s.apply(change, cx));
        if reset_style && result.is_ok() {
            self.clear_sample(window);
        }
        match result {
            Ok(()) if self.mode != Mode::Browse => {
                if matches!(self.mode, Mode::ResetBindings(_)) {
                    self.selected_commands = None;
                }
                self.cancel(window, cx)
            }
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
        // Validate before offering to reassign a reserved key such as Enter.
        if let Err(message) = crate::hotkeys::encode(&key) {
            self.cancel(window, cx);
            self.error = Some(message);
            return;
        }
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
        if let Mode::Choices(s) = &self.mode {
            let filter = self.value.read(cx).content.trim().to_lowercase();
            if !filter.is_empty() {
                let mut matches = self
                    .store
                    .read(cx)
                    .snapshot()
                    .choices(s)
                    .iter()
                    .enumerate()
                    .filter(|(_, name)| name.to_lowercase().contains(&filter));
                if let Some((index, _)) = matches.next()
                    && matches.next().is_none()
                {
                    self.send(
                        Change::Set {
                            id: s.id.clone(),
                            value: Value::Choice(index),
                        },
                        window,
                        cx,
                    );
                }
            }
            return;
        }
        let Mode::Edit(setting) = &self.mode else {
            return;
        };
        let content = &self.value.read(cx).content;
        let parsed = if setting.color_picker() {
            pickers::parse_rgb(content)
                .map(|n| Value::Text(format!("#{n:06X}")))
                .ok_or_else(|| "Enter a six-digit color, for example #FFCC80.".to_owned())
        } else {
            setting.value.parse(content)
        };
        match parsed {
            Ok(value) => self.send(
                Change::Set {
                    id: setting.id.clone(),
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

    pub(super) fn field(
        &self,
        input: &Entity<Input>,
        label: &str,
        t: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let focus = input.read(cx).focus.clone();
        row()
            .id(("input-frame", input.entity_id()))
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
        let target = self.active_section().unwrap_or(self.page.name());
        let hint = format!("Search {}", target.to_lowercase());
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
                                .right_0()
                                .truncate()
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

    pub(super) fn choice_search(&self, data: &Snapshot) -> bool {
        matches!(&self.mode,Mode::Choices(s) if data.choices(s).len() > 10)
    }

    pub(super) fn choice_field(&self, t: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        self.field(&self.value, "Filter choices", t, cx)
            .child(icon("search", 16., t.muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(20.))
                    .child(self.value.clone()),
            )
            .when(!self.value.read(cx).content.is_empty(), |d| {
                d.child(
                    button("clear-filter", "Clear filter", t)
                        .size(px(26.))
                        .child(icon("close", 14., t.muted))
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.value.update(cx, |v, cx| v.reset(String::new(), cx));
                            w.focus(&this.value.read(cx).focus.clone(), cx);
                        })),
                )
            })
    }

    fn detail(&self, t: &Theme, data: &Snapshot, cx: &Context<Self>) -> Div {
        let mut detail = column().gap(px(12.)).flex_none();
        match &self.mode {
            Mode::Edit(s) | Mode::Choices(s) => {
                detail = detail
                    .child(group_heading(groups::section_for(s), t))
                    .child(section(&s.label));
                if !s.description.is_empty() {
                    detail = detail.child(support(&s.description, t));
                }
                if matches!(self.mode, Mode::Edit(_)) {
                    let field = self
                        .field(&self.value, &s.label, t, cx)
                        .when(s.color_picker(), |d| {
                            d.when_some(
                                pickers::parse_rgb(&self.value.read(cx).content),
                                |d, color| d.child(pickers::swatch(color, t)),
                            )
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h(px(20.))
                                .child(self.value.clone()),
                        );
                    detail = if let Some(picker) = s.path_picker(data) {
                        let id = s.id.clone();
                        let browse = picker.button(
                            format!("Browse for {}", s.label),
                            &self.value,
                            t,
                            cx,
                            move |this| matches!(&this.mode, Mode::Edit(row) if row.id == id),
                            |this, error| this.error = error,
                        );
                        let input = row()
                            .gap(px(6.))
                            .child(field.flex_1().min_w_0())
                            .child(browse);
                        detail
                            .child(input)
                            .when(picker == PathPicker::SearchFolders, |d| {
                                d.child(support(
                                    "Choose folders to add, or separate paths with semicolons.",
                                    t,
                                ))
                            })
                    } else {
                        detail.child(field)
                    };
                    detail = detail
                        .when(s.color_picker(), |d| d.child(self.colors(t, cx)))
                        .when(s.font_picker(), |d| d.child(self.families(t, cx)))
                        .when(s.logo_picker(), |d| d.child(self.logo_controls(t, cx)))
                        .when_some(s.slider_range(), |d, (min, max)| {
                            let current = self.value.read(cx).content.trim().parse().unwrap_or(min);
                            d.child(
                                row()
                                    .gap(px(10.))
                                    .child(support(&min.to_string(), t))
                                    .child(div().flex_1().child(self.slider.render(
                                        &s.label,
                                        current,
                                        (min, max),
                                        t,
                                        cx,
                                    )))
                                    .child(support(&max.to_string(), t)),
                            )
                        })
                        .child(
                            primary(
                                if s.id == "subsource.key"
                                    && self.value.read(cx).content.trim().is_empty()
                                {
                                    "Remove key"
                                } else {
                                    "Save"
                                },
                                t,
                            )
                            .on_click(cx.listener(|this, _, w, cx| this.submit(w, cx))),
                        );
                } else {
                    let choices = data.choices(s);
                    let filter = self.value.read(cx).content.trim().to_lowercase();
                    let mut visible = choices
                        .iter()
                        .enumerate()
                        .filter(|(_, name)| {
                            filter.is_empty() || name.to_lowercase().contains(&filter)
                        })
                        .peekable();
                    if visible.peek().is_none() {
                        detail = detail.child(support("No matching choices.", t));
                    }
                    detail = detail.children(visible.map(|(i, choice)| {
                        let id = s.id.clone();
                        let selected = s.value == Value::Choice(i);
                        let used = data.collision(&id, &Value::Choice(i));
                        let label = used
                            .map_or_else(|| choice.clone(), |other| format!("{choice} · {other}"));
                        selection(("choice", i), &label, None, selected, t).on_click(cx.listener(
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
                    }));
                }
            }
            Mode::ResetBindings(ids) => {
                let names = data
                    .shortcuts
                    .iter()
                    .filter(|s| ids.contains(&s.id))
                    .map(|s| s.label.as_str())
                    .collect::<Vec<_>>();
                let change = Change::ResetBindings(ids.clone());
                let target = match names.as_slice() {
                    [only] => only.to_string(),
                    _ => format!("{} commands", names.len()),
                };
                let help = "Restore the default keyboard, mouse, media key and WinLIRC bindings for the selected commands.";
                let conflicts = data.reset_conflicts(ids);
                detail = detail
                    .child(section(&format!("Reset bindings for {target}?")))
                    .child(support(help, t))
                    .when(!conflicts.is_empty(), |d| {
                        d.child(shortcut_warning(
                            "These commands will share a shortcut after reset.",
                            t,
                        ))
                        .children(
                            conflicts
                                .into_iter()
                                .map(|conflict| support(&conflict, t).debug_selector(|| conflict)),
                        )
                    })
                    .child(primary("Reset bindings", t).on_click(
                        cx.listener(move |this, _, w, cx| this.send(change.clone(), w, cx)),
                    ))
                    .when(names.len() > 1, |d| d.child(support(&names.join(", "), t)));
            }
            Mode::FilterGroup { group, enabled } => {
                let change = Change::FilterGroup {
                    group: group.clone(),
                    enabled: *enabled,
                };
                let action = if *enabled { "Enable" } else { "Disable" };
                detail = detail
                    .child(section(&format!("{action} all {}?", group.to_lowercase())))
                    .child(support("This changes every switch in the group.", t))
                    .child(primary("Confirm", t).on_click(
                        cx.listener(move |this, _, w, cx| this.send(change.clone(), w, cx)),
                    ));
            }
            Mode::ReplaceExport(path) => {
                let path = path.clone();
                detail = detail
                    .child(section("Replace existing settings file?"))
                    .child(support(
                        "The file with the required extension already exists.",
                        t,
                    ))
                    .child(path.display().to_string())
                    .child(primary("Replace file", t).on_click(
                        cx.listener(move |this, _, w, cx| this.export_to(path.clone(), w, cx)),
                    ));
            }
            Mode::Confirm(s) => {
                let id = s.id.clone();
                detail = detail
                    .child(group_heading(groups::section_for(s), t))
                    .child(
                        row()
                            .gap(px(8.))
                            .child(icon("warning", 18., t.accent))
                            .child(section(&format!("{}?", s.label))),
                    )
                    .when(!s.description.is_empty(), |d| {
                        d.child(support(&s.description, t))
                    })
                    .child(
                        primary("Confirm", t).on_click(cx.listener(move |this, _, w, cx| {
                            this.send(
                                Change::Set {
                                    id: id.clone(),
                                    value: Value::Action { confirm: true },
                                },
                                w,
                                cx,
                            )
                        })),
                    );
            }
            Mode::Capture(ShortcutCapture { id, .. }) => {
                if let Some(s) = data.shortcuts.iter().find(|s| &s.id == id) {
                    let action = |label: &'static str, key: &'static str| {
                        let id = id.clone();
                        button(label, label, t)
                            .flex_1()
                            .min_h(px(36.))
                            .border_1()
                            .border_color(rgb(t.edge))
                            .child(label)
                            .on_click(cx.listener(move |this, _, w, cx| {
                                if matches!(&this.mode, Mode::Capture(target) if target.id == id) {
                                    this.bind(id.clone(), key.into(), w, cx);
                                }
                            }))
                    };
                    detail = detail
                        .child(section(&s.label))
                        .child(
                            row()
                                .justify_center()
                                .h(px(64.))
                                .rounded(px(8.))
                                .border_2()
                                .border_color(rgb(t.accent))
                                .text_color(rgb(t.accent))
                                .child("Press a shortcut"),
                        )
                        .child(support(
                            "Press Backspace or Delete to clear the binding. Escape cancels.",
                            t,
                        ))
                        .child(
                            row()
                                .gap(px(8.))
                                .child(action("Assign Escape", "escape"))
                                .child(action("Assign Delete", "delete")),
                        )
                        .child(
                            row()
                                .gap(px(8.))
                                .child(action("Assign Backspace", "backspace"))
                                .child(action("Clear binding", "")),
                        );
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
            Mode::Sections => detail = detail.child(self.sections(t, data, cx)),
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
        matched_choice: Option<&str>,
        data: &Snapshot,
        t: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let choices = data.choices(s);
        let reason = s.unavailable.as_deref().or_else(|| data.disabled_reason(s));
        let disabled =
            reason.is_some() || (matches!(s.value, Value::Choice(_)) && choices.is_empty());
        let id = s.id.clone();
        let reset_visible = !disabled && s.value != s.default;
        let caption = column()
            .gap(px(2.))
            .child(s.label.clone())
            .when(!s.description.is_empty(), |d| {
                d.child(support(&s.description, t))
            })
            .when_some(matched_choice, |d, choice| {
                d.child(support(&format!("Choice · {choice}"), t))
            })
            .when_some(data.collision(&s.id, &s.value), |d, other| {
                d.child(support(&format!("Also assigned to {other}"), t))
            })
            .when_some(reason, |d, reason| d.child(support(reason, t)));
        let setting = row().id(("setting", i)).flex_none();
        let setting = match &s.value {
            Value::Action { confirm } => {
                let confirm = *confirm;
                let caption = caption.when(id == paths::EXPORT, |d| {
                    d.when_some(self.last_export.as_ref(), |d, message| {
                        d.child(
                            support(message, t)
                                .id("export-status")
                                .debug_selector(|| "Settings exported".into())
                                .role(Role::Status)
                                .aria_label(message.clone())
                                .truncate()
                                .text_ellipsis_middle(),
                        )
                    })
                });
                return setting.child(
                    button(("action", i), s.label.clone(), t)
                        .min_h(px(46.))
                        .flex_1()
                        .gap(px(10.))
                        .px(px(10.))
                        .py(px(6.))
                        .child(caption.flex_1().min_w_0())
                        .child(icon(
                            if confirm { "warning" } else { "chevron-right" },
                            16.,
                            t.accent,
                        ))
                        .when(disabled, |d| d.cursor_not_allowed().tab_stop(false))
                        .when(!disabled, |d| {
                            d.on_click(cx.listener(move |this, _, w, cx| {
                                if id == paths::EXPORT {
                                    this.choose_export(w, cx);
                                } else if confirm {
                                    let Some(row) =
                                        this.store.read(cx).snapshot().options.get(i).filter(|s| {
                                            s.id == id
                                                && matches!(
                                                    s.value,
                                                    Value::Action { confirm: true }
                                                )
                                                && s.unavailable.is_none()
                                        })
                                    else {
                                        return;
                                    };
                                    this.mode = Mode::Confirm(Box::new(row.clone()));
                                    this.detail_scroll = ScrollHandle::new();
                                    this.error = None;
                                    w.focus(&this.focus, cx);
                                    cx.notify();
                                } else {
                                    this.send(
                                        Change::Set {
                                            id: id.clone(),
                                            value: Value::Action { confirm },
                                        },
                                        w,
                                        cx,
                                    );
                                }
                            }))
                        }),
                );
            }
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
                    Value::Bool(_) | Value::Action { .. } => unreachable!(),
                };
                let display = if label.is_empty() { "Empty" } else { &label };
                let font = s.font_picker();
                let searchable = choice && choices.len() > 10;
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
                    .when(s.color_picker(), |d| {
                        d.when_some(pickers::parse_rgb(display), |d, color| {
                            d.child(pickers::swatch(color, t))
                        })
                    })
                    .child(div().min_w_0().truncate().child(display.to_owned()))
                    .when(choice, |d| d.child(icon("chevron-down", 14., t.muted)))
                    .when(disabled, |d| {
                        d.opacity(0.45).tab_stop(false).cursor_not_allowed()
                    })
                    .when(!disabled, |d| {
                        d.on_click(cx.listener(move |this, _, w, cx| {
                            let Some(row) = this
                                .store
                                .read(cx)
                                .snapshot()
                                .options
                                .get(i)
                                .filter(|s| s.id == id && s.unavailable.is_none())
                            else {
                                return;
                            };
                            let row = Box::new(row.clone());
                            this.error = None;
                            this.detail_scroll = ScrollHandle::new();
                            if choice {
                                this.mode = Mode::Choices(row);
                                this.value.update(cx, |v, cx| {
                                    v.reset(String::new(), cx);
                                    v.set_placeholder("Filter choices", cx);
                                });
                                if searchable {
                                    w.focus(&this.value.read(cx).focus.clone(), cx);
                                } else {
                                    w.focus(&this.focus, cx);
                                }
                            } else {
                                let logo = row.logo_picker();
                                this.mode = Mode::Edit(row);
                                if font {
                                    this.fonts
                                        .get_or_insert_with(|| w.text_system().all_font_names());
                                }
                                this.value.update(cx, |v, cx| {
                                    v.masked = id == "subsource.key";
                                    v.set_placeholder(
                                        if v.masked {
                                            "Paste a new SubSource API key"
                                        } else if logo {
                                            "Image file path"
                                        } else {
                                            ""
                                        },
                                        cx,
                                    );
                                    v.reset(
                                        if v.masked {
                                            String::new()
                                        } else {
                                            label.clone()
                                        },
                                        cx,
                                    );
                                });
                                if logo {
                                    this.preview_logo(w, cx);
                                }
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
                    .when_some(s.browse_action(data), |d, action| {
                        let id = action.id.clone();
                        d.child(
                            button(("browse", i), action.label.clone(), t)
                                .size(px(34.))
                                .flex_none()
                                .child(icon("folder", 17., t.text))
                                .when(disabled || action.unavailable.is_some(), |d| {
                                    d.opacity(0.45).tab_stop(false).cursor_not_allowed()
                                })
                                .when(!disabled && action.unavailable.is_none(), |d| {
                                    d.on_click(cx.listener(move |this, _, w, cx| {
                                        this.send(
                                            Change::Set {
                                                id: id.clone(),
                                                value: Value::Action { confirm: false },
                                            },
                                            w,
                                            cx,
                                        )
                                    }))
                                }),
                        )
                    })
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

    pub(super) fn editor(
        &mut self,
        t: &Theme,
        data: &Snapshot,
        available: Size<Pixels>,
        single: bool,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        if self.mode != Mode::Browse {
            return vec![self.detail(t, data, cx).into_any_element()];
        }
        let global = self.searching(cx);
        let input = if global { &self.global } else { &self.query };
        let query = input.read(cx).content.trim().to_lowercase();
        let mut results = Vec::new();
        let mut choices = Vec::new();
        let pages = if global {
            search::pages(data, &query)
        } else {
            PAGES
        };
        for page in pages {
            if !global && page != self.page {
                continue;
            }
            let filter = Filter {
                page,
                query: &query,
                global,
            };
            let mut rows = self.page_rows(t, data, available, filter, &mut choices, cx);
            if page == Page::Appearance
                && let Some(appearance) = self.appearance(t, single, filter, cx)
            {
                rows.insert(0, appearance.into_any_element());
            }
            if global && !rows.is_empty() {
                results.push(
                    row()
                        .flex_none()
                        .gap(px(8.))
                        .when(!results.is_empty(), |d| d.mt(px(12.)))
                        .typeset(Type::Navigation)
                        .text_color(rgb(t.accent))
                        .child(icon(page.icon(), 18., t.accent))
                        .child(page.name())
                        .into_any_element(),
                );
            }
            results.extend(rows);
        }
        // A command can be an available choice on many mouse controls.
        // Keep these secondary matches below all directly matched settings.
        results.extend(choices);
        if results.is_empty() {
            let text = if !query.is_empty() {
                "No matches. Try a different search."
            } else if self.page == Page::Chapters {
                "No chapters available for the current media."
            } else {
                "No settings available in this section."
            };
            results.push(
                support(text, t)
                    .debug_selector(|| text.into())
                    .into_any_element(),
            );
        }
        results
    }

    fn page_rows(
        &mut self,
        t: &Theme,
        data: &Snapshot,
        available: Size<Pixels>,
        filter: Filter<'_>,
        choices: &mut Vec<AnyElement>,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let Filter {
            page,
            query,
            global,
        } = filter;
        let section = if global { None } else { self.active_section() };
        let matches = |text: &str| query.is_empty() || text.to_lowercase().contains(query);
        let mut rows = Vec::new();
        let style_section = page == Page::Subtitles
            && section.is_none_or(|name| name == "Subtitle style")
            && data
                .options
                .iter()
                .any(|s| groups::topic(s) == "Subtitle style");
        let show_reset = style_section && matches("Reset subtitle style");
        let kind = match page {
            Page::Audio => Some(TrackKind::Audio),
            Page::Subtitles => Some(TrackKind::Subtitle),
            _ => None,
        };
        if let Some(kind) = kind
            && section.is_none()
        {
            let mut tracks = data
                .tracks
                .iter()
                .enumerate()
                .filter(|(_, track)| track.kind == kind)
                .filter_map(|(i, track)| {
                    let folder = track.audio_folder();
                    filter
                        .matches(&["Track", &track.label, folder.as_deref().unwrap_or_default()])
                        .then_some((i, track, folder))
                })
                .peekable();
            if tracks.peek().is_some() {
                rows.push(group_heading("Track", t).into_any_element());
                let revision = self.store.read(cx).track_revision;
                for (i, track, folder) in tracks {
                    let id = track.id;
                    // GPUI retains a pending press by element ID across redraws.
                    // Also check the live revision if the old listener is still painted.
                    rows.push(
                        selection(
                            format!("track-{revision}-{i}"),
                            &track.label,
                            folder.as_deref(),
                            track.selected,
                            t,
                        )
                        .on_click(cx.listener(move |this, _, w, cx| {
                            if this.store.read(cx).track_revision == revision {
                                this.send(Change::SelectTrack { kind, id }, w, cx)
                            }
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
        if page == Page::Chapters {
            let hours = data.chapters.iter().any(|c| c.start_ms >= 3_600_000);
            for (i, chapter) in data.chapters.iter().enumerate() {
                let ms = chapter.start_ms;
                let time = timestamp(ms, hours);
                let name = if chapter.title.is_empty() {
                    format!("Chapter {}", i + 1)
                } else {
                    chapter.title.clone()
                };
                if !filter.matches(&[&name, &time]) {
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
        if page == Page::Hotkeys && self.input_group == "WinLIRC" && query.is_empty() {
            rows.push(support("Assign a remote command or use the player command ID. Set the repeat interval to 0 to act only on the first press.",t).into_any_element());
        }
        if page == Page::Hotkeys && (global || self.input_group == "Keyboard") {
            for (i, s) in data.shortcuts.iter().enumerate() {
                let name = shortcut_label(&s.key);
                let matched = if global {
                    filter.matches(&["Keyboard", &s.label, &s.id, &s.key, &name])
                } else {
                    bulk::matches_shortcut(s, query, &name)
                };
                if !matched {
                    continue;
                }
                if global && rows.is_empty() {
                    rows.push(group_heading("Keyboard", t).into_any_element());
                }
                let warning = data
                    .shortcut_conflict(&s.id, &s.key)
                    .map(|other| format!("Also assigned to {other}"));
                if !global
                    && let Some(selected) = &self.selected_commands
                    && s.id != "831"
                {
                    let select = self.select_command(i, s, selected.contains(&s.id), name, t, cx);
                    rows.push(if let Some(warning) = warning {
                        column()
                            .flex_none()
                            .child(select.aria_description(warning.clone()))
                            .child(shortcut_warning(&warning, t))
                            .into_any_element()
                    } else {
                        select.into_any_element()
                    });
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
                                .child(support(&format!("ID {}", s.id), t))
                                .when_some(warning.as_deref(), |d, text| {
                                    d.child(shortcut_warning(text, t))
                                }),
                        )
                        .when(s.id == "831", |d| d.child(support("Enter · Reserved", t)))
                        .when(s.id != "831", |d| {
                            d.child(
                                button(("bind", i), format!("Change {} · {name}", s.label), t)
                                    .when_some(warning, |d, text| d.aria_description(text))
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
                        .when(s.id != "831" && s.key != s.default, |d| {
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
        // Keep each format's association and restore controls next to its
        // extensions, including when the user searches for a suffix like mkv.
        let matching_formats: std::collections::HashSet<_> = data
            .options
            .iter()
            .filter(|s| {
                !query.is_empty()
                    && s.page == page
                    && s.group.starts_with("Formats › ")
                    && matches!(&s.value,Value::Text(value) if matches(value))
            })
            .map(|s| s.group.as_str())
            .collect();
        let mut groups: Vec<(&str, Vec<AnyElement>)> = Vec::new();
        let mut style_start = None;
        for (i, s) in data.options.iter().enumerate().filter(|(_, s)| {
            s.page == page
                && (global || page != Page::Hotkeys || s.group == self.input_group)
                && section.is_none_or(|name| name == groups::topic(s))
        }) {
            let group_name = groups::section_for(s);
            // Existing native browse commands apply immediately. Keep them
            // next to the saved value and retain stand-alone search hits.
            if matches!(s.value, Value::Action { confirm: false })
                && s.id.ends_with(".browse")
                && data.options.iter().any(|target| {
                    target.browse_id() == Some(s.id.as_str())
                        && filter.setting(target, data).is_some()
                })
            {
                continue;
            }
            if !matching_formats.contains(s.group.as_str()) {
                match filter.setting(s, data) {
                    None => continue,
                    Some(Hit::Choice(name)) => {
                        choices.push(
                            group_panel(&format!("{} · {group_name}", page.name()), t)
                                .child(self.setting(i, s, Some(name), data, t, cx))
                                .into_any_element(),
                        );
                        continue;
                    }
                    Some(Hit::Direct) => {}
                }
            }
            if page == Page::Subtitles && groups::topic(s) == "Subtitle style" {
                style_start.get_or_insert(rows.len() + groups.len());
            }
            let element = self.setting(i, s, None, data, t, cx).into_any_element();
            if let Some((_, group)) = groups.iter_mut().find(|(name, _)| *name == group_name) {
                group.push(element);
            } else {
                groups.push((group_name, vec![element]));
            }
        }
        if page == Page::Hotkeys
            && let Some(connection) = self.winlirc_connection(t, cx)
        {
            if let Some((_, controls)) = groups.iter_mut().find(|(name, _)| *name == "WinLIRC") {
                controls.push(connection.into_any_element());
            } else {
                groups.insert(0, ("WinLIRC", vec![connection.into_any_element()]));
            }
        }
        // The native catalog enumerates all per-format rows before the global
        // association commands. Keep those commands ahead of the long list.
        if let Some(global) = groups.iter().position(|(name, _)| *name == "Formats")
            && let Some(first) = groups
                .iter()
                .position(|(name, _)| name.starts_with("Formats › "))
            && first < global
        {
            groups[first..=global].rotate_right(1);
        }
        if page == Page::Filters && (query.is_empty() || global) {
            for group in ["Source filters", "Video decoders", "Audio decoders"] {
                if !filter.matches(&["Enable all", group])
                    && !filter.matches(&["Disable all", group])
                {
                    continue;
                }
                let mut members = data
                    .options
                    .iter()
                    .filter(|s| s.page == page && s.group == group)
                    .peekable();
                if members.peek().is_none() || members.any(|s| s.unavailable.is_some()) {
                    continue;
                }
                let actions = self.filter_actions(group, t, cx).into_any_element();
                if let Some((_, controls)) = groups.iter_mut().find(|(name, _)| *name == group) {
                    controls.insert(0, actions);
                } else if global {
                    groups.push((group, vec![actions]));
                }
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
        let style_index = style_start.unwrap_or(rows.len());
        if (style_start.is_some() || (style_section && matches("Subtitle preview")))
            && let Some(panel) = self.style_preview(t, available, show_reset, cx)
        {
            rows.insert(style_index, panel.into_any_element());
        } else if show_reset {
            rows.insert(
                style_index,
                self.reset_style(t, cx)
                    .child("Reset subtitle style")
                    .into_any_element(),
            );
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
fn shortcut_warning(text: &str, t: &Theme) -> Div {
    row()
        .gap(px(5.))
        .debug_selector(|| text.to_owned())
        .child(icon("warning", 14., t.accent))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .typeset(Type::Help)
                .child(text.to_owned()),
        )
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
fn selection(
    id: impl Into<ElementId>,
    label: &str,
    folder: Option<&str>,
    selected: bool,
    t: &Theme,
) -> Stateful<Div> {
    let name = folder.map_or_else(|| label.to_owned(), |path| format!("{label} · {path}"));
    button(id, name, t)
        .aria_selected(selected)
        .min_h(px(44.))
        .flex_none()
        .gap(px(10.))
        .px(px(10.))
        .when(selected, |d| d.bg(rgb(t.accent).opacity(0.16)))
        .child(
            column()
                .flex_1()
                .min_w_0()
                .child(label.to_owned())
                .when_some(folder, |d, path| {
                    d.py(px(4.))
                        .gap(px(2.))
                        .child(support(path, t).truncate().text_ellipsis_middle())
                }),
        )
        .when(selected, |d| d.child(icon("check", 16., t.accent)))
}
pub(super) fn shortcut_label(key: &str) -> String {
    if key.is_empty() {
        "Unbound".into()
    } else {
        crate::hotkeys::display(key)
    }
}
pub(crate) fn timestamp(ms: u64, hours: bool) -> String {
    mpc_typography::clock(ms, if hours { 3_600_000 } else { 0 })
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::{Change, Page, Setting, Settings, Snapshot, Store, Value};
    use gpui::{AppContext, Modifiers, TestAppContext, VisualTestContext, px, size};
    #[test]
    fn subsource_key_is_masked_and_never_enters_the_snapshot() {
        use std::{cell::Cell, rc::Rc};
        let mut app = TestAppContext::single();
        let dir = tempfile::tempdir().unwrap();
        let saved = Rc::new(Cell::new(false));
        let store = app.update(|cx| {
            let flag = saved.clone();
            let state = saved.clone();
            let snapshot = move || {
                let label = Value::Text(if state.get() { "Saved" } else { "Add key" }.into());
                Snapshot {
                    options: vec![Setting {
                        id: "subsource.key".into(),
                        page: Page::Subtitles,
                        group: "Online subtitles".into(),
                        label: "SubSource API key".into(),
                        description: String::new(),
                        value: label.clone(),
                        default: label,
                        choices: vec![],
                        unavailable: None,
                    }],
                    ..Default::default()
                }
            };
            cx.new(|_| {
                Store::new(
                    dir.path().join("prefs.json"),
                    snapshot(),
                    move |change, _| {
                        let Change::Set {
                            value: Value::Text(key),
                            ..
                        } = change
                        else {
                            panic!()
                        };
                        assert!(key.is_empty() || key == "abc");
                        flag.set(!key.is_empty());
                        Ok(())
                    },
                )
                .with_reload(snapshot)
            })
        });
        let (ui, cx) =
            app.add_window_view(|w, cx| Settings::new(store.clone(), Page::Subtitles, w, cx));
        cx.simulate_resize(size(px(680.), px(820.)));
        let click = |cx: &mut VisualTestContext, label| {
            cx.update(|w, cx| w.draw(cx).clear(cx));
            let bounds = cx
                .debug_bounds(label)
                .unwrap_or_else(|| panic!("Missing {label}"));
            cx.simulate_click(bounds.center(), Modifiers::default());
        };
        click(cx, "SubSource API key · Add key");
        cx.simulate_keystrokes("a b c");
        cx.update(|_, cx| assert_eq!(ui.read(cx).value.read(cx).display_text(), "***"));
        click(cx, "Save");
        assert!(saved.get());
        cx.update(|_, cx| {
            assert_eq!(
                store.read(cx).snapshot.options[0].value,
                Value::Text("Saved".into())
            );
            assert!(ui.read(cx).value.read(cx).content.is_empty());
        });
        click(cx, "SubSource API key · Saved");
        cx.simulate_keystrokes("enter");
        assert!(saved.get());
        click(cx, "Remove key");
        assert!(!saved.get());
    }
}
