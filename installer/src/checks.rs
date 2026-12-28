//! Test-only native screenshots and isolated exercise of the UI worker.
use super::*;
use anyhow::ensure;
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

pub(super) fn run(handle: AnyWindowHandle, app: Entity<Setup>, output: PathBuf, cx: &mut App) {
    cx.spawn(async move |cx| {
        if let Err(error) = verify(handle, app, &output, cx).await {
            let _ = fs::write(output.join("error.txt"), format!("{error:#}"));
        }
        cx.update(|cx| cx.quit());
    })
    .detach();
}

async fn verify(
    handle: AnyWindowHandle,
    app: Entity<Setup>,
    output: &Path,
    cx: &mut AsyncApp,
) -> anyhow::Result<()> {
    fs::create_dir_all(output)?;
    if std::env::var("MPC_TEST_SECONDARY").as_deref() == Ok("1") {
        let on_secondary = cx.update(|cx| {
            handle.update(cx, |_, window, cx| {
                window
                    .display(cx)
                    .zip(cx.primary_display())
                    .is_some_and(|(a, b)| a.id() != b.id())
            })
        })?;
        ensure!(on_secondary, "Setup is outside the secondary display");
    }
    ensure!(
        cx.update(|cx| app.read(cx).desktop_shortcut),
        "Desktop shortcut must default to enabled"
    );
    for mode in ["ready", "installing", "failed", "complete"] {
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.launch = mode == "ready";
                app.installing = mode == "installing";
                app.installed = mode == "complete";
                app.progress = match mode {
                    "installing" => 0.42,
                    "complete" => 1.,
                    _ => 0.,
                };
                app.status = match mode {
                    "installing" => INSTALLING,
                    "failed" => "This folder is in use. Choose a new or empty folder.",
                    "complete" => COMPLETE,
                    _ => READY,
                }
                .into();
                cx.notify();
            })
        });
        cx.background_executor()
            .timer(Duration::from_millis(350))
            .await;
        let image = cx.update(|cx| {
            handle.update(cx, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
                window.render_to_image()
            })
        })??;
        image.save(output.join(format!("installer-{mode}.png")))?;
        ensure!(
            image.width() >= 620 && image.height() >= 400,
            "Installer viewport too small"
        );
        ensure!(
            image.pixels().any(|p| p.0[..3] == [20, 39, 27]),
            "Missing Canopy panel"
        );
    }

    let manifest: Manifest = serde_json::from_slice(MANIFEST)?;
    for (name, shortcut, cancel) in [
        ("With shortcut", true, false),
        ("Without shortcut", false, false),
        ("Canceled", false, true),
    ] {
        let work = tempfile::tempdir_in(output)?;
        let desktop = work.path().join("Desktop fixture");
        fs::create_dir(&desktop)?;
        let target = work.path().join(name).join("nested").join("MPC-REDUX");
        cx.update(|cx| {
            handle.update(cx, |_, window, cx| {
                app.update(cx, |app, cx| {
                    app.installing = false;
                    app.installed = false;
                    app.launch = false;
                    app.desktop_shortcut = shortcut;
                    app.shortcut_test_folder = Some(desktop.clone());
                    app.destination.update(cx, |state, cx| {
                        state.reset(target.to_string_lossy().to_string(), cx)
                    });
                    app.start(window, cx);
                    if cancel {
                        app.cancel.store(true, Ordering::Relaxed);
                    }
                })
            })
        })?;
        let deadline = Instant::now() + Duration::from_secs(45);
        while cx.update(|cx| app.read(cx).installing) {
            ensure!(Instant::now() < deadline, "{name} timed out");
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
        }
        ensure!(
            cx.update(|cx| app.read(cx).installed) != cancel,
            "{name} ended in the wrong state"
        );
        if cancel {
            ensure!(!target.exists(), "Canceled setup committed files");
        } else {
            mpc_redux_setup::verify_tree(&target, &manifest)?;
        }
        ensure!(
            desktop.join("MPC-REDUX.lnk").is_file() == shortcut,
            "Unexpected desktop contents for {name}"
        );
    }
    fs::write(
        output.join("ui-checks-passed.txt"),
        "Rendered four GPUI frames. Verified extraction, shortcuts and cancellation.",
    )?;
    Ok(())
}
