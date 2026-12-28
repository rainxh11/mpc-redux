use super::{Client, Error, JSON_LIMIT, archive::ZIP_LIMIT, fetch};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};
use tokio::sync::Mutex;

#[derive(Clone, Copy)]
pub(super) struct Policy {
    ttl: Duration,
    limit: usize,
}
pub(super) const SEARCH: Policy = Policy {
    ttl: Duration::from_secs(24 * 3600),
    limit: JSON_LIMIT,
};
pub(super) const LIST: Policy = Policy {
    ttl: Duration::from_secs(3600),
    limit: JSON_LIMIT,
};
pub(super) const DOWNLOAD: Policy = Policy {
    ttl: Duration::from_secs(7 * 24 * 3600),
    limit: ZIP_LIMIT,
};
const BUDGET: u64 = 128 * 1024 * 1024;

#[derive(Clone)]
pub(super) struct Cache {
    directory: PathBuf,
    namespace: [u8; 32],
    // Serialize misses for this client, rechecking disk after waiting behind a request.
    cooldown: Arc<Mutex<Option<Instant>>>,
}

impl Cache {
    pub(super) fn new(root: PathBuf, key: &str) -> Self {
        Self {
            directory: root.join("responses-v1"),
            namespace: Sha256::digest(key.as_bytes()).into(),
            cooldown: Arc::default(),
        }
    }
    fn path(&self, url: &str) -> PathBuf {
        let hash = Sha256::new()
            .chain_update(self.namespace)
            .chain_update(url)
            .finalize();
        use std::fmt::Write;
        let mut name = String::with_capacity(70);
        for byte in hash {
            write!(&mut name, "{byte:02x}").unwrap();
        }
        name.push_str(".cache");
        self.directory.join(name)
    }
}

impl Client {
    pub(super) async fn cached<T>(
        &self,
        request: reqwest::RequestBuilder,
        policy: Policy,
        parse: fn(Vec<u8>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let request = request.build().map_err(reqwest::Error::without_url)?;
        let path = self.cache.path(request.url().as_str());
        let mut cooldown = self.cache.cooldown.lock().await;
        let file = path.clone();
        if let Ok(Ok(bytes)) = tokio::task::spawn_blocking(move || read(&file, policy)).await
            && let Ok(value) = parse(bytes)
        {
            return Ok(value);
        }
        if let Some(wait) = cooldown.and_then(|until| until.checked_duration_since(Instant::now()))
        {
            return Err(Error::RateLimited {
                retry_after: Some(wait),
            });
        }
        let bytes = match fetch(&self.http, request, policy.limit).await {
            Err(Error::RateLimited { retry_after }) => {
                *cooldown =
                    Instant::now().checked_add(retry_after.unwrap_or(Duration::from_secs(60)));
                return Err(Error::RateLimited { retry_after });
            }
            result => result?,
        };
        let value = parse(bytes.clone())?;
        // A read-only or full cache should not lose a successful download.
        let _ = tokio::task::spawn_blocking(move || write(&path, &bytes, BUDGET)).await;
        Ok(value)
    }
}

fn read(path: &Path, policy: Policy) -> io::Result<Vec<u8>> {
    let file = fs::File::open(path)?;
    let age = file
        .metadata()?
        .modified()?
        .elapsed()
        .unwrap_or(Duration::MAX);
    if age >= policy.ttl {
        return Err(io::ErrorKind::NotFound.into());
    }
    let mut bytes = Vec::new();
    file.take(policy.limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > policy.limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

fn write(path: &Path, bytes: &[u8], budget: u64) -> io::Result<()> {
    let directory = path.parent().unwrap();
    fs::create_dir_all(directory)?;
    let mut tmp = tempfile::NamedTempFile::new_in(directory)?;
    tmp.write_all(bytes)?;
    tmp.persist(path)?;
    let mut entries = Vec::new();
    let mut total = 0u64;
    for entry in fs::read_dir(directory)?.flatten() {
        let name = entry.file_name();
        let Some(stem) = name.to_str().and_then(|n| n.strip_suffix(".cache")) else {
            continue;
        };
        if stem.len() != 64 || !stem.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        total = total.saturating_add(meta.len());
        entries.push((modified, entry.path(), meta.len()));
    }
    entries.sort_unstable();
    for (modified, old, size) in entries {
        if total <= budget && modified.elapsed().unwrap_or_default() < DOWNLOAD.ttl {
            break;
        }
        if fs::remove_file(old).is_ok() {
            total = total.saturating_sub(size);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_age_key_isolation_and_eviction() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::new(dir.path().into(), "one");
        let other = Cache::new(dir.path().into(), "two");
        let old = cache.path("movie");
        let new = cache.path("subtitle");
        assert_ne!(old, other.path("movie"));
        assert_ne!(old, new);
        write(&old, b"old", 6).unwrap();
        let unrelated = cache.directory.join("unrelated.cache");
        fs::write(&unrelated, b"keep").unwrap();
        let file = fs::File::options().write(true).open(&old).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(7200))
            .unwrap();
        drop(file);
        assert!(read(&old, LIST).is_err());
        assert_eq!(read(&old, SEARCH).unwrap(), b"old");
        write(&new, b"new!", 6).unwrap();
        assert!(!old.exists());
        assert_eq!(read(&new, LIST).unwrap(), b"new!");
        assert_eq!(fs::read(unrelated).unwrap(), b"keep");
    }
}
