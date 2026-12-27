use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

pub const EXECUTABLE: &str = "MPC-REDUX.exe";
// No directory walks. Player settings, test media and unrelated builds must
// never enter the archive, even if they live alongside the executable.
pub const FILES: &[&str] = &[
    EXECUTABLE,
    "MPC-BE-LICENSE.txt",
    "fonts/Geist/OFL.txt",
    "fonts/JetBrainsMono/OFL.txt",
    "fonts/JetBrainsMono/Nerd-Fonts-LICENSE.txt",
];

pub const COMPRESSION_LEVEL: i32 = 9;

#[cfg(windows)]
pub mod shortcut;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub product: String,
    pub version: String,
    pub compression_level: i32,
    pub archive_sha256: String,
    pub total_bytes: u64,
    pub items: Vec<Item>,
}

pub fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}
pub fn file_digest(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    let mut buf = [0; 131072];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hex::encode(hash.finalize()))
}

fn ordinary(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !metadata.file_type().is_symlink() && (metadata.is_file() || metadata.is_dir())
}

fn inventory(root: &Path) -> Result<Vec<Item>> {
    FILES
        .iter()
        .map(|&name| {
            let mut path = root.to_owned();
            for component in name.split('/') {
                path.push(component);
                let metadata = fs::symlink_metadata(&path).with_context(|| {
                    format!("Missing release file or folder: {}", path.display())
                })?;
                ensure!(ordinary(&metadata), "Unsupported link: {}", path.display());
            }
            let metadata = path.metadata()?;
            ensure!(
                metadata.is_file() && metadata.len() > 0,
                "Invalid release file: {name}"
            );
            Ok(Item {
                path: name.into(),
                size: metadata.len(),
                sha256: file_digest(&path)?,
            })
        })
        .collect()
}

pub fn pack(release: &Path, archive: &Path, manifest_path: &Path) -> Result<Manifest> {
    let root = release.canonicalize()?;
    let items = inventory(&root)?;
    // Hash and verify each source file again after streaming the archive.
    let encoder = zstd::Encoder::new(File::create(archive)?, COMPRESSION_LEVEL)?;
    let mut tar = tar::Builder::new(encoder);
    tar.mode(tar::HeaderMode::Deterministic);
    for item in &items {
        let path = root.join(&item.path);
        tar.append_path_with_name(path, &item.path)?;
    }
    tar.into_inner()?.finish()?.sync_all()?;
    let manifest = Manifest {
        product: "MPC-REDUX".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        compression_level: COMPRESSION_LEVEL,
        archive_sha256: file_digest(archive)?,
        total_bytes: items.iter().map(|i| i.size).sum(),
        items,
    };
    verify_tree(&root, &manifest)?;
    fs::write(manifest_path, serde_json::to_vec_pretty(&manifest)?)?;
    Ok(manifest)
}

pub fn verify_tree(root: &Path, manifest: &Manifest) -> Result<()> {
    ensure!(
        inventory(root)? == manifest.items,
        "Player or license files failed verification."
    );
    Ok(())
}

/// Unpack in a private disposable folder, without shortcuts or a player launch.
pub fn verify_payload(payload: &[u8], manifest: &Manifest) -> Result<()> {
    let work = tempfile::tempdir()?;
    let target = work.path().join("MPC-REDUX");
    install(
        payload,
        manifest,
        &target,
        &AtomicBool::new(false),
        |_, _| {},
    )?;
    verify_tree(&target, manifest)
}

/// Writes only into a private staging directory. A verified fresh install is
/// committed with one same-volume rename. Existing user data is never replaced.
pub fn install(
    payload: &[u8],
    manifest: &Manifest,
    destination: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64, u64),
) -> Result<()> {
    ensure!(
        digest(payload) == manifest.archive_sha256,
        "The installation package is damaged."
    );
    ensure!(
        destination.is_absolute() && destination.file_name().is_some(),
        "Enter a full folder path."
    );
    let parent = destination.parent().context("Invalid destination")?;
    ensure!(!cancel.load(Ordering::Relaxed), "Installation canceled.");
    fs::create_dir_all(parent).context("Could not create the installation folder")?;
    let parent = parent.canonicalize()?;
    let destination = parent.join(destination.file_name().unwrap());
    if destination.exists() {
        let metadata = fs::symlink_metadata(&destination)?;
        ensure!(
            ordinary(&metadata)
                && metadata.is_dir()
                && fs::read_dir(&destination)?.next().is_none(),
            "This folder is in use. Choose a new or empty folder."
        );
    }
    let staging = tempfile::Builder::new()
        .prefix(".mpc-redux-setup-")
        .tempdir_in(&parent)?;
    let root = staging.path().join("app");
    fs::create_dir(&root)?;
    // Even a modified manifest cannot supply a path. Resolve each exact
    // archive name against our fixed, ordered set before joining it.
    ensure!(
        manifest
            .items
            .iter()
            .map(|i| i.path.as_str())
            .eq(FILES.iter().copied()),
        "Invalid release manifest"
    );
    let mut seen = BTreeSet::new();
    let mut total = 0u64;
    let mut archive = tar::Archive::new(zstd::Decoder::new(payload)?);
    for entry in archive.entries()? {
        ensure!(!cancel.load(Ordering::Relaxed), "Installation canceled.");
        let mut entry = entry?;
        let name = entry.path_bytes();
        let item = manifest
            .items
            .iter()
            .find(|item| item.path.as_bytes() == name.as_ref())
            .context("Unexpected archive entry")?;
        ensure!(seen.insert(&item.path), "Duplicate archive entry");
        let target = root.join(&item.path);
        ensure!(
            entry.header().entry_type().is_file() && entry.size() == item.size,
            "Unsafe archive file"
        );
        fs::create_dir_all(target.parent().unwrap())?;
        let mut file = File::options().write(true).create_new(true).open(&target)?;
        let mut hash = Sha256::new();
        let mut buf = [0; 131072];
        loop {
            ensure!(!cancel.load(Ordering::Relaxed), "Installation canceled.");
            let n = entry.read(&mut buf)?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n])?;
            hash.update(&buf[..n]);
            total += n as u64;
            ensure!(
                total <= manifest.total_bytes,
                "Archive exceeds declared size"
            );
            progress(total, manifest.total_bytes);
        }
        file.sync_all()?;
        ensure!(
            hex::encode(hash.finalize()) == item.sha256,
            "Archive file hash mismatch"
        );
    }
    ensure!(
        seen.len() == FILES.len() && total == manifest.total_bytes,
        "Incomplete release archive"
    );
    ensure!(!cancel.load(Ordering::Relaxed), "Installation canceled.");
    // Empty-directory removal fails if another process has written into it.
    if destination.exists() {
        fs::remove_dir(&destination)?;
    }
    if let Err(error) = fs::rename(&root, &destination) {
        if !destination.exists() {
            let _ = fs::create_dir(&destination);
        }
        bail!("Could not finish installation. {error}");
    }
    progress(manifest.total_bytes, manifest.total_bytes);
    Ok(())
}
