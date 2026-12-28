//! Export the active playlist with the native format writers. Only the
//! destination picker runs outside the modeless GPUI window.
use super::{Store, Theme, panels::icon};
use gpui::{prelude::*, *};
use mpc_typography::{Type, Typeset};
use std::{ffi::c_void, os::windows::ffi::OsStrExt, path::PathBuf, ptr::NonNull};

const TITLE: &str = "Save playlist";
// Order matches the one-based M_SAVEAS filter indexes.
const FORMATS: [(&str, &str); 4] = [
    ("MPC playlist", "mpcpl"),
    ("PLS playlist", "pls"),
    ("Winamp playlist", "m3u"),
    ("Windows Media", "asx"),
];
const ENCODINGS: [(&str, u32); 4] = [
    ("UTF-8", 65001),
    ("UTF-16 LE", 1200),
    ("UTF-16 BE", 1201),
    ("ANSI", 20127),
];

unsafe extern "C" {
    fn mpc_playlist_export_open(count: *mut usize, directory: *mut *const u16) -> *mut c_void;
    fn mpc_playlist_export_close(source: *mut c_void);
    fn mpc_playlist_export_save(
        source: *mut c_void,
        filename: *const u16,
        format: i32,
        encoding: u32,
        replace: i32,
    ) -> i32;
}

struct Source {
    handle: NonNull<c_void>,
    count: usize,
    directory: PathBuf,
}

impl Source {
    fn current() -> Option<Self> {
        let mut count = 0;
        let mut directory = std::ptr::null();
        let handle = NonNull::new(unsafe { mpc_playlist_export_open(&mut count, &mut directory) })?;
        // The source owns the directory string until export_close.
        let directory = PathBuf::from(unsafe { crate::backend::label(directory) });
        Some(Self {
            handle,
            count,
            directory,
        })
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        unsafe { mpc_playlist_export_close(self.handle.as_ptr()) }
    }
}

pub(super) fn open(store: Entity<Store>, player: &Window, cx: &mut App) {
    let owner = Store::dialog_owner(player).capture(cx);
    if let Some(handle) = cx.windows().iter().find_map(|w| w.downcast::<Export>())
        && handle
            .update(cx, |this, w, cx| {
                if !this.choosing {
                    owner.attach(w, cx);
                    this.reload(cx);
                    w.activate_window();
                }
            })
            .is_ok()
    {
        return;
    }
    let options = WindowOptions {
        display_id: owner.display_id,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            owner.display_id,
            size(px(610.), px(412.)),
            cx,
        ))),
        window_min_size: Some(size(px(500.), px(270.))),
        titlebar: Some(TitlebarOptions {
            title: Some(TITLE.into()),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    mpc_preferences::open_dialog(cx, options, move |w, cx| {
        owner.attach(w, cx);
        cx.new(|cx| {
            let focus = cx.focus_handle();
            w.focus(&focus, cx);
            cx.observe(&store, |_, _, cx| cx.notify()).detach();
            Export {
                store,
                focus,
                source: Source::current(),
                format: 0,
                encoding: 0,
                choosing: false,
                pending: None,
                error: None,
            }
        })
    })
    .detach_and_log_err(cx);
}

struct Export {
    store: Entity<Store>,
    focus: FocusHandle,
    source: Option<Source>,
    format: usize,
    encoding: usize,
    choosing: bool,
    pending: Option<PathBuf>,
    error: Option<String>,
}

impl Export {
    fn reload(&mut self, cx: &mut Context<Self>) {
        self.source = Source::current();
        self.pending = None;
        self.error = None;
        cx.notify();
    }

    fn choose(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.choosing {
            return;
        }
        if let Some(path) = self.pending.take() {
            self.save(path, true, w, cx);
            return;
        }
        let Some(source) = self.source.as_ref() else {
            self.reload(cx);
            return;
        };
        self.error = None;
        self.choosing = true;
        let name = format!("playlist.{}", FORMATS[self.format].1);
        let picker = cx.prompt_for_new_path(&source.directory, Some(&name));
        cx.notify();
        cx.spawn_in(w, async move |weak, cx| {
            let result = picker.await;
            let _ = cx.update(|w, cx| {
                weak.update(cx, |this, cx| {
                    this.choosing = false;
                    match result {
                        Ok(Ok(Some(path))) => this.save(path, false, w, cx),
                        Ok(Ok(None)) => (),
                        Ok(Err(err)) => this.error = Some(err.to_string()),
                        Err(_) => this.error = Some("Could not open the save dialog.".into()),
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }

    fn save(&mut self, mut path: PathBuf, replace: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(source) = self.source.as_ref() else {
            return;
        };
        let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        match unsafe {
            mpc_playlist_export_save(
                source.handle.as_ptr(),
                name.as_ptr(),
                self.format as i32 + 1,
                ENCODINGS[self.encoding].1,
                replace.into(),
            )
        } {
            1 => w.remove_window(),
            2 => {
                // The native writer added a missing extension. The system
                // picker only confirmed the path without it.
                path.as_mut_os_string()
                    .push(format!(".{}", FORMATS[self.format].1));
                self.pending = Some(path);
            }
            -1 => {
                self.source = None;
                self.error = Some("The playlist changed. Reload it before exporting.".into());
            }
            _ => {
                self.error = Some(
                    "Could not write the playlist. Check the destination and available space."
                        .into(),
                )
            }
        }
        cx.notify();
    }

    fn cancel(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending.take().is_some() {
            cx.notify();
        } else if !self.choosing {
            w.remove_window();
        }
    }

    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        match e.keystroke.key.as_str() {
            "escape" => self.cancel(w, cx),
            "tab" if e.keystroke.modifiers.shift => w.focus_prev(cx),
            "tab" => w.focus_next(cx),
            "enter" if self.focus.is_focused(w) && self.pending.is_none() && !e.is_held => {
                self.choose(w, cx)
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }
}

fn row() -> Div {
    div().flex().items_center()
}
fn column() -> Div {
    div().flex().flex_col()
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
        .tab_index(0)
        .typeset(Type::Button)
        .cursor_pointer()
        .gap(px(6.))
        .h(px(36.))
        .px(px(9.))
        .rounded(px(8.))
        .border_2()
        .border_color(transparent_black())
        .bg(rgb(t.raised))
        .when(selected, |d| {
            d.aria_selected(true)
                .bg(rgb(t.accent).opacity(0.16))
                .text_color(rgb(t.accent))
                .child(icon("check", t.accent, 15.))
        })
        .focus_visible(|s| s.border_color(rgb(t.accent)))
        .hover(|s| s.bg(rgb(t.text).opacity(0.09)))
        .active(|s| s.bg(rgb(t.text).opacity(0.15)))
}

impl Export {
    fn options(&self, t: &Theme, cx: &Context<Self>) -> Div {
        let mut body = column().flex_none().gap(px(10.));
        let heading = |text: &'static str| div().typeset(Type::GroupHeading).child(text);
        if let Some(path) = self.pending.as_ref() {
            return body
                .child(heading("Replace the existing playlist?"))
                .child(help(
                    "The file with the selected extension already exists.",
                    t,
                ))
                .child(
                    div()
                        .p(px(12.))
                        .bg(rgb(t.base))
                        .rounded(px(8.))
                        .whitespace_normal()
                        .child(path.display().to_string()),
                );
        }
        let Some(source) = self.source.as_ref() else {
            return body.child(heading("No playlist available")).child(help(
                "Open a playlist with at least one item and choose Reload.",
                t,
            ));
        };
        body = body.child(
            row()
                .justify_between()
                .child(heading("File format"))
                .child(help(
                    format!(
                        "{} {}",
                        source.count,
                        if source.count == 1 { "item" } else { "items" }
                    ),
                    t,
                )),
        );
        for start in [0, 2] {
            let mut pair = row().gap(px(8.));
            for (i, &(label, ext)) in FORMATS.iter().enumerate().skip(start).take(2) {
                pair = pair.child(
                    button(label, self.format == i, t)
                        .flex_1()
                        .min_w_0()
                        .h(px(44.))
                        .child(div().flex_1().min_w_0().child(label))
                        .child(help(format!(".{ext}"), t))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.choosing {
                                this.format = i;
                                this.error = None;
                                cx.notify();
                            }
                        })),
                );
            }
            body = body.child(pair);
        }
        let encodings =
            row()
                .gap(px(6.))
                .children(ENCODINGS.iter().enumerate().map(|(i, &(label, _))| {
                    button(label, i == self.encoding, t)
                        .flex_1()
                        .justify_center()
                        .child(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.choosing {
                                this.encoding = i;
                                cx.notify();
                            }
                        }))
                }));
        body.child(heading("Text encoding").mt(px(6.)))
            .child(encodings)
            .child(help(
                if self.encoding == 3 {
                    "ANSI uses the system code page. Some characters may be lost."
                } else if self.format == 0 {
                    "MPCPL keeps track selections, additional audio files and subtitles."
                } else {
                    "This format saves file entries with their full paths."
                },
                t,
            ))
    }
}

impl Render for Export {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.store.read(cx).theme();
        let action = if self.pending.is_some() {
            "Replace"
        } else if self.source.is_some() {
            "Save as…"
        } else {
            "Reload"
        };
        let back = if self.pending.is_some() {
            "Back"
        } else {
            "Cancel"
        };
        let header = row()
            .h(px(50.))
            .flex_none()
            .px(px(14.))
            .gap(px(10.))
            .border_b_1()
            .border_color(rgb(t.edge))
            .child(icon("playlist", t.accent, 20.))
            .child(
                row()
                    .flex_1()
                    .h_full()
                    .typeset(Type::WindowTitle)
                    .window_control_area(WindowControlArea::Drag)
                    .child(TITLE),
            )
            .child(
                button("Close", false, t)
                    .child(icon("close", t.text, 16.))
                    .on_click(|_, w, _| w.remove_window()),
            );
        let footer = row()
            .min_h(px(60.))
            .flex_none()
            .px(px(16.))
            .py(px(8.))
            .gap(px(8.))
            .border_t_1()
            .border_color(rgb(t.edge))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when_some(self.error.clone(), |d, message| d.child(help(message, t))),
            )
            .child(
                button(back, false, t)
                    .child(back)
                    .on_click(cx.listener(|this, _, w, cx| this.cancel(w, cx))),
            )
            .child(
                button(action, false, t)
                    .child(action)
                    .px(px(16.))
                    .bg(rgb(t.accent))
                    .text_color(rgb(t.on_accent))
                    .focus_visible(|s| s.border_color(rgb(t.on_accent)))
                    .hover(|s| s.bg(rgb(t.accent).opacity(0.9)))
                    .on_click(cx.listener(|this, _, w, cx| this.choose(w, cx))),
            );
        column()
            .id("save-playlist")
            .on_mouse_up(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, w, cx| {
                    if this.pending.is_some() {
                        cx.stop_propagation();
                        this.cancel(w, cx);
                    }
                }),
            )
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .size_full()
            .overflow_hidden()
            .typeset(Type::Label)
            .text_color(rgb(t.text))
            .bg(rgb(t.panel))
            .child(header)
            .child(
                column()
                    .id("playlist-options")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(20.))
                    .py(px(16.))
                    .child(self.options(t, cx)),
            )
            .child(footer)
    }
}
