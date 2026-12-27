#![cfg(windows)]
use mpc_redux_setup::{
    EXECUTABLE,
    shortcut::{create_desktop_shortcut, create_shortcut_in},
};
use std::{fs, process::Command};

#[test]
fn disabled_shortcut_does_not_touch_the_desktop_or_an_existing_shortcut() {
    let work = tempfile::tempdir().unwrap();
    let desktop = work.path().join("desktop");
    assert!(
        create_desktop_shortcut(false, work.path())
            .unwrap()
            .is_none()
    );
    assert!(
        create_shortcut_in(false, work.path(), &desktop)
            .unwrap()
            .is_none()
    );
    assert!(!desktop.exists());
    fs::create_dir(&desktop).unwrap();
    let existing = desktop.join("MPC-REDUX.lnk");
    fs::write(&existing, b"existing user shortcut").unwrap();
    create_shortcut_in(false, work.path(), &desktop).unwrap();
    assert_eq!(fs::read(&existing).unwrap(), b"existing user shortcut");
}

#[test]
fn enabled_shortcut_targets_installed_executable_with_working_directory_and_icon() {
    let work = tempfile::tempdir().unwrap();
    let installation = work.path().join("Unicode folder é");
    let desktop = work.path().join("Redirected desktop");
    fs::create_dir(&installation).unwrap();
    fs::create_dir(&desktop).unwrap();
    let target = installation.join(EXECUTABLE);
    fs::write(&target, b"synthetic test executable; never launched").unwrap();
    let link = create_shortcut_in(true, &installation, &desktop)
        .unwrap()
        .unwrap();
    assert_eq!(link.file_name().unwrap(), "MPC-REDUX.lnk");
    // An independent Windows Automation API reads the actual Shell Link file.
    let script = work.path().join("verify.ps1");
    fs::write(&script, r#"param([string]$Link,[string]$Target,[string]$Working)
$ErrorActionPreference='Stop'
$shell=New-Object -ComObject WScript.Shell
$shortcut=$shell.CreateShortcut($Link)
if($shortcut.TargetPath -ne $Target) { throw "Wrong shortcut target: $($shortcut.TargetPath)" }
if($shortcut.WorkingDirectory -ne $Working) { throw "Wrong working directory: $($shortcut.WorkingDirectory)" }
if($shortcut.IconLocation -ne ($Target + ',0')) { throw "Wrong icon: $($shortcut.IconLocation)" }
if($shortcut.Arguments -ne '') { throw 'Unexpected shortcut arguments' }
"#).unwrap();
    let result = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-File"])
        .arg(&script)
        .arg("-Link")
        .arg(&link)
        .arg("-Target")
        .arg(&target)
        .arg("-Working")
        .arg(&installation)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        fs::read_dir(&desktop).unwrap().count(),
        1,
        "Temporary shortcut file left behind"
    );
}

#[test]
fn enabled_shortcut_preserves_an_existing_link() {
    let work = tempfile::tempdir().unwrap();
    let desktop = work.path().join("desktop");
    fs::create_dir(&desktop).unwrap();
    fs::write(work.path().join(EXECUTABLE), b"fixture").unwrap();
    let existing = desktop.join("MPC-REDUX.lnk");
    fs::write(&existing, b"custom link").unwrap();
    assert!(create_shortcut_in(true, work.path(), &desktop).is_err());
    assert_eq!(fs::read(&existing).unwrap(), b"custom link");
    assert_eq!(fs::read_dir(&desktop).unwrap().count(), 1);
}
