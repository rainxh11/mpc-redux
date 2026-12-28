use super::{
    Appearance, Change, OverlayMode, Page, Setting, Snapshot, Store, THEMES, Theme, TrackKind,
    Value,
    gpuikit::{self, Input, Slider},
};
use gpui::{prelude::*, *};
use mpc_typography::{Type, Typeset};
use std::time::Instant;

mod bulk;
#[cfg(windows)]
mod capture;
mod dialog;
pub use dialog::open_dialog;
pub(super) mod editor;
mod groups;
mod logo;
mod palette;
mod paths;
pub use paths::PathPicker;
mod pickers;
pub use pickers::Wheel;
mod controls;
mod preview;
mod scrollbar;
mod search;
mod winlirc;
use groups::{group_heading, group_panel};

const PAGES: [Page; 12] = [
    Page::Appearance,
    Page::Player,
    Page::Playback,
    Page::Video,
    Page::Audio,
    Page::Subtitles,
    Page::Chapters,
    Page::Hotkeys,
    Page::Filters,
    Page::Network,
    Page::Devices,
    Page::Advanced,
];

impl Page {
    fn name(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Player => "Player",
            Self::Filters => "Filters",
            Self::Network => "Network",
            Self::Devices => "Devices",
            Self::Playback => "Playback",
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::Subtitles => "Subtitles",
            Self::Chapters => "Chapters",
            Self::Hotkeys => "Hotkeys",
            Self::Advanced => "Advanced",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Appearance => "appearance",
            Self::Player => "window",
            Self::Filters => "chip",
            Self::Network => "network",
            Self::Devices => "camera",
            Self::Playback => "play",
            Self::Video => "video",
            Self::Audio => "volume",
            Self::Subtitles => "subtitles",
            Self::Chapters => "chapters",
            Self::Hotkeys => "keyboard",
            Self::Advanced => "advanced",
        }
    }
}

/// Open or activate the store's single modeless Settings window.
pub fn open(store: Entity<Store>, cx: &mut App) -> anyhow::Result<()> {
    let page = store.read(cx).prefs.page;
    open_page(store, page, cx)
}

pub fn open_page(store: Entity<Store>, page: Page, cx: &mut App) -> anyhow::Result<()> {
    open_page_for(store, page, None, cx)
}

/// Standalone file associations editor for /adminoption. The caller owns the
/// application lifetime. Opening this window never changes the saved page.
pub async fn open_formats(
    store: Entity<Store>,
    display_id: Option<DisplayId>,
    cx: &mut AsyncApp,
) -> anyhow::Result<()> {
    cx.update(|cx| {
        let options = settings_options(display_id, "MPC-REDUX · Formats", cx);
        open_dialog(cx, options, move |window, cx| {
            Store::follow_system(&store, window, cx);
            cx.new(|cx| {
                let mut settings = Settings::new(store, Page::Player, window, cx);
                settings.formats_only = true;
                settings
            })
        })
    })
    .await?;
    Ok(())
}

fn settings_options(display_id: Option<DisplayId>, title: &'static str, cx: &App) -> WindowOptions {
    // GPUI interprets explicit bounds using the target display's DPI.
    WindowOptions {
        display_id,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            display_id,
            size(px(660.), px(680.)),
            cx,
        ))),
        window_min_size: Some(size(px(420.), px(420.))),
        titlebar: Some(TitlebarOptions {
            title: Some(title.into()),
            appears_transparent: true,
            ..Default::default()
        }),
        window_background: WindowBackgroundAppearance::Blurred,
        ..Default::default()
    }
}

fn open_page_for(
    store: Entity<Store>,
    page: Page,
    owner: Option<dialog::DialogOwner>,
    cx: &mut App,
) -> anyhow::Result<()> {
    if let Some(handle) = store.read(cx).window
        && handle
            .update(cx, |this, window, cx| {
                if this.page != page {
                    this.navigate(page, window, cx);
                }
                if let Some(owner) = owner {
                    owner.attach(window, cx);
                }
                window.activate_window();
            })
            .is_ok()
    {
        return Ok(());
    }

    let options = settings_options(owner.and_then(|owner| owner.display_id), "Settings", cx);
    let pending = store.update(cx, |s, cx| {
        // The link switch is local to one settings session.
        if let Some(link) = s
            .snapshot
            .options
            .iter_mut()
            .find(|s| s.id == "subtitle.link")
        {
            link.value = Value::Bool(false);
        }
        if s.prefs.page != page {
            s.prefs.page = page;
            s.changed(cx);
        }
        std::mem::replace(&mut s.opening, true)
    });
    if pending {
        return Ok(());
    }
    let root = store.clone();
    let task = open_dialog(cx, options, move |window, cx| {
        if let Some(owner) = owner {
            owner.attach(window, cx);
        }
        let page = root.read(cx).prefs.page;
        cx.new(|cx| Settings::new(root, page, window, cx))
    });
    cx.spawn(async move |cx| {
        let result = task.await;
        cx.update(|cx| {
            store.update(cx, |s, cx| {
                s.opening = false;
                s.window = result.as_ref().ok().copied();
                cx.notify();
            })
        });
        result.map(|_| ())
    })
    .detach_and_log_err(cx);
    Ok(())
}

// Leaving capture mode drops the native subclass immediately, including on
// navigation, focus loss, conflict review and removal of the target command.
#[derive(PartialEq)]
struct ShortcutCapture {
    id: String,
    #[cfg(all(windows, not(test)))]
    raw: Option<capture::Capture>,
}

#[derive(PartialEq)]
enum Mode {
    Browse,
    Sections,
    ResetBindings(Vec<String>),
    FilterGroup {
        group: String,
        enabled: bool,
    },
    Edit(Box<Setting>),
    Confirm(Box<Setting>),
    ReplaceExport(std::path::PathBuf),
    Choices(Box<Setting>),
    Capture(ShortcutCapture),
    Conflict {
        id: String,
        key: String,
        clear: Vec<String>,
    },
}

pub(super) struct Settings {
    store: Entity<Store>,
    formats_only: bool,
    page: Page,
    input_group: &'static str,
    winlirc: Option<winlirc::Monitor>,
    selected_commands: Option<std::collections::HashSet<String>>,
    section: Option<String>,
    menu: bool,
    mode: Mode,
    dialog_pending: bool,
    focus: FocusHandle,
    color_mode: FocusHandle,
    palette: FocusHandle,
    global: Entity<Input>,
    results_scroll: ScrollHandle,
    query: Entity<Input>,
    value: Entity<Input>,
    fonts: Option<Vec<String>>,
    subtitle_sample: Option<preview::Sample>,
    logo: Option<logo::Draft>,
    last_export: Option<String>,
    font_scroll: UniformListScrollHandle,
    detail_scroll: ScrollHandle,
    wheel: Wheel,
    trigger: Bounds<Pixels>,
    cursor: Option<usize>,
    popup_focus: FocusHandle,
    editor_slider: Slider,
    slider: Slider,
    scroll: ScrollHandle,
    scrollbar: scrollbar::Scrollbar,
    surface: Option<Surface>,
    page_changed: Option<Instant>,
    error: Option<String>,
}

// Retarget a transition from the last painted colors to avoid a jump on
// rapid key repeats. Light/dark switches always replace the surface directly.
struct Surface {
    target: u32,
    light: bool,
    started: Instant,
    from: [Rgba; 2],
    painted: [Rgba; 2],
}

impl Surface {
    fn colors(state: &mut Option<Self>, t: &Theme, instant: bool, w: &Window) -> [Rgba; 2] {
        let end = [rgb(t.base), rgb(t.panel)];
        if instant || state.as_ref().is_none_or(|s| s.light != t.light) {
            *state = None;
            if instant {
                return end;
            }
        }
        let s = state.get_or_insert_with(|| Self {
            target: t.panel,
            light: t.light,
            started: Instant::now(),
            from: end,
            painted: end,
        });
        if s.target != t.panel {
            s.from = s.painted;
            s.target = t.panel;
            s.started = Instant::now();
        }
        let progress = (s.started.elapsed().as_secs_f32() / 0.2).min(1.);
        if progress < 1. && s.from != end {
            w.request_animation_frame();
            let blend = 1. - (1. - progress).powi(3);
            s.painted = std::array::from_fn(|i| s.from[i].blend(end[i].opacity(blend)));
        } else {
            s.painted = end;
        }
        s.painted
    }
}

impl Settings {
    fn new(store: Entity<Store>, page: Page, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let global = cx.new(|cx| {
            let mut input = Input::new(cx);
            input.set_placeholder(search::HINT, cx);
            input
        });
        cx.observe(&global, |this, _, cx| {
            this.results_scroll.set_offset(point(px(0.), px(0.)));
            cx.notify();
        })
        .detach();
        let query = cx.new(Input::new);
        let value = cx.new(Input::new);
        cx.observe_in(&store, window, |this, store, window, cx| {
            this.refresh_winlirc(false, cx);
            let data = store.read(cx).snapshot();
            if this
                .subtitle_sample
                .as_ref()
                .is_some_and(|sample| sample.stale(data))
            {
                this.clear_sample(window);
            }
            if let Some(selected) = &mut this.selected_commands {
                selected.retain(|id| data.shortcuts.iter().any(|s| &s.id == id));
            }
            let stale = match &this.mode {
                // Dynamic rules and filters reuse numeric slots. Never let a
                // pending edit or confirmation move to a replacement row.
                Mode::Edit(row) | Mode::Choices(row) | Mode::Confirm(row) => {
                    !data.options.contains(row)
                }
                Mode::Capture(ShortcutCapture { id, .. }) | Mode::Conflict { id, .. } => {
                    !data.shortcuts.iter().any(|s| s.id == *id)
                }
                Mode::ResetBindings(ids) => this
                    .selected_commands
                    .as_ref()
                    .is_none_or(|selected| selected.len() != ids.len()),
                Mode::FilterGroup { group, .. } => !data.options.iter().any(|s| &s.group == group),
                _ => false,
            };
            if let Some(section) = this.section.as_deref()
                && !data
                    .options
                    .iter()
                    .any(|s| s.page == this.page && groups::topic(s) == section)
            {
                this.section = None;
            }
            if stale {
                this.clear_secret(cx);
                this.clear_interface_preview(cx);
                this.clear_logo(window);
                this.mode = Mode::Browse;
                // A removed editor's input can no longer receive Escape or Tab.
                window.focus(&this.focus, cx);
            }
            cx.notify();
        })
        .detach();
        cx.observe(&query, |this, _, cx| {
            this.scroll.set_offset(point(px(0.), px(0.)));
            cx.notify();
        })
        .detach();
        cx.observe_in(&value, window, |this, value, window, cx| {
            if let Mode::Edit(row) = &this.mode
                && row.group == "Interface"
            {
                let preview = this.interface_draft(&row.id, &value.read(cx).content, cx);
                this.store
                    .update(cx, |s, cx| s.preview_interface(preview, cx));
            }
            if let Some(draft) = &this.logo
                && draft.path != value.read(cx).content
            {
                this.clear_logo(window);
                this.error = None;
            }
            this.font_scroll.scroll_to_item(0, ScrollStrategy::Top);
            if let Mode::Choices(s) = &this.mode {
                let selected = match s.value {
                    Value::Choice(index) if value.read(cx).content.is_empty() => index,
                    _ => 0,
                };
                this.cursor = Some(selected);
                this.detail_scroll.scroll_to_item(selected);
            }
            cx.notify()
        })
        .detach();
        cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.slider.stop();
                this.editor_slider.stop();
                this.wheel.stop();
                this.scrollbar.stop();
                if matches!(this.mode, Mode::Capture(_)) {
                    this.mode = Mode::Browse;
                    cx.notify();
                }
            }
        })
        .detach();
        cx.on_release(|this, cx| this.clear_interface_preview(cx))
            .detach();
        cx.on_app_quit(|this, cx| {
            let _ = this.store.update(cx, |s, _| s.flush());
            async {}
        })
        .detach();
        Self {
            store,
            formats_only: false,
            page,
            input_group: "Keyboard",
            winlirc: None,
            selected_commands: None,
            section: None,
            menu: false,
            mode: Mode::Browse,
            dialog_pending: false,
            focus,
            color_mode: cx.focus_handle().tab_stop(true),
            palette: cx.focus_handle().tab_stop(true),
            global,
            results_scroll: ScrollHandle::new(),
            query,
            value,
            fonts: None,
            subtitle_sample: None,
            logo: None,
            last_export: None,
            font_scroll: UniformListScrollHandle::default(),
            detail_scroll: ScrollHandle::new(),
            wheel: Default::default(),
            trigger: Bounds::default(),
            cursor: None,
            popup_focus: cx.focus_handle(),
            editor_slider: Slider::new(cx),
            slider: Slider::new(cx),
            scroll: ScrollHandle::new(),
            scrollbar: scrollbar::Scrollbar::default(),
            surface: None,
            page_changed: None,
            error: None,
        }
    }

    // The standalone scope survives Escape and catalog replacements, even
    // when there are temporarily no matching settings.
    fn active_section(&self) -> Option<&str> {
        if self.formats_only {
            Some("Formats")
        } else {
            self.section.as_deref()
        }
    }

    fn clear_secret(&self, cx: &mut Context<Self>) {
        if self.value.read(cx).masked {
            self.value.update(cx, |input, cx| {
                input.masked = false;
                input.reset(String::new(), cx);
            });
        }
    }

    fn navigate(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_secret(cx);
        self.clear_interface_preview(cx);
        self.clear_logo(window);
        self.menu = false;
        self.page = page;
        self.selected_commands = None;
        self.section = None;
        self.page_changed = Some(Instant::now());
        self.mode = Mode::Browse;
        self.error = None;
        self.slider.stop();
        self.editor_slider.stop();
        self.wheel.stop();
        self.scrollbar.stop();
        self.global.update(cx, |q, cx| q.reset(String::new(), cx));
        self.query.update(cx, |q, cx| q.reset(String::new(), cx));
        self.scroll = ScrollHandle::new();
        self.store.update(cx, |s, cx| {
            if s.prefs.page != page {
                s.prefs.page = page;
                s.changed(cx);
            }
        });
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_secret(cx);
        self.clear_interface_preview(cx);
        self.clear_logo(window);
        self.slider.stop();
        self.editor_slider.stop();
        self.wheel.stop();
        self.scrollbar.stop();
        self.mode = Mode::Browse;
        self.detail_scroll = ScrollHandle::new();
        self.menu = false;
        self.error = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.mode != Mode::Browse || self.menu || self.error.is_some() {
            self.cancel(window, cx);
        } else if !self.global.read(cx).content.is_empty() {
            self.clear_global(window, cx);
        } else if !self.query.read(cx).content.is_empty() {
            self.query.update(cx, |q, cx| q.reset(String::new(), cx));
        } else if self.selected_commands.take().is_some() {
            cx.notify();
        } else if self.section.take().is_some() {
            self.scroll = ScrollHandle::new();
            cx.notify();
        } else {
            return false;
        }
        true
    }

    fn start_capture(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        window.focus(&self.focus, cx);
        let target = ShortcutCapture {
            id,
            #[cfg(all(windows, not(test)))]
            raw: capture::Capture::start(window),
        };
        #[cfg(all(windows, not(test)))]
        if let Some(raw) = &target.raw {
            let slot = raw.slot;
            cx.spawn_in(window, async move |weak, cx| {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(16))
                        .await;
                    if !matches!(
                        cx.update(|window, cx| weak.update(cx, |this, cx| {
                            let Mode::Capture(target) = &this.mode else {
                                return false;
                            };
                            let Some(raw) = target.raw.as_ref().filter(|raw| raw.slot == slot)
                            else {
                                return false;
                            };
                            match raw.state() {
                                capture::State::Waiting => return true,
                                capture::State::Lost => this.cancel(window, cx),
                                capture::State::Key(code) => this.captured_key(
                                    target.id.clone(),
                                    crate::hotkeys::describe(code),
                                    window,
                                    cx,
                                ),
                            }
                            false
                        })),
                        Ok(Ok(true))
                    ) {
                        break;
                    }
                }
            })
            .detach();
        }
        self.mode = Mode::Capture(target);
        cx.notify();
    }

    fn captured_key(
        &mut self,
        id: String,
        key: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match key.as_str() {
            "escape" => self.cancel(window, cx),
            "backspace" | "delete" => self.bind(id, String::new(), window, cx),
            _ => self.bind(id, key, window, cx),
        }
    }

    fn keys(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        let key = stroke.key.as_str();
        if let Mode::Capture(target) = &self.mode {
            // GPUI translates shortcuts before DispatchMessage. Let the armed
            // window subclass receive the original virtual key and scan code.
            #[cfg(all(windows, not(test)))]
            if target.raw.is_some() {
                return;
            }
            window.prevent_default();
            cx.stop_propagation();
            if event.is_held || stroke.is_modifier_key() || matches!(key, "win" | "fn" | "") {
                return;
            }
            self.captured_key(
                target.id.clone(),
                stroke.unparse(OperatingSystem::Windows),
                window,
                cx,
            );
            return;
        }
        if self.popup_key(event, window, cx) {
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        match key {
            "escape" => {
                if !self.back(window, cx) {
                    window.remove_window();
                }
            }
            "tab" => {
                if stroke.modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
            }
            "pageup" | "pagedown"
                if !self.slider.focus.is_focused(window)
                    && !self.editor_slider.focus.is_focused(window)
                    && !self.menu =>
            {
                let scroll = self.active_scroll(cx);
                let page = (scroll.bounds().size.height - px(44.)).max(px(44.));
                let dy = if key == "pageup" { page } else { -page };
                let y = (scroll.offset().y + dy).clamp(-scroll.max_offset().y, px(0.));
                scroll.set_offset(point(px(0.), y));
                cx.notify();
            }
            "enter" if self.value.read(cx).focus.is_focused(window) => {
                let input = self.value.read(cx);
                // Removing a saved key requires an explicit click on Remove key.
                if !input.masked || !input.content.trim().is_empty() {
                    self.submit(window, cx);
                }
            }
            "f" if stroke.modifiers.control
                && self.choice_search(&self.store.read(cx).snapshot)
                && !self.menu =>
            {
                window.focus(&self.value.read(cx).focus.clone(), cx);
            }
            "f" if stroke.modifiers.control && self.mode == Mode::Browse => {
                self.menu = false;
                let field = if self.formats_only {
                    &self.query
                } else {
                    &self.global
                };
                field.update(cx, |q, cx| q.reset(q.content.clone(), cx));
                window.focus(&field.read(cx).focus.clone(), cx);
                cx.notify();
            }
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn active_scroll(&self, cx: &App) -> &ScrollHandle {
        if self.mode != Mode::Browse {
            &self.detail_scroll
        } else {
            self.page_scroll(cx)
        }
    }

    fn page_scroll(&self, cx: &App) -> &ScrollHandle {
        if self.searching(cx) {
            &self.results_scroll
        } else {
            &self.scroll
        }
    }

    fn header(&self, t: &Theme, cx: &Context<Self>) -> Div {
        row()
            .h(px(48.))
            .flex_none()
            .pl(px(22.))
            .pr(px(4.))
            .border_b_1()
            .border_color(divider(t))
            .child(
                row()
                    .h_full()
                    .flex_1()
                    .gap(px(12.))
                    .window_control_area(WindowControlArea::Drag)
                    .child(icon("settings", 21., t.text))
                    .child(div().typeset(Type::WindowTitle).child("Settings")),
            )
            .when(!self.formats_only && !self.menu, |d| {
                d.child(self.global_search(t, cx))
            })
            .child(
                button_base("close", "Close Settings", t)
                    .w(px(46.))
                    .h(px(40.))
                    .child(icon("close", 18., t.text))
                    .hover(|s| s.bg(rgb(0xb42336)))
                    .on_click(cx.listener(|_, _, w, _| w.remove_window())),
            )
    }

    fn navigation(&self, t: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        column()
            .id("navigation")
            .overflow_y_scroll()
            .gap(px(4.))
            .p(px(12.))
            .children(PAGES.into_iter().enumerate().map(|(i, page)| {
                let selected = self.page == page && !self.searching(cx);
                button(("page", i), page.name(), t)
                    .typeset(Type::Navigation)
                    .aria_selected(selected)
                    .h(px(40.))
                    .flex_none()
                    .justify_start()
                    .px(px(10.))
                    .gap(px(10.))
                    .when(selected, |d| d.bg(rgb(t.accent).opacity(0.16)))
                    .child(icon(
                        page.icon(),
                        18.,
                        if selected { t.accent } else { t.text },
                    ))
                    .child(page.name())
                    .on_click(cx.listener(move |this, _, w, cx| this.navigate(page, w, cx)))
            }))
    }

    fn notice(&self, text: String, retry: bool, t: &Theme, cx: &Context<Self>) -> Div {
        row()
            .gap(px(8.))
            .flex_none()
            .px(px(16.))
            .py(px(6.))
            .bg(rgb(t.raised))
            .child(icon("warning", 18., t.text))
            .child(
                div()
                    .id(if retry { "save-error" } else { "action-error" })
                    .role(Role::Alert)
                    .aria_label(text.clone())
                    .debug_selector(|| text.clone())
                    .flex_1()
                    .min_w_0()
                    .typeset(Type::Help)
                    .child(text),
            )
            .child(
                button(
                    if retry { "retry" } else { "dismiss" },
                    if retry { "Retry" } else { "Dismiss" },
                    t,
                )
                .px(px(10.))
                .h(px(34.))
                .text_color(rgb(t.accent))
                .child(if retry { "Retry" } else { "Dismiss" })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if retry {
                        this.store.update(cx, |s, cx| {
                            let _ = s.flush();
                            cx.notify();
                        });
                    } else {
                        this.error = None;
                        cx.notify();
                    }
                })),
            )
    }
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = window.viewport_size().width;
        let compact = !self.formats_only && width < px(580.);
        let sidebar = !self.formats_only && !compact;
        // Swatches (48), check (17), two gaps (16), padding (20), border (4).
        let longest = THEMES
            .iter()
            .map(|theme| Type::PaletteName.width(window, &theme.name))
            .fold(0_f32, f32::max)
            .ceil();
        let content_width = width - if sidebar { px(218.) } else { px(50.) };
        let single = content_width < px(2. * (105. + longest) + 10.);
        let searching = self.searching(cx);
        self.watch_winlirc(window, cx);
        let store = self.store.read(cx);
        let t = store.theme();
        let a = store.appearance();
        let opacity = if a.reduce_transparency {
            1.
        } else {
            a.acrylic_opacity
        };
        let reduce_motion = a.reduce_motion || cx.reduce_motion();
        let [base, panel] = Surface::colors(&mut self.surface, t, reduce_motion, window);
        let panel = panel.opacity(opacity);
        let mut body = column()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .bg(panel)
            .p(px(24.))
            .gap(px(16.));
        if compact {
            body = body.child(
                button("picker", "Settings page", t)
                    .flex_none()
                    .h(px(40.))
                    .px(px(10.))
                    .aria_expanded(self.menu)
                    .justify_between()
                    .border_color(rgb(t.edge))
                    .child(
                        row()
                            .gap(px(10.))
                            .child(icon(self.page.icon(), 18., t.accent))
                            .child(self.page.name()),
                    )
                    .child(icon("chevron-down", 16., t.text))
                    .on_click(cx.listener(|this, _, w, cx| {
                        if matches!(this.mode, Mode::Capture(_)) {
                            this.cancel(w, cx);
                        }
                        this.menu = !this.menu;
                        cx.notify();
                    })),
            );
        }
        if self.menu && compact {
            body = body.child(self.navigation(t, cx).flex_1().min_h_0());
        } else {
            body = body.child(self.page_heading(t, &store.snapshot, cx));
            if !searching && self.page != Page::Appearance {
                if self.selected_commands.is_some() {
                    body = body.child(self.selection_bar(t, &store.snapshot, cx));
                } else if self.page == Page::Hotkeys {
                    body = body.child(
                        row().flex_none().gap(px(4.)).children(
                            ["Keyboard", "Media keys", "WinLIRC"]
                                .into_iter()
                                .enumerate()
                                .map(|(i, label)| {
                                    let selected = self.input_group == label;
                                    button(("input-group", i), label, t)
                                        .flex_1()
                                        .h(px(34.))
                                        .aria_selected(selected)
                                        .when(selected, |d| {
                                            d.bg(rgb(t.accent).opacity(0.16))
                                                .text_color(rgb(t.accent))
                                        })
                                        .child(label)
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            this.input_group = label;
                                            this.navigate(Page::Hotkeys, w, cx);
                                        }))
                                }),
                        ),
                    );
                }
                body = body.child(self.search(t, cx));
            }
            let content = column()
                .id("content")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(self.page_scroll(cx))
                .gap(px(12.))
                .pb(px(8.));
            let available = size(content_width, window.viewport_size().height);
            let content = content.children(self.editor(t, &store.snapshot, available, single, cx));
            let mut travel = 0.;
            if let Some(start) = self.page_changed {
                let progress = start.elapsed().as_secs_f32() / 0.15;
                if !reduce_motion && progress < 1. {
                    travel = (1. - progress).powi(3);
                    window.request_animation_frame();
                } else {
                    self.page_changed = None;
                }
            }
            body = body.child(
                column()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .mt(px(4. * travel))
                    .opacity(1. - travel)
                    .child(content)
                    .child(self.scrollbar.render(self.page_scroll(cx), t)),
            );
        }
        column()
            .id("settings")
            .on_mouse_up(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, w, cx| {
                    if this.back(w, cx) {
                        cx.stop_propagation();
                    }
                }),
            )
            .track_focus(&self.focus)
            .key_context("Settings")
            .capture_key_down(cx.listener(Self::keys))
            .size_full()
            .overflow_hidden()
            .border_1()
            .border_color(rgba(0xffffff24))
            .typeset(Type::Label)
            .text_color(rgb(t.text))
            .child(self.header(t, cx).bg(panel))
            .when_some(store.save_error.as_ref(), |d, error| {
                d.child(self.notice(format!("Could not save preferences. {error}"), true, t, cx))
            })
            .when_some(
                self.error.clone().filter(|_| self.mode == Mode::Browse),
                |d, text| d.child(self.notice(text, false, t, cx)),
            )
            .child(
                row()
                    .items_stretch()
                    .min_h_0()
                    .flex_1()
                    .when(sidebar, |r| {
                        r.child(
                            self.navigation(t, cx)
                                .w(px(168.))
                                .flex_none()
                                .border_r_1()
                                .border_color(divider(t))
                                .bg(base.opacity(opacity)),
                        )
                    })
                    .child(body),
            )
            .when(self.mode != Mode::Browse, |d| {
                d.child(self.popup(t, &store.snapshot, window.viewport_size(), cx))
            })
    }
}

fn row() -> Div {
    div().flex().flex_row().items_center()
}
fn column() -> Div {
    div().flex().flex_col()
}
fn divider(t: &Theme) -> Rgba {
    rgb(t.text).opacity(0.14)
}
fn icon(name: &str, size: f32, color: u32) -> Svg {
    svg()
        .path(format!("icons/{name}.svg"))
        .size(px(size))
        .flex_none()
        .text_color(rgb(color))
}

fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, t: &Theme) -> Stateful<Div> {
    button_base(id, label, t)
        .hover(|s| s.bg(rgb(t.text).opacity(0.09)))
        .active(|s| s.bg(rgb(t.text).opacity(0.15)))
}

fn button_base(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    t: &Theme,
) -> Stateful<Div> {
    let label = label.into();
    row()
        .id(id)
        .debug_selector(|| label.to_string())
        .tab_index(0)
        .typeset(Type::Button)
        .role(Role::Button)
        .aria_label(label)
        .justify_center()
        .cursor_pointer()
        .rounded(px(8.))
        .border_2()
        .border_color(transparent_black())
        .focus_visible(|s| s.border_color(rgb(t.accent)))
}
