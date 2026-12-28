//! Only directories tied to the same BitTorrent info hash and bearing the
//! player's ownership marker may be resumed or expired. The marker stays
//! locked while rqbit owns the files, even across concurrent player instances.
use anyhow::{Context, ensure};
use std::{
    fs,
    io::{Read, Write},
    num::NonZeroU32,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

const PREFIX: &str = "mpc-stream-";
const MARKER: &str = ".mpc-redux-expiry";
pub const DEFAULT_KEEP_HOURS: u32 = 24;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TorrentOptions {
    pub folder: PathBuf,
    pub keep_hours: u32,
    pub limit_kib: u32,
}

impl Default for TorrentOptions {
    fn default() -> Self {
        Self {
            folder: std::env::temp_dir(),
            keep_hours: DEFAULT_KEEP_HOURS,
            limit_kib: 0,
        }
    }
}

impl TorrentOptions {
    pub(super) fn rate(&self) -> Option<NonZeroU32> {
        // rqbit requests whole 16 KiB blocks from its token bucket.
        NonZeroU32::new(self.limit_kib.saturating_mul(1024))
            .map(|rate| rate.max(NonZeroU32::new(16384).unwrap()))
    }
}

pub(super) struct CacheDir {
    path: PathBuf,
    marker: fs::File,
    pub keep_hours: u32,
}

fn ordinary(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        } // reparse point
    }
    !meta.is_symlink()
}

fn valid_hash(hash: &str) -> bool {
    hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

fn lock_owned(path: &Path, hash: &str) -> anyhow::Result<fs::File> {
    let dir = fs::symlink_metadata(path)?;
    ensure!(
        ordinary(&dir) && dir.is_dir(),
        "Invalid torrent cache directory"
    );
    let file = path.join(MARKER);
    let meta =
        fs::symlink_metadata(&file).context("Existing folder is not an MPC-REDUX torrent cache")?;
    ensure!(
        ordinary(&meta) && meta.is_file() && meta.len() == 40,
        "Invalid torrent cache marker"
    );
    let mut marker = fs::File::options().read(true).write(true).open(file)?;
    marker
        .try_lock()
        .context("This torrent is open in another player")?;
    let mut owner = [0; 40];
    marker.read_exact(&mut owner)?;
    ensure!(owner == hash.as_bytes(), "Torrent cache owner mismatch");
    Ok(marker)
}

impl CacheDir {
    pub fn open(options: &TorrentOptions, hash: &str) -> anyhow::Result<Self> {
        ensure!(valid_hash(hash), "Invalid torrent identifier");
        fs::create_dir_all(&options.folder).context("Cannot create torrent temporary folder")?;
        let path = options.folder.join(format!("{PREFIX}{hash}"));
        let marker = match fs::create_dir(&path) {
            Ok(()) => {
                let mut file = fs::File::create_new(path.join(MARKER))?;
                file.try_lock()?;
                file.write_all(hash.as_bytes())?;
                file.sync_data()?;
                file
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let file = lock_owned(&path, hash)?;
                if expired(&file, options.keep_hours, SystemTime::now()) {
                    // Keep the lock and ownership marker in place during cleanup.
                    for entry in fs::read_dir(&path)? {
                        let entry = entry?;
                        if entry.file_name() == MARKER {
                            continue;
                        }
                        if entry.file_type()?.is_dir() {
                            fs::remove_dir_all(entry.path())?;
                        } else {
                            fs::remove_file(entry.path())?;
                        }
                    }
                }
                file
            }
            Err(e) => return Err(e.into()),
        };
        marker.set_modified(SystemTime::now())?;
        Ok(Self {
            path,
            marker,
            keep_hours: options.keep_hours,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for CacheDir {
    fn drop(&mut self) {
        if self.keep_hours == 0 {
            let _ = fs::remove_dir_all(&self.path);
        } else {
            let _ = self.marker.set_modified(SystemTime::now());
        }
    }
}

fn expired(file: &fs::File, hours: u32, now: SystemTime) -> bool {
    hours == 0
        || file
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|stamp| {
                now.duration_since(stamp).unwrap_or_default()
                    >= Duration::from_secs(u64::from(hours) * 3600)
            })
}

pub(super) fn sweep(folder: &Path, hours: u32) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(hash) = name.to_str().and_then(|name| name.strip_prefix(PREFIX)) else {
            continue;
        };
        if valid_hash(hash)
            && let Ok(marker) = lock_owned(&entry.path(), hash)
            && expired(&marker, hours, SystemTime::now())
        {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const HASH: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn resume_and_expiry_only_touch_inactive_owned_directories() {
        let root = tempfile::tempdir().unwrap();
        let opts = TorrentOptions {
            folder: root.path().join("cache"),
            ..Default::default()
        };
        let live = CacheDir::open(&opts, HASH).unwrap();
        let path = live.path().to_owned();
        fs::write(path.join("movie"), "partial").unwrap();
        assert!(CacheDir::open(&opts, HASH).is_err());
        sweep(&opts.folder, 0);
        assert!(path.join("movie").exists());
        drop(live);
        let resumed = CacheDir::open(&opts, HASH).unwrap();
        assert_eq!(path, resumed.path());
        assert_eq!(fs::read(path.join("movie")).unwrap(), b"partial");
        drop(resumed);
        sweep(&opts.folder, 24);
        assert!(path.exists());
        let marker = fs::File::options()
            .write(true)
            .open(path.join(MARKER))
            .unwrap();
        marker
            .set_modified(SystemTime::now() - Duration::from_secs(86401))
            .unwrap();
        drop(marker);
        sweep(&opts.folder, 24);
        assert!(!path.exists());
        let mut live = CacheDir::open(&opts, HASH).unwrap();
        live.keep_hours = 0;
        drop(live);
        assert!(!path.exists());
        fs::create_dir(&path).unwrap();
        fs::write(path.join("personal"), "private").unwrap();
        assert!(CacheDir::open(&opts, HASH).is_err());
        sweep(&opts.folder, 0);
        assert!(path.join("personal").exists());
    }

    #[test]
    fn limiter_uses_bytes_and_zero_disables_it() {
        let mut opts = TorrentOptions::default();
        assert_eq!(opts.rate(), None);
        opts.limit_kib = 512;
        assert_eq!(opts.rate().unwrap().get(), 524288);
    }
}
