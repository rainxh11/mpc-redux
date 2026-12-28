//! Take the profile snapshot on the playback thread. The worker owns every
//! string it uses and never calls the frame or reads the live settings.
use super::Backend;
use crate::media;
use std::{
    collections::HashSet,
    ffi::{OsString, c_void},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr,
};

type Visitor = unsafe extern "C" fn(*mut c_void, *const u16, usize);
unsafe extern "C" {
    fn mpc_subtitle_paths(ctx: *mut c_void, visit: Visitor);
    fn mpc_subtitle_matches(
        video: *const u16,
        profile: *const *const u16,
        count: usize,
        ctx: *mut c_void,
        visit: Visitor,
    );
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct SubtitleSearch(Vec<Vec<u16>>);

impl Backend {
    pub fn subtitle_search(&self) -> SubtitleSearch {
        unsafe extern "C" fn copy(ctx: *mut c_void, value: *const u16, len: usize) {
            // SAFETY: the native visitor lends a CString for the synchronous call.
            unsafe {
                let mut path = std::slice::from_raw_parts(value, len).to_vec();
                path.push(0);
                (*ctx.cast::<SubtitleSearch>()).0.push(path);
            }
        }
        let mut profile = SubtitleSearch(Vec::new());
        // SAFETY: called on the frame thread, with exclusive access to profile.
        unsafe { mpc_subtitle_paths(ptr::from_mut(&mut profile).cast(), copy) };
        profile
    }
}

impl SubtitleSearch {
    pub fn find(self, video: &Path) -> Vec<PathBuf> {
        unsafe extern "C" fn collect(ctx: *mut c_void, value: *const u16, len: usize) {
            // SAFETY: copy the borrowed string before the visitor returns.
            unsafe {
                let path = OsString::from_wide(std::slice::from_raw_parts(value, len));
                (*ctx.cast::<Vec<PathBuf>>()).push(path.into());
            }
        }
        let video: Vec<_> = video.as_os_str().encode_wide().chain([0]).collect();
        let profile: Vec<_> = self.0.iter().map(|v| v.as_ptr()).collect();
        let mut paths: Vec<PathBuf> = Vec::new();
        // SAFETY: all inputs remain alive during the synchronous enumeration.
        unsafe {
            mpc_subtitle_matches(
                video.as_ptr(),
                profile.as_ptr(),
                profile.len(),
                ptr::from_mut(&mut paths).cast(),
                collect,
            );
        }
        let mut unique = HashSet::new();
        paths
            .into_iter()
            .map(|path| media::subtitle_path(&path))
            .filter(|path| unique.insert(media::subtitle_key(path)) && path.is_file())
            .collect()
    }

    pub(super) fn report(self, output: &Path) -> std::io::Result<()> {
        let video = PathBuf::from(
            std::env::var_os("MPC_REDUX_SUBTITLE_VIDEO").ok_or(std::io::ErrorKind::InvalidInput)?,
        );
        let paths = std::thread::spawn(move || self.find(&video))
            .join()
            .map_err(|_| std::io::Error::other("Subtitle scan failed"))?;
        std::fs::write(output, serde_json::to_vec(&paths)?)
    }
}
