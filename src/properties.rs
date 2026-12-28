//! Modeless file properties. Native metadata is a snapshot. Reading a report
//! or decoding artwork never borrows the playback graph or blocks the UI.
use super::{Store, Theme, panels::icon};
use crate::file_info::{Info, Resource, media_info, save_report};
use gpui::{prelude::*, *};
use mpc_typography::{Type, Typeset};
use std::{io::Cursor, ops::Range, path::Path, sync::Arc};

#[derive(Clone, Copy, PartialEq, Default)]
enum Tab {
    #[default]
    Details,
    Clip,
    Resources,
    MediaInfo,
}

impl Tab {
    fn label(self) -> &'static str {
        match self {
            Self::Details => "Details",
            Self::Clip => "Clip",
            Self::Resources => "Resources",
            Self::MediaInfo => "MediaInfo",
        }
    }
}

#[derive(Default)]
struct LastView {
    tab: Tab,
    size: Option<Size<Pixels>>,
}
impl Global for LastView {}

pub(super) fn open(
    info: Info,
    media_info: bool,
    store: Entity<Store>,
    player: &Window,
    cx: &mut App,
) -> anyhow::Result<()> {
    let owner = Store::dialog_owner(player).capture(cx);
    if let Some(handle) = cx.windows().iter().find_map(|w| w.downcast::<Properties>()) {
        handle.update(cx, |this, w, cx| {
            owner.attach(w, cx);
            this.replace(info, media_info, w, cx);
            w.activate_window();
        })?;
        return Ok(());
    }
    let min = size(px(520.), px(360.));
    let mut initial = cx
        .default_global::<LastView>()
        .size
        .unwrap_or(size(px(820.), px(590.)));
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
            title: Some("File properties".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    mpc_preferences::open_dialog(cx, options, move |w, cx| {
        owner.attach(w, cx);
        cx.new(|cx| Properties::new(info, media_info, store, w, cx))
    })
    .detach_and_log_err(cx);
    Ok(())
}

// Never pass an embedded attachment's path, drive or alternate data stream
// through to the OS file picker. Only its suggested leaf name is metadata.
pub(super) fn suggested_name(raw: &str, fallback: &str) -> String {
    let leaf = raw.rsplit(['/', '\\']).next().unwrap_or_default().trim();
    let name: String = leaf
        .chars()
        .filter(|c| !c.is_control() && !r#":*?"<>|"#.contains(*c))
        .take(110)
        .collect();
    let name = name.trim_matches([' ', '.']);
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if stem.is_empty()
        || matches!(
            stem.as_str(),
            "CON" | "AUX" | "PRN" | "NUL" | "CONIN$" | "CONOUT$"
        )
        || stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
    {
        fallback.to_owned()
    } else {
        name.to_owned()
    }
}

fn resource_name(resource: &Resource) -> String {
    let mut name = suggested_name(&resource.name, "Attachment");
    if Path::new(&name).extension().is_none() {
        let mime = resource.mime.to_ascii_lowercase();
        let ext = match mime.as_str() {
            "font/ttf" | "application/x-truetype-font" | "application/x-font-ttf" => "ttf",
            "font/otf" | "application/vnd.ms-opentype" => "otf",
            "font/collection" => "ttc",
            "image/heic" => "heic",
            "image/avif" => "avif",
            "image/jxl" => "jxl",
            "image/jls" => "jls",
            _ => ImageFormat::from_mime_type(&mime).map_or("bin", |f| f.extension()),
        };
        name.push('.');
        name.push_str(ext);
    }
    name
}

fn preview(data: &[u8]) -> Option<Arc<RenderImage>> {
    let mut reader = image::ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(128 * 1024 * 1024);
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let mut pixels = if image.width().max(image.height()) > 1024 {
        image.thumbnail(1024, 1024)
    } else {
        image
    }
    .into_rgba8();
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
}

enum Export {
    Report(SharedString),
    Attachment(Arc<[u8]>),
}

struct Properties {
    info: Info,
    store: Entity<Store>,
    focus: FocusHandle,
    tab: Tab,
    file: usize,
    resource: usize,
    sidebar: ScrollHandle,
    body: ScrollHandle,
    report: SharedString,
    image: Option<Arc<RenderImage>>,
    loading: Option<Task<()>>,
    error: String,
    message: String,
    saving: bool,
    anchor: usize,
    caret: usize,
    dragging: bool,
}

impl Properties {
    fn new(
        info: Info,
        media_info: bool,
        store: Entity<Store>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        cx.observe_window_bounds(w, |_, w, cx| {
            if !w.is_maximized() && !w.is_fullscreen() {
                let size = w.bounds().size;
                if size.width >= px(520.) && size.height >= px(360.) {
                    cx.default_global::<LastView>().size = Some(size);
                }
            }
        })
        .detach();
        let mut this = Self {
            info: Info::default(),
            store,
            focus: cx.focus_handle(),
            tab: Tab::Details,
            file: 0,
            resource: 0,
            sidebar: ScrollHandle::new(),
            body: ScrollHandle::new(),
            report: SharedString::default(),
            image: None,
            loading: None,
            error: String::new(),
            message: String::new(),
            saving: false,
            anchor: 0,
            caret: 0,
            dragging: false,
        };
        this.replace(info, media_info, w, cx);
        this
    }

    fn replace(&mut self, info: Info, media_info: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.info = info;
        self.file = 0;
        self.resource = 0;
        let tabs = self.tabs();
        let preferred = if media_info {
            Tab::MediaInfo
        } else {
            cx.default_global::<LastView>().tab
        };
        self.tab = if tabs.contains(&preferred) {
            preferred
        } else {
            tabs[0]
        };
        self.sidebar = ScrollHandle::new();
        self.load(w, cx);
    }

    fn tabs(&self) -> Vec<Tab> {
        // An inactive playlist item has no live graph to supply the other pages.
        if self.info.details.is_empty()
            && self.info.clip.is_empty()
            && self.info.resources.is_empty()
            && !self.info.files.is_empty()
        {
            return vec![Tab::MediaInfo];
        }
        let mut tabs = vec![Tab::Details, Tab::Clip];
        if !self.info.resources.is_empty() {
            tabs.push(Tab::Resources);
        }
        if !self.info.files.is_empty() {
            tabs.push(Tab::MediaInfo);
        }
        tabs
    }

    fn tab(&mut self, tab: Tab, w: &mut Window, cx: &mut Context<Self>) {
        if tab == self.tab {
            return;
        }
        self.tab = tab;
        cx.default_global::<LastView>().tab = tab;
        self.sidebar = ScrollHandle::new();
        self.load(w, cx);
    }

    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    fn list(&self) -> (usize, usize) {
        match self.tab {
            Tab::MediaInfo => (self.file, self.info.files.len()),
            Tab::Resources => (self.resource, self.info.resources.len()),
            _ => (0, 0),
        }
    }

    fn select(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let (current, count) = self.list();
        if index >= count || index == current {
            return;
        }
        if self.tab == Tab::Resources {
            self.resource = index;
        } else {
            self.file = index;
        }
        self.load(w, cx);
    }

    fn load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // Dropping the previous consumer stops a slow read from replacing a
        // newer selection. Workers own their path or shared attachment bytes.
        self.loading = None;
        if let Some(old) = self.image.take() {
            let _ = w.drop_image(old);
        }
        self.report = SharedString::default();
        self.message.clear();
        self.error.clear();
        self.anchor = 0;
        self.caret = 0;
        self.dragging = false;
        self.body = ScrollHandle::new();
        w.focus(&self.focus, cx);
        cx.notify();
        let (index, count) = self.list();
        if count > 0 {
            self.sidebar.scroll_to_item(index);
        }
        match self.tab {
            Tab::MediaInfo => {
                let path = self.info.files[self.file].clone();
                let job = cx
                    .background_executor()
                    .spawn(async move { media_info(&path) });
                self.loading = Some(cx.spawn(async move |weak, cx| {
                    let result = job.await;
                    let _ = weak.update(cx, |this, cx| {
                        match result {
                            Ok(text) if !text.trim().is_empty() => this.report = text.into(),
                            Ok(_) => this.error = "No MediaInfo report available.".into(),
                            Err(error) => this.error = error,
                        }
                        this.loading = None;
                        cx.notify();
                    });
                }));
            }
            Tab::Resources => {
                let resource = &self.info.resources[self.resource];
                if !resource.mime.to_ascii_lowercase().starts_with("image/") {
                    return;
                }
                let bytes = resource.data.clone();
                let job = cx
                    .background_executor()
                    .spawn(async move { preview(&bytes) });
                self.loading = Some(cx.spawn(async move |weak, cx| {
                    let image = job.await;
                    let _ = weak.update(cx, |this, cx| {
                        this.image = image;
                        this.loading = None;
                        cx.notify();
                    });
                }));
            }
            _ => {}
        }
    }

    fn rows(&self) -> Vec<(&str, &str)> {
        let mut rows: Vec<(&str, &str)> = Vec::new();
        if self.tab == Tab::Resources {
            let res = &self.info.resources[self.resource];
            rows.extend([
                ("Name", res.name.as_str()),
                ("MIME type", res.mime.as_str()),
                ("Description", res.description.as_str()),
            ]);
        } else {
            rows.push(("File", self.info.title.as_str()));
            rows.push(("Location", &self.info.location));
            let data = if self.tab == Tab::Clip {
                &self.info.clip
            } else {
                &self.info.details
            };
            rows.extend(
                data.iter()
                    .map(|(key, value)| (key.as_str(), value.as_str())),
            );
        }
        rows
    }

    fn copy(&mut self, selected: bool, cx: &mut Context<Self>) {
        let text = if self.tab == Tab::MediaInfo {
            let range = self.selection();
            if selected && !range.is_empty() {
                self.report[range].to_owned()
            } else {
                self.report.to_string()
            }
        } else {
            self.rows()
                .into_iter()
                .map(|(k, v)| format!("{k}: {v}"))
                .collect::<Vec<_>>()
                .join("\r\n")
        };
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.message = "Copied to clipboard".into();
            cx.notify();
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let (name, export) = match self.tab {
            Tab::Resources => {
                let resource = &self.info.resources[self.resource];
                (
                    resource_name(resource),
                    Export::Attachment(resource.data.clone()),
                )
            }
            Tab::MediaInfo if !self.report.is_empty() => {
                let path = &self.info.files[self.file];
                let file = path.file_name().unwrap_or_default().to_string_lossy();
                let name = suggested_name(&file, "Report");
                (
                    format!("{name}.MediaInfo.txt"),
                    Export::Report(self.report.clone()),
                )
            }
            _ => return,
        };
        let directory = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(std::env::temp_dir);
        let picker = cx.prompt_for_new_path(&directory, Some(&name));
        self.saving = true;
        self.message.clear();
        cx.notify();
        cx.spawn(async move |weak, cx| {
            let result = match picker.await {
                Ok(Ok(Some(path))) => {
                    cx.background_executor()
                        .spawn(async move {
                            match export {
                                Export::Report(text) => save_report(&path, &text),
                                Export::Attachment(data) => {
                                    std::fs::write(&path, data.as_ref()).map_err(|e| e.to_string())
                                }
                            }
                            .map(|()| format!("Saved {}", path.display()))
                        })
                        .await
                }
                Ok(Ok(None)) => Ok(String::new()),
                Ok(Err(e)) => Err(e.to_string()),
                Err(_) => Err("Could not open the save dialog.".into()),
            };
            let _ = weak.update(cx, |this, cx| {
                this.saving = false;
                this.message = result.unwrap_or_else(|e| format!("Save failed. {e}"));
                cx.notify();
            });
        })
        .detach();
    }

    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        let (index, count) = self.list();
        match key {
            "escape" => w.remove_window(),
            "tab" if mods.control => self.cycle(mods.shift, w, cx),
            "tab" if mods.shift => w.focus_prev(cx),
            "tab" => w.focus_next(cx),
            "left" | "right" if !mods.modified() && !self.dragging => {
                self.cycle(key == "left", w, cx)
            }
            "c" if mods.control => self.copy(true, cx),
            "s" if mods.control && !event.is_held => self.save(cx),
            "a" if mods.control && self.tab == Tab::MediaInfo => {
                self.anchor = 0;
                self.caret = self.report.len();
                cx.notify();
            }
            "up" | "down" if count > 1 => {
                self.select(
                    if key == "up" {
                        index.saturating_sub(1)
                    } else {
                        index + 1
                    },
                    w,
                    cx,
                );
            }
            "pageup" | "pagedown" | "home" | "end" | "up" | "down" => {
                let step = (self.body.bounds().size.height - px(20.)).max(px(20.));
                let max = self.body.max_offset().y;
                let y = self.body.offset().y;
                let target = match key {
                    "home" => px(0.),
                    "end" => -max,
                    "pageup" => y + step,
                    "pagedown" => y - step,
                    "up" => y + px(20.),
                    _ => y - px(20.),
                };
                self.body
                    .set_offset(point(px(0.), target.clamp(-max, px(0.))));
                cx.notify();
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }

    fn cycle(&mut self, backwards: bool, w: &mut Window, cx: &mut Context<Self>) {
        let tabs = self.tabs();
        let current = tabs.iter().position(|t| *t == self.tab).unwrap_or_default();
        let step = if backwards { tabs.len() - 1 } else { 1 };
        self.tab(tabs[(current + step) % tabs.len()], w, cx);
    }

    fn sidebar(&self, t: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let (selected, count) = self.list();
        div()
            .id("properties-items")
            .track_scroll(&self.sidebar)
            .overflow_y_scroll()
            .w(relative(0.29))
            .min_w(px(164.))
            .max_w(px(280.))
            .flex_none()
            .bg(rgb(t.base))
            .border_r_1()
            .border_color(rgb(t.edge))
            .p(px(8.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .children((0..count).map(|index| {
                let (title, detail) = if self.tab == Tab::Resources {
                    let r = &self.info.resources[index];
                    (
                        if r.name.is_empty() {
                            resource_name(r)
                        } else {
                            r.name.clone()
                        },
                        r.mime.clone(),
                    )
                } else {
                    let path = &self.info.files[index];
                    (
                        path.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                        path.parent()
                            .unwrap_or_else(|| Path::new(""))
                            .display()
                            .to_string(),
                    )
                };
                let active = selected == index;
                div()
                    .id(("properties-item", index))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .py(px(9.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .role(Role::Button)
                    .aria_selected(active)
                    .aria_label(format!("{} · {title} · {detail}", index + 1))
                    .when(active, |d| {
                        d.bg(rgb(t.accent).opacity(0.16)).text_color(rgb(t.accent))
                    })
                    .when(!active, |d| d.hover(|s| s.bg(rgb(t.raised))))
                    .child(
                        div()
                            .typeset(Type::Navigation)
                            .truncate()
                            .text_ellipsis_middle()
                            .child(title),
                    )
                    .child(
                        div()
                            .typeset(Type::Help)
                            .text_color(rgb(t.muted))
                            .truncate()
                            .text_ellipsis_middle()
                            .child(detail),
                    )
                    .on_click(cx.listener(move |this, _, w, cx| this.select(index, w, cx)))
            }))
    }

    fn metadata(&self, t: &Theme, w: &Window) -> Stateful<Div> {
        let resource = self.tab == Tab::Resources;
        let stacked = resource && w.viewport_size().width < px(690.);
        let mut body = div()
            .id("properties-metadata")
            .track_scroll(&self.body)
            .overflow_y_scroll()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .px(px(20.))
            .py(px(12.));
        if resource {
            let res = &self.info.resources[self.resource];
            if let Some(image) = &self.image {
                body = body.child(
                    div()
                        .w_full()
                        .flex_none()
                        .h((w.viewport_size().height * 0.34).clamp(px(110.), px(320.)))
                        .bg(rgb(t.base))
                        .rounded(px(9.))
                        .mb(px(6.))
                        .p(px(8.))
                        .child(
                            img(image.clone())
                                .size_full()
                                .object_fit(ObjectFit::Contain),
                        ),
                );
            } else if res.mime.to_ascii_lowercase().starts_with("image/") {
                body = body.child(
                    div()
                        .flex_none()
                        .py(px(10.))
                        .text_color(rgb(t.muted))
                        .child(if self.loading.is_some() {
                            "Loading preview…"
                        } else {
                            "Preview unavailable"
                        }),
                );
            }
        }
        let mut rows = self.rows();
        let bytes;
        if resource {
            bytes = format!("{} bytes", self.info.resources[self.resource].data.len());
            rows.push(("Size", &bytes));
        }
        let reveal = self.info.files.first().filter(|p| p.is_absolute());
        body.children(rows.into_iter().enumerate().map(|(i, (key, value))| {
            let row = div()
                .id(("property", i))
                .flex()
                .flex_none()
                .gap(px(if stacked { 3. } else { 16. }))
                .when(stacked, |s| s.flex_col())
                .py(px(10.))
                .when(i != 0, |s| {
                    s.border_t_1().border_color(rgb(t.edge).opacity(0.65))
                })
                .child(
                    div()
                        .when(!stacked, |s| s.w(px(125.)).flex_none())
                        .typeset(Type::Navigation)
                        .text_color(rgb(t.muted))
                        .child(key.to_owned()),
                )
                .child(
                    div()
                        .when(!stacked, |s| s.flex_1())
                        .min_w_0()
                        .whitespace_normal()
                        .child(if value.trim().is_empty() {
                            "—".to_owned()
                        } else {
                            value.replace("\r\n", "\n")
                        }),
                );
            if !resource
                && i == 1
                && let Some(path) = reveal
            {
                let path = path.clone();
                row.cursor_pointer().on_click(move |e, _, cx| {
                    if e.click_count() == 2 {
                        cx.reveal_path(&path);
                    }
                })
            } else {
                row
            }
        }))
    }

    fn report_view(&self, t: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let panel = div()
            .id("properties-report")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .track_scroll(&self.body)
            .overflow_y_scroll()
            .bg(rgb(t.base))
            .px(px(18.))
            .py(px(14.));
        if self.report.is_empty() {
            return panel
                .text_color(rgb(t.muted))
                .child(if self.loading.is_some() {
                    "Reading MediaInfo…".to_owned()
                } else {
                    self.error.clone()
                });
        }
        let selection = self.selection();
        let text = StyledText::new(self.report.clone()).with_highlights(
            (!selection.is_empty()).then_some((
                selection,
                HighlightStyle {
                    background_color: Some(rgb(t.accent).opacity(0.32).into()),
                    ..Default::default()
                },
            )),
        );
        let layout = text.layout().clone();
        let index = move |position| layout.index_for_position(position).unwrap_or_else(|i| i);
        let down = index.clone();
        panel
            .cursor_text()
            .typeset(Type::ChapterTime)
            .whitespace_normal()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, w, cx| {
                    w.focus(&this.focus, cx);
                    let at = this.report.floor_char_boundary(down(e.position));
                    if e.click_count >= 2 {
                        this.anchor = this.report[..at].rfind('\n').map_or(0, |p| p + 1);
                        this.caret = this.report[at..]
                            .find('\n')
                            .map_or(this.report.len(), |p| at + p);
                    } else {
                        if !e.modifiers.shift {
                            this.anchor = at;
                        }
                        this.caret = at;
                    }
                    this.dragging = true;
                    this.message.clear();
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                if !e.dragging() {
                    this.dragging = false;
                }
                if this.dragging {
                    this.caret = this.report.floor_char_boundary(index(e.position));
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging = false),
            )
            .child(text)
    }
}

pub(super) fn button(id: &'static str, label: &'static str, t: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .tab_index(0)
        .typeset(Type::Button)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .h(px(36.))
        .gap(px(7.))
        .px(px(12.))
        .rounded(px(8.))
        .border_2()
        .border_color(transparent_black())
        .focus_visible(|s| s.border_color(rgb(t.accent)))
        .hover(|s| s.bg(rgb(t.text).opacity(0.09)))
}

impl Render for Properties {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.store.read(cx).theme();
        let (index, count) = self.list();
        let have_text = self.tab != Tab::MediaInfo || !self.report.is_empty();
        let save = self.tab == Tab::Resources || self.tab == Tab::MediaInfo && have_text;
        let file = if self.tab == Tab::MediaInfo {
            self.info.files[self.file]
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        } else {
            self.info.title.clone()
        };
        let status = if self.saving {
            "Saving…".to_owned()
        } else if !self.message.is_empty() {
            self.message.clone()
        } else if count > 1 {
            format!("{} of {count}", index + 1)
        } else {
            String::new()
        };
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(48.))
            .pl(px(18.))
            .pr(px(8.))
            .gap(px(9.))
            .child(icon("properties", t.accent, 19.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .window_control_area(WindowControlArea::Drag)
                    .child(
                        div()
                            .flex_none()
                            .typeset(Type::WindowTitle)
                            .child("File properties"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_ellipsis_middle()
                            .typeset(Type::Help)
                            .text_color(rgb(t.muted))
                            .child(file),
                    ),
            )
            .child({
                let (label, image) = if w.is_maximized() {
                    ("Restore", "restore")
                } else {
                    ("Maximize", "maximize")
                };
                button("properties-zoom", label, t)
                    .child(icon(image, t.text, 16.))
                    .on_click(|_, w, _| w.zoom_window())
            })
            .child(
                button("properties-close", "Close file properties", t)
                    .hover(|s| s.bg(rgb(0xb42336)))
                    .child(icon("close", t.text, 17.))
                    .on_click(|_, w, _| w.remove_window()),
            );
        let tabs = div()
            .flex()
            .flex_none()
            .items_center()
            .px(px(12.))
            .pb(px(10.))
            .gap(px(4.))
            .border_b_1()
            .border_color(rgb(t.edge))
            .children(self.tabs().into_iter().map(|tab| {
                button(tab.label(), tab.label(), t)
                    .aria_selected(tab == self.tab)
                    .when(tab == self.tab, |s| {
                        s.bg(rgb(t.accent).opacity(0.16)).text_color(rgb(t.accent))
                    })
                    .child(tab.label())
                    .on_click(cx.listener(move |this, _, w, cx| this.tab(tab, w, cx)))
            }));
        let content = div()
            .flex_1()
            .min_h_0()
            .flex()
            .when(count > 1 || self.tab == Tab::Resources, |s| {
                s.child(self.sidebar(t, cx))
            })
            .child(if self.tab == Tab::MediaInfo {
                self.report_view(t, cx)
            } else {
                self.metadata(t, w)
            });
        let footer = div()
            .flex()
            .flex_none()
            .items_center()
            .px(px(14.))
            .py(px(10.))
            .gap(px(8.))
            .border_t_1()
            .border_color(rgb(t.edge))
            .when_some(
                self.info
                    .files
                    .first()
                    .filter(|p| p.is_absolute() && matches!(self.tab, Tab::Details | Tab::Clip)),
                |s, path| {
                    let path = path.clone();
                    s.child(
                        button("properties-reveal", "Show in folder", t)
                            .child(icon("folder", t.muted, 17.))
                            .child("Show in folder")
                            .on_click(move |_, _, cx| cx.reveal_path(&path)),
                    )
                },
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_ellipsis_middle()
                    .typeset(Type::Help)
                    .text_color(rgb(t.muted))
                    .child(status),
            )
            .when(have_text, |s| {
                s.child(
                    button("properties-copy", "Copy to clipboard", t)
                        .bg(rgb(t.raised))
                        .child(if self.tab == Tab::MediaInfo {
                            "Copy report"
                        } else {
                            "Copy"
                        })
                        .on_click(cx.listener(|this, _, _, cx| this.copy(false, cx))),
                )
            })
            .when(save, |s| {
                s.child(
                    button("properties-save", "Save as", t)
                        .bg(rgb(t.accent))
                        .text_color(rgb(t.on_accent))
                        .hover(|s| s.bg(rgb(t.accent).opacity(0.88)))
                        .child(icon("download", t.on_accent, 16.))
                        .child("Save as…")
                        .when(self.saving, |s| s.opacity(0.6).cursor_not_allowed())
                        .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                )
            });
        div()
            .id("file-properties")
            .size_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .typeset(Type::Label)
            .text_color(rgb(t.text))
            .bg(rgb(t.panel))
            .child(header)
            .child(tabs)
            .child(content)
            .child(footer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn filenames_are_single_safe_windows_components() {
        for (input, expected) in [
            (r"..\..\covers/front.jpg", "front.jpg"),
            (r"\\server\share\..\NUL.txt", "Attachment"),
            ("../..", "Attachment"),
            ("COM1", "Attachment"),
            ("C:cover.png:stream", "Ccover.pngstream"),
            ("a\0b", "ab"),
            ("فيلم.mkv", "فيلم.mkv"),
        ] {
            assert_eq!(suggested_name(input, "Attachment"), expected);
        }
        let mut res = Resource {
            name: r"..\image".into(),
            description: String::new(),
            mime: "image/jpeg".into(),
            data: Arc::from([]),
        };
        assert_eq!(resource_name(&res), "image.jpg");
        res.name = "subtitles.ttf".into();
        res.mime = "font/ttf".into();
        assert_eq!(resource_name(&res), "subtitles.ttf");
    }
}
