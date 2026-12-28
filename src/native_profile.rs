//! C ABI for the native profile map. All strings crossing the ABI are UTF-16.
use mpc_preferences::config::{self, Native, NativeChange};
use std::{ffi::c_void, path::PathBuf, ptr};

struct Profile {
    path: PathBuf,
    original: Native,
    current: Native,
    writable: bool,
}

type Visit = unsafe extern "C" fn(*mut c_void, *const u16, *const u16, *const u16);

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

// Only pointers provided by the native caller are dereferenced, and never retained.
unsafe fn string(value: *const u16) -> Option<String> {
    if value.is_null() {
        return None;
    }
    let mut len = 0;
    while unsafe { *value.add(len) } != 0 {
        len += 1;
    }
    String::from_utf16(unsafe { std::slice::from_raw_parts(value, len) }).ok()
}

// Profile sections used for remembered passwords and cached online credentials
// are never copied. Also reject explicitly secret-named values and URLs carrying
// user information or query parameters, which can contain arbitrary tokens.
fn allowed(section: &str, key: &str, value: &str) -> bool {
    let section = section.to_lowercase();
    let key = key.to_lowercase();
    if section == "logins"
        || section.starts_with("logins\\")
        || section == "onlineservices\\youtubecache"
        || [
            "password",
            "passwd",
            "secret",
            "credential",
            "token",
            "apikey",
            "api_key",
            "api-key",
        ]
        .iter()
        .any(|x| section.contains(x) || key.contains(x))
    {
        return false;
    }
    let lower = value.to_lowercase();
    if let Some(start) = lower.find("://") {
        let url = &value[start + 3..];
        let authority = url.split(['/', '?', '#']).next().unwrap_or("");
        if authority.contains('@') || url.contains('?') {
            return false;
        }
    }
    true
}

fn changes(original: &Native, current: &Native) -> Vec<NativeChange> {
    let mut result = Vec::new();
    for (section, entries) in original {
        for key in entries.keys() {
            if !current.get(section).is_some_and(|e| e.contains_key(key)) {
                result.push((section.clone(), key.clone(), None));
            }
        }
    }
    for (section, entries) in current {
        for (key, value) in entries {
            if original.get(section).and_then(|e| e.get(key)) != Some(value) {
                result.push((section.clone(), key.clone(), Some(value.clone())));
            }
        }
    }
    result
}

fn open_path(path: PathBuf) -> Profile {
    let (original, writable) = match config::read_native(&path) {
        Ok(map) => (map, true),
        Err(_) => (Native::new(), false),
    };
    Profile {
        path,
        current: original.clone(),
        original,
        writable,
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn mpc_native_profile_enabled() -> i32 {
    std::panic::catch_unwind(|| i32::from(config::config_path().is_some())).unwrap_or(1)
}

/// Returns null only for portable mode (or an allocation/panic failure).
/// An unreadable config uses a read-only session and is never overwritten.
#[unsafe(no_mangle)]
unsafe extern "C" fn mpc_native_profile_open() -> *mut c_void {
    std::panic::catch_unwind(|| {
        let path = config::config_path()?;
        Some(Box::into_raw(Box::new(open_path(path))) as *mut c_void)
    })
    .ok()
    .flatten()
    .unwrap_or(ptr::null_mut())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn mpc_native_profile_close(handle: *mut c_void) {
    if !handle.is_null() {
        drop(unsafe { Box::from_raw(handle.cast::<Profile>()) });
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn mpc_native_profile_visit(
    handle: *mut c_void,
    context: *mut c_void,
    visit: Option<Visit>,
) -> i32 {
    std::panic::catch_unwind(|| {
        let (Some(profile), Some(visit)) = (unsafe { handle.cast::<Profile>().as_ref() }, visit)
        else {
            return 0;
        };
        for (section, entries) in &profile.current {
            let section = wide(section);
            for (key, value) in entries {
                if !allowed(
                    &String::from_utf16_lossy(&section[..section.len() - 1]),
                    key,
                    value,
                ) {
                    continue;
                }
                unsafe {
                    visit(
                        context,
                        section.as_ptr(),
                        wide(key).as_ptr(),
                        wide(value).as_ptr(),
                    );
                }
            }
        }
        1
    })
    .unwrap_or(0)
}

/// Replace the working snapshot before visiting the caller's map with `set`.
#[unsafe(no_mangle)]
unsafe extern "C" fn mpc_native_profile_clear(handle: *mut c_void) -> i32 {
    match unsafe { handle.cast::<Profile>().as_mut() } {
        Some(p) => {
            p.current.clear();
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn mpc_native_profile_set(
    handle: *mut c_void,
    section: *const u16,
    key: *const u16,
    value: *const u16,
) -> i32 {
    std::panic::catch_unwind(|| {
        let Some(p) = (unsafe { handle.cast::<Profile>().as_mut() }) else {
            return 0;
        };
        let (Some(section), Some(key), Some(value)) =
            (unsafe { string(section) }, unsafe { string(key) }, unsafe {
                string(value)
            })
        else {
            return 0;
        };
        if section.is_empty() || key.is_empty() {
            return 0;
        }
        if allowed(&section, &key, &value) {
            p.current.entry(section).or_default().insert(key, value);
        }
        1
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn mpc_native_profile_flush(handle: *mut c_void) -> i32 {
    std::panic::catch_unwind(|| {
        let Some(p) = (unsafe { handle.cast::<Profile>().as_mut() }) else {
            return 0;
        };
        if !p.writable {
            return 0;
        }
        if config::update_native(&p.path, &changes(&p.original, &p.current)).is_err() {
            return 0;
        }
        p.original = p.current.clone();
        1
    })
    .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn malformed_config_remains_untouched_and_flush_fails() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "not valid = [").unwrap();
        let mut profile = open_path(path.clone());
        profile
            .current
            .entry("settings".into())
            .or_default()
            .insert("volume".into(), "80".into());
        assert_eq!(
            unsafe { mpc_native_profile_flush((&mut profile as *mut Profile).cast()) },
            0
        );
        assert_eq!(std::fs::read_to_string(path).unwrap(), "not valid = [");
    }
    #[test]
    fn excludes_credential_sections_keys_and_urls() {
        assert!(!allowed("Logins", "alice", "encrypted"));
        assert!(!allowed("OnlineServices\\YoutubeCache", "alice", "value"));
        assert!(!allowed("network", "API_Key", "value"));
        assert!(!allowed(
            "recent",
            "item",
            "https://user:pass@example.test/a"
        ));
        assert!(!allowed("recent", "item", "https://example.test/a?token=x"));
        assert!(allowed("Settings", "Volume", "80"));
    }
    #[test]
    fn changes_include_deletions_and_only_modified_values() {
        let old = Native::from([(
            String::from("a"),
            [("x".into(), "one".into()), ("y".into(), "two".into())].into(),
        )]);
        let new = Native::from([(
            String::from("a"),
            [("x".into(), "one".into()), ("z".into(), "三".into())].into(),
        )]);
        assert_eq!(
            changes(&old, &new),
            vec![
                ("a".into(), "y".into(), None),
                ("a".into(), "z".into(), Some("三".into()))
            ]
        );
    }
    #[test]
    fn flush_preserves_other_namespaces_and_unmodified_native_keys() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        config::write(&path, "other", &"kept").unwrap();
        config::update_native(&path, &[("s".into(), "a".into(), Some("old".into()))]).unwrap();
        let original = config::read_native(&path).unwrap();
        let mut p = Profile {
            path: path.clone(),
            current: original.clone(),
            original,
            writable: true,
        };
        p.current
            .get_mut("s")
            .unwrap()
            .insert("a".into(), "new".into());
        config::update_native(
            &path,
            &[("s".into(), "concurrent".into(), Some("kept".into()))],
        )
        .unwrap();
        assert_eq!(
            unsafe { mpc_native_profile_flush((&mut p as *mut Profile).cast()) },
            1
        );
        assert_eq!(
            config::read::<String>(&path, "other").unwrap().as_deref(),
            Some("kept")
        );
        let result = config::read_native(&path).unwrap();
        assert_eq!(result["s"]["a"], "new");
        assert_eq!(result["s"]["concurrent"], "kept");
    }
}
