// UnRAR source license, paragraph 2 (also embedded in About → Licenses).
// UnRAR source code may be used in any software to handle
// RAR archives without limitations free of charge, but cannot be
// used to develop RAR (WinRAR) compatible archiver and to
// re-create RAR compression algorithm, which is proprietary.
// Distribution of modified UnRAR source code in separate form
// or as a part of other software is permitted, provided that
// full text of this paragraph, starting from "UnRAR source code"
// words, is included in license, or in documentation if license
// is not available, and in source code comments of resulting package.

use anyhow::{Context, Result, bail, ensure};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    ptr,
};
use unrar_sys as rar;

const CHUNK: usize = 64 * 1024;

#[derive(Clone, Debug)]
pub(crate) struct Member {
    pub id: usize,
    pub name: String,
    pub bytes: u64,
}

fn is_zip(path: &Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("zip"))
}

// Resolve a supplied continuation volume without changing any other path component.
fn first_volume(path: &Path) -> PathBuf {
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
    if ext.len() == 3
        && ext.as_bytes()[0].eq_ignore_ascii_case(&b'r')
        && ext.as_bytes()[1..].iter().all(u8::is_ascii_digit)
    {
        return path.with_extension("rar");
    }
    if ext.eq_ignore_ascii_case("rar") {
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            let lower = stem.to_ascii_lowercase();
            if let Some(i) = lower.rfind(".part") {
                let digits = &stem[i + 5..];
                if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                    let first = format!(
                        "{}{}.{ext}",
                        &stem[..i + 5],
                        format!("{:0width$}", 1, width = digits.len())
                    );
                    return path.with_file_name(first);
                }
            }
        }
    }
    path.to_owned()
}

// A blocking filesystem call (for example on a disconnected share) cannot
// be interrupted by dropping a Tokio future. Never make player shutdown wait
// for it. The result channel also cancels enumeration between members.
pub(crate) async fn scan(path: PathBuf) -> Result<Vec<Member>> {
    scan_on_worker(move |cancelled| list_members(&first_volume(&path), cancelled)).await
}

async fn scan_on_worker(
    scan: impl FnOnce(&dyn Fn() -> bool) -> Result<Vec<Member>> + Send + 'static,
) -> Result<Vec<Member>> {
    let (send, receive) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("archive-index".into())
        .spawn(move || {
            let result = scan(&|| send.is_closed());
            let _ = send.send(result);
        })?;
    receive.await.context("Archive index worker stopped")?
}

#[cfg(test)]
pub(crate) fn list(path: &Path) -> Result<Vec<Member>> {
    list_exact(&first_volume(path))
}

// VobSub uses the exact basename of the index, even when it ends in ".part2".
pub(crate) fn list_exact(path: &Path) -> Result<Vec<Member>> {
    list_members(path, &|| false)
}

fn list_members(path: &Path, cancelled: &dyn Fn() -> bool) -> Result<Vec<Member>> {
    ensure!(!cancelled(), "Archive scan cancelled");
    if is_zip(path) {
        let mut zip = zip::ZipArchive::new(
            File::open(path).with_context(|| format!("open {}", path.display()))?,
        )?;
        let mut members = Vec::new();
        for id in 0..zip.len() {
            ensure!(!cancelled(), "Archive scan cancelled");
            let entry = zip.by_index_raw(id)?;
            ensure!(!entry.encrypted(), "encrypted ZIP member is not supported");
            if entry.is_file() {
                members.push(Member {
                    id,
                    name: entry.name().replace('\\', "/"),
                    bytes: entry.size(),
                });
            }
        }
        return Ok(members);
    }
    let archive = Rar::open(path, rar::RAR_OM_LIST)?;
    let mut members = Vec::new();
    loop {
        ensure!(!cancelled(), "Archive scan cancelled");
        let Some(h) = archive.header()? else { break };
        ensure!(
            h.flags & rar::RHDF_ENCRYPTED == 0,
            "encrypted RAR member is not supported"
        );
        if h.flags & rar::RHDF_DIRECTORY == 0 && h.redir_type == 0 {
            let end = h
                .filename_w
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(h.filename_w.len());
            #[cfg(windows)]
            let name = String::from_utf16_lossy(&h.filename_w[..end]);
            #[cfg(not(windows))]
            let name: String = h.filename_w[..end]
                .iter()
                .map(|&c| char::from_u32(c as u32).unwrap_or('\u{fffd}'))
                .collect();
            members.push(Member {
                id: members.len(),
                name: name.replace('\\', "/"),
                bytes: ((h.unp_size_high as u64) << 32) | h.unp_size as u64,
            });
        }
        archive.process(rar::RAR_SKIP)?;
    }
    Ok(members)
}

pub(crate) fn decompress<F: FnMut(&[u8]) -> bool>(
    path: &Path,
    id: usize,
    consume: F,
) -> Result<()> {
    decompress_exact(&first_volume(path), id, consume)
}

pub(crate) fn decompress_exact<F: FnMut(&[u8]) -> bool>(
    path: &Path,
    id: usize,
    mut consume: F,
) -> Result<()> {
    if is_zip(path) {
        let mut zip = zip::ZipArchive::new(File::open(path)?)?;
        let mut entry = zip.by_index(id).context("open ZIP member")?;
        ensure!(entry.is_file(), "ZIP member is not a file");
        let mut buf = vec![0; CHUNK];
        loop {
            let n = entry.read(&mut buf)?;
            if n == 0 || !consume(&buf[..n]) {
                return Ok(());
            }
        }
    }
    let archive = Rar::open(path, rar::RAR_OM_EXTRACT)?;
    let mut current = 0;
    loop {
        let Some(h) = archive.header()? else {
            bail!("RAR member {id} not found")
        };
        ensure!(
            h.flags & rar::RHDF_ENCRYPTED == 0,
            "encrypted RAR member is not supported"
        );
        if h.flags & rar::RHDF_DIRECTORY == 0 && h.redir_type == 0 {
            if current == id {
                let mut state = CallbackState {
                    consume: &mut consume,
                    cancelled: false,
                    panicked: false,
                };
                unsafe {
                    rar::RARSetCallback(
                        archive.0,
                        Some(callback::<F>),
                        &mut state as *mut _ as rar::LPARAM,
                    )
                };
                let result = archive.process(rar::RAR_TEST);
                if state.panicked {
                    bail!("archive consumer panicked");
                }
                if state.cancelled {
                    return Ok(());
                }
                return result;
            }
            current += 1;
        }
        archive.process(rar::RAR_SKIP)?;
    }
}

struct CallbackState<'a, F> {
    consume: &'a mut F,
    cancelled: bool,
    panicked: bool,
}
extern "C" fn callback<F: FnMut(&[u8]) -> bool>(
    msg: rar::UINT,
    user: rar::LPARAM,
    p1: rar::LPARAM,
    p2: rar::LPARAM,
) -> i32 {
    if msg == rar::UCM_CHANGEVOLUME || msg == rar::UCM_CHANGEVOLUMEW {
        return if p2 == rar::RAR_VOL_ASK { -1 } else { 0 };
    }
    if msg == rar::UCM_NEEDPASSWORD || msg == rar::UCM_NEEDPASSWORDW {
        return -1;
    }
    if msg != rar::UCM_PROCESSDATA {
        return 0;
    }
    if user == 0 || p1 == 0 || p2 < 0 {
        return -1;
    }
    let state = unsafe { &mut *(user as *mut CallbackState<'_, F>) };
    let data = unsafe { std::slice::from_raw_parts(p1 as *const u8, p2 as usize) };
    for chunk in data.chunks(CHUNK) {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (state.consume)(chunk))) {
            Ok(true) => (),
            Ok(false) => {
                state.cancelled = true;
                return -1;
            }
            Err(_) => {
                state.panicked = true;
                return -1;
            }
        }
    }
    0
}

struct Rar(*const rar::Handle);
impl Rar {
    fn open(path: &Path, mode: u32) -> Result<Self> {
        #[cfg(windows)]
        let name: Vec<u16> = {
            use std::os::windows::ffi::OsStrExt;
            path.as_os_str().encode_wide().chain(Some(0)).collect()
        };
        #[cfg(not(windows))]
        let name = {
            use std::os::unix::ffi::OsStrExt;
            std::ffi::CString::new(path.as_os_str().as_bytes())?
        };
        #[cfg(windows)]
        let mut data = rar::OpenArchiveDataEx::new(name.as_ptr(), mode);
        #[cfg(not(windows))]
        let mut data = rar::OpenArchiveDataEx::new(name.as_ptr(), mode);
        let handle = unsafe { rar::RAROpenArchiveEx(&mut data) };
        let archive = Rar(handle);
        ensure!(
            !handle.is_null() && data.open_result == 0,
            "cannot open RAR archive (error {})",
            data.open_result
        );
        ensure!(
            data.flags & rar::ROADF_ENCHEADERS == 0,
            "encrypted RAR headers are not supported"
        );
        ensure!(
            data.flags & rar::ROADF_VOLUME == 0 || data.flags & rar::ROADF_FIRSTVOLUME != 0,
            "first RAR volume not found"
        );
        unsafe { rar::RARSetCallback(handle, Some(callback::<fn(&[u8]) -> bool>), 0) };
        Ok(archive)
    }
    fn header(&self) -> Result<Option<rar::HeaderDataEx>> {
        let mut header = rar::HeaderDataEx::default();
        match unsafe { rar::RARReadHeaderEx(self.0, &mut header) } {
            rar::ERAR_SUCCESS => Ok(Some(header)),
            rar::ERAR_END_ARCHIVE => Ok(None),
            code => bail!("cannot read RAR header (error {code})"),
        }
    }
    fn process(&self, op: i32) -> Result<()> {
        let code = unsafe { rar::RARProcessFile(self.0, op, ptr::null(), ptr::null()) };
        ensure!(
            code == rar::ERAR_SUCCESS,
            "cannot process RAR member (error {code})"
        );
        Ok(())
    }
}
impl Drop for Rar {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                rar::RARCloseArchive(self.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn closing_player_does_not_wait_for_archive_io() {
        use std::{sync::mpsc, time::Duration};
        let (ready, started) = tokio::sync::oneshot::channel();
        let (resume, paused) = mpsc::channel();
        let (done, outcome) = mpsc::channel();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        runtime.block_on(async {
            let task = tokio::spawn(scan_on_worker(move |cancelled| {
                let _ = ready.send(());
                // Stand in for a blocking OS read. Timeout guards against test hangs.
                let resumed = paused.recv_timeout(Duration::from_secs(5)).is_ok();
                let _ = done.send((resumed, cancelled()));
                Ok(Vec::new())
            }));
            started.await.unwrap();
            task.abort();
            assert!(task.await.unwrap_err().is_cancelled());
        });
        drop(runtime);
        resume.send(()).unwrap();
        assert_eq!(
            outcome.recv_timeout(Duration::from_secs(2)).unwrap(),
            (true, true)
        );
    }

    #[test]
    fn zip_lists_streams_and_cancels() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.zip");
        let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
        zip.add_directory("folder/", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.start_file("folder/vid.mkv", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&vec![7; CHUNK * 2]).unwrap();
        zip.finish().unwrap();
        let members = list(&path).unwrap();
        assert_eq!(members.len(), 1);
        assert_eq!(members[0].name, "folder/vid.mkv");
        assert_eq!(members[0].bytes, (CHUNK * 2) as u64);
        let mut calls = 0;
        decompress(&path, members[0].id, |data| {
            calls += 1;
            assert!(data.len() <= CHUNK);
            false
        })
        .unwrap();
        assert_eq!(calls, 1);
        let mut total = 0;
        decompress(&path, members[0].id, |data| {
            total += data.len();
            true
        })
        .unwrap();
        assert_eq!(total, CHUNK * 2);
    }

    #[test]
    fn resolves_continuation_names() {
        assert_eq!(first_volume(Path::new("movie.r00")), Path::new("movie.rar"));
        assert_eq!(
            first_volume(Path::new("movie.part023.rar")),
            Path::new("movie.part001.rar")
        );
        assert_eq!(first_volume(Path::new("movie.rar")), Path::new("movie.rar"));
    }

    #[test]
    fn supplied_rar_streams_without_extraction() {
        let Some(path) = std::env::var_os("MPC_TEST_RAR") else {
            return;
        };
        let path = Path::new(&path);
        let members = list(path).unwrap();
        assert!(!members.is_empty());
        let member = &members[0];
        eprintln!("member {:?}: {} bytes", member.name, member.bytes);
        let mut calls = 0;
        let mut received = 0;
        decompress(path, member.id, |bytes| {
            calls += 1;
            received += bytes.len();
            assert!(bytes.len() <= CHUNK);
            received < 55_000_000
        })
        .unwrap();
        assert!(calls > 1);
        assert!(received >= 55_000_000);
    }
}
