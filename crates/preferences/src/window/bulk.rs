use super::*;
use crate::Shortcut;

pub(super) fn matches_shortcut(s: &Shortcut, query: &str, name: &str) -> bool {
    query.is_empty()
        || [&s.id, &s.label, &s.key, name]
            .iter()
            .any(|text| text.to_lowercase().contains(query))
}

impl Settings {
    pub(super) fn select_bindings(&self, t: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let selecting = self.selected_commands.is_some();
        let label = if selecting { "Done" } else { "Select commands" };
        button("select-commands", label, t)
            .h(px(34.))
            .px(px(10.))
            .gap(px(6.))
            .text_color(rgb(t.accent))
            .child(icon(
                if selecting { "check" } else { "tracks" },
                16.,
                t.accent,
            ))
            .child(label)
            .on_click(cx.listener(move |this, _, w, cx| {
                this.selected_commands = (!selecting).then(Default::default);
                w.focus(&this.focus, cx);
                cx.notify();
            }))
    }

    pub(super) fn selection_bar(&self, t: &Theme, data: &Snapshot, cx: &Context<Self>) -> Div {
        let query = self.query.read(cx).content.trim().to_lowercase();
        let selected = self.selected_commands.as_ref().expect("Selection mode");
        let visible: Vec<_> = data
            .shortcuts
            .iter()
            .filter(|s| {
                s.id != "831" && matches_shortcut(s, &query, &editor::shortcut_label(&s.key))
            })
            .map(|s| s.id.clone())
            .collect();
        let all = !visible.is_empty() && visible.iter().all(|id| selected.contains(id));
        let label = match (all, query.is_empty()) {
            (true, true) => "Deselect all",
            (true, false) => "Deselect matches",
            (false, true) => "Select all",
            (false, false) => "Select matches",
        };
        row()
            .gap(px(8.))
            .flex_none()
            .child(
                button("select-all", label, t)
                    .flex_1()
                    .h(px(34.))
                    .border_1()
                    .border_color(rgb(t.edge))
                    .child(label)
                    .when(visible.is_empty(), |d| {
                        d.opacity(0.45).tab_stop(false).cursor_not_allowed()
                    })
                    .when(!visible.is_empty(), |d| {
                        d.on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(selected) = this.selected_commands.as_mut() {
                                for id in &visible {
                                    if all {
                                        selected.remove(id);
                                    } else {
                                        selected.insert(id.clone());
                                    }
                                }
                                cx.notify();
                            }
                        }))
                    }),
            )
            .child(
                button("reset-selected", "Reset selected", t)
                    .flex_1()
                    .h(px(34.))
                    .gap(px(6.))
                    .bg(rgb(t.accent).opacity(0.16))
                    .text_color(rgb(t.accent))
                    .child(icon("reset", 16., t.accent))
                    .child(format!("Reset ({})", selected.len()))
                    .when(selected.is_empty(), |d| {
                        d.opacity(0.45).tab_stop(false).cursor_not_allowed()
                    })
                    .when(!selected.is_empty(), |d| {
                        d.on_click(cx.listener(|this, _, w, cx| {
                            let Some(selected) = this.selected_commands.as_ref() else {
                                return;
                            };
                            let ids: Vec<_> = this
                                .store
                                .read(cx)
                                .snapshot()
                                .shortcuts
                                .iter()
                                .filter(|s| s.id != "831" && selected.contains(&s.id))
                                .map(|s| s.id.clone())
                                .collect();
                            if !ids.is_empty() {
                                this.review(Mode::ResetBindings(ids), w, cx);
                            }
                        }))
                    }),
            )
    }

    pub(super) fn select_command(
        &self,
        i: usize,
        s: &Shortcut,
        selected: bool,
        name: String,
        t: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = s.id.clone();
        button(("selected-command", i), format!("Select {}", s.label), t)
            .min_h(px(44.))
            .flex_none()
            .px(px(10.))
            .gap(px(10.))
            .aria_selected(selected)
            .when(selected, |d| d.bg(rgb(t.accent).opacity(0.16)))
            .child(
                row()
                    .justify_center()
                    .flex_none()
                    .size(px(18.))
                    .rounded(px(4.))
                    .border_1()
                    .border_color(rgb(t.muted))
                    .when(selected, |d| {
                        d.bg(rgb(t.accent)).border_color(rgb(t.accent)).child(icon(
                            "check",
                            14.,
                            t.on_accent,
                        ))
                    }),
            )
            .child(div().flex_1().min_w_0().child(s.label.clone()))
            .child(editor::support(&name, t).max_w(relative(0.42)))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(selected) = this.selected_commands.as_mut() {
                    if !selected.remove(&id) {
                        selected.insert(id.clone());
                    }
                    cx.notify();
                }
            }))
    }

    pub(super) fn filter_actions(
        &self,
        group: &str,
        t: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        row()
            .id(SharedString::from(format!("filter-{group}")))
            .gap(px(8.))
            .p(px(8.))
            .children(
                [(true, "Enable all"), (false, "Disable all")].map(|(enabled, label)| {
                    let group = group.to_owned();
                    button(label, format!("{label} {}", group.to_lowercase()), t)
                        .flex_1()
                        .h(px(34.))
                        .bg(rgb(t.raised))
                        .child(label)
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.review(
                                Mode::FilterGroup {
                                    group: group.clone(),
                                    enabled,
                                },
                                w,
                                cx,
                            );
                        }))
                }),
            )
    }

    fn review(&mut self, mode: Mode, w: &mut Window, cx: &mut Context<Self>) {
        self.mode = mode;
        self.detail_scroll = ScrollHandle::new();
        self.error = None;
        w.focus(&self.focus, cx);
        cx.notify();
    }
}
