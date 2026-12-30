//! Keep the filter inside the player so older updaters accept the portable ZIP.
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::Path,
    sync::OnceLock,
};
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

const FILTER: &[u8] = include_bytes!("../mpc-filters/MpcVideoRenderer64.ax");
const MANIFEST: &[u8] = include_bytes!("../mpc-filters/MpcVideoRenderer64.manifest");

struct Installation {
    manifest: Vec<u16>,
    // Prevent replacement between validation and COM loading the filter or its pages.
    _files: [File; 2],
}

fn verified_file(path: &Path, bytes: &[u8]) -> io::Result<File> {
    let verify = || {
        let mut file = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(path)?;
        let mut actual = Vec::new();
        (&mut file)
            .take(bytes.len() as u64 + 1)
            .read_to_end(&mut actual)?;
        if actual != bytes {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(file)
    };
    if let Ok(file) = verify() {
        return Ok(file);
    }

    // Publish complete files only. Another player may win the first-launch race.
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    temp.write_all(bytes)?;
    if let Err(error) = temp.persist(path) {
        return verify().map_err(|_| error.error);
    }
    verify()
}

fn install(root: &Path) -> io::Result<Installation> {
    let dir = root.join("MPC-REDUX/Filters/0.11.1.2636");
    fs::create_dir_all(&dir)?;
    let manifest = dir.join("MpcVideoRenderer64.manifest");
    Ok(Installation {
        manifest: manifest.as_os_str().encode_wide().chain([0]).collect(),
        _files: [
            verified_file(&dir.join("MpcVideoRenderer64.ax"), FILTER)?,
            verified_file(&manifest, MANIFEST)?,
        ],
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn canopy_mpcvr_manifest() -> *const u16 {
    static PRIVATE: OnceLock<Option<Installation>> = OnceLock::new();
    PRIVATE
        .get_or_init(|| {
            let root = std::env::var_os("LOCALAPPDATA")
                .map(std::path::PathBuf::from)
                .filter(|p| p.is_absolute())
                .or_else(dirs::data_local_dir)?;
            install(&root).ok()
        })
        .as_ref()
        .map_or(std::ptr::null(), |i| i.manifest.as_ptr())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_reuse_and_repair() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("MPC-REDUX/Filters/0.11.1.2636");
        let filter = dir.join("MpcVideoRenderer64.ax");
        let manifest = dir.join("MpcVideoRenderer64.manifest");
        let first = install(root.path()).unwrap();
        assert_eq!(fs::read(&filter).unwrap(), FILTER);
        assert_eq!(fs::read(&manifest).unwrap(), MANIFEST);
        assert!(fs::write(&filter, b"broken").is_err());
        let second = install(root.path()).unwrap();
        drop((first, second));
        fs::write(&filter, b"broken").unwrap();
        fs::remove_file(&manifest).unwrap();
        let _repaired = install(root.path()).unwrap();
        assert_eq!(fs::read(filter).unwrap(), FILTER);
        assert_eq!(fs::read(manifest).unwrap(), MANIFEST);
    }
}
