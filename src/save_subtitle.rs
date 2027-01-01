//! Choose the export settings in GPUI. Only the destination picker belongs to
//! Windows. The native writer validates the selected stream again after it closes.
use super::{Store, Theme, panels::icon};
#[path = "subtitle_files.rs"]
mod files;
use gpui::{prelude::*, *};
use mpc_preferences::switch_row;
use mpc_typography::{Type, Typeset};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    ffi::{OsStr, OsString, c_void},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr::NonNull,
    time::Duration,
};
use windows_sys::Win32::UI::Controls::Dialogs::{
    CommDlgExtendedError, GetSaveFileNameW, OFN_ENABLESIZING, OFN_EXPLORER, OFN_HIDEREADONLY,
    OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};

// Keep in sync with CanopySaveSubtitle::save, including SSA before ASS.
const FORMATS: [(&str, &str); 6] = [
    ("SubRip", "srt"),
    ("SubStation Alpha", "ssa"),
    ("Advanced SubStation Alpha", "ass"),
    ("MicroDVD", "sub"),
    ("SAMI", "smi"),
    ("PowerDivX", "psb"),
];
const ENCODINGS: [(&str, u32); 4] = [
    ("UTF-8", 65001),
    ("UTF-16 LE", 1200),
    ("UTF-16 BE", 1201),
    ("ANSI", 20127),
];

unsafe extern "C" {
    fn mpc_subtitle_export_open(
        bitmap: *mut i32,
        encoding: *mut u32,
        style: *mut i32,
        name: *mut *const u16,
    ) -> *mut c_void;
    fn mpc_subtitle_export_close(source: *mut c_void);
    fn mpc_subtitle_export_save(
        source: *mut c_void,
        path: *const u16,
        format: i32,
        encoding: u32,
        style: i32,
    ) -> i32;
    fn mpc_subtitle_export_saved(style: i32);
}

struct Source {
    handle: NonNull<c_void>,
    media: PathBuf,
    bitmap: bool,
    format: usize,
    encoding: usize,
    #[cfg(feature = "blood-backend")]
    source_encoding: Option<u32>,
    style: bool,
}

impl Drop for Source {
    fn drop(&mut self) {
        unsafe { mpc_subtitle_export_close(self.handle.as_ptr()) }
    }
}

impl Source {
    fn current(stream_name: Option<&str>) -> Option<Self> {
        let (mut bitmap, mut code, mut style, mut name) = (0, 0, 0, std::ptr::null());
        let handle = NonNull::new(unsafe {
            mpc_subtitle_export_open(&mut bitmap, &mut code, &mut style, &mut name)
        })?;
        Some(Self {
            handle,
            media: match stream_name {
                Some(s) => super::properties::suggested_name(s, "subtitle").into(),
                None => PathBuf::from(unsafe { crate::backend::label(name) }),
            },
            bitmap: bitmap != 0,
            format: 0,
            encoding: ENCODINGS
                .iter()
                .position(|item| item.1 == code)
                .unwrap_or_else(|| {
                    #[cfg(feature = "blood-backend")]
                    if code != 12000 && code != 12001 { return ENCODINGS.len(); }
                    0
                }),
            #[cfg(feature = "blood-backend")]
            source_encoding: (!ENCODINGS.iter().any(|item| item.1 == code) && code != 12000 && code != 12001).then_some(code),
            style: style != 0,
        })
    }

    fn output(&self) -> (&'static str, &'static str) {
        if self.bitmap {
            ("VobSub", "idx")
        } else {
            FORMATS[self.format]
        }
    }

    fn encoding_code(&self) -> u32 {
        #[cfg(feature = "blood-backend")]
        if self.encoding == ENCODINGS.len() { return self.source_encoding.unwrap_or(65001); }
        ENCODINGS[self.encoding].1
    }
}

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain([0]).collect()
}

// Use an owned picker so its modality and z-order follow the export window
// even if playback is pinned. The active format determines the default suffix.
fn pick(owner: isize, media: &Path, (label, ext): (&str, &str)) -> Result<Option<PathBuf>, String> {
    let mut buffer = vec![0u16; 32768];
    let name = media.with_extension(ext);
    let suggested = wide(name.file_name().unwrap_or_else(|| OsStr::new("subtitle")));
    if suggested.len() > buffer.len() {
        return Err("The suggested file name is too long.".into());
    }
    buffer[..suggested.len()].copy_from_slice(&suggested);
    let directory = wide(media.parent().unwrap_or(Path::new("")).as_os_str());
    let filter = if ext == "idx" {
        "VobSub (*.idx, *.sub)\0*.idx;*.sub\0\0".to_owned()
    } else {
        format!("{label} (*.{ext})\0*.{ext}\0\0")
    }
    .encode_utf16()
    .collect::<Vec<_>>();
    let extension = wide(OsStr::new(ext));
    let mut picker = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner as _,
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrDefExt: extension.as_ptr(),
        lpstrInitialDir: directory.as_ptr(),
        lpstrFile: buffer.as_mut_ptr(),
        nMaxFile: buffer.len() as u32,
        Flags: OFN_EXPLORER
            | OFN_ENABLESIZING
            | OFN_HIDEREADONLY
            | OFN_OVERWRITEPROMPT
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if unsafe { GetSaveFileNameW(&mut picker) } == 0 {
        return match unsafe { CommDlgExtendedError() } {
            0 => Ok(None),
            code => Err(format!(
                "Could not open the save dialog (Windows error {code})."
            )),
        };
    }
    let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    let path = PathBuf::from(OsString::from_wide(&buffer[..end]));
    if !path.extension().is_some_and(|suffix| {
        suffix.eq_ignore_ascii_case(OsStr::new(ext))
            || ext == "idx" && suffix.eq_ignore_ascii_case(OsStr::new("sub"))
    }) {
        return Err(format!(
            "Choose a name ending in .{ext} to save as {label}."
        ));
    }
    Ok(Some(path))
}

#[derive(Default)]
struct Opening(bool);
impl Global for Opening {}

pub(super) fn open(
    store: Entity<Store>,
    stream_name: Option<&str>,
    player: &Window,
    cx: &mut App,
) -> anyhow::Result<()> {
    let owner = Store::dialog_owner(player).capture(cx);
    if let Some(handle) = cx.windows().iter().find_map(|w| w.downcast::<Export>())
        && handle
            .update(cx, |this, w, cx| {
                if !this.busy {
                    owner.attach(w, cx);
                    this.reload(stream_name, cx);
                    w.activate_window();
                }
            })
            .is_ok()
    {
        return Ok(());
    }
    if std::mem::replace(&mut cx.default_global::<Opening>().0, true) {
        return Ok(());
    }
    let source = Source::current(stream_name);
    let height = if source.as_ref().is_some_and(|s| !s.bitmap) {
        510.
    } else {
        260.
    };
    let options = WindowOptions {
        display_id: owner.display_id,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            owner.display_id,
            size(px(610.), px(height)),
            cx,
        ))),
        window_min_size: Some(size(px(490.), px(240.))),
        titlebar: Some(TitlebarOptions {
            title: Some("Save subtitles".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    let task = mpc_preferences::open_dialog(cx, options, move |w, cx| {
        owner.attach(w, cx);
        cx.new(|cx| {
            let focus = cx.focus_handle();
            w.focus(&focus, cx);
            cx.observe(&store, |_, _, cx| cx.notify()).detach();
            Export {
                store,
                focus,
                source,
                pending: None,
                busy: false,
                error: None,
            }
        })
    });
    cx.spawn(async move |cx| {
        let result = task.await;
        cx.update(|cx| cx.default_global::<Opening>().0 = false);
        result.map(|_| ())
    })
    .detach_and_log_err(cx);
    Ok(())
}

struct Export {
    store: Entity<Store>,
    focus: FocusHandle,
    source: Option<Source>,
    pending: Option<PathBuf>,
    busy: bool,
    error: Option<String>,
}

impl Export {
    fn reload(&mut self, stream_name: Option<&str>, cx: &mut Context<Self>) {
        self.source = Source::current(stream_name);
        self.pending = None;
        self.error = None;
        cx.notify();
    }

    fn choose(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if let Some(path) = self.pending.take() {
            self.save(path, true, w, cx);
            return;
        }
        let Some(source) = self.source.as_ref() else {
            self.reload(None, cx);
            return;
        };
        let Some(RawWindowHandle::Win32(owner)) =
            HasWindowHandle::window_handle(w).ok().map(|h| h.as_raw())
        else {
            self.error = Some("Could not open the save dialog.".into());
            cx.notify();
            return;
        };
        let (media, format) = (source.media.clone(), source.output());
        self.busy = true;
        self.error = None;
        cx.notify();
        // Only the native picker runs off-thread. Keep the stream and all
        // player calls on the GPUI thread while the picker pumps messages.
        let hwnd = owner.hwnd.get();
        let Ok(dialog) = std::thread::Builder::new().spawn(move || pick(hwnd, &media, format))
        else {
            self.busy = false;
            self.error = Some("Could not start the save dialog.".into());
            return;
        };
        cx.spawn_in(w, async move |weak, cx| {
            while !dialog.is_finished() {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            }
            let result = dialog
                .join()
                .unwrap_or_else(|_| Err("The save dialog closed unexpectedly.".into()));
            let Some(view) = weak.upgrade() else { return };
            let _ = cx.update(|w, cx| {
                view.update(cx, |this, cx| {
                    this.busy = false;
                    match result {
                        Ok(Some(path)) => this.save(path, false, w, cx),
                        Ok(None) => (),
                        Err(message) => this.error = Some(message),
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }

    fn save(&mut self, path: PathBuf, overwrite: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.source.as_ref() else {
            return;
        };
        self.error = None;
        let staging = match files::Staging::new(&path, s.bitmap) {
            Ok(staging) => staging,
            Err(e) => {
                self.error = Some(format!("Could not prepare the destination folder. {e}"));
                cx.notify();
                return;
            }
        };
        let name = wide(staging.file.as_os_str());
        let written = unsafe {
            mpc_subtitle_export_save(
                s.handle.as_ptr(),
                name.as_ptr(),
                s.format as i32,
                s.encoding_code(),
                s.style.into(),
            )
        };
        match written {
            1 | 2 => match staging.publish(written == 2, overwrite) {
                Ok(true) => {
                    if !s.bitmap {
                        unsafe { mpc_subtitle_export_saved(s.style.into()) };
                    }
                    w.remove_window();
                }
                Ok(false) => self.pending = Some(path),
                Err(e) => self.error = Some(format!("Could not save subtitles. {e}")),
            },
            -1 => {
                self.source = None;
                self.error = Some(
                    "The active track changed. Reload the current subtitles to continue.".into(),
                );
            }
            _ => self.error = Some(
                "Could not write all subtitle files. Check folder permissions and available space."
                    .into(),
            ),
        }
        cx.notify();
    }

    fn options(&self, source: &Source, t: &Theme, cx: &Context<Self>) -> Div {
        let mut body = column().gap(px(10.)).flex_none();
        if let Some(path) = &self.pending {
            let companion = files::companion(path, source.bitmap);
            return body.child(heading("Replace the companion file?"))
                .child(help("This file already exists. Replacing it will also save the selected subtitle file.", t))
                .child(div().p(px(12.)).rounded(px(8.)).bg(rgb(t.base)).child(companion.display().to_string()));
        }
        if source.bitmap {
            return body.child(heading("VobSub"))
                .child(help("Save the .idx index and .sub subtitle images together. Choose either file name to save the pair.", t));
        }
        body = body.child(heading("File format"));
        for start in [0, 2, 4] {
            let mut pair = row().gap(px(8.));
            for index in start..start + 2 {
                let (label, suffix) = FORMATS[index];
                let selected = index == source.format;
                pair = pair.child(
                    button(label, selected, t)
                        .flex_1()
                        .min_w_0()
                        .h(px(44.))
                        .child(div().flex_1().min_w_0().child(label))
                        .child(help(format!(".{suffix}"), t))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(s) = this.source.as_mut() {
                                s.format = index;
                            }
                            this.error = None;
                            cx.notify();
                        })),
                );
            }
            body = body.child(pair);
        }
        let mut codes = row().gap(px(6.));
        for (index, (label, _)) in ENCODINGS.iter().enumerate() {
            codes = codes.child(
                button(label, source.encoding == index, t)
                    .flex_1()
                    .justify_center()
                    .child(*label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(s) = this.source.as_mut() {
                            s.encoding = index;
                        }
                        cx.notify();
                    })),
            );
        }
        #[cfg(feature = "blood-backend")]
        if let Some(code) = source.source_encoding {
            codes = codes.child(
                button("source-encoding", source.encoding == ENCODINGS.len(), t)
                    .flex_1().justify_center().child(format!("CP {code}"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(s) = this.source.as_mut() { s.encoding = ENCODINGS.len(); }
                        cx.notify();
                    })),
            );
        }
        let caption = column().gap(px(2.)).child("Save external style file")
            .child(help(if matches!(source.format, 1 | 2) {
                "This format embeds styles. The switch applies to other formats."
            } else {
                "Write a .style file alongside the subtitles when a custom default style is available."
            }, t));
        let reduce = self.store.read(cx).appearance().reduce_motion || cx.reduce_motion();
        body.child(heading("Text encoding").mt(px(4.)))
            .child(codes)
            .child(
                switch_row(
                    "save-style",
                    "Save external style file".into(),
                    caption,
                    source.style,
                    false,
                    reduce,
                    t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(s) = this.source.as_mut() {
                        s.style = !s.style;
                    }
                    cx.notify();
                })),
            )
    }

    fn cancel(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending.take().is_some() {
            cx.notify();
        } else if !self.busy {
            w.remove_window();
        }
    }
}

fn row() -> Div {
    div().flex().items_center()
}
fn column() -> Div {
    div().flex().flex_col()
}
fn heading(text: &'static str) -> Div {
    div().typeset(Type::GroupHeading).child(text)
}
fn help(text: impl Into<SharedString>, t: &Theme) -> Div {
    div()
        .typeset(Type::Help)
        .text_color(rgb(t.muted))
        .child(text.into())
}

fn button(label: &'static str, selected: bool, t: &Theme) -> Stateful<Div> {
    row()
        .id(label)
        .role(Role::Button)
        .aria_label(label)
        .debug_selector(|| label.to_owned())
        .tab_index(0)
        .typeset(Type::Button)
        .cursor_pointer()
        .gap(px(6.))
        .h(px(36.))
        .px(px(10.))
        .rounded(px(8.))
        .border_2()
        .border_color(transparent_black())
        .bg(rgb(t.raised))
        .when(selected, |d| {
            d.aria_toggled(true.into())
                .bg(rgb(t.accent).opacity(0.16))
                .text_color(rgb(t.accent))
                .child(icon("check", t.accent, 15.))
        })
        .focus_visible(|s| s.border_color(rgb(t.accent)))
        .hover(|s| s.bg(rgb(t.text).opacity(0.09)))
        .active(|s| s.bg(rgb(t.text).opacity(0.15)))
}

impl Render for Export {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.store.read(cx).theme();
        let action = if self.pending.is_some() {
            "Replace"
        } else if self.source.is_none() {
            "Reload"
        } else {
            "Save as…"
        };
        let back = if self.pending.is_some() {
            "Back"
        } else {
            "Cancel"
        };
        use mpc_preferences::WindowBack as _;
        column()
            .id("save-subtitles")
            .on_window_back(
                cx.listener(|this, _, w, cx| {
                    if this.pending.is_some() {
                        cx.stop_propagation();
                        this.cancel(w, cx);
                    }
                }),
            )
            .size_full()
            .overflow_hidden()
            .bg(rgb(t.panel))
            .text_color(rgb(t.text))
            .typeset(Type::Label)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" {
                    this.cancel(w, cx);
                } else if e.keystroke.key == "enter"
                    && this.focus.is_focused(w)
                    && !e.is_held
                    && this.pending.is_none()
                {
                    this.choose(w, cx);
                } else {
                    return;
                }
                cx.stop_propagation();
            }))
            .child(
                row()
                    .flex_none()
                    .h(px(50.))
                    .px(px(14.))
                    .border_b_1()
                    .border_color(rgb(t.edge))
                    .child(
                        row()
                            .flex_1()
                            .h_full()
                            .gap(px(10.))
                            .window_control_area(WindowControlArea::Drag)
                            .child(icon("subtitles", t.accent, 20.))
                            .child(div().typeset(Type::WindowTitle).child("Save subtitles")),
                    )
                    .child(
                        button("Close", false, t)
                            .child(icon("close", t.text, 16.))
                            .on_click(|_, w, _| w.remove_window()),
                    ),
            )
            .child(
                column()
                    .id("export-options")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(20.))
                    .py(px(14.))
                    .when_some(self.source.as_ref(), |d, s| d.child(self.options(s, t, cx)))
                    .when(self.source.is_none() && self.error.is_none(), |d| {
                        d.child(help(
                            "Select a text or VobSub subtitle track in the player, then reload.",
                            t,
                        ))
                    }),
            )
            .when_some(self.error.as_ref(), |d, error| {
                d.child(help(error.clone(), t).px(px(20.)).pb(px(8.)))
            })
            .child(
                row()
                    .flex_none()
                    .h(px(62.))
                    .gap(px(8.))
                    .px(px(18.))
                    .border_t_1()
                    .border_color(rgb(t.edge))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .typeset(Type::Help)
                            .text_color(rgb(t.muted))
                            .when_some(self.source.as_ref(), |d, s| {
                                let name = self
                                    .pending
                                    .clone()
                                    .unwrap_or_else(|| s.media.with_extension(s.output().1));
                                d.child(
                                    name.file_name()
                                        .unwrap_or_default()
                                        .to_string_lossy()
                                        .into_owned(),
                                )
                            }),
                    )
                    .child(
                        button(back, false, t)
                            .child(back)
                            .on_click(cx.listener(|this, _, w, cx| this.cancel(w, cx))),
                    )
                    .child(
                        row()
                            .id(action)
                            .debug_selector(|| action.to_owned())
                            .role(Role::Button)
                            .aria_label(action)
                            .typeset(Type::Button)
                            .tab_index(0)
                            .cursor_pointer()
                            .gap(px(6.))
                            .h(px(36.))
                            .px(px(12.))
                            .rounded(px(8.))
                            .border_2()
                            .border_color(transparent_black())
                            .focus_visible(|s| s.border_color(rgb(t.text)))
                            .hover(|s| s.bg(rgb(t.accent).opacity(0.85)))
                            .active(|s| s.bg(rgb(t.accent).opacity(0.72)))
                            .bg(rgb(t.accent))
                            .text_color(rgb(t.on_accent))
                            .child(icon(
                                if self.source.is_none() {
                                    "replay"
                                } else {
                                    "download"
                                },
                                t.on_accent,
                                16.,
                            ))
                            .child(action)
                            .on_click(cx.listener(|this, _, w, cx| this.choose(w, cx))),
                    ),
            )
    }
}
