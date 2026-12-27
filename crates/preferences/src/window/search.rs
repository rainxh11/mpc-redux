use super::*;

pub(super) const HINT: &str = "Search all settings";

/// Prefer a setting like "Small jump (ms)" over key bindings such as
/// "Jump Forward (small)" without splitting up pages or their sections.
pub(super) fn pages(data: &Snapshot, query: &str) -> [Page; PAGES.len()] {
    let mut pages = PAGES;
    // Keep the appearance palette anchored for keyboard navigation.
    pages[1..].sort_by_cached_key(|page| {
        data.options
            .iter()
            .filter(|s| s.page == *page)
            .filter_map(|s| {
                let label = s.label.to_lowercase();
                label.find(query).map(|pos| (label != query, pos))
            })
            .min()
            .unwrap_or((true, usize::MAX))
    });
    pages
}

impl Settings {
    pub(super) fn searching(&self, cx: &App) -> bool {
        self.mode == Mode::Browse && !self.global.read(cx).content.trim().is_empty()
    }

    pub(super) fn clear_global(&self, w: &mut Window, cx: &mut Context<Self>) {
        self.global.update(cx, |q, cx| q.reset(String::new(), cx));
        w.focus(&self.global.read(cx).focus.clone(), cx);
    }

    pub(super) fn global_search(&self, t: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let empty = self.global.read(cx).content.is_empty();
        self.field(&self.global, HINT, t, cx)
            .w(relative(0.56))
            .max_w(px(360.))
            .mr(px(6.))
            .child(icon("search", 16., t.muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(20.))
                    .child(self.global.clone()),
            )
            .when(empty, |d| d.child(editor::support("Ctrl+F", t).flex_none()))
            .when(!empty, |d| {
                d.child(
                    button("clear-global", "Clear global search", t)
                        .size(px(26.))
                        .child(icon("close", 14., t.muted))
                        .on_click(cx.listener(|this, _, w, cx| this.clear_global(w, cx))),
                )
            })
    }
}

/// The page being rendered can differ from the page retained for Back/Escape.
#[derive(Clone, Copy)]
pub(super) struct Filter<'a> {
    pub page: Page,
    pub query: &'a str,
    pub global: bool,
}

pub(super) enum Hit<'a> {
    Direct,
    Choice(&'a str),
}

impl Filter<'_> {
    pub(super) fn matches(self, fields: &[&str]) -> bool {
        if self.query.is_empty() {
            return true;
        }
        let text = self.text(fields);
        self.query
            .split_whitespace()
            .all(|term| text.contains(term))
    }

    fn text(self, fields: &[&str]) -> String {
        let mut text = fields.join(" ");
        if self.global {
            text.push(' ');
            text.push_str(self.page.name());
        }
        text.to_lowercase()
    }

    /// Return the matching choice as context when only an unselected option
    /// matched. Keep using the original snapshot index for edits and resets.
    pub(super) fn setting<'a>(self, s: &'a Setting, data: &'a Snapshot) -> Option<Hit<'a>> {
        if self.query.is_empty() {
            return Some(Hit::Direct);
        }
        let number;
        let value = match &s.value {
            Value::Choice(i) => data.choices(s).get(*i).map_or("", String::as_str),
            Value::Text(text) => text,
            Value::Int(n) if self.global => {
                number = n.to_string();
                &number
            }
            Value::Float(n) if self.global => {
                number = n.to_string();
                &number
            }
            _ => "",
        };
        let text = self.text(&[
            groups::section_for(s),
            groups::topic(s),
            &s.group,
            &s.label,
            &s.description,
            &s.id,
            value,
            if self.global {
                s.unavailable.as_deref().unwrap_or("")
            } else {
                ""
            },
        ]);
        // Allow terms spanning group, label and value, e.g. "Ctrl wheel up".
        let mut missing = self
            .query
            .split_whitespace()
            .filter(|term| !text.contains(term))
            .peekable();
        if missing.peek().is_none() {
            return Some(Hit::Direct);
        }
        if !self.global {
            return None;
        }
        // Media key assignments share one list. Search the actual assignment
        // above, so "Volume" doesn't return every unrelated command.
        s.choices.iter().find_map(|choice| {
            let name = choice.to_lowercase();
            missing
                .clone()
                .all(|term| name.contains(term))
                .then_some(Hit::Choice(choice))
        })
    }
}
