//! Windows thumbnail toolbar for the GPUI player window. Explorer owns the
//! buttons. COM calls can pump input messages while GPUI is borrowing the
//! player, so keep the shell interface and icon handles on a separate thread.
use super::State;
#[path = "taskbar_preview.rs"]
mod preview;
#[cfg(feature = "blood-backend")]
pub(super) use preview::canopy_submit_thumbnail as thumbnail_callback;
use image::ImageEncoder;
use std::{
    ffi::c_void,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{SyncSender, sync_channel},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::HWND,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize,
        },
        UI::{
            Shell::{
                ITaskbarList3, TBPF_INDETERMINATE, TBPF_NOPROGRESS, TBPF_NORMAL, TBPF_PAUSED,
                TBPFLAG, THB_FLAGS, THB_ICON, THB_TOOLTIP, THBF_DISABLED, THBF_ENABLED,
                THBF_HIDDEN, THUMBBUTTON, TaskbarList,
            },
            WindowsAndMessaging::{CreateIconFromResourceEx, DestroyIcon, HICON, LR_DEFAULTCOLOR},
        },
    },
    core::{PCWSTR, w},
};

unsafe extern "C" {
    fn mpc_taskbar_epoch() -> u32;
    fn mpc_taskbar_light() -> i32;
    fn mpc_taskbar_buttons(enabled: u32);
}

// IDTB_BUTTON1 through IDTB_BUTTON5, in the original resource ID order.
const STOP: u32 = 1;
const TOGGLE: u32 = 2;
const PREVIOUS: u32 = 4;
const NEXT: u32 = 8;
const FULLSCREEN: u32 = 16;

#[derive(Clone, Copy, PartialEq, Debug)]
struct Toolbar {
    visible: bool,
    buttons: u32,
    playback: Option<i32>,
    progress: TBPFLAG,
}

impl Toolbar {
    fn for_state(s: &State) -> Self {
        let visible = s.taskbar_enabled != 0;
        let playback = (visible && s.load == 2).then_some(s.play);
        let buttons = match playback {
            Some(_) if s.dvd_menu != 0 => FULLSCREEN,
            Some(play) => {
                FULLSCREEN
                    | TOGGLE
                    | if play != 0 { STOP } else { 0 }
                    | if s.can_skip != 0 { PREVIOUS | NEXT } else { 0 }
            }
            None if visible && s.has_playlist != 0 && s.load == 0 => TOGGLE,
            None => 0,
        };
        let progress = match playback {
            Some(2) if s.duration > 0 => TBPF_NORMAL,
            Some(1) => TBPF_PAUSED,
            None if visible && s.load == 1 => TBPF_INDETERMINATE,
            _ => TBPF_NOPROGRESS,
        };
        Self {
            visible,
            buttons,
            playback,
            progress,
        }
    }
}

struct Icon(HICON);

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: this handle was created without LR_SHARED and is owned here.
        unsafe {
            let _ = DestroyIcon(self.0);
        }
    }
}

fn icon(name: &str, light: bool) -> anyhow::Result<Icon> {
    let data = crate::assets::Assets::get(&format!("icons/{name}.svg"))
        .ok_or_else(|| anyhow::anyhow!("Missing taskbar icon {name}"))?;
    let tree = resvg::usvg::Tree::from_data(&data.data, &Default::default())?;
    let mut image = resvg::tiny_skia::Pixmap::new(32, 32).unwrap();
    let scale = 32. / tree.size().width();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut image.as_mut(),
    );
    // Convert premultiplied white antialiasing to straight-alpha monochrome.
    for pixel in image.data_mut().chunks_exact_mut(4) {
        pixel[..3].fill(if light { 0 } else { 255 });
    }
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png).write_image(
        image.data(),
        32,
        32,
        image::ExtendedColorType::Rgba8,
    )?;
    // SAFETY: the PNG remains alive throughout the synchronous resource copy.
    Ok(Icon(unsafe {
        CreateIconFromResourceEx(&png, true, 0x30000, 32, 32, LR_DEFAULTCOLOR)?
    }))
}

struct Shell {
    list: ITaskbarList3,
    icons: [Icon; 6],
    last: Option<Toolbar>,
    position: Option<(i64, i64)>,
    next_progress: Instant,
}

impl Shell {
    fn connect(light: bool) -> anyhow::Result<Self> {
        // SAFETY: the worker initializes COM before creating the shell interface.
        let list: ITaskbarList3 =
            unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)? };
        unsafe { list.HrInit()? };
        Ok(Self {
            list,
            icons: [
                icon("previous", light)?,
                icon("stop", light)?,
                icon("play", light)?,
                icon("pause", light)?,
                icon("next", light)?,
                icon("fullscreen", light)?,
            ],
            last: None,
            position: None,
            next_progress: Instant::now(),
        })
    }

    fn publish(&self, hwnd: HWND, model: Toolbar) -> windows::core::Result<()> {
        let [prev, stop, play, pause, next, full] = &self.icons;
        let button = |bit: u32, icon: &Icon, label: &str| {
            let mut b = THUMBBUTTON {
                dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                iId: 10371 + bit.trailing_zeros(),
                hIcon: icon.0,
                dwFlags: if !model.visible {
                    THBF_HIDDEN
                } else if model.buttons & bit == 0 {
                    THBF_DISABLED
                } else {
                    THBF_ENABLED
                },
                ..Default::default()
            };
            for (slot, unit) in b.szTip.iter_mut().zip(label.encode_utf16()) {
                *slot = unit;
            }
            b
        };
        let buttons = [
            button(PREVIOUS, prev, "Previous"),
            button(STOP, stop, "Stop"),
            if model.playback == Some(2) {
                button(TOGGLE, pause, "Pause")
            } else {
                button(TOGGLE, play, "Play")
            },
            button(NEXT, next, "Next"),
            button(FULLSCREEN, full, "Fullscreen"),
        ];
        let (overlay, description) = match model.playback {
            Some(2) => (play.0, w!("Playing")),
            Some(1) => (pause.0, w!("Paused")),
            Some(0) => (stop.0, w!("Stopped")),
            _ => (HICON::default(), PCWSTR::null()),
        };
        // SAFETY: the HWND is an opaque shell target. Buttons and icons remain
        // alive while Explorer copies their contents. A theme change may leave
        // an existing toolbar, while restarting Explorer removes it entirely.
        unsafe {
            if self.last.is_some() || self.list.ThumbBarAddButtons(hwnd, &buttons).is_err() {
                self.list.ThumbBarUpdateButtons(hwnd, &buttons)?;
            }
            self.list.SetOverlayIcon(hwnd, overlay, description)?;
            self.list.SetProgressState(hwnd, model.progress)?;
        }
        Ok(())
    }

    fn update(&mut self, hwnd: HWND, model: Toolbar, s: &State) -> anyhow::Result<()> {
        let now = Instant::now();
        if self.last != Some(model) {
            self.publish(hwnd, model)?;
            self.last = Some(model);
            self.position = None;
            self.next_progress = now;
        }
        if matches!(model.progress, TBPF_NORMAL | TBPF_PAUSED)
            && s.duration > 0
            && self.position != Some((s.pos, s.duration))
            && now >= self.next_progress
        {
            // SAFETY: duration is positive and the numerator is in range.
            unsafe {
                self.list.SetProgressValue(
                    hwnd,
                    s.pos.clamp(1, s.duration) as u64,
                    s.duration as u64,
                )?;
            }
            self.position = Some((s.pos, s.duration));
            self.next_progress = now + Duration::from_millis(250);
        }
        Ok(())
    }
}

#[derive(Default)]
struct Publisher {
    shell: Option<Shell>,
    epoch: u32,
    retry: Option<Instant>,
}

impl Publisher {
    fn update(
        &mut self,
        hwnd: HWND,
        model: Toolbar,
        state: &State,
        light: bool,
    ) -> anyhow::Result<()> {
        let shell = match &mut self.shell {
            Some(shell) => shell,
            None => self.shell.insert(Shell::connect(light)?),
        };
        shell.update(hwnd, model, state)
    }

    fn sync(&mut self, hwnd: HWND, epoch: u32, state: &State, light: bool, published: &AtomicU64) {
        if self.epoch != epoch {
            self.epoch = epoch;
            self.shell = None;
            self.retry = None;
        }
        let model = Toolbar::for_state(state);
        if (!model.visible && self.shell.is_none())
            || self.retry.is_some_and(|t| Instant::now() < t)
        {
            return;
        }
        if self.update(hwnd, model, state, light).is_err() {
            // Explorer can be absent, restarting, or still attaching its tab.
            self.shell = None;
            self.retry = Some(Instant::now() + Duration::from_secs(2));
        } else {
            self.retry = None;
            published.store(
                (u64::from(epoch) << 32) | u64::from(model.buttons),
                Ordering::Release,
            );
        }
    }
}

struct Worker {
    tx: SyncSender<(u32, State, bool)>,
    published: Arc<AtomicU64>,
}

impl Worker {
    fn start(window: usize) -> std::io::Result<Self> {
        let (tx, rx) = sync_channel(1);
        let published = Arc::new(AtomicU64::new(0));
        let ack = published.clone();
        std::thread::Builder::new()
            .name("Windows taskbar".into())
            .spawn(move || {
                // SAFETY: this dedicated thread owns the apartment and all COM
                // objects. No MFC or GPUI objects cross the thread boundary.
                if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
                    return;
                }
                let mut publisher = Publisher::default();
                let hwnd = HWND(window as *mut c_void);
                while let Ok((epoch, state, light)) = rx.recv() {
                    publisher.sync(hwnd, epoch, &state, light, &ack);
                }
                drop(publisher);
                unsafe { CoUninitialize() };
            })?;
        Ok(Self { tx, published })
    }
}

#[derive(Default)]
struct PlaybackChange {
    last: Option<i32>,
    hold_until: Option<Instant>,
}

impl PlaybackChange {
    fn settling(&mut self, playback: Option<i32>, now: Instant) -> bool {
        if self.last != playback {
            // Let the presenter submit its first frames before Explorer
            // redraws the thumbnail buttons, overlay icon and progress bar.
            // Opening, stopping or disabling controls still publishes at once.
            self.hold_until = matches!(
                (self.last, playback),
                (Some(1), Some(2)) | (Some(2), Some(1))
            )
            .then(|| now + Duration::from_millis(50));
            self.last = playback;
        }
        self.hold_until.is_some_and(|t| now < t)
    }
}

#[derive(Default)]
pub(super) struct Taskbar {
    change: PlaybackChange,
    preview: preview::Preview,
    worker: Option<Worker>,
    epoch: Option<u32>,
    light: bool,
}

impl Taskbar {
    pub(super) fn sync(&mut self, hwnd: *mut c_void, state: &State) {
        let toolbar = Toolbar::for_state(state);
        if self.change.settling(toolbar.playback, Instant::now()) {
            return;
        }
        self.preview.sync(hwnd, state);
        if self.worker.is_none() && state.taskbar_enabled != 0 {
            self.worker = Worker::start(hwnd as usize).ok();
        }
        let Some(worker) = &self.worker else { return };
        // SAFETY: only the player STA reads settings and enables commands.
        let epoch = unsafe { mpc_taskbar_epoch() };
        if self.epoch != Some(epoch) {
            self.epoch = Some(epoch);
            self.light = unsafe { mpc_taskbar_light() != 0 };
        }
        // Never wait on Explorer. A full queue will get a fresh snapshot on
        // the next tick. Stale confirmations cannot enable a replaced toolbar.
        let _ = worker.tx.try_send((epoch, *state, self.light));
        let ack = worker.published.load(Ordering::Acquire);
        let mask = if (ack >> 32) as u32 == epoch {
            ack as u32
        } else {
            0
        };
        unsafe { mpc_taskbar_buttons(mask & toolbar.buttons) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_refresh_waits_for_presentation_but_close_and_stop_are_immediate() {
        let mut changes = PlaybackChange::default();
        let now = Instant::now();
        assert!(!changes.settling(Some(2), now));
        assert!(changes.settling(Some(1), now));
        assert!(changes.settling(Some(2), now + Duration::from_millis(20)));
        assert!(changes.settling(Some(2), now + Duration::from_millis(60)));
        assert!(!changes.settling(Some(2), now + Duration::from_millis(70)));
        assert!(!changes.settling(Some(0), now + Duration::from_millis(80)));
        assert!(!changes.settling(None, now + Duration::from_millis(90)));
    }

    #[test]
    fn playback_thumbnail_controls_follow_graph_and_playlist() {
        let mut s = State {
            taskbar_enabled: 1,
            ..State::default()
        };
        assert_eq!(Toolbar::for_state(&s).buttons, 0);
        s.has_playlist = 1;
        assert_eq!(Toolbar::for_state(&s).buttons, TOGGLE);
        s.load = 1;
        assert_eq!(Toolbar::for_state(&s).progress, TBPF_INDETERMINATE);
        assert_eq!(Toolbar::for_state(&s).buttons, 0);
        s.load = 2;
        assert_eq!(Toolbar::for_state(&s).buttons, TOGGLE | FULLSCREEN);
        s.play = 2;
        assert_eq!(Toolbar::for_state(&s).buttons, STOP | TOGGLE | FULLSCREEN);
        assert_eq!(Toolbar::for_state(&s).progress, TBPF_NOPROGRESS);
        s.duration = 60000;
        s.can_skip = 1;
        assert_eq!(Toolbar::for_state(&s).buttons, 31);
        assert_eq!(Toolbar::for_state(&s).progress, TBPF_NORMAL);
        s.play = 1;
        assert_eq!(Toolbar::for_state(&s).progress, TBPF_PAUSED);
        s.dvd_menu = 1;
        assert_eq!(Toolbar::for_state(&s).buttons, FULLSCREEN);
        s.taskbar_enabled = 0;
        assert_eq!(
            Toolbar::for_state(&s),
            Toolbar {
                visible: false,
                buttons: 0,
                playback: None,
                progress: TBPF_NOPROGRESS,
            }
        );
    }

    #[test]
    fn icons_create_owned_windows_handles_for_both_taskbar_themes() {
        for name in ["previous", "stop", "play", "pause", "next", "fullscreen"] {
            for light in [false, true] {
                let handle = icon(name, light).unwrap();
                assert!(!handle.0.is_invalid(), "{name}");
            }
        }
    }
}
