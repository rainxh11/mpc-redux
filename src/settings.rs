use mpc_preferences::{Page, Setting, Value};
use mpc_stream::{DEFAULT_CONNECTIONS, MAX_CONNECTIONS};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const DEFAULT_ARCHIVE_SECONDS: usize = 60;
const MAX_ARCHIVE_SECONDS: usize = 3600;
const DEFAULT_ARCHIVE_CAP_MIB: usize = 512;
const MAX_ARCHIVE_CAP_MIB: usize = 4096;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Downloads {
    pub connections: usize,
    pub folder: PathBuf,
    pub torrent_folder: PathBuf,
    pub torrent_keep_hours: u32,
    pub torrent_limit_kib: u32,
    pub archive_seconds: usize,
    pub archive_cap_mib: usize,
}
impl Default for Downloads {
    fn default() -> Self {
        Self {
            connections: DEFAULT_CONNECTIONS,
            folder: dirs::download_dir()
                .or_else(dirs::home_dir)
                .unwrap_or_else(std::env::temp_dir)
                .join(crate::APP_NAME),
            torrent_folder: std::env::temp_dir(),
            torrent_keep_hours: mpc_stream::DEFAULT_KEEP_HOURS,
            torrent_limit_kib: 0,
            archive_seconds: DEFAULT_ARCHIVE_SECONDS,
            archive_cap_mib: DEFAULT_ARCHIVE_CAP_MIB,
        }
    }
}
impl Downloads {
    pub fn load(path: &Path) -> Self {
        let saved = if path.extension().is_some_and(|e| e == "toml") {
            match mpc_preferences::config::read_or_import(
                path,
                "downloads",
                &mpc_preferences::config::legacy_path("downloads.json"),
            ) {
                Ok(Some(settings)) => Some(settings),
                Ok(None) => None,
                Err(_) => None,
            }
        } else {
            std::fs::read(path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok())
        };
        let mut settings = saved
            .filter(|s| (1..=MAX_CONNECTIONS).contains(&s.connections) && s.folder.is_absolute())
            .unwrap_or_default();
        if !(1..=MAX_ARCHIVE_SECONDS).contains(&settings.archive_seconds) {
            settings.archive_seconds = DEFAULT_ARCHIVE_SECONDS;
        }
        if !(1..=MAX_ARCHIVE_CAP_MIB).contains(&settings.archive_cap_mib) {
            settings.archive_cap_mib = DEFAULT_ARCHIVE_CAP_MIB;
        }
        if !settings.torrent_folder.is_absolute() {
            settings.torrent_folder = std::env::temp_dir();
        }
        if settings.torrent_keep_hours > 8760 {
            settings.torrent_keep_hours = mpc_stream::DEFAULT_KEEP_HOURS;
        }
        if !matches!(settings.torrent_limit_kib, 0 | 16..=1048576) {
            settings.torrent_limit_kib = 0;
        }
        settings
    }
    pub fn torrent(&self) -> mpc_stream::TorrentOptions {
        mpc_stream::TorrentOptions {
            folder: self.torrent_folder.clone(),
            keep_hours: self.torrent_keep_hours,
            limit_kib: self.torrent_limit_kib,
        }
    }
    pub fn change(&mut self, path: &Path, id: &str, v: Value) -> Result<(), String> {
        let mut next = self.clone();
        match (id, v) {
            ("torrent.folder", Value::Text(s)) if Path::new(s.trim()).is_absolute() => {
                next.torrent_folder = s.trim().into()
            }
            ("torrent.folder", _) => return Err("Enter an absolute torrent folder path.".into()),
            ("torrent.keep_hours", Value::Int(n @ 0..=8760)) => next.torrent_keep_hours = n as u32,
            ("torrent.keep_hours", _) => return Err("Enter 0 to 8760 hours.".into()),
            ("torrent.limit_kib", Value::Int(n @ (0 | 16..=1048576))) => {
                next.torrent_limit_kib = n as u32
            }
            ("torrent.limit_kib", _) => {
                return Err("Enter 0 for unlimited or 16 to 1048576 KiB/s.".into());
            }
            ("http.connections", Value::Int(n)) if (1..=MAX_CONNECTIONS as i64).contains(&n) => {
                next.connections = n as usize
            }
            ("http.folder", Value::Text(s)) if Path::new(s.trim()).is_absolute() => {
                next.folder = s.trim().into()
            }
            ("archive.seconds", Value::Int(n)) if (1..=MAX_ARCHIVE_SECONDS as i64).contains(&n) => {
                next.archive_seconds = n as usize
            }
            ("archive.cap_mib", Value::Int(n)) if (1..=MAX_ARCHIVE_CAP_MIB as i64).contains(&n) => {
                next.archive_cap_mib = n as usize
            }
            ("archive.seconds", _) => {
                return Err(format!("Enter 1 to {MAX_ARCHIVE_SECONDS} seconds."));
            }
            ("archive.cap_mib", _) => return Err(format!("Enter 1 to {MAX_ARCHIVE_CAP_MIB} MiB.")),
            ("http.connections", _) => {
                return Err(format!("Enter 1 to {MAX_CONNECTIONS} connections."));
            }
            ("http.folder", _) => return Err("Enter an absolute download folder path.".into()),
            _ => return Err("Unknown setting.".into()),
        }
        if path.extension().is_some_and(|e| e == "toml") {
            mpc_preferences::config::write_after_import(
                path,
                "downloads",
                &next,
                &mpc_preferences::config::legacy_path("downloads.json"),
            )
            .map_err(|e| e.to_string())?;
            *self = next;
            return Ok(());
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let bytes = serde_json::to_vec_pretty(&next).map_err(|e| e.to_string())?;
        let temp = path.with_extension("tmp");
        std::fs::write(&temp, bytes)
            .and_then(|_| std::fs::rename(temp, path))
            .map_err(|e| e.to_string())?;
        *self = next;
        Ok(())
    }
    pub fn options(&self) -> [Setting; 7] {
        let row = |group: &str, id: &str, label: &str, description: &str, value, default| Setting {
            id: id.into(),
            page: Page::Playback,
            group: group.into(),
            label: label.into(),
            description: description.into(),
            value,
            default,
            choices: vec![],
            unavailable: None,
        };
        [
            row(
                "Downloads",
                "http.connections",
                "HTTP range connections",
                &format!("1 to {MAX_CONNECTIONS} per download. Changes apply to the next link."),
                Value::Int(self.connections as i64),
                Value::Int(DEFAULT_CONNECTIONS as i64),
            ),
            row(
                "Downloads",
                "http.folder",
                "Download folder",
                "Completed HTTP files are saved here.",
                Value::Text(self.folder.display().to_string()),
                Value::Text(Self::default().folder.display().to_string()),
            ),
            row(
                "Torrents",
                "torrent.folder",
                "Torrent temporary folder",
                "Reopen a torrent or its magnet to resume verified pieces from this folder.",
                Value::Text(self.torrent_folder.display().to_string()),
                Value::Text(std::env::temp_dir().display().to_string()),
            ),
            row(
                "Torrents",
                "torrent.keep_hours",
                "Keep temporary files (hours)",
                "After closing a torrent, keep its files for up to 8760 hours. Use 0 to delete on close.",
                Value::Int(self.torrent_keep_hours.into()),
                Value::Int(mpc_stream::DEFAULT_KEEP_HOURS.into()),
            ),
            row(
                "Torrents",
                "torrent.limit_kib",
                "Download speed limit (KiB/s)",
                "Applies to active and future torrents. Use 0 for unlimited or enter 16 to 1048576.",
                Value::Int(self.torrent_limit_kib.into()),
                Value::Int(0),
            ),
            row(
                "Archive playback",
                "archive.seconds",
                "Buffer duration (seconds)",
                &format!(
                    "Target 1 to {MAX_ARCHIVE_SECONDS} seconds at the total bitrate, up to the RAM limit."
                ),
                Value::Int(self.archive_seconds as i64),
                Value::Int(DEFAULT_ARCHIVE_SECONDS as i64),
            ),
            row(
                "Archive playback",
                "archive.cap_mib",
                "Buffer RAM limit (MiB)",
                &format!("Set a limit of 1 to {MAX_ARCHIVE_CAP_MIB} MiB for ZIP and RAR video."),
                Value::Int(self.archive_cap_mib as i64),
                Value::Int(DEFAULT_ARCHIVE_CAP_MIB as i64),
            ),
        ]
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloads_share_toml_with_native_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        mpc_preferences::config::update_native(
            &path,
            &[("Settings".into(), "key".into(), Some("value".into()))],
        )
        .unwrap();
        let mut settings = Downloads::default();
        settings
            .change(&path, "http.connections", Value::Int(3))
            .unwrap();
        assert_eq!(Downloads::load(&path).connections, 3);
        assert_eq!(
            mpc_preferences::config::read_native(&path).unwrap()["Settings"]["key"],
            "value"
        );
    }

    #[test]
    fn torrent_preferences_are_independent_and_persist() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut cfg = Downloads::default();
        let folder = dir.path().join("Temporary files");
        for (id, value) in [
            ("torrent.folder", Value::Text(folder.display().to_string())),
            ("torrent.keep_hours", Value::Int(72)),
            ("torrent.limit_kib", Value::Int(512)),
        ] {
            cfg.change(&path, id, value).unwrap();
        }
        let saved = Downloads::load(&path);
        assert_eq!(saved.torrent().folder, folder);
        assert_eq!(saved.torrent_keep_hours, 72);
        assert_eq!(saved.torrent_limit_kib, 512);
        assert_eq!(saved.folder, Downloads::default().folder);
        for (id, value) in [
            ("torrent.folder", Value::Text("relative".into())),
            ("torrent.keep_hours", Value::Int(-1)),
            ("torrent.keep_hours", Value::Int(8761)),
            ("torrent.limit_kib", Value::Int(15)),
            ("torrent.limit_kib", Value::Int(1048577)),
        ] {
            assert!(cfg.change(&path, id, value).is_err());
        }
        assert_eq!(Downloads::load(&path), saved);
    }

    #[test]
    fn archive_defaults_preserve_existing_download_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("downloads.json");
        let mut old = serde_json::json!({"connections": 3, "folder": dir.path()});
        std::fs::write(&path, old.to_string()).unwrap();
        let cfg = Downloads::load(&path);
        assert_eq!(cfg.connections, 3);
        assert_eq!(cfg.folder, dir.path());
        assert_eq!((cfg.archive_seconds, cfg.archive_cap_mib), (60, 512));

        old["archive_seconds"] = 0.into();
        old["archive_cap_mib"] = 4097.into();
        std::fs::write(&path, old.to_string()).unwrap();
        assert_eq!(Downloads::load(&path), cfg);
    }

    #[test]
    fn archive_options_validate_persist_and_reset() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("downloads.json");
        let mut cfg = Downloads::default();
        for (id, default, max) in [
            ("archive.seconds", 60, 3600),
            ("archive.cap_mib", 512, 4096),
        ] {
            for n in [1, max] {
                cfg.change(&path, id, Value::Int(n)).unwrap();
                let loaded = Downloads::load(&path);
                let row = loaded.options().into_iter().find(|s| s.id == id).unwrap();
                assert_eq!(row.page, Page::Playback);
                assert_eq!(row.group, "Archive playback");
                assert_eq!(row.value, Value::Int(n));
                assert_eq!(row.default, Value::Int(default));
                for invalid in [-1, 0, max + 1, i64::MAX] {
                    assert!(cfg.change(&path, id, Value::Int(invalid)).is_err());
                }
                assert_eq!(cfg, loaded);
                assert_eq!(Downloads::load(&path), loaded);
                cfg.change(&path, id, row.default).unwrap();
                assert_eq!(Downloads::load(&path), Downloads::default());
            }
        }
    }

    #[test]
    fn settings_connection_limits_and_persistence() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("downloads.json");
        let mut cfg = Downloads::load(&path);
        assert_eq!(cfg.connections, 8);
        for n in [-1, 0, 33] {
            assert!(
                cfg.change(&path, "http.connections", Value::Int(n))
                    .is_err()
            );
        }
        cfg.change(&path, "http.connections", Value::Int(3))
            .unwrap();
        assert!(
            cfg.change(&path, "http.folder", Value::Text("relative".into()))
                .is_err()
        );
        cfg.change(
            &path,
            "http.folder",
            Value::Text(dir.path().display().to_string()),
        )
        .unwrap();
        assert_eq!(Downloads::load(&path), cfg);
        assert_eq!(cfg.options()[0].default, Value::Int(8));
    }
}
