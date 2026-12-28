use crate::archive_reader;
use std::path::Path;

// CMemFile uses UINT-sized storage; leave room for its allocation growth.
const MAX_SUB_BYTES: u64 = (u32::MAX as u64) - 1024 * 1024;

fn extract(path: &Path, mut consume: impl FnMut(&[u8]) -> bool) -> bool {
    if !path.is_file() {
        return false;
    }
    let Ok(members) = archive_reader::list_exact(path) else {
        return false;
    };
    let Some(member) = members.iter().find(|m| {
        Path::new(&m.name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("sub"))
    }) else {
        return false;
    };
    if member.bytes > MAX_SUB_BYTES {
        return false;
    }
    let mut received = 0u64;
    let mut cancelled = false;
    let result = archive_reader::decompress_exact(path, member.id, |bytes| {
        let Some(next) = received.checked_add(bytes.len() as u64) else {
            cancelled = true;
            return false;
        };
        if next > member.bytes || !consume(bytes) {
            cancelled = true;
            return false;
        }
        received = next;
        true
    });
    result.is_ok() && !cancelled && received == member.bytes
}

// Path is a counted Windows UTF-16 string; all callbacks finish before return.
#[cfg(windows)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canopy_vobsub_rar(
    path: *const u16,
    path_len: usize,
    consume: Option<unsafe extern "C" fn(*mut std::ffi::c_void, *const u8, usize) -> i32>,
    context: *mut std::ffi::c_void,
) -> i32 {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    if path.is_null() || path_len == 0 || path_len > 32767 || consume.is_none() {
        return 0;
    }
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let units = unsafe { std::slice::from_raw_parts(path, path_len) };
        if units.contains(&0) {
            return false;
        }
        let path = OsString::from_wide(units);
        let callback = consume.unwrap();
        extract(Path::new(&path), |bytes| unsafe {
            callback(context, bytes.as_ptr(), bytes.len()) != 0
        })
    }))
    .unwrap_or(false) as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, process::Command};

    #[test]
    fn extracts_first_sub_and_rejects_missing_or_cancelled() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("movie.part2.rar");
        assert!(!extract(&path, |_| true));
        let source = dir.path().join("input");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("a.SUB"), b"first subtitle").unwrap();
        fs::write(source.join("b.sub"), b"second subtitle").unwrap();
        let status = match Command::new("rar")
            .current_dir(&source)
            .args(["a", "-idq", "-ep", path.to_str().unwrap(), "a.SUB", "b.sub"])
            .status()
        {
            Ok(status) => status,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(e) => panic!("rar failed: {e}"),
        };
        assert!(status.success());
        let mut data = Vec::new();
        assert!(extract(&path, |chunk| {
            data.extend_from_slice(chunk);
            true
        }));
        assert_eq!(data, b"first subtitle");
        assert!(!extract(&path, |_| false));
        let first = dir.path().join("movie.part1.rar");
        fs::rename(&path, &first).unwrap();
        assert!(!extract(&path, |_| true));
    }
}
