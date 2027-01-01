use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var_os("CARGO_FEATURE_BLOOD_BACKEND").is_none() {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for input in [
        "assets/logo.png",
        "assets/file_icons",
        "native/file-icons.txt",
        "scripts/icon-resources.ps1",
        "scripts/blood-env.ps1",
        "scripts/blood-resources.ps1",
    ] {
        println!("cargo:rerun-if-changed={input}");
    }
    let result = Command::new("pwsh")
        .args(["-NoProfile", "-File", "scripts/blood-resources.ps1", "-Out"])
        .arg(&out)
        .args(["-Version", env!("CARGO_PKG_VERSION")])
        .status()
        .expect("PowerShell 7 is required to generate Windows resources");
    assert!(result.success(), "Failed to compile Blood player resources");
    let res = out.join("player.res");
    // The GPUI Windows platform already embeds its PerMonitorV2 manifest.
    println!("cargo:rustc-link-arg-bin=MPC-REDUX-Blood={}", res.display());
}
