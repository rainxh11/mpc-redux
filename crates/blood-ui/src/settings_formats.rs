//! Supported file-extension filtering and read-only Windows associations.
use std::path::Path;
unsafe extern "C" {
    fn redux_settings_migration_list(
        kind: i32,
        input: *const u8,
        len: usize,
        output: *mut u8,
        cap: usize,
    ) -> i64;
    fn redux_settings_extension_valid(s: *const u8, n: usize) -> i32;
    fn redux_settings_extension_equal(a: *const u8, an: usize, b: *const u8, bn: usize) -> i32;
}
pub struct FormatDef {
    pub name: &'static str,
    pub defaults: &'static str,
    pub representative: &'static str,
}
pub const DEFS: &[FormatDef] = &[
    FormatDef {
        name: "Video",
        defaults: "avi divx mpg mpeg mpe m1v m2v mpv2 ts tp trp m2t m2ts mts mkv mk3d webm mp4 m4v mp4v mov 3gp 3g2 flv f4v ogv rm rmvb wmv asf smk bik fli flc roq mxf ivf nut",
        representative: "mp4",
    },
    FormatDef {
        name: "Audio",
        defaults: "ac3 ec3 eac3 dts aif aifc aiff alac amr ape au snd dsf dff flac m4a m4b aac mka weba mlp mp3 mpa mp2 mpc ogg oga ra tak tta wav w64 wma wv opus spx",
        representative: "mp3",
    },
    FormatDef {
        name: "Playlists",
        defaults: "asx m3u m3u8 pls mpcpl",
        representative: "m3u",
    },
];
pub fn defaults() -> Vec<String> {
    DEFS.iter().map(|d| d.defaults.to_owned()).collect()
}
pub fn normalize(input: &str) -> Result<String, String> {
    // Bound allocation before passing the buffer to Blood.
    if input.len() > 4096 {
        return Err("Extension list is too long".into());
    }
    let mut output = vec![0u8; input.len()];
    let n = unsafe {
        redux_settings_migration_list(
            0,
            input.as_ptr(),
            input.len(),
            output.as_mut_ptr(),
            output.len(),
        )
    };
    match n {
        -1 => Err("Extension list is too long".into()),
        -2 => Err("Use extension names containing letters, digits, hyphens or underscores".into()),
        -3 => Err("Too many extensions".into()),
        n if n >= 0 && (n as usize) <= output.len() => {
            output.truncate(n as usize);
            String::from_utf8(output).map_err(|_| "Invalid normalized extension list".into())
        }
        _ => Err("Could not normalize extension list".into()),
    }
}

pub fn matches(filename: &str, lists: &[String]) -> bool {
    let path = filename.split(['?', '#']).next().unwrap_or(filename);
    let ext = Path::new(path)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    lists
        .iter()
        .flat_map(|v| v.split_ascii_whitespace())
        .any(|x| unsafe {
            redux_settings_extension_equal(x.as_ptr(), x.len(), ext.as_ptr(), ext.len()) != 0
        })
}
#[cfg(windows)]
#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *mut std::ffi::c_void, flags: u32) -> i32;
    fn CoUninitialize();
}
#[cfg(windows)]
struct Apartment(bool);
#[cfg(windows)]
impl Apartment {
    fn enter() -> Option<Self> {
        let result = unsafe { CoInitializeEx(std::ptr::null_mut(), 2) };
        if result >= 0 {
            Some(Self(true))
        } else if result as u32 == 0x80010106 {
            Some(Self(false))
        } else {
            None
        }
    }
}
#[cfg(windows)]
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() }
        }
    }
}
#[cfg(windows)]
#[link(name = "shlwapi")]
unsafe extern "system" {
    fn AssocQueryStringW(
        flags: u32,
        kind: u32,
        assoc: *const u16,
        extra: *const u16,
        out: *mut u16,
        len: *mut u32,
    ) -> i32;
}
/// Returns the system's resolved executable, or None if no association exists.
/// This function never writes the registry or changes default programs.
#[cfg(windows)]
pub fn default_executable(extension: &str) -> Option<std::path::PathBuf> {
    let _apartment = Apartment::enter()?;
    if unsafe { redux_settings_extension_valid(extension.as_ptr(), extension.len()) } == 0 {
        return None;
    }
    let ext = crate::wide(&format!(".{extension}"));
    let mut n = 0u32;
    unsafe {
        AssocQueryStringW(
            0x400,
            2,
            ext.as_ptr(),
            std::ptr::null(),
            std::ptr::null_mut(),
            &mut n,
        )
    };
    if n == 0 || n > 32768 {
        return None;
    }
    let mut out = vec![0u16; n as usize];
    let hr = unsafe {
        AssocQueryStringW(
            0x400,
            2,
            ext.as_ptr(),
            std::ptr::null(),
            out.as_mut_ptr(),
            &mut n,
        )
    };
    if hr < 0 {
        return None;
    }
    let end = out.iter().position(|c| *c == 0).unwrap_or(out.len());
    Some(std::path::PathBuf::from(String::from_utf16_lossy(
        &out[..end],
    )))
}
#[cfg(not(windows))]
pub fn default_executable(_: &str) -> Option<std::path::PathBuf> {
    None
}
pub fn association_status(extension: &str) -> String {
    match default_executable(extension) {
        None => "No default application".into(),
        Some(app) => {
            let ours = std::env::current_exe().ok().is_some_and(|p| {
                p.to_string_lossy()
                    .eq_ignore_ascii_case(&app.to_string_lossy())
            });
            if ours {
                "MPC-REDUX is the default".into()
            } else {
                format!(
                    "Default: {}",
                    app.file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("another application")
                )
            }
        }
    }
}
