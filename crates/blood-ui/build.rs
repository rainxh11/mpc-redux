use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    if env::var_os("CARGO_FEATURE_BACKEND").is_none() {
        return;
    }
    assert_eq!(env::var("TARGET").unwrap(), "x86_64-pc-windows-msvc",
        "The experimental player requires Windows x64 MSVC");
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("missing Cargo manifest directory"))
        .join("../..").canonicalize().expect("missing workspace root");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for path in ["blood", "scripts/blood-clang.rs", "scripts/blood-env.ps1",
        "scripts/blood-codecs.ps1", "scripts/blood-static.ps1"] {
        println!("cargo:rerun-if-changed={}", root.join(path).display());
    }
    println!("cargo:rerun-if-env-changed=REDUX_FFMPEG");
    println!("cargo:rerun-if-env-changed=REDUX_BLOOD_INPUTS");
    let ok = Command::new("pwsh").current_dir(root)
        .args(["-NoProfile", "-File", "scripts/blood-static.ps1", "-Out"])
        .arg(&out).status().expect("PowerShell 7 is required");
    assert!(ok.success(), "Blood static build failed");
    let sdk = fs::read_to_string(out.join("ffmpeg.path")).expect("missing FFmpeg SDK");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=redux_blood");
    println!("cargo:rustc-link-lib=static=redux_codec");
    println!("cargo:rustc-link-search=native={}/lib", sdk.trim());
    for lib in ["avformat", "avdevice", "avcodec", "avutil", "swscale", "swresample",
                "ole32", "oleaut32", "bcrypt", "legacy_stdio_definitions", "ucrt", "vcruntime"] {
        println!("cargo:rustc-link-lib=dylib={lib}");
    }
}
