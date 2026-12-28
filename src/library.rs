//! Modeless history and favorites. Keep native snapshot indices through
//! filtering so a visible row can never address a different session.
use super::{
    Input, Store, Theme,
    panels::icon,
    sessions::{self, Action, Item, Snapshot, Tab},
};
use gpui::{prelude::*, *};
use mpc_preferences::{PathPicker, switch_row};
use mpc_typography::{Type, Typeset};
use std::collections::BTreeSet;

const TABS: [(Tab, &str, &str); 3] = [
    (Tab::History, "History", "history"),
    (Tab::Files, "Favorite files", "favorite"),
    (Tab::Dvds, "Favorite DVDs", "disc"),
];

pub(super) fn open(
    tab: Tab,
    store: Entity<Store>,
    player: &Window,
    cx: &mut App,
) -> anyhow::Result<()> {
    let owner = Store::dialog_owner(player).capture(cx);
    if let Some(handle) = cx.windows().iter().find_map(|w| w.downcast::<Library>())
        && handle
            .update(cx, |this, w, cx| {
                owner.attach(w, cx);
                this.switch(tab, w, cx);
                w.activate_window();
            })
            .is_ok()
    {
        return Ok(());
    }
    let options = WindowOptions {
        display_id: owner.display_id,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            owner.display_id,
            size(px(880.), px(600.)),
            cx,
        ))),
        window_min_size: Some(size(px(620.), px(420.))),
        titlebar: Some(TitlebarOptions {
            title: Some("Playback library".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    mpc_preferences::open_dialog(cx, options, move |w, cx| {
        owner.attach(w, cx);
        cx.new(|cx| Library::new(tab, store, w, cx))
    })
    .detach_and_log_err(cx);
    Ok(())
}

fn items(data: &Snapshot, tab: Tab) -> &[Item] {
    match tab {
        Tab::History => &data.history,
        Tab::Files => &data.files,
        Tab::Dvds => &data.dvds,
        Tab::Add => &[],
    }
}

fn title(item: &Item) -> &str {
    if item.title.trim().is_empty() {
        item.path
            .rsplit(['/', '\\'])
            .find(|part| !part.is_empty())
            .unwrap_or(&item.path)
    } else {
        &item.title
    }
}

#[derive(Default)]
struct Selection {
    visible: Vec<usize>,
    selected: BTreeSet<usize>,
    // Cursor and range anchor refer to rows in the filtered view.
    cursor: usize,
    anchor: usize,
}

impl Selection {
    fn filtered(entries: &[Item], query: &str) -> Self {
        let needle = query.trim().to_lowercase();
        let visible: Vec<_> = entries
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                needle.is_empty()
                    || [&item.title, &item.path, &item.position]
                        .iter()
                        .any(|v| v.to_lowercase().contains(&needle))
            })
            .map(|(i, _)| i)
            .collect();
        Self {
            selected: visible.first().copied().into_iter().collect(),
            visible,
            ..Default::default()
        }
    }

    fn choose(&mut self, row: usize, toggle: bool, range: bool) {
        let Some(&index) = self.visible.get(row) else {
            return;
        };
        self.cursor = row;
        if !toggle {
            self.selected.clear();
        }
        if range {
            self.selected
                .extend(&self.visible[self.anchor.min(row)..=self.anchor.max(row)]);
        } else {
            self.anchor = row;
            if !self.selected.insert(index) {
                self.selected.remove(&index);
            }
        }
    }

    fn all(&mut self, invert: bool) {
        self.selected = self
            .visible
            .iter()
            .copied()
            .filter(|i| !invert || !self.selected.contains(i))
            .collect();
    }

    fn indices(&self) -> Vec<usize> {
        self.selected.iter().copied().collect()
    }

    fn can_move(&self, down: bool) -> bool {
        if down {
            self.selected
                .last()
                .is_some_and(|&i| i + 1 < self.visible.len())
        } else {
            self.selected.first().is_some_and(|&i| i > 0)
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Browse,
    Edit(usize),
    Remove,
    Missing,
    Clear,
}

struct Library {
    store: Entity<Store>,
    data: Snapshot,
    tab: Tab,
    back: Option<Tab>,
    mode: Mode,
    focus: FocusHandle,
    query: Entity<Input>,
    name: Entity<Input>,
    path: Entity<Input>,
    filter: String,
    selection: Selection,
    scroll: UniformListScrollHandle,
    remember: bool,
    relative: bool,
    error: Option<String>,
    copied: bool,
}

impl Library {
    fn new(tab: Tab, store: Entity<Store>, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = store.read(cx).theme().clone();
        let mut input = |label: &'static str| {
            let field = cx.new(Input::new);
            field.update(cx, |i, cx| {
                i.set_theme(&theme, cx);
                i.set_placeholder(label, cx);
            });
            field
        };
        let query = input("Search title or path");
        let name = input("Favorite name");
        let path = input("File path or URL");
        cx.observe(&store, |this, store, cx| {
            let theme = store.read(cx).theme().clone();
            for field in [&this.query, &this.name, &this.path] {
                field.update(cx, |i, cx| i.set_theme(&theme, cx));
            }
            cx.notify();
        })
        .detach();
        cx.observe(&query, |this, field, cx| {
            let filter = &field.read(cx).content;
            if this.filter != *filter {
                this.filter.clone_from(filter);
                this.refilter();
                cx.notify();
            }
        })
        .detach();
        for field in [&name, &path] {
            cx.observe(field, |_, _, cx| cx.notify()).detach();
        }
        let mut this = Self {
            store,
            data: Snapshot::default(),
            tab,
            back: None,
            mode: Mode::Browse,
            focus: cx.focus_handle(),
            query,
            name,
            path,
            filter: String::new(),
            selection: Selection::default(),
            scroll: UniformListScrollHandle::new(),
            remember: false,
            relative: false,
            error: None,
            copied: false,
        };
        this.switch(tab, w, cx);
        this
    }

    fn switch(&mut self, tab: Tab, w: &mut Window, cx: &mut Context<Self>) {
        if tab == Tab::Add && self.tab != Tab::Add {
            self.back = Some(self.tab);
        } else if tab != Tab::Add {
            self.back = None;
        }
        self.tab = tab;
        self.mode = Mode::Browse;
        self.error = None;
        self.data = sessions::load();
        self.filter.clear();
        self.query
            .update(cx, |input, cx| input.reset(String::new(), cx));
        self.refilter();
        if tab == Tab::Add
            && let Some(first) = self.data.suggest.first()
        {
            self.remember = self.data.remember;
            // The native writer remembers this preference even when the
            // current media has no drive letter and the control is hidden.
            self.relative = self.data.relative;
            self.set_name(first.clone(), w, cx);
        } else {
            w.focus(&self.focus, cx);
        }
        cx.notify();
    }

    fn refilter(&mut self) {
        self.selection = Selection::filtered(items(&self.data, self.tab), &self.filter);
        self.scroll = UniformListScrollHandle::new();
        self.copied = false;
    }

    fn choose(
        &mut self,
        row: usize,
        toggle: bool,
        range: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selection.choose(row, toggle, range);
        self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        self.copied = false;
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn set_name(&self, title: String, w: &mut Window, cx: &mut Context<Self>) {
        self.name.update(cx, |input, cx| input.reset(title, cx));
        w.focus(&self.name.read(cx).focus.clone(), cx);
    }

    fn edit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.tab == Tab::History || self.selection.selected.len() != 1 {
            return;
        }
        let index = self.selection.selected.first().copied().unwrap();
        let item = &items(&self.data, self.tab)[index];
        self.mode = Mode::Edit(index);
        self.error = None;
        self.path.update(cx, |input, cx| {
            input.set_placeholder(
                if self.tab == Tab::Dvds {
                    "DVD folder"
                } else {
                    "File path or URL"
                },
                cx,
            );
            input.reset(item.path.clone(), cx);
        });
        self.set_name(title(item).to_owned(), w, cx);
        cx.notify();
    }

    fn confirm(&mut self, mode: Mode, w: &mut Window, cx: &mut Context<Self>) {
        if mode == Mode::Remove && self.selection.selected.is_empty() {
            return;
        }
        self.mode = mode;
        self.error = None;
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn cancel(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.tab == Tab::Add
            && let Some(back) = self.back
        {
            self.switch(back, w, cx);
        } else if self.mode != Mode::Browse {
            self.mode = Mode::Browse;
            self.error = None;
            w.focus(&self.focus, cx);
            cx.notify();
        } else {
            w.remove_window();
        }
    }

    fn valid(&self, cx: &App) -> bool {
        if self.tab == Tab::Add {
            !self.data.suggest.is_empty() && !self.name.read(cx).content.trim().is_empty()
        } else if matches!(self.mode, Mode::Edit(_)) {
            !self.name.read(cx).content.trim().is_empty()
                && !self.path.read(cx).content.trim().is_empty()
        } else {
            true
        }
    }

    fn submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.valid(cx) {
            return;
        }
        let name = || self.name.read(cx).content.trim().to_owned();
        let action = match self.mode {
            Mode::Browse if self.tab == Tab::Add => {
                Action::Add(name(), self.remember, self.relative)
            }
            Mode::Browse => {
                let Some(&index) = self.selection.selected.first() else {
                    return;
                };
                Action::Play(self.tab, index)
            }
            Mode::Edit(index) => Action::Edit(
                self.tab,
                index,
                name(),
                self.path.read(cx).content.trim().to_owned(),
            ),
            Mode::Remove => Action::Remove(self.tab, self.selection.indices()),
            Mode::Missing => Action::RemoveMissing,
            Mode::Clear => Action::ClearHistory,
        };
        self.change(action, w, cx);
    }

    fn reorder(&mut self, down: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.tab != Tab::History
            && self.filter.trim().is_empty()
            && self.selection.can_move(down)
        {
            self.change(
                Action::Move(self.tab, self.selection.indices(), down),
                w,
                cx,
            );
        }
    }

    fn change(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        let keep: Vec<_> = match &action {
            Action::Move(_, indices, down) => indices
                .iter()
                .map(|&i| if *down { i + 1 } else { i - 1 })
                .collect(),
            Action::Edit(_, i, _, _) => vec![*i],
            _ => Vec::new(),
        };
        let play = matches!(action, Action::Play(..));
        if let Err(message) = sessions::change(&self.data, action) {
            self.error = Some(message);
            cx.notify();
            return;
        }
        if play {
            w.remove_window();
            return;
        }
        if self.tab == Tab::Add {
            // Returning to a library tab loads its newly saved snapshot.
            self.cancel(w, cx);
            return;
        }
        self.data = sessions::load();
        self.error = None;
        self.mode = Mode::Browse;
        self.refilter();
        if let Some(&first) = keep.first()
            && let Ok(row) = self.selection.visible.binary_search(&first)
        {
            self.selection.selected = keep
                .into_iter()
                .filter(|i| self.selection.visible.binary_search(i).is_ok())
                .collect();
            self.selection.cursor = row;
            self.selection.anchor = row;
            self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        if self.selection.selected.is_empty() {
            return;
        }
        let entries = items(&self.data, self.tab);
        let paths = self
            .selection
            .selected
            .iter()
            .map(|&i| entries[i].path.as_str())
            .collect::<Vec<_>>()
            .join("\r\n");
        cx.write_to_clipboard(ClipboardItem::new_string(paths));
        self.copied = true;
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        let list = self.tab != Tab::Add && self.mode == Mode::Browse;
        let search = self.query.read(cx).focus.is_focused(w);
        let editing =
            self.name.read(cx).focus.is_focused(w) || self.path.read(cx).focus.is_focused(w);
        match key {
            "escape" if list && !self.filter.is_empty() => {
                self.query.update(cx, |i, cx| i.reset(String::new(), cx));
                w.focus(&self.focus, cx);
            }
            "escape" => self.cancel(w, cx),
            "tab" if list && mods.control => {
                let index = TABS
                    .iter()
                    .position(|&(tab, _, _)| tab == self.tab)
                    .unwrap_or_default();
                self.switch(
                    TABS[(index + if mods.shift { 2 } else { 1 }) % TABS.len()].0,
                    w,
                    cx,
                );
            }
            "tab" if mods.shift => w.focus_prev(cx),
            "tab" => w.focus_next(cx),
            "enter" if !event.is_held && (search || editing || self.focus.is_focused(w)) => {
                self.submit(w, cx)
            }
            _ if !list => return,
            "f" if mods.control => w.focus(&self.query.read(cx).focus.clone(), cx),
            "down" if search && !self.selection.visible.is_empty() => {
                self.choose(0, false, false, w, cx)
            }
            _ if search => return,
            "a" | "i" if mods.control => {
                self.selection.all(key == "i");
                self.copied = false;
                cx.notify();
            }
            "c" if mods.control => self.copy(cx),
            "f2" if !event.is_held => self.edit(w, cx),
            "delete" if !event.is_held => self.confirm(Mode::Remove, w, cx),
            "up" | "down" if mods.control => self.reorder(key == "down", w, cx),
            "up" | "down" | "home" | "end" | "pageup" | "pagedown"
                if !self.selection.visible.is_empty() =>
            {
                let last = self.selection.visible.len() - 1;
                let row = self.selection.cursor;
                let next = match key {
                    "up" => row.saturating_sub(1),
                    "down" => row + 1,
                    "home" => 0,
                    "end" => last,
                    "pageup" => row.saturating_sub(7),
                    _ => row + 7,
                };
                self.choose(next.min(last), false, mods.shift, w, cx);
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }

    fn header(&self, t: &Theme, cx: &Context<Self>) -> Div {
        let list = self.mode == Mode::Browse && self.tab != Tab::Add;
        row()
            .flex_none()
            .h(px(52.))
            .px(px(12.))
            .gap(px(6.))
            .border_b_1()
            .border_color(rgb(t.edge))
            .child(
                row()
                    .flex_1()
                    .gap(px(10.))
                    .pl(px(6.))
                    .h_full()
                    .window_control_area(WindowControlArea::Drag)
                    .child(icon("history", t.accent, 20.))
                    .child(div().typeset(Type::WindowTitle).child("Playback library")),
            )
            .when(list, |d| {
                d.child(command("Refresh", "replay", true, t, cx, |s, w, cx| {
                    s.switch(s.tab, w, cx)
                }))
                .child(
                    command(
                        "Add favorite",
                        "plus",
                        !self.data.suggest.is_empty(),
                        t,
                        cx,
                        |s, w, cx| s.switch(Tab::Add, w, cx),
                    )
                    .bg(rgb(t.accent).opacity(0.16))
                    .text_color(rgb(t.accent)),
                )
            })
            .child(
                button("close-library", "Close library", true, t)
                    .w(px(40.))
                    .child(icon("close", t.text, 17.))
                    .on_click(|_, w, _| w.remove_window()),
            )
    }

    fn browse(&self, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        let total = items(&self.data, self.tab).len();
        let count = self.selection.visible.len();
        let n = self.selection.selected.len();
        let all = n == count && count > 0;
        let summary = if self.copied {
            if n == 1 {
                "Path copied".into()
            } else {
                format!("{n} paths copied")
            }
        } else if self.filter.is_empty() {
            format!("{n} selected · {total} total")
        } else {
            format!("{n} selected · {count} found")
        };
        let tabs = TABS.into_iter().map(|(tab, label, symbol)| {
            let active = self.tab == tab;
            button(label, label, true, t)
                .aria_selected(active)
                .when(active, |d| {
                    d.bg(rgb(t.accent).opacity(0.16)).text_color(rgb(t.accent))
                })
                .child(icon(symbol, if active { t.accent } else { t.muted }, 16.))
                .child(label)
                .on_click(cx.listener(move |this, _, w, cx| {
                    if this.tab != tab {
                        this.switch(tab, w, cx);
                    }
                }))
        });
        let search = input(&self.query, t, w, cx, true)
            .flex_1()
            .max_w(px(310.))
            .when(!self.filter.is_empty(), |d| {
                d.child(
                    button("clear", "Clear search", true, t)
                        .size(px(28.))
                        .px(px(0.))
                        .child(icon("close", t.text, 14.))
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.query.update(cx, |i, cx| i.reset(String::new(), cx));
                            w.focus(&this.query.read(cx).focus.clone(), cx);
                        })),
                )
            });
        let select = if all { "Deselect all" } else { "Select all" };
        let mut tools = row()
            .gap(px(6.))
            .flex_none()
            .h(px(44.))
            .px(px(12.))
            .child(
                button("select-visible", select, count > 0, t)
                    .child(check(all, t))
                    .child(select)
                    .when(count > 0, |d| {
                        d.on_click(cx.listener(move |this, _, w, cx| {
                            if all {
                                this.selection.selected.clear();
                            } else {
                                this.selection.all(false);
                            }
                            this.copied = false;
                            w.focus(&this.focus, cx);
                            cx.notify();
                        }))
                    }),
            )
            .child(help(summary, t).flex_1().min_w_0().truncate());
        if self.tab == Tab::History {
            tools = tools
                .child(command(
                    "Remove missing",
                    "folder",
                    total > 0,
                    t,
                    cx,
                    |s, w, cx| s.confirm(Mode::Missing, w, cx),
                ))
                .child(command(
                    "Clear history",
                    "trash",
                    total > 0,
                    t,
                    cx,
                    |s, w, cx| s.confirm(Mode::Clear, w, cx),
                ));
        } else {
            let clear = self.filter.trim().is_empty();
            tools = tools
                .child(command("Edit", "edit", n == 1, t, cx, Self::edit).aria_keyshortcuts("F2"))
                .child(
                    command(
                        "Up",
                        "arrow-up",
                        clear && self.selection.can_move(false),
                        t,
                        cx,
                        |s, w, cx| s.reorder(false, w, cx),
                    )
                    .aria_keyshortcuts("Control+ArrowUp"),
                )
                .child(
                    command(
                        "Down",
                        "arrow-down",
                        clear && self.selection.can_move(true),
                        t,
                        cx,
                        |s, w, cx| s.reorder(true, w, cx),
                    )
                    .aria_keyshortcuts("Control+ArrowDown"),
                );
        }
        let list = uniform_list(
            "sessions",
            count,
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                let theme = this.store.read(cx).theme();
                range.map(|r| this.entry(r, theme, cx)).collect()
            }),
        )
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0();
        let message = if total > 0 {
            "No matches. Try a different title or path."
        } else {
            match self.tab {
                Tab::History => "No playback history yet.",
                Tab::Files => "No favorite files yet.",
                _ => "No favorite DVDs yet.",
            }
        };
        let hint = if self.tab != Tab::History && !self.filter.trim().is_empty() {
            "Clear search to reorder favorites."
        } else if self.data.suggest.is_empty() {
            "Open media to add a favorite."
        } else {
            "Double-click or press Enter to play."
        };
        column()
            .flex_1()
            .min_h_0()
            .child(
                row()
                    .flex_none()
                    .h(px(58.))
                    .px(px(14.))
                    .gap(px(10.))
                    .justify_between()
                    .child(row().flex_none().gap(px(3.)).children(tabs))
                    .child(search),
            )
            .child(tools)
            .child(
                column()
                    .flex_1()
                    .min_h_0()
                    .bg(rgb(t.base))
                    .border_t_1()
                    .border_b_1()
                    .border_color(rgb(t.edge))
                    .when(count > 0, |d| d.child(list))
                    .when(count == 0, |d| {
                        d.items_center()
                            .justify_center()
                            .gap(px(12.))
                            .child(icon(
                                if total > 0 {
                                    "search"
                                } else if self.tab == Tab::History {
                                    "history"
                                } else {
                                    "favorite"
                                },
                                t.muted,
                                28.,
                            ))
                            .child(help(message, t))
                    }),
            )
            .child(
                row()
                    .h(px(60.))
                    .flex_none()
                    .px(px(16.))
                    .gap(px(6.))
                    .child(help(hint, t).flex_1().min_w_0())
                    .child(
                        command("Copy paths", "link", n > 0, t, cx, |s, _, cx| s.copy(cx))
                            .aria_keyshortcuts("Control+C"),
                    )
                    .child(
                        command("Remove", "trash", n > 0, t, cx, |s, w, cx| {
                            s.confirm(Mode::Remove, w, cx)
                        })
                        .aria_keyshortcuts("Delete"),
                    )
                    .child(
                        command("Play", "play", n > 0, t, cx, Self::submit)
                            .px(px(16.))
                            .text_color(rgb(t.accent))
                            .bg(rgb(t.accent).opacity(0.16)),
                    ),
            )
    }

    fn entry(&self, row_number: usize, t: &Theme, cx: &Context<Self>) -> Div {
        let index = self.selection.visible[row_number];
        let item = &items(&self.data, self.tab)[index];
        let active = self.selection.selected.contains(&index);
        let caption = title(item);
        let checkbox = row()
            .id(("pick-session", index))
            .justify_center()
            .w(px(36.))
            .h_full()
            .role(Role::CheckBox)
            .aria_label(format!("Select {caption}"))
            .aria_toggled(active.into())
            .child(check(active, t))
            .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                cx.stop_propagation();
                if this.selection.visible.get(row_number) == Some(&index) {
                    this.choose(row_number, true, e.modifiers().shift, w, cx);
                }
            }));
        div().h(px(66.)).px(px(12.)).py(px(2.)).child(
            row()
                .id(("session", index))
                .size_full()
                .gap(px(8.))
                .pr(px(12.))
                .cursor_pointer()
                .rounded(px(8.))
                .role(Role::Button)
                .aria_label(format!("{caption} · {} · {}", item.path, item.position))
                .aria_selected(active)
                .when(active, |d| d.bg(rgb(t.accent).opacity(0.15)))
                .when(!active, |d| d.hover(|s| s.bg(rgb(t.raised))))
                .child(checkbox)
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .gap(px(3.))
                        .child(
                            div()
                                .typeset(Type::Navigation)
                                .truncate()
                                .child(caption.to_owned()),
                        )
                        .child(help(item.path.clone(), t).truncate()),
                )
                .when(!item.position.trim().is_empty(), |d| {
                    d.child(
                        row()
                            .gap(px(6.))
                            .flex_none()
                            .child(icon("clock", t.muted, 14.))
                            .child(
                                div()
                                    .typeset(Type::ChapterTime)
                                    .text_color(rgb(if active { t.accent } else { t.muted }))
                                    .child(item.position.trim().to_owned()),
                            ),
                    )
                })
                .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                    if this.selection.visible.get(row_number) != Some(&index) {
                        return;
                    }
                    let mods = e.modifiers();
                    this.choose(row_number, mods.control, mods.shift, w, cx);
                    if e.click_count() == 2 && !mods.control && !mods.shift {
                        this.change(Action::Play(this.tab, index), w, cx);
                    }
                })),
        )
    }

    fn form(&self, t: &Theme, w: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let adding = self.tab == Tab::Add;
        let available = !self.data.suggest.is_empty();
        let count = self.selection.selected.len();
        let (heading, prompt, submit, symbol) = match self.mode {
            Mode::Edit(_) => (
                "Edit favorite",
                "Change the saved name or location.",
                "Save changes",
                "edit",
            ),
            Mode::Remove => (
                "Remove selected entries?",
                "Only the selected entries will be removed. Your media files will be kept.",
                "Remove",
                "trash",
            ),
            Mode::Missing => (
                "Remove missing files?",
                "Check the entire history for missing files. Connect removable drives first to keep their entries.",
                "Remove missing",
                "trash",
            ),
            Mode::Clear => (
                "Clear playback history?",
                "This removes all playback history, including entries outside your search. Your favorites and media files will be kept.",
                "Clear history",
                "trash",
            ),
            Mode::Browse => (
                "Add favorite",
                "Give the current media a name or choose a suggestion.",
                "Add favorite",
                "favorite",
            ),
        };
        let mut content = column()
            .w_full()
            .max_w(px(556.))
            .flex_none()
            .gap(px(14.))
            .child(
                row()
                    .gap(px(12.))
                    .child(icon(symbol, t.accent, 22.))
                    .child(div().typeset(Type::PageHeading).child(heading)),
            );
        content = content.child(help(
            if adding && !available {
                "Open a file or DVD in the player before adding a favorite."
            } else {
                prompt
            },
            t,
        ));
        if (adding && available) || matches!(self.mode, Mode::Edit(_)) {
            content = content.child(
                column()
                    .flex_none()
                    .gap(px(6.))
                    .child(div().typeset(Type::GroupHeading).child("Name"))
                    .child(input(&self.name, t, w, cx, false)),
            );
        }
        if adding && available {
            let choices = self
                .data
                .suggest
                .iter()
                .enumerate()
                .filter(|(i, s)| !self.data.suggest[..*i].contains(s))
                .map(|(i, s)| {
                    let name = s.clone();
                    let chosen = self.name.read(cx).content == *s;
                    button(("suggestion", i), "Use suggested name", true, t)
                        .justify_start()
                        .aria_label(s.clone())
                        .aria_selected(chosen)
                        .child(icon(
                            if chosen { "check" } else { "type" },
                            if chosen { t.accent } else { t.muted },
                            16.,
                        ))
                        .child(div().flex_1().min_w_0().truncate().child(s.clone()))
                        .on_click(
                            cx.listener(move |this, _, w, cx| this.set_name(name.clone(), w, cx)),
                        )
                });
            let reduce = self.store.read(cx).appearance().reduce_motion || cx.reduce_motion();
            let option = |label: &'static str, caption: &'static str, on| {
                let description = column().gap(px(2.)).child(label).child(help(caption, t));
                switch_row(label, label.into(), description, on, false, reduce, t)
            };
            content = content
                .child(
                    column()
                        .flex_none()
                        .rounded(px(10.))
                        .bg(rgb(t.base))
                        .p(px(6.))
                        .children(choices),
                )
                .child(
                    column()
                        .flex_none()
                        .gap(px(4.))
                        .child(
                            option(
                                "Remember playback position",
                                "Resume from the saved point when opening this favorite.",
                                self.remember,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.remember = !this.remember;
                                cx.notify();
                            })),
                        )
                        .when(self.data.can_relative, |d| {
                            d.child(
                                option(
                                    "Use a relative drive",
                                    "Use the player's drive letter when opening this favorite.",
                                    self.relative,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.relative = !this.relative;
                                        cx.notify();
                                    },
                                )),
                            )
                        }),
                );
        } else if matches!(self.mode, Mode::Edit(_)) {
            let (tab, mode) = (self.tab, self.mode);
            let (picker, label) = if tab == Tab::Dvds {
                (PathPicker::Folder, "Browse for favorite DVD folder")
            } else {
                (PathPicker::File, "Browse for favorite file")
            };
            content = content.child(
                column()
                    .flex_none()
                    .gap(px(6.))
                    .child(
                        div()
                            .typeset(Type::GroupHeading)
                            .child(if tab == Tab::Dvds {
                                "DVD folder"
                            } else {
                                "Path or URL"
                            }),
                    )
                    .child(
                        row()
                            .gap(px(6.))
                            .child(input(&self.path, t, w, cx, false).flex_1())
                            .child(picker.button(
                                label,
                                &self.path,
                                t,
                                cx,
                                move |this| this.tab == tab && this.mode == mode,
                                |this, error| this.error = error,
                            )),
                    ),
            );
        } else if self.mode == Mode::Remove {
            let entries = items(&self.data, self.tab);
            let preview = self
                .selection
                .selected
                .iter()
                .take(3)
                .map(|&index| div().truncate().child(title(&entries[index]).to_owned()));
            content = content.child(
                column()
                    .gap(px(6.))
                    .rounded(px(8.))
                    .bg(rgb(t.base))
                    .p(px(12.))
                    .children(preview)
                    .when(count > 3, |d| {
                        d.child(help(format!("And {} more", count - 3), t))
                    }),
            );
        }
        let cancel = if adding && self.back.is_none() {
            "Close"
        } else {
            "Cancel"
        };
        content = content.child(
            row()
                .gap(px(8.))
                .justify_end()
                .pt(px(6.))
                .child(
                    button("cancel", cancel, true, t)
                        .child(cancel)
                        .on_click(cx.listener(|this, _, w, cx| this.cancel(w, cx))),
                )
                .when(adding && !available, |d| {
                    d.child(command("Refresh", "replay", true, t, cx, |this, w, cx| {
                        this.switch(Tab::Add, w, cx)
                    }))
                })
                .child(
                    command(submit, symbol, self.valid(cx), t, cx, Self::submit)
                        .bg(rgb(t.accent).opacity(0.16))
                        .text_color(rgb(t.accent)),
                ),
        );
        column()
            .id("library-form")
            .overflow_y_scroll()
            .min_h_0()
            .flex_1()
            .items_center()
            .p(px(24.))
            .child(content)
    }
}

fn row() -> Div {
    div().flex().items_center()
}
fn column() -> Div {
    div().flex().flex_col()
}

fn check(on: bool, t: &Theme) -> Div {
    row()
        .justify_center()
        .size(px(18.))
        .flex_none()
        .rounded(px(5.))
        .border_1()
        .border_color(rgb(if on { t.accent } else { t.muted }))
        .when(on, |d| {
            d.bg(rgb(t.accent)).child(icon("check", t.on_accent, 14.))
        })
}

fn help(text: impl Into<SharedString>, t: &Theme) -> Div {
    div()
        .typeset(Type::Help)
        .text_color(rgb(t.muted))
        .child(text.into())
}

fn button(
    id: impl Into<ElementId>,
    label: &'static str,
    enabled: bool,
    t: &Theme,
) -> Stateful<Div> {
    row()
        .id(id)
        .debug_selector(|| label.to_owned())
        .role(Role::Button)
        .aria_label(label)
        .typeset(Type::Button)
        .justify_center()
        .h(px(36.))
        .px(px(10.))
        .gap(px(7.))
        .rounded(px(8.))
        .border_2()
        .border_color(transparent_black())
        .when(enabled, |d| {
            d.tab_index(0)
                .cursor_pointer()
                .focus_visible(|s| s.border_color(rgb(t.accent)))
                .hover(|s| s.bg(rgb(t.text).opacity(0.09)))
                .active(|s| s.bg(rgb(t.text).opacity(0.15)))
        })
        .when(!enabled, |d| d.opacity(0.45).cursor_not_allowed())
}

fn command(
    label: &'static str,
    symbol: &'static str,
    enabled: bool,
    t: &Theme,
    cx: &Context<Library>,
    on_click: impl Fn(&mut Library, &mut Window, &mut Context<Library>) + 'static,
) -> Stateful<Div> {
    button(label, label, enabled, t)
        .child(icon(symbol, t.text, 16.))
        .child(label)
        .when(enabled, |d| {
            d.on_click(cx.listener(move |this, _, w, cx| on_click(this, w, cx)))
        })
}

fn input(field: &Entity<Input>, t: &Theme, w: &Window, cx: &App, search: bool) -> Div {
    let focused = field.read(cx).focus.is_focused(w);
    row()
        .min_w_0()
        .h(px(36.))
        .rounded(px(8.))
        .gap(px(8.))
        .px(px(10.))
        .bg(rgb(t.raised))
        .border_1()
        .border_color(rgb(if focused { t.accent } else { t.edge }))
        .when(search, |d| d.child(icon("search", t.muted, 16.)))
        .child(div().flex_1().min_w_0().h(px(20.)).child(field.clone()))
}

impl Render for Library {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.store.read(cx).theme();
        column()
            .id("playback-library")
            .on_mouse_up(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, w, cx| {
                    if this.tab == Tab::Add && this.back.is_some() {
                        cx.stop_propagation();
                        this.cancel(w, cx);
                    }
                }),
            )
            .size_full()
            .overflow_hidden()
            .bg(rgb(t.panel))
            .typeset(Type::Label)
            .text_color(rgb(t.text))
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .child(self.header(t, cx))
            .when_some(self.error.as_ref(), |d, error| {
                d.child(
                    row()
                        .px(px(12.))
                        .py(px(6.))
                        .gap(px(8.))
                        .bg(rgb(t.raised))
                        .flex_none()
                        .child(icon("warning", t.accent, 16.))
                        .child(help(error.clone(), t).flex_1())
                        .when(self.tab == Tab::Add || self.mode != Mode::Browse, |d| {
                            d.child(command("Refresh", "replay", true, t, cx, |s, w, cx| {
                                s.switch(s.tab, w, cx)
                            }))
                        })
                        .child(
                            button("dismiss", "Dismiss", true, t)
                                .child("Dismiss")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.error = None;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .when(self.tab != Tab::Add && self.mode == Mode::Browse, |d| {
                d.child(self.browse(t, w, cx))
            })
            .when(self.tab == Tab::Add || self.mode != Mode::Browse, |d| {
                d.child(self.form(t, w, cx))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn item(path: &str) -> Item {
        Item {
            title: String::new(),
            path: path.to_owned(),
            position: String::new(),
        }
    }

    #[test]
    fn filtered_selection_tracks_native_indices_in_display_order() {
        let items = [
            item("a"),
            item(r"D:\Films\one.mkv"),
            item("b"),
            item("films/two.mkv"),
            item("films/three.mkv"),
        ];
        let mut rows = Selection::filtered(&items, "FILMS");
        assert_eq!(title(&items[1]), "one.mkv");
        assert_eq!(rows.indices(), [1]);
        rows.choose(2, false, true);
        assert_eq!(rows.indices(), [1, 3, 4]);
        rows.choose(1, true, false);
        assert_eq!(rows.indices(), [1, 4]);
        rows.all(true);
        assert_eq!(rows.indices(), [3]);
        rows.all(false);
        assert_eq!(rows.indices(), [1, 3, 4]);
        assert!(Selection::filtered(&items, "missing").indices().is_empty());
    }

    #[test]
    fn moving_favorites_stops_at_either_selected_boundary() {
        let mut rows = Selection::filtered(&[item("a"), item("b"), item("c"), item("d")], "");
        rows.choose(1, false, false);
        rows.choose(2, false, true);
        assert!(rows.can_move(true) && rows.can_move(false));
        rows.choose(3, true, false);
        assert!(!rows.can_move(true) && rows.can_move(false));
        rows.choose(0, true, false);
        assert!(!rows.can_move(true) && !rows.can_move(false));
    }
}
