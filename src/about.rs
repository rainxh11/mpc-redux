use super::{APP_NAME, Input, Store, Theme, panels::icon};
use gpui::{prelude::*, *};
use mpc_typography::{Type, Typeset};
use std::sync::OnceLock;

const REPOSITORY: &str = "https://github.com/rainxh11/mpc-redux";

#[derive(serde::Deserialize)]
struct Entry {
    name: String,
    license: String,
    docs: Vec<usize>,
}

#[derive(serde::Deserialize)]
struct Catalog {
    entries: Vec<Entry>,
    texts: Vec<String>,
}

fn catalog() -> &'static Catalog {
    static DATA: OnceLock<Catalog> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../licenses/catalog.json"))
            .expect("checked-in license catalog")
    })
}

impl Entry {
    fn content(&self) -> SharedString {
        self.docs
            .iter()
            .map(|&i| catalog().texts[i].as_str())
            .collect::<Vec<_>>()
            .join("\n\n")
            .into()
    }
}

pub(super) fn open(store: Entity<Store>, player: &Window, cx: &mut App) {
    let owner = Store::dialog_owner(player).capture(cx);
    if let Some(handle) = cx.windows().iter().find_map(|w| w.downcast::<About>())
        && handle
            .update(cx, |_, window, cx| {
                owner.attach(window, cx);
                window.activate_window();
            })
            .is_ok()
    {
        return;
    }
    // Leave room for 80-column licenses on desktop displays.
    let mut initial = size(px(960.), px(540.));
    if let Some(display) = owner
        .display_id
        .and_then(|id| cx.find_display(id))
        .or_else(|| cx.primary_display())
    {
        let available = display.visible_bounds().size;
        initial.width = initial.width.min((available.width - px(32.)).max(px(520.)));
        initial.height = initial
            .height
            .min((available.height - px(32.)).max(px(380.)));
    }
    let options = WindowOptions {
        display_id: owner.display_id,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            owner.display_id,
            initial,
            cx,
        ))),
        window_min_size: Some(size(px(520.), px(380.))),
        titlebar: Some(TitlebarOptions {
            title: Some("About MPC-REDUX".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    mpc_preferences::open_dialog(cx, options, move |w, cx| {
        owner.attach(w, cx);
        cx.new(|cx| About::new(store, w, cx))
    })
    .detach_and_log_err(cx);
}

struct About {
    store: Entity<Store>,
    focus: FocusHandle,
    licenses: bool,
    search: Entity<Input>,
    filter: String,
    matches: Vec<usize>,
    selected: usize,
    text: SharedString,
    sidebar: UniformListScrollHandle,
    body: ScrollHandle,
}

impl About {
    fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let search = cx.new(Input::new);
        let theme = store.read(cx).theme().clone();
        search.update(cx, |input, cx| {
            input.set_theme(&theme, cx);
            input.set_placeholder("Search licenses", cx);
        });
        cx.observe(&store, |this, store, cx| {
            let theme = store.read(cx).theme().clone();
            this.search
                .update(cx, |input, cx| input.set_theme(&theme, cx));
            cx.notify();
        })
        .detach();
        cx.observe(&search, |this, search, cx| {
            let query = search.read(cx).content.trim().to_lowercase();
            if this.filter == query {
                return;
            }
            this.matches = catalog()
                .entries
                .iter()
                .enumerate()
                .filter_map(|(i, entry)| {
                    (entry.name.to_lowercase().contains(&query)
                        || entry.license.to_lowercase().contains(&query))
                    .then_some(i)
                })
                .collect();
            this.filter = query;
            this.select(0, cx);
        })
        .detach();
        Self {
            store,
            focus,
            search,
            licenses: false,
            filter: String::new(),
            matches: (0..catalog().entries.len()).collect(),
            selected: 0,
            text: catalog().entries[0].content(),
            sidebar: UniformListScrollHandle::new(),
            body: ScrollHandle::new(),
        }
    }

    fn select(&mut self, row: usize, cx: &mut Context<Self>) {
        self.selected = row;
        if let Some(&i) = self.matches.get(row) {
            self.text = catalog().entries[i].content();
            self.sidebar.scroll_to_item(row, ScrollStrategy::Nearest);
            self.body.set_offset(Point::default());
        }
        cx.notify();
    }

    fn tab(&mut self, licenses: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.licenses = licenses;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        let editing = self.search.read(cx).focus.is_focused(window);
        match key {
            "escape" if editing && !self.filter.is_empty() => {
                self.search.update(cx, |i, cx| i.reset(String::new(), cx))
            }
            "escape" => window.remove_window(),
            "tab" if mods.control => self.tab(!self.licenses, window, cx),
            "tab" if mods.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            "f" if mods.control => {
                self.licenses = true;
                window.focus(&self.search.read(cx).focus.clone(), cx);
                cx.notify();
            }
            "left" | "right" if !editing => self.tab(key == "right", window, cx),
            "up" | "down" if self.licenses && !self.matches.is_empty() => {
                let next = if key == "up" {
                    self.selected.saturating_sub(1)
                } else {
                    (self.selected + 1).min(self.matches.len() - 1)
                };
                self.select(next, cx);
            }
            "pageup" | "pagedown" if self.licenses => {
                let step = self.body.bounds().size.height - px(20.);
                let y = self.body.offset().y + if key == "pageup" { step } else { -step };
                self.body
                    .set_offset(point(px(0.), y.clamp(-self.body.max_offset().y, px(0.))));
                cx.notify();
            }
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn overview(&self, t: &Theme) -> Div {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .child(
                div().mb(px(8.)).child(
                    img("logo.png")
                        .size(px(116.))
                        .object_fit(ObjectFit::Contain),
                ),
            )
            .child(div().typeset(Type::PageHeading).child(APP_NAME))
            .child(
                div()
                    .typeset(Type::Label)
                    .child(concat!("Version ", env!("CARGO_PKG_VERSION"))),
            )
            .child(
                div()
                    .text_color(rgb(t.muted))
                    .child("Based on MPC-BE 1.9.3"),
            )
            .child(
                button("repository", REPOSITORY, t)
                    .mt(px(12.))
                    .gap(px(8.))
                    .px(px(12.))
                    .text_color(rgb(t.accent))
                    .child(icon("link", t.accent, 17.))
                    .child(REPOSITORY)
                    .on_click(|_, _, cx| cx.open_url(REPOSITORY)),
            )
    }

    fn licenses(&self, t: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let list = uniform_list(
            "components",
            self.matches.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                let t = this.store.read(cx).theme();
                range
                    .map(|row| {
                        let entry = &catalog().entries[this.matches[row]];
                        let selected = row == this.selected;
                        div().h(px(52.)).px(px(8.)).py(px(2.)).child(
                            div()
                                .id(("component", row))
                                .flex()
                                .flex_col()
                                .size_full()
                                .justify_center()
                                .px(px(10.))
                                .rounded(px(8.))
                                .cursor_pointer()
                                .role(Role::Button)
                                .aria_label(entry.name.clone())
                                .aria_selected(selected)
                                .when(selected, |s| s.bg(rgb(t.accent).opacity(0.16)))
                                .when(!selected, |s| s.hover(|s| s.bg(rgb(t.raised))))
                                .child(
                                    div()
                                        .truncate()
                                        .typeset(Type::Navigation)
                                        .when(selected, |s| s.text_color(rgb(t.accent)))
                                        .child(entry.name.as_str()),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .typeset(Type::Help)
                                        .text_color(rgb(t.muted))
                                        .child(entry.license.as_str()),
                                )
                                .on_click(cx.listener(move |this, _, _, cx| this.select(row, cx))),
                        )
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.sidebar)
        .flex_1()
        .min_h_0();
        let mut content = div()
            .flex_1()
            .min_w_0()
            .p(px(20.))
            .flex()
            .flex_col()
            .gap(px(14.));
        if let Some(&id) = self.matches.get(self.selected) {
            let entry = &catalog().entries[id];
            content = content
                .child(
                    div()
                        .flex_none()
                        .child(div().typeset(Type::GroupHeading).child(entry.name.as_str()))
                        .child(
                            div()
                                .typeset(Type::Help)
                                .text_color(rgb(t.muted))
                                .child(entry.license.as_str()),
                        ),
                )
                .child(
                    div()
                        .id("notice")
                        .track_scroll(&self.body)
                        .overflow_y_scroll()
                        .flex_1()
                        .min_h_0()
                        .typeset(Type::Help)
                        .font(Type::ChapterTime.font())
                        .child(self.text.clone()),
                );
        } else {
            content = content
                .items_center()
                .justify_center()
                .child("No matching licenses");
        }
        let focused = self.search.read(cx).focus.is_focused(window);
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(relative(0.32))
                    .min_w(px(178.))
                    .max_w(px(272.))
                    .bg(rgb(t.base))
                    .border_r_1()
                    .border_color(rgb(t.edge))
                    .pb(px(8.))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .mx(px(12.))
                            .my(px(12.))
                            .gap(px(7.))
                            .h(px(36.))
                            .px(px(9.))
                            .bg(rgb(t.raised))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(rgb(if focused { t.accent } else { t.edge }))
                            .child(icon("search", t.muted, 16.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(20.))
                                    .child(self.search.clone()),
                            ),
                    )
                    .child(list),
            )
            .child(content)
    }
}

fn button(id: &'static str, label: &'static str, t: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .h(px(36.))
        .typeset(Type::Button)
        .rounded(px(8.))
        .role(Role::Button)
        .aria_label(label)
        .tab_index(0)
        .border_2()
        .border_color(transparent_black())
        .focus_visible(|s| s.border_color(rgb(t.accent)))
        .hover(|s| s.bg(rgb(t.text).opacity(0.09)))
}

impl Render for About {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.store.read(cx).theme();
        div()
            .id("about-dialog")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .bg(rgb(t.panel))
            .typeset(Type::Label)
            .text_color(rgb(t.text))
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_none()
                    .h(px(52.))
                    .px(px(8.))
                    .gap(px(4.))
                    .border_b_1()
                    .border_color(rgb(t.edge))
                    .children([("About", false), ("Licenses", true)].into_iter().map(
                        |(label, licenses)| {
                            let active = self.licenses == licenses;
                            button(label, label, t)
                                .px(px(16.))
                                .aria_selected(active)
                                .when(active, |s| {
                                    s.bg(rgb(t.accent).opacity(0.16)).text_color(rgb(t.accent))
                                })
                                .child(label)
                                .on_click(
                                    cx.listener(move |this, _, w, cx| this.tab(licenses, w, cx)),
                                )
                        },
                    ))
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .window_control_area(WindowControlArea::Drag),
                    )
                    .child(
                        button("close", "Close About", t)
                            .w(px(42.))
                            .hover(|s| s.bg(rgb(0xb42336)))
                            .child(icon("close", t.text, 17.))
                            .on_click(|_, w, _| w.remove_window()),
                    ),
            )
            .child(if self.licenses {
                self.licenses(t, window, cx)
            } else {
                self.overview(t)
            })
    }
}
