//! Save Copy owns one native transfer. The worker has no GPUI handles and
//! never calls the player's graph. The view polls and restores it on the STA.
use super::{Store, panels::icon, properties::button};
use crate::{backend::label, media::transfer_label};
use gpui::{prelude::*, *};
use mpc_typography::{Type, Typeset};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    ffi::c_void,
    path::Path,
    ptr::NonNull,
    time::{Duration, Instant},
};

#[repr(C)]
#[derive(Default)]
struct Status {
    name: *const u16,
    destination: *const u16,
    message: *const u16,
    written: u64,
    length: u64,
    phase: i32,
    index: i32,
    count: i32,
    flags: i32,
}

unsafe extern "C" {
    fn mpc_copy_create() -> *mut c_void;
    fn mpc_copy_free(job: *mut c_void);
    fn mpc_copy_start(job: *mut c_void, path: *const u16, merge: i32, overwrite: i32);
    fn mpc_copy_stop(job: *mut c_void, keep: i32);
    fn mpc_copy_status(job: *mut c_void, out: *mut Status);
    fn mpc_copy_pick(
        owner: isize,
        name: *const u16,
        tracks: i32,
        context: *mut c_void,
        visit: unsafe extern "C" fn(*mut c_void, *const u16),
    ) -> i32;
}

struct Job(NonNull<c_void>);

impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: this is the unique owner and native destruction cancels
        // and joins any remaining work before returning.
        unsafe { mpc_copy_free(self.0.as_ptr()) }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Ready,
    Copying,
    Merging,
    Saved,
    Failed,
    Cancelled,
    Confirm,
    Finishing,
}

impl Phase {
    fn active(self) -> bool {
        matches!(self, Self::Copying | Self::Merging | Self::Finishing)
    }
}

struct Snapshot {
    name: String,
    path: String,
    message: String,
    phase: Phase,
    index: i32,
    count: i32,
    written: u64,
    length: u64,
    merge: bool,
    ffmpeg: bool,
    udp: bool,
}

impl Job {
    fn status(&self) -> Snapshot {
        let mut s = Status::default();
        // SAFETY: the STA owns the job. Copy its strings before any mutation.
        unsafe {
            mpc_copy_status(self.0.as_ptr(), &mut s);
            Snapshot {
                name: label(s.name),
                path: label(s.destination),
                message: label(s.message),
                phase: match s.phase {
                    0 => Phase::Ready,
                    1 => Phase::Copying,
                    2 => Phase::Merging,
                    3 => Phase::Saved,
                    5 => Phase::Cancelled,
                    6 => Phase::Confirm,
                    7 => Phase::Finishing,
                    _ => Phase::Failed,
                },
                index: s.index,
                count: s.count,
                written: s.written,
                length: s.length,
                merge: s.flags & 1 != 0,
                ffmpeg: s.flags & 2 != 0,
                udp: s.flags & 4 != 0,
            }
        }
    }
}

fn pick(owner: isize, name: String, tracks: i32) -> Result<Option<Vec<u16>>, String> {
    // Preserve the selected Windows path losslessly, including unpaired UTF-16.
    unsafe extern "C" fn receive(ctx: *mut c_void, path: *const u16) {
        // SAFETY: this call lends a terminated shell path until the callback returns.
        unsafe {
            let mut n = 0;
            while *path.add(n) != 0 {
                n += 1;
            }
            *ctx.cast::<Vec<u16>>() = std::slice::from_raw_parts(path, n + 1).to_owned();
        }
    }
    let name: Vec<_> = name.encode_utf16().chain([0]).collect();
    let mut path = Vec::new();
    // SAFETY: both buffers live for the entire synchronous picker invocation.
    match unsafe {
        mpc_copy_pick(
            owner,
            name.as_ptr(),
            tracks,
            (&raw mut path).cast(),
            receive,
        )
    } {
        0 => Ok(None),
        1 if !path.is_empty() => Ok(Some(path)),
        _ => Err("The file picker could not open.".into()),
    }
}

pub(super) fn open(store: Entity<Store>, player: &Window, cx: &mut App) -> anyhow::Result<()> {
    let owner = Store::dialog_owner(player).capture(cx);
    if let Some(handle) = cx.windows().iter().find_map(|w| w.downcast::<SaveCopy>()) {
        handle.update(cx, |this, w, cx| {
            owner.attach(w, cx);
            if !this.state.phase.active() && !this.picking {
                if let Some(job) = NonNull::new(unsafe { mpc_copy_create() }).map(Job) {
                    this.state = job.status();
                    this.merge = this.state.merge;
                    this.job = Some(job);
                    this.error.clear();
                    cx.notify();
                }
            }
            w.activate_window();
        })?;
        return Ok(());
    }
    // SAFETY: this is the player thread and we own the returned transfer.
    let job = NonNull::new(unsafe { mpc_copy_create() })
        .map(Job)
        .ok_or_else(|| anyhow::anyhow!("Open a file or stream to save a copy."))?;
    let options = WindowOptions {
        display_id: owner.display_id,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            owner.display_id,
            size(px(550.), px(304.)),
            cx,
        ))),
        window_min_size: Some(size(px(428.), px(260.))),
        titlebar: Some(TitlebarOptions {
            title: Some("Save a copy".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    mpc_preferences::open_dialog(cx, options, move |w, cx| {
        owner.attach(w, cx);
        cx.new(|cx| SaveCopy::new(store, job, w, cx))
    })
    .detach_and_log_err(cx);
    Ok(())
}

struct SaveCopy {
    store: Entity<Store>,
    focus: FocusHandle,
    job: Option<Job>,
    state: Snapshot,
    merge: bool,
    picking: bool,
    stopping: bool,
    error: String,
    destination: Vec<u16>,
    started: Instant,
}

impl SaveCopy {
    fn new(store: Entity<Store>, job: Job, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        cx.on_app_quit(|this, _| {
            this.job.take();
            async {}
        })
        .detach();
        let weak = cx.weak_entity();
        w.on_window_should_close(cx, move |_, cx| {
            weak.update(cx, |this, cx| this.can_close(cx))
                .unwrap_or(true)
        });
        let state = job.status();
        Self {
            job: Some(job),
            store,
            focus,
            merge: state.merge,
            state,
            picking: false,
            stopping: false,
            error: String::new(),
            destination: Vec::new(),
            started: Instant::now(),
        }
    }

    fn can_close(&mut self, cx: &mut Context<Self>) -> bool {
        if self.state.phase.active() {
            self.stop(false, cx);
            false
        } else {
            !self.picking
        }
    }

    fn close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.can_close(cx) {
            w.remove_window();
        }
    }

    fn stop(&mut self, keep: bool, cx: &mut Context<Self>) {
        if self.stopping || self.state.phase == Phase::Finishing {
            return;
        }
        if let Some(job) = &self.job {
            unsafe { mpc_copy_stop(job.0.as_ptr(), keep.into()) };
            self.stopping = true;
            cx.notify();
        }
    }

    fn choose(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.picking || self.state.phase.active() {
            return;
        }
        let Ok(RawWindowHandle::Win32(hwnd)) =
            HasWindowHandle::window_handle(w).map(|h| h.as_raw())
        else {
            self.error = "The player window is unavailable.".into();
            cx.notify();
            return;
        };
        let owner = hwnd.hwnd.get();
        let name = self.state.name.clone();
        let tracks = self.state.count;
        self.error.clear();
        // A system picker needs a fresh STA. A thread from the shared executor
        // may already belong to a different COM apartment.
        let Ok(dialog) = std::thread::Builder::new().spawn(move || pick(owner, name, tracks))
        else {
            self.error = "Could not start the file picker.".into();
            cx.notify();
            return;
        };
        self.picking = true;
        cx.notify();
        cx.spawn(async move |weak, cx| {
            while !dialog.is_finished() {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            }
            let result = dialog
                .join()
                .unwrap_or_else(|_| Err("The file picker closed unexpectedly.".into()));
            let _ = weak.update(cx, |this, cx| {
                this.picking = false;
                match result {
                    Ok(Some(path)) => {
                        this.destination = path;
                        this.start(false, cx);
                    }
                    Ok(None) => {}
                    Err(error) => this.error = error,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start(&mut self, overwrite: bool, cx: &mut Context<Self>) {
        let Some(job) = &self.job else { return };
        if self.destination.is_empty() || self.state.phase.active() {
            return;
        }
        // SAFETY: the picker supplied a terminated path and the adapter copies it.
        unsafe {
            mpc_copy_start(
                job.0.as_ptr(),
                self.destination.as_ptr(),
                self.merge.into(),
                overwrite.into(),
            )
        };
        self.started = Instant::now();
        self.stopping = false;
        self.error.clear();
        self.state = job.status();
        cx.notify();
        if !self.state.phase.active() {
            return;
        }
        cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                if !weak
                    .update(cx, |this, cx| {
                        let Some(job) = &this.job else { return false };
                        let state = job.status();
                        if state.index != this.state.index || state.written < this.state.written {
                            this.started = Instant::now();
                        }
                        this.state = state;
                        if !this.state.phase.active() {
                            this.stopping = false;
                        }
                        cx.notify();
                        this.state.phase.active()
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        match e.keystroke.key.as_str() {
            "escape" => self.close(w, cx),
            "tab" if e.keystroke.modifiers.shift => w.focus_prev(cx),
            "tab" => w.focus_next(cx),
            "enter" if self.focus.is_focused(w) && !e.is_held => match self.state.phase {
                Phase::Ready | Phase::Failed | Phase::Cancelled => self.choose(w, cx),
                Phase::Saved => self.close(w, cx),
                _ => return,
            },
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }

    fn progress(&self) -> String {
        let s = &self.state;
        let speed = (s.written as f64 / self.started.elapsed().as_secs_f64().max(0.1)) as u64;
        let mut stats = transfer_label(s.written, (s.length > 0).then_some(s.length), speed);
        if speed > 0 && s.length > s.written {
            let secs = (s.length - s.written).div_ceil(speed);
            stats.push_str(&format!("   {}:{:02} left", secs / 60, secs % 60));
        }
        stats
    }
}

impl Render for SaveCopy {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.store.read(cx).theme();
        let s = &self.state;
        let active = s.phase.active();
        let choose = matches!(s.phase, Phase::Ready | Phase::Failed | Phase::Cancelled);
        let summary = match s.phase {
            _ if self.picking => "Choose a destination".into(),
            Phase::Finishing => "Finishing the copy…".into(),
            _ if self.stopping => "Stopping…".into(),
            Phase::Copying if s.udp => "Recording the stream".to_owned(),
            Phase::Copying if s.count > 1 => format!("Saving file {} of {}", s.index + 1, s.count),
            Phase::Copying => "Saving a copy".into(),
            Phase::Merging => "Merging tracks with FFmpeg…".into(),
            Phase::Saved => "Copy saved".into(),
            Phase::Failed => "Could not save a copy".into(),
            Phase::Cancelled => "Copy cancelled".into(),
            Phase::Confirm => "Replace these additional files?".into(),
            Phase::Ready if s.udp => "Record a UDP stream".into(),
            Phase::Ready if s.count > 1 => format!("Save {} files", s.count),
            Phase::Ready => "Save the current media".into(),
        };
        let detail = if !self.error.is_empty() {
            self.error.clone()
        } else {
            match s.phase {
                Phase::Copying => self.progress(),
                Phase::Ready if s.udp => {
                    "Choose Stop and save to keep the recording. Cancel discards it.".into()
                }
                Phase::Ready if s.count > 1 && !s.ffmpeg => {
                    "FFmpeg is unavailable. Tracks will be saved separately.".into()
                }
                Phase::Ready => "Playing media will pause while the copy is saved.".into(),
                _ => s.message.clone(),
            }
        };
        let header = div()
            .flex()
            .items_center()
            .flex_none()
            .h(px(48.))
            .pl(px(18.))
            .pr(px(8.))
            .gap(px(9.))
            .child(icon("download", t.accent, 19.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h_full()
                    .flex_1()
                    .window_control_area(WindowControlArea::Drag)
                    .typeset(Type::WindowTitle)
                    .child("Save a copy"),
            )
            .child(
                button(
                    "copy-close",
                    if active { "Cancel copy" } else { "Close" },
                    t,
                )
                .hover(|d| d.bg(rgb(0xb42336)))
                .child(icon("close", t.text, 17.))
                .on_click(cx.listener(|this, _, w, cx| this.close(w, cx))),
            );
        let body = div()
            .id("copy-details")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .bg(rgb(t.base))
            .border_t_1()
            .border_b_1()
            .border_color(rgb(t.edge))
            .p(px(18.))
            .flex()
            .flex_col()
            .gap(px(9.))
            .child(div().flex_none().typeset(Type::GroupHeading).child(summary))
            .child(
                div()
                    .flex_none()
                    .min_w_0()
                    .truncate()
                    .text_ellipsis_middle()
                    .child(if s.path.is_empty() {
                        s.name.clone()
                    } else {
                        s.path.clone()
                    }),
            )
            .when(s.phase == Phase::Copying && s.length > 0, |d| {
                let progress = (s.written as f64 / s.length as f64).clamp(0., 1.) as f32;
                d.child(
                    div()
                        .flex_none()
                        .w_full()
                        .h(px(6.))
                        .bg(rgb(t.raised))
                        .rounded_full()
                        .overflow_hidden()
                        .child(div().h_full().w(relative(progress)).bg(rgb(t.accent))),
                )
            })
            .when(!detail.is_empty(), |d| {
                d.child(
                    div()
                        .flex_none()
                        .typeset(Type::Help)
                        .whitespace_normal()
                        .text_color(rgb(t.muted))
                        .child(detail),
                )
            })
            .when(choose && s.ffmpeg && !self.picking, |d| {
                d.child(
                    button("copy-merge", "Merge tracks with FFmpeg", t)
                        .role(Role::CheckBox)
                        .aria_toggled(self.merge.into())
                        .justify_start()
                        .px(px(4.))
                        .child(
                            div()
                                .size(px(18.))
                                .border_1()
                                .border_color(rgb(t.muted))
                                .rounded(px(4.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(self.merge, |d| {
                                    d.bg(rgb(t.accent)).border_color(rgb(t.accent)).child(icon(
                                        "check",
                                        t.on_accent,
                                        14.,
                                    ))
                                }),
                        )
                        .child("Merge tracks with FFmpeg")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.merge = !this.merge;
                            cx.notify();
                        })),
                )
            });
        let cancel = if active || choose || s.phase == Phase::Confirm {
            "Cancel"
        } else {
            "Close"
        };
        let mut footer = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_end()
            .gap(px(8.))
            .px(px(14.))
            .py(px(10.));
        if s.phase == Phase::Saved {
            let path = s.path.clone();
            footer = footer.child(
                button("copy-reveal", "Show in folder", t)
                    .child(icon("folder", t.muted, 16.))
                    .child("Show in folder")
                    .on_click(move |_, _, cx| cx.reveal_path(Path::new(&path))),
            );
        }
        if !self.picking && !self.stopping && s.phase != Phase::Finishing {
            footer = footer.child(
                button("copy-cancel", cancel, t)
                    .bg(rgb(t.raised))
                    .child(cancel)
                    .on_click(cx.listener(|this, _, w, cx| this.close(w, cx))),
            );
            let action = match s.phase {
                Phase::Confirm => Some("Replace files"),
                Phase::Copying if s.udp => Some("Stop and save"),
                _ if choose => Some("Save as…"),
                _ => None,
            };
            if let Some(action) = action {
                footer = footer.child(
                    button("copy-save", action, t)
                        .bg(rgb(t.accent))
                        .text_color(rgb(t.on_accent))
                        .hover(|d| d.bg(rgb(t.accent).opacity(0.88)))
                        .child(action)
                        .on_click(cx.listener(|this, _, w, cx| match this.state.phase {
                            Phase::Confirm => this.start(true, cx),
                            Phase::Copying if this.state.udp => this.stop(true, cx),
                            _ => this.choose(w, cx),
                        })),
                );
            }
        }
        div()
            .id("save-copy")
            .size_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .bg(rgb(t.panel))
            .text_color(rgb(t.text))
            .typeset(Type::Label)
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .child(header)
            .child(body)
            .child(footer)
    }
}
