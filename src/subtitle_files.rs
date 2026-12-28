//! MPC-BE writes file pairs sequentially. Keep both writes away from the
//! destination until the native serializer has finished and GPUI has consent.
use super::wide;
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::MoveFileW;

pub(super) fn companion(path: &Path, bitmap: bool) -> PathBuf {
    if bitmap {
        let sub = path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("sub"));
        path.with_extension(if sub { "idx" } else { "sub" })
    } else {
        let mut name = path.to_owned();
        name.as_mut_os_string().push(".style");
        name
    }
}

// Unlike std::fs::rename on Windows this fails if the destination appeared
// between the existence check and publication.
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    if unsafe {
        MoveFileW(
            wide(from.as_os_str()).as_ptr(),
            wide(to.as_os_str()).as_ptr(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub(super) struct Staging {
    dir: tempfile::TempDir,
    pub(super) file: PathBuf,
    destination: PathBuf,
    bitmap: bool,
}

impl Staging {
    pub(super) fn new(path: &Path, bitmap: bool) -> io::Result<Self> {
        let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let dir = tempfile::tempdir_in(parent)?;
        let suffix = path
            .extension()
            .ok_or(io::ErrorKind::InvalidInput)?
            .to_ascii_lowercase();
        let file = dir.path().join("track").with_extension(suffix);
        Ok(Self {
            dir,
            file,
            destination: path.to_owned(),
            bitmap,
        })
    }

    // A false result requests confirmation for an existing companion. No
    // original is moved until both staged outputs have been checked.
    pub(super) fn publish(self, pair: bool, overwrite: bool) -> io::Result<bool> {
        if !pair {
            fs::rename(self.file, self.destination)?;
            return Ok(true);
        }
        let staged = companion(&self.file, self.bitmap);
        let target = companion(&self.destination, self.bitmap);
        if !self.file.is_file() || !staged.is_file() {
            return Err(io::ErrorKind::NotFound.into());
        }
        let backup = self.dir.path().join("previous");
        let existing = target.try_exists()?;
        if existing {
            if !overwrite {
                return Ok(false);
            }
            let meta = target.symlink_metadata()?;
            if !meta.is_file() || meta.permissions().readonly() {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            move_new(&target, &backup)?;
        }
        let result = move_new(&staged, &target).and_then(|()| {
            if let Err(error) = fs::rename(&self.file, &self.destination) {
                move_new(&target, &staged)?;
                return Err(error);
            }
            Ok(())
        });
        if let Err(error) = result {
            if existing && move_new(&backup, &target).is_err() {
                let _ = self.dir.keep();
                return Err(io::Error::other(format!(
                    "Could not restore the original companion. Recover it from {}",
                    backup.display()
                )));
            }
            return Err(error);
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    fn stage(path: &Path, bitmap: bool) -> Staging {
        let temp = Staging::new(path, bitmap).unwrap();
        fs::write(&temp.file, "new main").unwrap();
        fs::write(companion(&temp.file, bitmap), "new side").unwrap();
        temp
    }

    #[test]
    fn confirm_and_replace_only_the_expected_pair() {
        for (main, side, bitmap) in [
            ("test.SRT", "test.SRT.style", false),
            ("字幕.IDX", "字幕.sub", true),
            ("test.01.SUB", "test.01.idx", true),
        ] {
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join(main);
            let other = folder.path().join(side);
            fs::write(&path, "original").unwrap();
            fs::write(&other, "sidecar").unwrap();
            assert!(!stage(&path, bitmap).publish(true, false).unwrap());
            assert_eq!(fs::read_to_string(&path).unwrap(), "original");
            assert_eq!(fs::read_to_string(&other).unwrap(), "sidecar");
            assert!(stage(&path, bitmap).publish(true, true).unwrap());
            assert_eq!(fs::read_to_string(&path).unwrap(), "new main");
            assert_eq!(fs::read_to_string(&other).unwrap(), "new side");
            assert_eq!(folder.path().read_dir().unwrap().count(), 2);
        }
    }

    #[test]
    fn locked_output_preserves_both_originals_and_cleans_up() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("movie.idx");
        let other = folder.path().join("movie.sub");
        fs::write(&path, "original").unwrap();
        fs::write(&other, "sidecar").unwrap();
        for file in [&path, &other] {
            let lock = fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(file)
                .unwrap();
            assert!(stage(&path, true).publish(true, true).is_err());
            drop(lock);
            assert_eq!(fs::read_to_string(&path).unwrap(), "original");
            assert_eq!(fs::read_to_string(&other).unwrap(), "sidecar");
            assert_eq!(folder.path().read_dir().unwrap().count(), 2);
        }
    }

    #[test]
    fn locked_primary_does_not_leave_a_new_companion() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("movie.srt");
        fs::write(&path, "original").unwrap();
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        assert!(stage(&path, false).publish(true, false).is_err());
        drop(lock);
        assert_eq!(fs::read_to_string(&path).unwrap(), "original");
        assert_eq!(folder.path().read_dir().unwrap().count(), 1);
    }

    #[test]
    fn missing_style_is_an_error_only_when_writer_promises_it() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("movie.srt");
        let other = companion(&path, false);
        fs::write(&other, "unrelated").unwrap();
        for pair in [true, false] {
            let temp = Staging::new(&path, false).unwrap();
            fs::write(&temp.file, "main").unwrap();
            assert_eq!(temp.publish(pair, true).is_err(), pair);
            assert_eq!(path.exists(), !pair);
            assert_eq!(fs::read_to_string(&other).unwrap(), "unrelated");
        }
    }
}
