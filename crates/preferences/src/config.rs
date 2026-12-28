//! Shared, locked transactions for the user configuration document.
use serde::{Serialize, de::DeserializeOwned};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

pub type Native = BTreeMap<String, BTreeMap<String, String>>;
pub type NativeChange = (String, String, Option<String>);

/// Explicit overrides win; a portable executable with an adjacent INI keeps
/// using the legacy profile. An override is a directory, not a file name.
pub fn config_path() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("MPC_REDUX_CONFIG_DIR").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(dir).join("config.toml"));
    }
    if std::env::current_exe()
        .ok()
        .is_some_and(|p| p.with_extension("ini").is_file())
    {
        return None;
    }
    std::env::var_os("USERPROFILE")
        .filter(|v| !v.is_empty())
        .map(|p| PathBuf::from(p).join(".mpc-redux").join("config.toml"))
}

/// Location of a JSON source for the initial import. Explicit test overrides
/// are self-contained and never import the real user's LOCALAPPDATA profile.
pub fn legacy_path(name: &str) -> PathBuf {
    if let Some(dir) = std::env::var_os("MPC_REDUX_CONFIG_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(dir).join(name);
    }
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
        .join("MPC-REDUX")
        .join(name)
}

fn invalid(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

fn transaction<T>(
    path: &Path,
    operation: impl FnOnce(&mut toml::Table) -> io::Result<(T, bool)>,
) -> io::Result<T> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let lock_path = path.with_extension("lock");
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)?;
    lock.lock()?;
    let mut doc: toml::Table = match fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text).map_err(invalid)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => toml::Table::new(),
        Err(e) => return Err(e),
    };
    if let Some(version) = doc.get("version") {
        if version.as_integer() != Some(1) {
            return Err(invalid("unsupported config version"));
        }
    }
    let (result, dirty) = operation(&mut doc)?;
    if dirty {
        doc.insert("version".into(), toml::Value::Integer(1));
        let text = toml::to_string_pretty(&doc).map_err(invalid)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(text.as_bytes())?;
        file.flush()?;
        file.as_file().sync_all()?;
        file.persist(path).map_err(|e| e.error)?;
    }
    Ok(result)
}

pub fn read<T: DeserializeOwned>(path: &Path, key: &str) -> io::Result<Option<T>> {
    transaction(path, |doc| {
        let value = doc
            .get(key)
            .cloned()
            .map(|v| v.try_into().map_err(invalid))
            .transpose()?;
        Ok((value, false))
    })
}

pub fn write<T: Serialize>(path: &Path, key: &str, value: &T) -> io::Result<()> {
    let value = toml::Value::try_from(value).map_err(invalid)?;
    transaction(path, |doc| {
        doc.insert(key.into(), value);
        Ok(((), true))
    })
}

pub fn write_if_missing<T: Serialize>(path: &Path, key: &str, value: &T) -> io::Result<()> {
    let value = toml::Value::try_from(value).map_err(invalid)?;
    transaction(path, |doc| {
        if doc.contains_key(key) {
            Ok(((), false))
        } else {
            doc.insert(key.into(), value);
            Ok(((), true))
        }
    })
}

/// Do not replace an unreadable legacy namespace with a default value.
pub fn write_after_import<T: Serialize + DeserializeOwned>(
    path: &Path,
    key: &str,
    value: &T,
    legacy: &Path,
) -> io::Result<()> {
    let value = toml::Value::try_from(value).map_err(invalid)?;
    transaction(path, |doc| {
        if !doc.contains_key(key) {
            match fs::read(legacy) {
                Ok(bytes) => {
                    let old: T = serde_json::from_slice(&bytes).map_err(invalid)?;
                    let _ = toml::Value::try_from(old).map_err(invalid)?;
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
        doc.insert(key.into(), value);
        Ok(((), true))
    })
}

/// Import a legacy JSON value once, while holding the same lock used by all
/// writers. Malformed or unreadable sources are never replaced by defaults.
pub fn read_or_import<T: DeserializeOwned + Serialize>(
    path: &Path,
    key: &str,
    legacy: &Path,
) -> io::Result<Option<T>> {
    transaction(path, |doc| {
        if let Some(value) = doc.get(key) {
            return Ok((Some(value.clone().try_into().map_err(invalid)?), false));
        }
        let bytes = match fs::read(legacy) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((None, false)),
            Err(e) => return Err(e),
        };
        let value: T = serde_json::from_slice(&bytes).map_err(invalid)?;
        doc.insert(key.into(), toml::Value::try_from(&value).map_err(invalid)?);
        Ok((Some(value), true))
    })
}

pub fn read_native(path: &Path) -> io::Result<Native> {
    let mut native: Native = read(path, "native")?.unwrap_or_default();
    native.retain(|section, _| !secret_section(section));
    Ok(native)
}

fn secret_section(section: &str) -> bool {
    let section = section.to_ascii_lowercase();
    section == "logins"
        || section.starts_with("logins\\")
        || section == "onlineservices\\youtubecache"
        || section.starts_with("onlineservices\\youtubecache\\")
}

/// Apply only changed keys, preserving updates to other keys and namespaces.
pub fn update_native(path: &Path, changes: &[NativeChange]) -> io::Result<()> {
    transaction(path, |doc| {
        let mut native: Native = doc
            .get("native")
            .cloned()
            .map(|v| v.try_into().map_err(invalid))
            .transpose()?
            .unwrap_or_default();
        for (section, key, value) in changes {
            if secret_section(section) {
                continue;
            }
            if let Some(value) = value {
                native
                    .entry(section.clone())
                    .or_default()
                    .insert(key.clone(), value.clone());
            } else if let Some(entries) = native.get_mut(section) {
                entries.remove(key);
                if entries.is_empty() {
                    native.remove(section);
                }
            }
        }
        doc.insert(
            "native".into(),
            toml::Value::try_from(native).map_err(invalid)?,
        );
        Ok(((), !changes.is_empty()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_updates_preserve_other_tables_and_quote_names() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        write(&path, "appearance", &BTreeMap::from([("palette", "dark")])).unwrap();
        update_native(
            &path,
            &[
                ("a.b\\雪".into(), "x\"y".into(), Some("é".into())),
                ("Logins".into(), "user".into(), Some("secret".into())),
            ],
        )
        .unwrap();
        assert_eq!(read_native(&path).unwrap()["a.b\\雪"]["x\"y"], "é");
        assert!(!fs::read_to_string(&path).unwrap().contains("secret"));
        assert_eq!(
            read::<BTreeMap<String, String>>(&path, "appearance")
                .unwrap()
                .unwrap()["palette"],
            "dark"
        );
        update_native(&path, &[("a.b\\雪".into(), "x\"y".into(), None)]).unwrap();
        assert!(read_native(&path).unwrap().is_empty());
    }

    #[test]
    fn invalid_and_future_files_are_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        for contents in ["[broken", "version = 99\n"] {
            fs::write(&path, contents).unwrap();
            assert!(write(&path, "test", &"changed").is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), contents);
        }
    }

    #[test]
    fn concurrent_transactions_keep_distinct_updates() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::thread::scope(|scope| {
            for i in 0..12 {
                let path = path.clone();
                scope.spawn(move || {
                    update_native(
                        &path,
                        &[("section".into(), i.to_string(), Some(i.to_string()))],
                    )
                    .unwrap()
                });
            }
        });
        assert_eq!(read_native(&path).unwrap()["section"].len(), 12);
    }

    #[test]
    fn import_is_once_only_and_invalid_source_is_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let legacy = dir.path().join("old.json");
        fs::write(&legacy, "{").unwrap();
        assert!(read_or_import::<BTreeMap<String, String>>(&path, "preferences", &legacy).is_err());
        assert!(
            write_after_import(
                &path,
                "preferences",
                &BTreeMap::from([("palette".to_string(), "default".to_string())]),
                &legacy
            )
            .is_err()
        );
        assert!(!path.exists());
        fs::write(&legacy, r#"{"palette":"first"}"#).unwrap();
        assert_eq!(
            read_or_import::<BTreeMap<String, String>>(&path, "preferences", &legacy)
                .unwrap()
                .unwrap()["palette"],
            "first"
        );
        fs::write(&legacy, r#"{"palette":"second"}"#).unwrap();
        assert_eq!(
            read_or_import::<BTreeMap<String, String>>(&path, "preferences", &legacy)
                .unwrap()
                .unwrap()["palette"],
            "first"
        );
    }

    #[test]
    fn appearance_round_trips_in_shared_document() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut prefs = crate::Preferences::default();
        prefs.appearance.palette = "canopy".into();
        prefs.appearance.seek_previews = false;
        prefs.save(&path).unwrap();
        update_native(
            &path,
            &[("section".into(), "key".into(), Some("value".into()))],
        )
        .unwrap();
        let restored = crate::Preferences::load_with_timeline(&path, true, true);
        assert!(!restored.appearance.seek_previews);
        assert_eq!(restored.appearance.palette, "canopy");
        assert_eq!(read_native(&path).unwrap()["section"]["key"], "value");
    }

    #[test]
    fn appearance_json_import_keeps_partial_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let legacy = dir.path().join("appearance.json");
        fs::write(
            &legacy,
            r#"{"appearance":{"palette":"canopy","seek_previews":false},"page":"Playback"}"#,
        )
        .unwrap();
        let _: serde_json::Value = read_or_import(&path, "preferences", &legacy)
            .unwrap()
            .unwrap();
        let value: serde_json::Value = read(&path, "preferences").unwrap().unwrap();
        assert_eq!(value["appearance"]["seek_previews"], false);
        assert!(value["appearance"].get("chapter_markers").is_none());
        assert!(legacy.exists());
    }
}
