#![cfg_attr(windows, windows_subsystem = "windows")]
extern crate gpui_kit as gpui;
use gpui::{prelude::*, *};
#[path = "../../crates/preferences/src/gpuikit/input.rs"]
mod input;
use input::Input;
mod gpuikit;
use mpc_redux_setup::Manifest;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

static PAYLOAD: &[u8] = include_bytes!(env!("SETUP_PAYLOAD"));
static MANIFEST: &[u8] = include_bytes!(env!("SETUP_MANIFEST"));
mod canopy;
use canopy::*;

const READY: &str = "Choose a new or empty folder.";
const COMPLETE: &str = "MPC-REDUX is ready to use.";
const INSTALLING: &str = "Verifying and installing files…";

enum Event {
    Progress(u64, u64),
    Done(Result<Option<String>, String>),
}
struct Setup {
    destination: Entity<Input>,
    launch: bool,
    desktop_shortcut: bool,
    #[cfg(feature = "visual-verification")]
    shortcut_test_folder: Option<PathBuf>,
    installing: bool,
    installed: bool,
    choosing: bool,
    closing: bool,
    status: String,
    progress: f32,
    cancel: Arc<AtomicBool>,
    target: PathBuf,
    manifest: Manifest,
}
impl Setup {
    fn new(cx: &mut Context<Self>) -> Self {
        let target = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_else(|| ".".into()))
            .join("Programs")
            .join("MPC-REDUX");
        Self {
            destination: cx.new(|cx| {
                let mut input = Input::new(cx);
                let theme = *cx.global::<Theme>();
                input.set_theme(&theme, cx);
                input.set_placeholder("Installation folder", cx);
                input.reset(target.to_string_lossy().to_string(), cx);
                input
            }),
            launch: true,
            desktop_shortcut: true,
            #[cfg(feature = "visual-verification")]
            shortcut_test_folder: None,
            installing: false,
            installed: false,
            choosing: false,
            closing: false,
            status: READY.into(),
            progress: 0.,
            cancel: Arc::new(AtomicBool::new(false)),
            target,
            manifest: serde_json::from_slice(MANIFEST).expect("embedded release manifest"),
        }
    }
    fn browse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.installing || self.installed || self.choosing {
            return;
        }
        self.choosing = true;
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose a parent folder for MPC-REDUX".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let selection = picker.await;
            let _ = this.update_in(cx, |app, _, cx| {
                app.choosing = false;
                match selection {
                    Ok(Ok(Some(paths))) if !paths.is_empty() => {
                        app.status = READY.into();
                        app.destination.update(cx, |s, cx| {
                            s.reset(paths[0].join("MPC-REDUX").to_string_lossy().to_string(), cx)
                        })
                    }
                    Ok(Ok(_)) => {}
                    _ => app.status = "Could not open the folder picker.".into(),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.installing || self.installed || self.choosing {
            return;
        }
        let target = PathBuf::from(self.destination.read(cx).content.trim());
        // The UI test binary can only use its injected temporary desktop and
        // destinations beneath the same temporary workspace.
        #[cfg(feature = "visual-verification")]
        let Some(shortcut_test_folder) = self.shortcut_test_folder.clone().filter(|desktop| {
            desktop
                .parent()
                .is_some_and(|root| target.starts_with(root))
                && !target
                    .components()
                    .any(|part| part == std::path::Component::ParentDir)
        }) else {
            return;
        };
        self.target = target;
        self.installing = true;
        self.progress = 0.;
        self.status = INSTALLING.into();
        self.cancel.store(false, Ordering::Relaxed);
        let target = self.target.clone();
        let desktop_shortcut = self.desktop_shortcut;
        let manifest = self.manifest.clone();
        let cancel = self.cancel.clone();
        let (sender, receiver) = futures::channel::mpsc::unbounded();
        std::thread::spawn(move || {
            let result = (|| {
                mpc_redux_setup::install(PAYLOAD, &manifest, &target, &cancel, |n, all| {
                    let _ = sender.unbounded_send(Event::Progress(n, all));
                })?;
                #[cfg(feature = "visual-verification")]
                let shortcut_result = mpc_redux_setup::shortcut::create_shortcut_in(
                    desktop_shortcut,
                    &target,
                    &shortcut_test_folder,
                );
                #[cfg(not(feature = "visual-verification"))]
                let shortcut_result =
                    mpc_redux_setup::shortcut::create_desktop_shortcut(desktop_shortcut, &target);
                Ok(shortcut_result.err().map(|_| {
                    "Installed, but the desktop shortcut could not be created.".to_owned()
                }))
            })()
            .map_err(|e: anyhow::Error| e.to_string());
            let _ = sender.unbounded_send(Event::Done(result));
        });
        cx.spawn_in(window, async move |this, cx| {
            use futures::StreamExt;
            let mut receiver = receiver;
            while let Some(event) = receiver.next().await {
                let done = matches!(event, Event::Done(_));
                if this
                    .update_in(cx, |app, _, cx| {
                        match event {
                            Event::Progress(n, all) => {
                                app.progress = if all == 0 { 0. } else { n as f32 / all as f32 }
                            }
                            Event::Done(result) => {
                                app.installing = false;
                                match result {
                                    Ok(warning) => {
                                        app.installed = true;
                                        app.progress = 1.;
                                        app.status = warning.unwrap_or_else(|| COMPLETE.into());
                                        #[cfg(not(feature = "visual-verification"))]
                                        if app.launch && !app.cancel.load(Ordering::Relaxed) {
                                            app.launch_app();
                                        }
                                    }
                                    Err(error) => {
                                        app.progress = 0.;
                                        app.status = error;
                                    }
                                }
                                if app.closing {
                                    cx.quit();
                                }
                            }
                        }
                        cx.notify();
                    })
                    .is_err()
                    || done
                {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }
    #[cfg(not(feature = "visual-verification"))]
    fn launch_app(&mut self) {
        if let Err(error) =
            std::process::Command::new(self.target.join(mpc_redux_setup::EXECUTABLE))
                .current_dir(&self.target)
                .spawn()
        {
            self.status = format!("Installed, but the player could not start. {error}");
        }
    }
}

fn main() {
    if std::env::args_os().nth(1).as_deref() == Some("--verify".as_ref()) {
        // The packager supplies its manifest to catch stale embedded payloads.
        let result = (|| -> anyhow::Result<()> {
            if let Some(path) = std::env::args_os().nth(2) {
                anyhow::ensure!(std::fs::read(path)? == MANIFEST, "Stale release manifest");
            }
            mpc_redux_setup::verify_payload(PAYLOAD, &serde_json::from_slice(MANIFEST)?)
        })();
        std::process::exit(i32::from(result.is_err()));
    }
    gpui_kit::application().with_assets(Assets).run(|cx| {
        gpui_kit::init(cx);
        canopy::init(cx);
        let display_id = None;
        #[cfg(feature = "visual-verification")]
        let display_id = if std::env::var("MPC_TEST_SECONDARY").as_deref() == Ok("1") {
            let primary = cx.primary_display().expect("primary monitor").id();
            Some(
                cx.displays()
                    .into_iter()
                    .find(|d| d.id() != primary)
                    .expect("MPC_TEST_SECONDARY requires a secondary monitor")
                    .id(),
            )
        } else {
            display_id
        };
        let options = WindowOptions {
            display_id,
            window_bounds: Some(WindowBounds::centered(
                display_id,
                size(px(620.), px(424.)),
                cx,
            )),
            window_min_size: Some(size(px(620.), px(424.))),
            titlebar: Some(TitlebarOptions {
                title: Some("MPC-REDUX Setup".into()),
                ..Default::default()
            }),
            app_id: Some("MPC-REDUX.Setup".into()),
            ..Default::default()
        };
        let (handle, app) = gpui_kit::open_window(options, cx, |window, cx| {
            let app = cx.new(Setup::new);
            let weak = app.downgrade();
            window.on_window_should_close(cx, move |_, cx| {
                weak.update(cx, |app, cx| {
                    if app.installing {
                        app.closing = true;
                        app.cancel.store(true, Ordering::Relaxed);
                        app.status = "Canceling…".into();
                        cx.notify();
                        false
                    } else {
                        cx.quit();
                        true
                    }
                })
                .unwrap_or(true)
            });
            app
        })
        .expect("open installer window");
        #[cfg(feature = "visual-verification")]
        if let Some(output) = std::env::var_os("SETUP_UI_VERIFICATION") {
            checks::run(handle, app.clone(), PathBuf::from(output), cx);
        }
        #[cfg(not(feature = "visual-verification"))]
        let _ = (handle, app);
        cx.activate(true);
    });
}

#[cfg(feature = "visual-verification")]
mod checks;
