//! Background release checks and post-exit update scheduling.
#[cfg(not(feature = "blood-backend"))]
use anyhow::{Result, ensure};
use gpui::Context;
#[cfg(not(feature = "blood-backend"))]
use semver::Version;
#[cfg(not(feature = "blood-backend"))]
use std::time::Duration;

#[cfg(not(feature = "blood-backend"))]
const LATEST: &str = "https://api.github.com/repos/rainxh11/mpc-redux/releases/latest";
#[cfg(not(feature = "blood-backend"))]
const MAX_RESPONSE: usize = 1024 * 1024;

#[cfg(not(feature = "blood-backend"))]
unsafe extern "C" {
    fn mpc_update_checked() -> i32;
}

#[derive(Debug, Default, PartialEq)]
pub(super) enum Status {
    #[default]
    Idle,
    #[cfg(feature = "blood-backend")]
    Unavailable,
    Checking,
    Current,
    Available(String),
    Scheduling,
    Scheduled,
    InstallFailed,
    Failed,
}

#[derive(Default)]
pub(super) struct Updates {
    pub status: Status,
    pub automatic: bool,
}

impl Updates {
    #[cfg(feature = "blood-backend")]
    pub fn check(&mut self, _automatic: bool, cx: &mut Context<Self>) {
        self.status = Status::Unavailable;
        cx.notify();
    }

    #[cfg(feature = "blood-backend")]
    pub fn schedule(&mut self, cx: &mut Context<Self>) {
        self.status = Status::Unavailable;
        cx.notify();
    }

    #[cfg(not(feature = "blood-backend"))]
    pub fn check(&mut self, automatic: bool, cx: &mut Context<Self>) {
        if matches!(
            self.status,
            Status::Checking | Status::Scheduling | Status::Scheduled
        ) {
            return;
        }
        self.automatic = automatic;
        self.status = Status::Checking;
        cx.notify();
        let job = cx.background_executor().spawn(async { fetch_latest() });
        cx.spawn(async move |weak, cx| {
            let result = job.await;
            let _ = weak.update(cx, |this, cx| {
                // Match MPC-BE's scheduling. A failed check should retry next
                // startup and a manual check must not move the automatic timer.
                // SAFETY: GPUI updates run on the native player's STA.
                let install = automatic && result.is_ok() && unsafe { mpc_update_checked() != 0 };
                this.status = result.unwrap_or(Status::Failed);
                if install && matches!(this.status, Status::Available(_)) {
                    this.schedule(cx);
                } else {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    #[cfg(not(feature = "blood-backend"))]
    pub fn schedule(&mut self, cx: &mut Context<Self>) {
        let Status::Available(version) = &self.status else {
            return;
        };
        let version = version.clone();
        self.status = Status::Scheduling;
        cx.notify();
        let job = cx
            .background_executor()
            .spawn(async move { launch_helper(&version) });
        cx.spawn(async move |weak, cx| {
            let result = job.await;
            let _ = weak.update(cx, |this, cx| {
                this.status = if result.is_ok() {
                    Status::Scheduled
                } else {
                    Status::InstallFailed
                };
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(all(windows, not(feature = "blood-backend")))]
fn launch_helper(version: &str) -> Result<()> {
    use std::{io::Write, os::windows::process::CommandExt, process::Command};
    #[repr(C)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> isize;
        fn GetProcessTimes(
            process: isize,
            creation: *mut FileTime,
            exit: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
    }
    let mut creation = FileTime { low: 0, high: 0 };
    let mut exit = FileTime { low: 0, high: 0 };
    let mut kernel = FileTime { low: 0, high: 0 };
    let mut user = FileTime { low: 0, high: 0 };
    // SAFETY: All output pointers are valid for FILETIME values.
    ensure!(
        unsafe {
            GetProcessTimes(
                GetCurrentProcess(),
                &mut creation,
                &mut exit,
                &mut kernel,
                &mut user,
            )
        } != 0,
        "Cannot identify player process"
    );
    let started = ((creation.high as u64) << 32) | creation.low as u64;
    let executable = std::env::current_exe()?;
    let powershell = std::path::PathBuf::from(
        std::env::var_os("SystemRoot").ok_or_else(|| anyhow::anyhow!("Missing SystemRoot"))?,
    )
    .join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let mut script = tempfile::Builder::new()
        .prefix("mpc-redux-update-")
        .suffix(".ps1")
        .tempfile()?;
    script.write_all(include_bytes!("update-helper.ps1"))?;
    let (file, path) = script.keep()?;
    drop(file);
    let result = Command::new(powershell)
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&path)
        .arg("-Version")
        .arg(version)
        .arg("-Executable")
        .arg(executable)
        .arg("-PlayerId")
        .arg(std::process::id().to_string())
        .arg("-Started")
        .arg(started.to_string())
        .creation_flags(0x08000000)
        .spawn();
    if let Err(error) = result {
        let _ = std::fs::remove_file(path);
        return Err(error.into());
    }
    Ok(())
}

#[cfg(all(not(windows), not(feature = "blood-backend")))]
fn launch_helper(_: &str) -> Result<()> {
    anyhow::bail!("Updates are supported on Windows only")
}

pub(super) fn release_url(version: &str) -> String {
    format!("https://github.com/rainxh11/mpc-redux/releases/tag/v{version}")
}

#[cfg(not(feature = "blood-backend"))]
#[derive(serde::Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
}

#[cfg(not(feature = "blood-backend"))]
fn compare(bytes: &[u8], installed: &str) -> Result<Status> {
    let release: Release = serde_json::from_slice(bytes)?;
    ensure!(
        !release.draft && !release.prerelease,
        "Not a stable release"
    );
    let version = Version::parse(release.tag_name.strip_prefix('v').unwrap_or(""))?;
    ensure!(
        version.pre.is_empty() && version.build.is_empty(),
        "Expected vX.Y.Z"
    );
    Ok(if version > Version::parse(installed)? {
        Status::Available(version.to_string())
    } else {
        Status::Current
    })
}

#[cfg(not(feature = "blood-backend"))]
fn fetch_latest() -> Result<Status> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let client = reqwest::Client::builder()
                .user_agent(concat!("MPC-REDUX/", env!("CARGO_PKG_VERSION")))
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(15))
                .build()?;
            let mut response = client
                .get(LATEST)
                .header("Accept", "application/vnd.github+json")
                .send()
                .await?;
            ensure!(
                response.status() == reqwest::StatusCode::OK,
                "GitHub returned {}",
                response.status()
            );
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await? {
                ensure!(
                    chunk.len() <= MAX_RESPONSE - bytes.len(),
                    "Release response too large"
                );
                bytes.extend_from_slice(&chunk);
            }
            compare(&bytes, env!("CARGO_PKG_VERSION"))
        })
}

#[cfg(all(test, not(feature = "blood-backend")))]
mod tests {
    use super::*;

    #[test]
    fn compares_stable_versions_numerically_and_only_links_to_this_repository() {
        let bytes = br#"{"tag_name":"v0.10.0","draft":false,"prerelease":false,"html_url":"https://example.org/unrelated"}"#;
        assert_eq!(compare(bytes, "0.10.0").unwrap(), Status::Current);
        assert_eq!(compare(bytes, "1.0.0").unwrap(), Status::Current);
        let Status::Available(v) = compare(bytes, "0.9.9").unwrap() else {
            panic!()
        };
        assert_eq!(
            release_url(&v),
            "https://github.com/rainxh11/mpc-redux/releases/tag/v0.10.0"
        );
    }

    #[test]
    fn ignores_unpublished_or_malformed_releases() {
        for (tag, draft, prerelease) in [
            ("v2.0.0", true, false),
            ("v2.0.0", false, true),
            ("v2.0.0-rc.1", false, false),
            ("v2.0.0+test", false, false),
            ("v2.0.0/../../bad", false, false),
            ("v1.02.0", false, false),
            ("1.9.3", false, false),
        ] {
            let data = serde_json::json!({"tag_name":tag,"draft":draft,"prerelease":prerelease});
            assert!(compare(data.to_string().as_bytes(), "0.1.5").is_err());
        }
        assert!(compare(br#"{"message":"Not Found"}"#, "0.1.5").is_err());
    }

    #[test]
    #[ignore = "requires public GitHub access"]
    fn published_player_release() {
        let status = fetch_latest().unwrap();
        println!(
            "GitHub release check for {}: {status:?}",
            env!("CARGO_PKG_VERSION")
        );
        assert!(matches!(status, Status::Current | Status::Available(_)));
    }
}
