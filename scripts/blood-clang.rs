//! Blood 0.0.25 generates COFF on Windows but only packages staticlib for
//! Mach-O and ELF. Use the same object list the compiler passes to Clang.
//! A DLL import library must never be substituted for the archive.
use std::{env, ffi::OsString, fs, io, path::{Path, PathBuf}, process::{Command, ExitCode}};

fn archive(args: &[OsString], out: &Path) -> io::Result<()> {
    let response = args.iter().find_map(|arg| arg.to_str()?.strip_prefix('@'))
        .ok_or_else(|| io::Error::other("Blood link response file missing"))?;
    let list = fs::read_to_string(response)?;
    let mut members = Vec::new();
    for line in list.lines().map(str::trim).filter(|line| !line.is_empty()) {
        // The .res contains the intermediate DLL's metadata. The player has its own.
        if line.trim_matches('"').ends_with(".res") { continue; }
        let path = PathBuf::from(line.trim_matches('"').replace(r"\\", r"\"));
        if !matches!(path.extension().and_then(|s| s.to_str()), Some("o" | "obj")) || !path.is_file() {
            return Err(io::Error::other(format!("Unexpected Blood link input {line}")));
        }
        members.push(path);
    }
    if members.is_empty() {
        return Err(io::Error::other("No Blood objects in link response"));
    }
    // Use a response file even for large packages and paths containing spaces.
    let objects = out.join("members.rsp");
    let mut contents = String::new();
    for path in &members {
        contents.push_str(&format!("\"{}\"\n", path.display()));
    }
    fs::write(&objects, contents)?;
    let status = Command::new("llvm-lib.exe")
        .arg(format!("/OUT:{}", out.join("redux_blood.lib").display()))
        .arg(format!("@{}", objects.display())).status()?;
    if !status.success() { return Err(io::Error::other("llvm-lib failed")); }
    Ok(())
}

fn main() -> io::Result<ExitCode> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let mut compiler = Command::new(env::var_os("REDUX_CLANG").expect("REDUX_CLANG"));
    compiler.args(&args);
    if args.iter().any(|s| s == "-shared") {
        let out = env::var_os("REDUX_BLOOD_OUT").expect("REDUX_BLOOD_OUT");
        archive(&args, Path::new(&out))?;
    }
    if !args.iter().any(|s| s == "-c") && args.iter().any(|s| s == "-o") {
        if let Some(adapter) = env::var_os("REDUX_CODEC_ADAPTER") {
            let sdk = PathBuf::from(env::var_os("REDUX_FFMPEG").expect("REDUX_FFMPEG"));
            compiler.arg(adapter);
            compiler.args(["-lole32", "-loleaut32"]);
            for lib in ["avformat", "avdevice", "avcodec", "avutil", "swresample", "swscale"] {
                compiler.arg(sdk.join("lib").join(format!("{lib}.lib")));
            }
        }
    }
    Ok(if compiler.status()?.success() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}
