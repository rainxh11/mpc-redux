//! The GPUI review owns a snapshot, never a pointer to the native playlist.
use super::{Backend, c_void, label, wide};
use std::{
    fs,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
    ptr,
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_OPEN_REPARSE_POINT, GetDriveTypeW, GetFileInformationByHandle,
};

unsafe extern "C" {
    fn mpc_playlist_files(
        tab: u32,
        ids: *const u32,
        count: u32,
        ctx: *mut c_void,
        visit: unsafe extern "C" fn(*mut c_void, *const u16),
    ) -> i32;
    fn mpc_playlist_delete_local(path: *const u16) -> i32;
}

const CHANGED: &str = "The playlist or files changed. Review the selection again.";
const UNAVAILABLE: &str = "Select local media files on a fixed drive. Folders, links and disc structures cannot be deleted here.";

#[derive(Debug, PartialEq)]
struct Identity {
    volume: u32,
    index: (u32, u32),
    created: (u32, u32),
}

fn identity(path: &str) -> Option<Identity> {
    // No device, UNC, stream, traversal or ambiguous Win32 names. The path
    // shown to the user must identify the same file the shell will receive.
    let bytes = path.as_bytes();
    if bytes.len() < 4
        || !bytes[0].is_ascii_alphabetic()
        || &bytes[1..3] != b":\\"
        || path[3..].contains([':', '/', '\u{fffd}'])
        || path.chars().any(|c| {
            c.is_control() || matches!(c,'\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        || path[3..]
            .split('\\')
            .any(|p| p.is_empty() || p.ends_with([' ', '.']))
    {
        return None;
    }
    if unsafe { GetDriveTypeW(wide(&path[..3]).as_ptr()) } != 3 {
        return None;
    } // DRIVE_FIXED
    let resolved = Path::new(path).canonicalize().ok()?;
    if !resolved
        .to_str()?
        .strip_prefix(r"\\?\")?
        .eq_ignore_ascii_case(path)
    {
        return None;
    }
    let file = fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0
        || info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0
    {
        return None;
    }
    Some(Identity {
        volume: info.dwVolumeSerialNumber,
        index: (info.nFileIndexHigh, info.nFileIndexLow),
        created: (
            info.ftCreationTime.dwHighDateTime,
            info.ftCreationTime.dwLowDateTime,
        ),
    })
}

#[derive(Debug, PartialEq)]
pub struct Deletion {
    tab: u32,
    ids: Vec<u32>,
    paths: Vec<String>,
    files: Vec<Identity>,
}

impl Deletion {
    pub fn paths(&self) -> &[String] {
        &self.paths
    }

    fn snapshot(tab: u32, mut ids: Vec<u32>, mut paths: Vec<String>) -> Result<Self, &'static str> {
        ids.sort_unstable();
        if ids.is_empty() || ids.windows(2).any(|pair| pair[0] == pair[1]) || paths.is_empty() {
            return Err(UNAVAILABLE);
        }
        for path in &mut paths {
            *path = path.replace('/', "\\");
        }
        paths.sort();
        paths.dedup();
        let files = paths
            .iter()
            .map(|path| identity(path))
            .collect::<Option<Vec<_>>>()
            .ok_or(UNAVAILABLE)?;
        Ok(Self {
            tab,
            ids,
            paths,
            files,
        })
    }

    fn apply(
        self,
        current: Self,
        remove: impl FnOnce() -> Result<bool, &'static str>,
        mut delete: impl FnMut(&str) -> bool,
    ) -> Result<(bool, usize), &'static str> {
        if self != current {
            return Err(CHANGED);
        }
        let closed = remove()?;
        // Closing the graph can pump Windows messages. Check again before
        // handing each path to MPC-BE's existing shell file operation.
        let mut failed = 0;
        for (path, expected) in self.paths.iter().zip(self.files) {
            if identity(path) != Some(expected) || !delete(path) {
                failed += 1;
            }
        }
        Ok((closed, failed))
    }
}

impl Backend {
    pub fn review_delete(&self, tab: u32, ids: Vec<u32>) -> Result<Deletion, &'static str> {
        unsafe extern "C" fn visit(ctx: *mut c_void, path: *const u16) {
            // No pointer from the native visitor escapes this callback.
            unsafe {
                (*ctx.cast::<Vec<String>>()).push(label(path));
            }
        }
        let mut paths = Vec::<String>::new();
        let count = u32::try_from(ids.len()).map_err(|_| UNAVAILABLE)?;
        match unsafe {
            mpc_playlist_files(
                tab,
                ids.as_ptr(),
                count,
                ptr::from_mut(&mut paths).cast(),
                visit,
            )
        } {
            1 => Deletion::snapshot(tab, ids, paths),
            -1 => Err(CHANGED),
            _ => Err(UNAVAILABLE),
        }
    }

    pub fn confirm_delete(
        &self,
        review: Deletion,
        tab: u32,
        ids: Vec<u32>,
    ) -> Result<(bool, usize), &'static str> {
        let current = self.review_delete(tab, ids).map_err(|_| CHANGED)?;
        let selected = current.ids.clone();
        review.apply(
            current,
            || self.playlist_remove(tab, &selected),
            |path| unsafe { mpc_playlist_delete_local(wide(path).as_ptr()) == 1 },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (tempfile::TempDir, Vec<String>) {
        let dir = tempfile::tempdir().unwrap();
        let paths = ["episode.mkv", "episode.srt", "audio.ac3"].map(|name| {
            let path = dir.path().join(name);
            fs::write(&path, b"fixture").unwrap();
            path.to_str().unwrap().to_owned()
        });
        (dir, paths.to_vec())
    }

    #[test]
    fn duplicate_attachments_are_reviewed_and_processed_once() {
        let (_dir, mut paths) = fixture();
        paths.push(paths[1].clone());
        let review = Deletion::snapshot(7, vec![2, 1], paths.clone()).unwrap();
        assert_eq!(review.paths().len(), 3);
        let expected = review.paths().to_owned();
        let current = Deletion::snapshot(7, vec![1, 2], paths).unwrap();
        let mut calls = Vec::new();
        let result = review.apply(
            current,
            || Ok(true),
            |path| {
                calls.push(path.to_owned());
                !path.ends_with(".ac3")
            },
        );
        assert_eq!(result, Ok((true, 1)));
        assert_eq!(calls, expected);
        assert!(calls.iter().all(|p| Path::new(p).exists()));
    }

    #[test]
    fn change_in_tab_selection_or_attached_files_prevents_any_action() {
        let (_dir, paths) = fixture();
        for (tab, ids, files) in [
            (9, vec![1], paths.clone()),
            (7, vec![2], paths.clone()),
            (7, vec![1], paths[..2].to_vec()),
        ] {
            let review = Deletion::snapshot(7, vec![1], paths.clone()).unwrap();
            let current = Deletion::snapshot(tab, ids, files).unwrap();
            assert_eq!(
                review.apply(
                    current,
                    || panic!("stale remove"),
                    |_| panic!("stale delete")
                ),
                Err(CHANGED)
            );
        }
        let review = Deletion::snapshot(7, vec![1], paths.clone()).unwrap();
        let current = Deletion::snapshot(7, vec![1], paths).unwrap();
        assert_eq!(
            review.apply(current, || Err("busy"), |_| panic!("remove failed")),
            Err("busy")
        );
    }

    #[test]
    fn replacement_at_same_path_is_detected_before_and_after_close() {
        let (dir, paths) = fixture();
        let snapshot = || Deletion::snapshot(7, vec![1], vec![paths[0].clone()]).unwrap();
        let before = snapshot();
        fs::rename(&paths[0], dir.path().join("copy-1")).unwrap();
        fs::write(&paths[0], b"replacement").unwrap();
        assert_eq!(
            before.apply(snapshot(), || panic!("changed file"), |_| panic!()),
            Err(CHANGED)
        );
        assert_eq!(
            snapshot().apply(
                snapshot(),
                || {
                    fs::rename(&paths[0], dir.path().join("copy-2")).unwrap();
                    fs::write(&paths[0], b"replacement").unwrap();
                    Ok(true)
                },
                |_| panic!("replacement must be left alone")
            ),
            Ok((true, 1))
        );
    }

    #[test]
    fn review_rejects_ambiguous_paths_and_incomplete_snapshots() {
        let (dir, paths) = fixture();
        for path in [
            "",
            r"..\film.mkv",
            r"\\host\share\film.mkv",
            "https://example.org/video",
            r"C:\dir\..\file",
            r"C:\movie.mkv:stream",
            dir.path().to_str().unwrap(),
        ] {
            assert!(identity(path).is_none());
        }
        assert!(Deletion::snapshot(7, vec![1], vec![]).is_err());
        assert!(Deletion::snapshot(7, vec![1, 1], paths).is_err());
    }
}
