//! Copy graph-owned metadata synchronously. Only ordinary local file paths
//! cross into the background MediaInfo reader.
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Default, Clone, Debug)]
pub struct Info {
    pub title: String,
    pub location: String,
    pub details: Vec<(String, String)>,
    pub clip: Vec<(String, String)>,
    pub resources: Vec<Resource>,
    pub files: Vec<PathBuf>,
}

#[derive(Clone, Debug)]
#[cfg_attr(test, allow(dead_code))]
pub struct Resource {
    pub name: String,
    pub description: String,
    pub mime: String,
    pub data: Arc<[u8]>,
}

fn display_source(source: &str) -> String {
    if source.to_ascii_lowercase().starts_with("magnet:") {
        return "Magnet link".into();
    }
    if let Some((protocol, rest)) = source.split_once("://") {
        let rest = rest.split(['?', '#']).next().unwrap_or("");
        let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        let host = host.rsplit('@').next().unwrap_or("");
        return format!("{protocol}://{host}{path}");
    }
    source.to_owned()
}

impl Info {
    fn describe(&mut self, source: &str, selected: Option<(&str, u64)>, saved: Option<&Path>) {
        let display = display_source(source);
        if let Some((name, bytes)) = selected {
            // The graph sees only a private range endpoint. Its secret must
            // never appear in a window title or an exported report.
            self.title = name.to_owned();
            self.location = display;
            let is_local = crate::media::is_archive(source);
            let kind = if is_local {
                "Archive"
            } else if crate::media::is_torrent(source) {
                "Torrent"
            } else {
                "Download"
            };
            self.details
                .retain(|(name, _)| !matches!(name.as_str(), "Size" | "Type" | "Created"));
            self.details.insert(0, ("Source".into(), kind.into()));
            if bytes > 0 {
                self.details.insert(
                    1,
                    (
                        "Size".into(),
                        format!("{} ({bytes} bytes)", crate::media::size_label(bytes)),
                    ),
                );
            }
            if let Some(path) = saved.filter(|p| p.is_file()) {
                if !self.files.contains(&path.to_path_buf()) {
                    self.files.insert(0, path.into());
                }
                self.details
                    .push(("Saved file".into(), path.display().to_string()));
            }
        } else {
            let display = display.trim_end_matches(['/', '\\']);
            if let Some((parent, name)) = display.rsplit_once(['/', '\\']) {
                self.title = name.into();
                self.location = if parent.ends_with(':') {
                    format!("{parent}\\")
                } else {
                    parent.into()
                };
            } else {
                self.title = display.into();
            }
        }
    }

    pub fn playlist(path: PathBuf) -> Result<Self, String> {
        if !path.is_file() {
            return Err("This playlist item has no local file to inspect.".into());
        }
        let mut info = Self::default();
        info.describe(&path.to_string_lossy(), None, None);
        info.files.push(path);
        Ok(info)
    }
}

/// The original MediaInfo "Save As" format is UTF-16LE with a BOM.
pub fn save_report(path: &Path, text: &str) -> Result<(), String> {
    let bytes: Vec<u8> = std::iter::once(0xfeff)
        .chain(text.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

#[cfg(feature = "native")]
pub use native::{current, media_info, menu_summary};

#[cfg(feature = "native")]
mod native {
    use super::*;
    use crate::backend::label;
    use std::{ffi::c_void, os::windows::ffi::OsStrExt, ptr};

    unsafe extern "C" {
        fn mpc_menu_summary(ctx: *mut c_void, visit: unsafe extern "C" fn(*mut c_void, *const u16));
        fn mpc_file_info(
            ctx: *mut c_void,
            field: unsafe extern "C" fn(*mut c_void, i32, *const u16, *const u16),
            resource: unsafe extern "C" fn(
                *mut c_void,
                *const u16,
                *const u16,
                *const u16,
                *const u8,
                usize,
            ),
        ) -> i32;
        fn mpc_media_info(
            path: *const u16,
            ctx: *mut c_void,
            visit: unsafe extern "C" fn(*mut c_void, *const u16),
        ) -> i32;
    }

    pub fn menu_summary() -> String {
        unsafe extern "C" fn visit(ctx: *mut c_void, text: *const u16) {
            // The native string remains valid for this synchronous callback.
            unsafe { *ctx.cast::<String>() = label(text) };
        }
        let mut result = String::new();
        unsafe { mpc_menu_summary(ptr::from_mut(&mut result).cast(), visit) };
        result
    }

    pub fn current(
        source: &str,
        selected: Option<(&str, u64)>,
        saved: Option<&Path>,
    ) -> Result<Info, String> {
        unsafe extern "C" fn field(
            ctx: *mut c_void,
            group: i32,
            name: *const u16,
            value: *const u16,
        ) {
            // SAFETY: the synchronous caller owns the Info for the entire visit,
            // and both strings are NUL-terminated for this callback.
            let (info, name, value) =
                unsafe { (&mut *ctx.cast::<Info>(), label(name), label(value)) };
            match group {
                0 => info.details.push((name, value)),
                1 => info.clip.push((name, value)),
                2 => {
                    let path = PathBuf::from(value);
                    if !info.files.contains(&path) {
                        info.files.push(path);
                    }
                }
                3 => info.title = value,
                _ => {}
            }
        }
        unsafe extern "C" fn resource(
            ctx: *mut c_void,
            name: *const u16,
            description: *const u16,
            mime: *const u16,
            data: *const u8,
            len: usize,
        ) {
            // SAFETY: bytes belong to the native resource collector until this
            // callback returns. Retain an independent copy, including empty files.
            unsafe {
                let bytes = if data.is_null() || len == 0 {
                    &[]
                } else {
                    std::slice::from_raw_parts(data, len)
                };
                (*ctx.cast::<Info>()).resources.push(Resource {
                    name: label(name),
                    description: label(description),
                    mime: label(mime),
                    data: Arc::from(bytes),
                });
            }
        }
        let mut info = Info::default();
        if unsafe { mpc_file_info(ptr::from_mut(&mut info).cast(), field, resource) } == 0 {
            return Err("File properties are available for an open file or DVD.".into());
        }
        let graph_path = std::mem::take(&mut info.title);
        let origin = if selected.is_some() || graph_path.is_empty() || crate::media::http(source) {
            source
        } else {
            &graph_path
        };
        info.describe(origin, selected, saved);
        Ok(info)
    }

    pub fn media_info(path: &Path) -> Result<String, String> {
        unsafe extern "C" fn visit(ctx: *mut c_void, text: *const u16) {
            // SAFETY: MediaInfo retains its text until the synchronous visit completes.
            unsafe {
                *ctx.cast::<String>() = label(text);
            }
        }
        let mut path: Vec<_> = path.as_os_str().encode_wide().collect();
        if path.contains(&0) {
            return Err("Invalid filename.".into());
        }
        path.push(0);
        let mut result = String::new();
        if unsafe { mpc_media_info(path.as_ptr(), ptr::from_mut(&mut result).cast(), visit) } == 0 {
            Err("MediaInfo could not read this file.".into())
        } else {
            Ok(result)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stream_properties_do_not_show_credentials_or_tracking_tokens() {
        let mut info = Info::default();
        info.describe(
            "https://name:secret@example.org/film.mp4?token=abc#time",
            Some(("film.mp4", 125)),
            None,
        );
        assert_eq!(info.location, "https://example.org/film.mp4");
        assert_eq!(info.title, "film.mp4");
        assert!(info.details[1].1.contains("125 bytes"));
        assert!(info.resources.is_empty() && info.clip.is_empty());
        assert_eq!(display_source("magnet:?xt=abc"), "Magnet link");
    }
    #[test]
    fn playlist_report_preserves_utf16_and_root_directory() {
        let mut info = Info::default();
        info.describe(r"D:\film.mkv", None, None);
        assert_eq!(info.location, r"D:\");
        let path = std::env::temp_dir().join(format!("mpc-report-test-{}.txt", std::process::id()));
        save_report(&path, "A🌊").unwrap();
        assert_eq!(
            std::fs::read(&path).unwrap(),
            [255, 254, 65, 0, 60, 216, 10, 223]
        );
        assert_eq!(Info::playlist(path.clone()).unwrap().files, [path.clone()]);
        std::fs::remove_file(&path).unwrap();
        assert!(Info::playlist(path).is_err());
    }
}
