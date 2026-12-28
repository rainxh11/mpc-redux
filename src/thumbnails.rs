//! GPUI owns export options and progress. The native job owns the temporary
//! image, seeks and restoration of the original playback position and volume.
use super::{Input, Store, Theme, panels::icon};
use gpui::{prelude::*, *};
use mpc_preferences::switch_row;
use mpc_typography::{Type, Typeset};
use std::{
    ffi::c_void,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Default, Clone, Copy)]
#[repr(C)]
struct Options {
    epoch: u64,
    sheet: i32,
    rows: i32,
    columns: i32,
    width: i32,
    quality: i32,
    compression: i32,
    format: i32,
    subtitles: i32,
    can_draw: i32,
}
unsafe extern "C" {
    fn mpc_export_defaults(sheet: i32, opts: *mut Options, text: *mut u16, cap: usize) -> i32;
    fn mpc_export_begin(
        opts: *const Options,
        path: *const u16,
        replace: i32,
        error: *mut u16,
        cap: usize,
    ) -> *mut c_void;
    fn mpc_export_poll(job: *mut c_void, error: *mut u16, cap: usize) -> i32;
    fn mpc_export_close(job: *mut c_void);
}
const EXTENSIONS: [&str; 3] = ["bmp", "jpg", "png"];
const FORMATS: [&str; 3] = ["BMP", "JPEG", "PNG"];
const COMPLETE: i32 = i16::MAX as i32;
fn text(buf: &[u16]) -> String {
    String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())])
}
struct Job(*mut c_void);
impl Job {
    fn begin(opts: &Options, path: &Path, replace: bool) -> Result<Self, String> {
        let encoded: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut error = [0; 1024];
        let job = unsafe {
            mpc_export_begin(
                opts,
                encoded.as_ptr(),
                i32::from(replace),
                error.as_mut_ptr(),
                error.len(),
            )
        };
        if job.is_null() {
            Err(text(&error))
        } else {
            Ok(Self(job))
        }
    }
    fn poll(&self) -> Result<i32, String> {
        let mut error = [0; 1024];
        let value = unsafe { mpc_export_poll(self.0, error.as_mut_ptr(), error.len()) };
        if value < 0 {
            Err(text(&error))
        } else {
            Ok(value)
        }
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        // Covers Cancel, Escape, title bar close and removal of the owner.
        unsafe { mpc_export_close(self.0) };
    }
}

pub(super) fn open(
    sheet: bool,
    store: Entity<Store>,
    player: &Window,
    cx: &mut App,
) -> anyhow::Result<()> {
    let owner = Store::dialog_owner(player).capture(cx);
    if let Some(handle) = cx.windows().iter().find_map(|w| w.downcast::<Export>()) {
        handle.update(cx, |_, w, cx| {
            owner.attach(w, cx);
            w.activate_window();
        })?;
        return Ok(());
    }
    let mut opts = Options::default();
    let mut output = vec![0; 32768];
    let ok = unsafe {
        mpc_export_defaults(
            i32::from(sheet),
            &mut opts,
            output.as_mut_ptr(),
            output.len(),
        )
    };
    anyhow::ensure!(ok != 0, "{}", text(&output));
    let path = PathBuf::from(text(&output));
    let min = size(px(426.), px(318.));
    let mut initial = size(px(530.), px(if sheet { 482. } else { 390. }));
    if let Some(display) = player.display(cx).or_else(|| cx.primary_display()) {
        let area = display.visible_bounds().size;
        initial.width = initial.width.min((area.width - px(32.)).max(min.width));
        initial.height = initial.height.min((area.height - px(32.)).max(min.height));
    }
    let title = if sheet {
        "Save thumbnails"
    } else {
        "Save image"
    };
    let options = WindowOptions {
        display_id: owner.display_id,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            owner.display_id,
            initial,
            cx,
        ))),
        window_min_size: Some(min),
        // Like the original save sheet, block transport input while DirectShow
        // uses the playback graph to seek and capture individual frames.
        kind: WindowKind::Dialog,
        titlebar: Some(TitlebarOptions {
            title: Some(title.into()),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    mpc_preferences::open_dialog(cx, options, move |w, cx| {
        owner.attach(w, cx);
        cx.new(|cx| Export::new(store, opts, path, title, w, cx))
    })
    .detach_and_log_err(cx);
    Ok(())
}

const FIELDS: [(&str, i32, i32); 5] = [
    ("Rows", 1, 20),
    ("Columns", 1, 10),
    ("Width (px)", 256, 5120),
    ("JPEG quality", 70, 100),
    ("PNG compression", 1, 9),
];
struct Export {
    store: Entity<Store>,
    focus: FocusHandle,
    title: &'static str,
    opts: Options,
    path: PathBuf,
    fields: Vec<Entity<Input>>,
    choosing: bool,
    confirm: Option<PathBuf>,
    job: Option<Job>,
    progress: i32,
    message: String,
}
impl Export {
    fn new(
        store: Entity<Store>,
        opts: Options,
        path: PathBuf,
        title: &'static str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        let theme = store.read(cx).theme().clone();
        let mut fields = vec![];
        for value in [
            opts.rows,
            opts.columns,
            opts.width,
            opts.quality,
            opts.compression,
        ] {
            let input = cx.new(Input::new);
            input.update(cx, |i, cx| {
                i.set_theme(&theme, cx);
                i.reset(value.to_string(), cx);
            });
            let mut previous = value.to_string();
            cx.observe(&input, move |this, input, cx| {
                let text = &input.read(cx).content;
                if *text != previous {
                    previous.clone_from(text);
                    this.message.clear();
                    cx.notify();
                }
            })
            .detach();
            fields.push(input);
        }
        cx.observe(&store, |this, s, cx| {
            let theme = s.read(cx).theme().clone();
            for input in &this.fields {
                input.update(cx, |i, cx| i.set_theme(&theme, cx));
            }
            cx.notify();
        })
        .detach();
        Self {
            store,
            focus,
            title,
            opts,
            path,
            fields,
            choosing: false,
            confirm: None,
            job: None,
            progress: 0,
            message: String::new(),
        }
    }
    fn parse(&self, cx: &App) -> Result<Options, String> {
        let mut opts = self.opts;
        for (i, target) in [
            &mut opts.rows,
            &mut opts.columns,
            &mut opts.width,
            &mut opts.quality,
            &mut opts.compression,
        ]
        .into_iter()
        .enumerate()
        {
            if (i < 3 && opts.sheet == 0)
                || (i == 3 && opts.format != 1)
                || (i == 4 && opts.format != 2)
            {
                continue;
            }
            let (label, min, max) = FIELDS[i];
            *target = self.fields[i]
                .read(cx)
                .content
                .trim()
                .parse::<i32>()
                .ok()
                .filter(|n| (min..=max).contains(n))
                .ok_or_else(|| format!("{label} must be a whole number from {min} to {max}."))?;
        }
        Ok(opts)
    }
    fn pick(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.choosing || self.job.is_some() || self.confirm.is_some() {
            return;
        }
        self.opts = match self.parse(cx) {
            Ok(opts) => opts,
            Err(msg) => {
                self.message = msg;
                cx.notify();
                return;
            }
        };
        self.message.clear();
        self.choosing = true;
        let path = self
            .path
            .with_extension(EXTENSIONS[self.opts.format as usize]);
        let parent = path.parent().unwrap_or_else(|| Path::new(""));
        let picker = cx.prompt_for_new_path(parent, path.file_name().and_then(|s| s.to_str()));
        cx.notify();
        cx.spawn_in(w, async move |weak, cx| {
            let selection = picker.await;
            let _ = cx.update(|w, cx| {
                weak.update(cx, |this, cx| {
                    this.choosing = false;
                    match selection {
                        Ok(Ok(Some(path))) => {
                            let ext = EXTENSIONS[this.opts.format as usize];
                            let target = path.with_extension(ext);
                            let exists = target.exists();
                            // The OS confirmed the typed path only. If MPC-BE's
                            // selected format changes it, ask about the actual file.
                            if exists && target != path {
                                this.confirm = Some(target);
                            } else {
                                this.start(target, exists, w, cx);
                            }
                        }
                        Ok(Ok(None)) => (),
                        Ok(Err(err)) => this.message = err.to_string(),
                        Err(_) => this.message = "Could not open the save dialog.".into(),
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }
    fn start(&mut self, path: PathBuf, replace: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.path = path;
        self.progress = 0;
        self.message.clear();
        w.focus(&self.focus, cx);
        self.job = match Job::begin(&self.opts, &self.path, replace) {
            Ok(job) => Some(job),
            Err(msg) => {
                self.message = msg;
                cx.notify();
                return;
            }
        };
        cx.notify();
        cx.spawn_in(w, async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(24))
                    .await;
                if !matches!(
                    cx.update(|w, cx| weak.update(cx, |this, cx| this.tick(w, cx))),
                    Ok(Ok(true))
                ) {
                    break;
                }
            }
        })
        .detach();
    }
    fn tick(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(job) = &self.job else {
            return false;
        };
        match job.poll() {
            Ok(COMPLETE) => {
                self.job = None;
                w.remove_window();
                false
            }
            Ok(n) => {
                if self.progress != n {
                    self.progress = n;
                    cx.notify();
                }
                true
            }
            Err(msg) => {
                self.job = None;
                self.message = msg;
                cx.notify();
                false
            }
        }
    }
    fn cancel(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.confirm.take().is_some() {
            cx.notify();
            return;
        }
        self.job = None;
        w.remove_window();
    }
    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => self.cancel(w, cx),
            "tab" if event.keystroke.modifiers.shift => w.focus_prev(cx),
            "tab" => w.focus_next(cx),
            "enter"
                if !event.is_held && self.fields.iter().any(|i| i.read(cx).focus.is_focused(w)) =>
            {
                self.pick(w, cx)
            }
            "s" if event.keystroke.modifiers.control && !event.is_held => self.pick(w, cx),
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }
}

fn row() -> Div {
    div().flex().items_center().gap(px(10.))
}
fn column() -> Div {
    div().flex().flex_col().min_w_0()
}
fn help(text: impl Into<SharedString>, t: &Theme) -> Div {
    div()
        .typeset(Type::Help)
        .text_color(rgb(t.muted))
        .child(text.into())
}
fn button(id: &'static str, label: &'static str, t: &Theme) -> Stateful<Div> {
    row()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .tab_index(0)
        .rounded(px(8.))
        .h(px(36.))
        .px(px(13.))
        .justify_center()
        .typeset(Type::Button)
        .cursor_pointer()
        .border_2()
        .border_color(transparent_black())
        .focus_visible(|s| s.border_color(rgb(t.accent)))
        .bg(rgb(t.raised))
        .hover(|s| s.bg(rgb(t.text).opacity(0.10)))
}
impl Export {
    fn input(&self, i: usize, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        let (label, min, max) = FIELDS[i];
        let input = &self.fields[i];
        let focused = input.read(cx).focus.is_focused(w);
        column()
            .flex_1()
            .gap(px(5.))
            .child(div().typeset(Type::Button).child(label))
            .child(
                row()
                    .px(px(10.))
                    .h(px(36.))
                    .rounded(px(8.))
                    .bg(rgb(t.raised))
                    .border_1()
                    .border_color(rgb(if focused { t.accent } else { t.edge }))
                    .child(div().h(px(20.)).flex_1().min_w_0().child(input.clone())),
            )
            .child(help(format!("{min} – {max}"), t))
    }
    fn form(&self, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        let options = self.opts;
        let formats = row()
            .gap(px(6.))
            .children(FORMATS.iter().copied().enumerate().map(|(i, label)| {
                let selected = options.format == i as i32;
                button(label, label, t)
                    .flex_1()
                    .aria_selected(selected)
                    .when(selected, |s| {
                        s.bg(rgb(t.accent).opacity(0.15)).text_color(rgb(t.accent))
                    })
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.opts.format = i as i32;
                        this.message.clear();
                        cx.notify();
                    }))
            }));
        let mut body = column().gap(px(14.)).child(
            column()
                .gap(px(7.))
                .child(div().typeset(Type::Button).child("Image format"))
                .child(formats),
        );
        if options.sheet != 0 {
            body = body.child(row().children((0..3).map(|i| self.input(i, t, w, cx))));
        }
        body = match options.format {
            1 | 2 => {
                let (idx, desc) = if options.format == 1 {
                    (
                        3,
                        "Higher quality preserves more detail and makes larger files.",
                    )
                } else {
                    (
                        4,
                        "Higher compression takes longer and keeps the same image quality.",
                    )
                };
                body.child(
                    row()
                        .child(self.input(idx, t, w, cx))
                        .child(help(desc, t).flex_1().min_w_0()),
                )
            }
            _ => body.child(help("BMP stores the image without compression.", t)),
        };
        if options.can_draw != 0 {
            let reduce = self.store.read(cx).appearance().reduce_motion;
            body = body.child(
                switch_row(
                    "export-subtitles",
                    "Include subtitles".into(),
                    div().child("Include subtitles"),
                    options.subtitles != 0,
                    false,
                    reduce,
                    t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.opts.subtitles = i32::from(this.opts.subtitles == 0);
                    cx.notify();
                })),
            );
        }
        body
    }
    fn progress_view(&self, t: &Theme) -> Div {
        let count = self.opts.rows * self.opts.columns;
        let percent = if self.opts.sheet != 0 {
            self.progress as f32 / (count + 2) as f32
        } else {
            0.5
        };
        let status = if self.opts.sheet == 0 {
            "Saving image…".into()
        } else if self.progress == 0 {
            "Preparing the thumbnail sheet…".into()
        } else if self.progress > count {
            "Encoding the image…".into()
        } else {
            format!("Capturing frame {} of {count}", self.progress)
        };
        column()
            .gap(px(13.))
            .child(div().typeset(Type::GroupHeading).child(status))
            .child(
                div()
                    .relative()
                    .h(px(6.))
                    .rounded_full()
                    .bg(rgb(t.raised))
                    .child(
                        div()
                            .rounded_full()
                            .h_full()
                            .w(relative(percent.clamp(0., 1.)))
                            .bg(rgb(t.accent)),
                    ),
            )
            .child(
                help(self.path.to_string_lossy().into_owned(), t)
                    .truncate()
                    .text_ellipsis_middle(),
            )
            .when(self.opts.sheet != 0, |s| {
                s.child(help(
                    "Playback will return to its original position when the export ends.",
                    t,
                ))
            })
    }
    fn footer(&self, t: &Theme, cx: &Context<Self>) -> Div {
        let replacing = self.confirm.is_some();
        let save = if replacing { "Replace" } else { "Save as…" };
        let cancel = if replacing { "Back" } else { "Cancel" };
        let summary = if self.job.is_some() {
            "".into()
        } else if self.choosing {
            "Choosing a location…".into()
        } else if self.opts.sheet != 0 {
            self.parse(cx)
                .map(|s| format!("{} frames  ·  {} px wide", s.columns * s.rows, s.width))
                .unwrap_or_default()
        } else {
            "Current video frame".into()
        };
        row()
            .flex_none()
            .border_t_1()
            .border_color(rgb(t.edge))
            .p(px(14.))
            .child(help(summary, t).min_w_0().flex_1().truncate())
            .child(
                button("cancel", cancel, t)
                    .child(cancel)
                    .on_click(cx.listener(|this, _, w, cx| this.cancel(w, cx))),
            )
            .when(self.job.is_none() && !self.choosing, |s| {
                s.child(
                    button("save", save, t)
                        .child(save)
                        .bg(rgb(t.accent))
                        .text_color(rgb(t.on_accent))
                        .hover(|s| s.bg(rgb(t.accent).opacity(0.85)))
                        .on_click(cx.listener(|this, _, w, cx| {
                            if let Some(path) = this.confirm.take() {
                                this.start(path, true, w, cx);
                            } else {
                                this.pick(w, cx);
                            }
                        })),
                )
            })
    }
}
impl Render for Export {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.store.read(cx).theme();
        let header = row()
            .flex_none()
            .h(px(52.))
            .pl(px(18.))
            .pr(px(8.))
            .border_b_1()
            .border_color(rgb(t.edge))
            .child(icon(
                if self.opts.sheet != 0 {
                    "layers"
                } else {
                    "camera"
                },
                t.accent,
                20.,
            ))
            .child(div().typeset(Type::WindowTitle).child(self.title))
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(
                button("close", "Close", t)
                    .w(px(42.))
                    .px(px(0.))
                    .hover(|s| s.bg(rgb(0xb42336)))
                    .child(icon("close", t.text, 17.))
                    .on_click(cx.listener(|this, _, w, _| {
                        this.job = None;
                        w.remove_window()
                    })),
            );
        let body = if self.job.is_some() {
            self.progress_view(t)
        } else if let Some(path) = &self.confirm {
            column()
                .gap(px(12.))
                .child(
                    div()
                        .typeset(Type::GroupHeading)
                        .child("Replace the existing image?"),
                )
                .child(help(
                    format!(
                        "The selected format changes the destination to {}.",
                        path.display()
                    ),
                    t,
                ))
        } else {
            self.form(t, w, cx)
        };
        column()
            .id("image-export")
            .on_mouse_up(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, w, cx| {
                    if this.confirm.is_some() {
                        cx.stop_propagation();
                        this.cancel(w, cx);
                    }
                }),
            )
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .size_full()
            .overflow_hidden()
            .bg(rgb(t.panel))
            .text_color(rgb(t.text))
            .typeset(Type::Label)
            .child(header)
            .child(
                div()
                    .id("export-options")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(18.))
                    .child(body),
            )
            .when(!self.message.is_empty(), |s| {
                s.child(
                    row()
                        .flex_none()
                        .px(px(16.))
                        .pb(px(10.))
                        .child(icon("warning", t.accent, 17.))
                        .child(
                            div()
                                .typeset(Type::Help)
                                .flex_1()
                                .min_w_0()
                                .child(self.message.clone()),
                        ),
                )
            })
            .child(self.footer(t, cx))
    }
}
