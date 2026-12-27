use mpc_preferences::{Page, Setting, Value};
use mpc_stream::{DEFAULT_CONNECTIONS, MAX_CONNECTIONS};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Downloads {
    pub connections: usize,
    pub folder: PathBuf,
}
impl Default for Downloads {
    fn default() -> Self {
        Self {
            connections: DEFAULT_CONNECTIONS,
            folder: dirs::download_dir()
                .or_else(dirs::home_dir)
                .unwrap_or_else(std::env::temp_dir)
                .join(crate::APP_NAME),
        }
    }
}
impl Downloads {
    pub fn load(path: &Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok())
            .filter(|s| (1..=MAX_CONNECTIONS).contains(&s.connections) && s.folder.is_absolute())
            .unwrap_or_default()
    }
    pub fn change(&mut self, path: &Path, id: &str, v: Value) -> Result<(), String> {
        let mut next = self.clone();
        match (id, v) {
            ("http.connections", Value::Int(n)) if (1..=MAX_CONNECTIONS as i64).contains(&n) => {
                next.connections = n as usize
            }
            ("http.folder", Value::Text(s)) if Path::new(s.trim()).is_absolute() => {
                next.folder = s.trim().into()
            }
            ("http.connections", _) => {
                return Err(format!("Enter 1 to {MAX_CONNECTIONS} connections."));
            }
            _ => return Err("Enter an absolute download folder path.".into()),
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
    pub fn options(&self) -> [Setting; 2] {
        let row = |id: &str, label: &str, description: &str, value, default| Setting {
            id: id.into(),
            page: Page::Playback,
            group: "Downloads".into(),
            label: label.into(),
            description: description.into(),
            value,
            default,
            choices: vec![],
            unavailable: None,
        };
        [
            row(
                "http.connections",
                "HTTP range connections",
                &format!("1 to {MAX_CONNECTIONS} per download. Changes apply to the next link."),
                Value::Int(self.connections as i64),
                Value::Int(DEFAULT_CONNECTIONS as i64),
            ),
            row(
                "http.folder",
                "Download folder",
                "Completed HTTP files are saved here.",
                Value::Text(self.folder.display().to_string()),
                Value::Text(Self::default().folder.display().to_string()),
            ),
        ]
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
