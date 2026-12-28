//! Transient settings editors. The settings page and its search and scroll
//! handles stay mounted while an editor owns keyboard and pointer input.
use super::*;
use std::{cell::Cell, rc::Rc};

#[derive(Default)]
pub(super) struct Trigger(Rc<Cell<Bounds<Pixels>>>);

impl Trigger {
    pub(super) fn measure(&self) -> impl IntoElement {
        let target = self.0.clone();
        canvas(|_, _, _| (), move |bounds, _, _, _| target.set(bounds))
            .absolute()
            .inset_0()
    }

    pub(super) fn bounds(&self) -> Bounds<Pixels> {
        self.0.get()
    }
}

impl Setting {
    pub(super) fn numeric(&self) -> bool {
        matches!(self.value, Value::Int(_) | Value::Float(_))
            || matches!(self.value, Value::Text(_))
                && matches!(
                    (self.group.as_str(), self.label.as_str()),
                    ("Subtitle font", "Font size" | "Character spacing")
                        | ("Subtitle outline", "Outline width" | "Shadow depth")
                )
    }

    pub(super) fn unit(&self) -> Option<&'static str> {
        if !self.numeric() {
            return None;
        }
        Some(match self.label.rsplit_once(" (").map(|(_, unit)| unit) {
            Some("degrees)") => "°",
            Some("hours)") => "h",
            Some("minutes)") => "min",
            Some("days)") => "days",
            Some("seconds)" | "s)") => "s",
            Some("ms)") => "ms",
            Some("MiB)") => "MiB",
            Some("KiB/s)") => "KiB/s",
            Some("dB)") => "dB",
            Some("%)") => "%",
            _ => match self.label.as_str() {
                "Font size" => "pt",
                "Specified window height" | "Specified window width" | "OSD border width" => "px",
                "Volume" | "Volume step" | "Fit screen margin percent" | "Normalization level" => {
                    "%"
                }
                "Hold speed multiplier" => "×",
                _ => return None,
            },
        })
    }

    pub(super) fn prefix(&self, text: &str) -> Option<&'static str> {
        // Show the sign on relative adjustments, without adding it to the editable value.
        (self.numeric()
            && (self.unit() == Some("dB") || self.label == "Audio time shift (ms)")
            && !text.trim().starts_with('+')
            && text.trim().parse::<f64>().is_ok_and(|n| n > 0.))
        .then_some("+")
    }

    fn increment(&self, draft: Option<&str>, delta: i64) -> Option<String> {
        if let Value::Int(current) = self.value {
            let n = match draft {
                Some(text) => text.trim().parse().ok()?,
                None => current,
            };
            let step = if self.label == "Font weight" { 100 } else { 1 };
            let next = n.checked_add(delta * step)?;
            let next =
                match self.slider_range() {
                    Some((lo, hi)) => next.clamp(lo.into(), hi.into()),
                    None if self.id == "torrent.limit_kib" && (1..16).contains(&next) => {
                        if delta > 0 { 16 } else { 0 }
                    }
                    _ => next,
                };
            return Some(next.to_string());
        }
        let current = match (&self.value, draft) {
            (_, Some(text)) => text.trim().parse::<f64>().ok()?,
            (Value::Text(text), None) => text.trim().parse::<f64>().ok()?,
            (Value::Float(number), None) => *number,
            _ => return None,
        };
        let step = if self.label == "Font size" { 1. } else { 0.1 };
        let next = ((current + delta as f64 * step) * 10000.).round() / 10000.;
        next.is_finite().then(|| next.to_string())
    }
}

impl Settings {
    fn step(
        &mut self,
        s: &Setting,
        editing: bool,
        delta: i64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let draft = editing.then(|| self.value.read(cx).content.as_str());
        let Some(text) = s.increment(draft, delta) else {
            self.error = Some("Enter a valid number.".into());
            cx.notify();
            return;
        };
        if editing {
            self.value.update(cx, |v, cx| v.reset(text, cx));
            self.error = None;
            w.focus(&self.value.read(cx).focus.clone(), cx);
        } else if let Ok(value) = s.value.parse(&text) {
            self.send(
                Change::Set {
                    id: s.id.clone(),
                    value,
                },
                w,
                cx,
            );
        }
    }

    pub(super) fn stepper(
        &self,
        i: usize,
        s: &Setting,
        editing: bool,
        t: &Theme,
        cx: &Context<Self>,
    ) -> Div {
        let arrow = |name: &'static str, glyph, delta| {
            let s = s.clone();
            button((name, i), format!("{name} {}", s.label), t)
                .flex_1()
                .min_h_0()
                .w_full()
                .rounded(px(4.))
                .border_0()
                .child(icon(glyph, 13., t.text))
                .on_click(cx.listener(move |this, _, w, cx| this.step(&s, editing, delta, w, cx)))
        };
        column()
            .flex_none()
            .w(px(26.))
            .h(px(if editing { 32. } else { 34. }))
            .bg(rgb(t.raised))
            .rounded_r(px(6.))
            .when(!editing, |d| d.border_1().border_l_0())
            .when(editing, |d| d.border_l_1())
            .border_color(rgb(t.edge))
            .child(arrow("Increase", "chevron-up", 1))
            .child(div().h(px(1.)).bg(divider(t)))
            .child(arrow("Decrease", "chevron-down", -1))
    }

    fn filtered<'a>(
        &self,
        s: &'a Setting,
        data: &'a Snapshot,
        cx: &App,
    ) -> Vec<(usize, &'a String)> {
        let query = self.value.read(cx).content.trim().to_lowercase();
        data.choices(s)
            .iter()
            .enumerate()
            .filter(|(_, label)| query.is_empty() || label.to_lowercase().contains(&query))
            .collect()
    }

    pub(super) fn popup_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = e.keystroke.key.as_str();
        if self.mode == Mode::Browse {
            return false;
        }
        if key == "tab" {
            if e.keystroke.modifiers.shift {
                w.focus_prev(cx);
            } else {
                w.focus_next(cx);
            }
            if !self.popup_focus.contains_focused(w, cx) {
                w.focus(&self.popup_focus, cx);
            }
            return true;
        }
        if let Mode::Edit(s) = &self.mode
            && s.numeric()
            && self.value.read(cx).focus.is_focused(w)
            && matches!(key, "up" | "down")
        {
            self.step(&s.clone(), true, if key == "up" { 1 } else { -1 }, w, cx);
            return true;
        }
        if !matches!(
            key,
            "up" | "down" | "enter" | "home" | "end" | "pageup" | "pagedown"
        ) {
            return false;
        }
        if matches!(key, "home" | "end") && self.value.read(cx).focus.is_focused(w) {
            return false;
        }
        let data = self.store.read(cx).snapshot();
        let current = self.cursor.unwrap_or(0);
        let count = match &self.mode {
            Mode::Choices(s) => {
                let visible = self.filtered(s, data, cx);
                if key == "enter" {
                    if let Some((index, _)) = visible.get(current) {
                        self.send(
                            Change::Set {
                                id: s.id.clone(),
                                value: Value::Choice(*index),
                            },
                            w,
                            cx,
                        );
                    }
                    return true;
                }
                visible.len()
            }
            Mode::Sections => {
                let topics = self.topics(data);
                if key == "enter" {
                    let section = current
                        .checked_sub(1)
                        .and_then(|i| topics.get(i))
                        .map(|(name, _)| name.to_string());
                    self.choose_section(section, w, cx);
                    return true;
                }
                topics.len() + 1
            }
            _ => return false,
        };
        let last = count.saturating_sub(1);
        let page = (self.detail_scroll.bounds().size.height / px(36.))
            .floor()
            .max(1.) as usize;
        let index = match key {
            "up" => current.saturating_sub(1),
            "down" => (current + 1).min(last),
            "pageup" => current.saturating_sub(page),
            "pagedown" => (current + page).min(last),
            "home" => 0,
            _ => last,
        };
        self.cursor = Some(index);
        self.detail_scroll.scroll_to_item(index);
        cx.notify();
        true
    }

    fn dropdown(
        &self,
        s: &Setting,
        data: &Snapshot,
        t: &Theme,
        height: Pixels,
        cx: &Context<Self>,
    ) -> Div {
        let visible = self.filtered(s, data, cx);
        let search = self.choice_search(data);
        let max_height = height - if search { px(44.) } else { px(0.) };
        let list = column()
            .id("choices")
            .role(Role::ListBox)
            .aria_label(s.label.clone())
            .w_full()
            .min_h_0()
            .max_h(max_height)
            .track_scroll(&self.detail_scroll)
            .overflow_y_scroll()
            .when(visible.is_empty(), |d| {
                d.child(editor::support("No matching choices.", t).p(px(10.)))
            })
            .children(visible.into_iter().enumerate().map(|(pos, (index, name))| {
                let id = s.id.clone();
                let value = Value::Choice(index);
                let checked = s.value == value;
                let label = data
                    .collision(&id, &value)
                    .map_or_else(|| name.clone(), |other| format!("{name} · {other}"));
                button(("choice", index), label.clone(), t)
                    .tab_stop(false)
                    .min_h(px(36.))
                    .flex_none()
                    .gap(px(6.))
                    .px(px(9.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .role(Role::ListBoxOption)
                    .aria_selected(checked)
                    .when(self.cursor == Some(pos), |d| {
                        d.bg(rgb(t.accent).opacity(0.15))
                    })
                    .when(checked, |d| d.text_color(rgb(t.accent)))
                    .child(div().flex_1().min_w_0().child(label))
                    .when(checked, |d| d.child(icon("check", 16., t.accent)))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.send(
                            Change::Set {
                                id: id.clone(),
                                value: Value::Choice(index),
                            },
                            w,
                            cx,
                        )
                    }))
            }));
        column()
            .gap(px(6.))
            .when(search, |d| d.child(self.choice_field(t, cx)))
            .child(
                column().relative().min_h_0().child(list).child(
                    self.scrollbar
                        .render(&self.detail_scroll, t)
                        .right(px(-10.)),
                ),
            )
    }

    pub(super) fn popup(
        &self,
        t: &Theme,
        data: &Snapshot,
        viewport: Size<Pixels>,
        cx: &Context<Self>,
    ) -> Div {
        let choice = matches!(self.mode, Mode::Choices(_) | Mode::Sections);
        let modal = match &self.mode {
            Mode::Choices(_) | Mode::Sections => false,
            Mode::Edit(s) => s.logo_picker() || s.color_picker(),
            _ => true,
        };
        let width = match &self.mode {
            Mode::Choices(s) => {
                let longest = data
                    .choices(s)
                    .iter()
                    .map(|x| x.chars().count())
                    .max()
                    .unwrap_or(0);
                (longest as f32 * 7.3 + 68.).clamp(222., 420.)
            }
            Mode::Sections => 296.,
            Mode::Edit(s) if s.color_picker() => 336.,
            Mode::Edit(s) if s.numeric() => 300.,
            _ => 416.,
        };
        let padding = if choice { 8. } else { 16. };
        let height = (viewport.height
            - px(2. * padding + if self.error.is_some() { 112. } else { 26. }))
        .min(px(if choice { 360. } else { 540. }));
        let surface = column()
            .id("setting-dialog")
            .track_focus(&self.popup_focus)
            .occlude()
            .w(px(width).min(viewport.width - px(28.)))
            .p(px(padding))
            .gap(px(8.))
            .bg(rgb(t.panel))
            .rounded(px(12.))
            .border_1()
            .border_color(rgb(t.edge))
            .shadow_lg()
            .when_some(self.error.clone(), |d, message| {
                d.child(self.notice(message, false, t, cx).rounded(px(6.)))
            })
            .map(|d| {
                if let Mode::Choices(s) = &self.mode {
                    d.child(self.dropdown(s, data, t, height, cx))
                } else {
                    let body = if self.mode == Mode::Sections {
                        self.sections(t, data, cx)
                    } else {
                        column().child(self.detail(t, data, cx))
                    };
                    d.child(
                        column()
                            .relative()
                            .child(
                                body.id("popup-content")
                                    .when(self.mode == Mode::Sections, |d| {
                                        d.role(Role::ListBox).aria_label("Sections")
                                    })
                                    .overflow_y_scroll()
                                    .max_h(height)
                                    .track_scroll(&self.detail_scroll),
                            )
                            .child(
                                self.scrollbar
                                    .render(&self.detail_scroll, t)
                                    .right(px(-padding)),
                            ),
                    )
                }
            });
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .id("dismiss-popup")
                    .when(modal, |d| d.bg(rgba(0x00000050)))
                    .on_click(cx.listener(|this, _, w, cx| this.cancel(w, cx))),
            )
            .map(|d| {
                if modal {
                    d.child(surface)
                } else {
                    d.child(
                        anchored()
                            .anchor(Anchor::TopRight)
                            .attach(self.trigger, Anchor::BottomRight)
                            .offset(point(px(0.), px(5.)))
                            .snap_to_window_with_margin(px(10.))
                            .child(surface),
                    )
                }
            })
    }
}
