//! Bounded, local VobSub companion archive reader.
use std::{io::Read, path::{Component, Path}};

unsafe extern "C" {
    fn redux_sub_archive_read(data: *const u8, len: usize, expected: *const u8, expected_len: usize, out: *mut u8, cap: usize) -> u64;
    fn redux_sub_archive_probe(data: *const u8, len: usize, expected: *const u8, expected_len: usize, out: *mut u8, cap: usize) -> u64;
    fn redux_sub_archive_crc(data: *const u8, len: usize) -> u64;
}
#[cfg(windows)]
use mpc_stream::canopy_vobsub_rar;
const MAX_ARCHIVE: u64 = 64 * 1024 * 1024;

fn unpack(data: &[u8], name: &[u8]) -> Result<Vec<u8>, String> {
    let n = unsafe { redux_sub_archive_read(data.as_ptr(), data.len(), name.as_ptr(), name.len(), std::ptr::null_mut(), 0) };
    let n = usize::try_from(n).ok().filter(|n| *n > 0 && *n <= MAX_ARCHIVE as usize).ok_or("Invalid or unsupported VobSub archive")?;
    let mut output = vec![0u8; n];
    let written = unsafe { redux_sub_archive_read(data.as_ptr(), data.len(), name.as_ptr(), name.len(), output.as_mut_ptr(), output.len()) };
    if written != n as u64 { return Err("Could not read VobSub archive member".into()); }
    Ok(output)
}

#[cfg(windows)]
fn decompress(archive: &Path, length: usize, checksum: u64) -> Result<Vec<u8>, String> {
    use std::{ffi::c_void, os::windows::ffi::OsStrExt};
    struct Sink { data: Vec<u8>, length: usize }
    unsafe extern "C" fn consume(context: *mut c_void, data: *const u8, len: usize) -> i32 {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if context.is_null() || (data.is_null() && len != 0) { return false; }
            let sink = unsafe { &mut *context.cast::<Sink>() };
            let Some(end) = sink.data.len().checked_add(len) else { return false; };
            if end > sink.length || sink.data.try_reserve(len).is_err() { return false; }
            if len != 0 { sink.data.extend_from_slice(unsafe { std::slice::from_raw_parts(data, len) }); }
            true
        })).unwrap_or(false) as i32
    }
    let path: Vec<u16> = archive.as_os_str().encode_wide().collect();
    if path.is_empty() || path.len() > 32767 || path.contains(&0) { return Err("Invalid archive path".into()); }
    let mut sink = Sink { data: Vec::new(), length };
    let ok = unsafe { canopy_vobsub_rar(path.as_ptr(), path.len(), Some(consume), (&mut sink as *mut Sink).cast()) };
    if ok == 0 || sink.data.len() != length { return Err("Could not decompress VobSub archive".into()); }
    let actual = unsafe { redux_sub_archive_crc(sink.data.as_ptr(), sink.data.len()) };
    if actual != checksum { return Err("VobSub archive checksum mismatch".into()); }
    Ok(sink.data)
}

#[cfg(windows)]
fn reparse(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_type().is_symlink() || metadata.file_attributes() & 0x400 != 0
}
#[cfg(not(windows))]
fn reparse(metadata: &std::fs::Metadata) -> bool { metadata.file_type().is_symlink() }

#[cfg(windows)]
fn check_components(path: &Path) -> Result<Vec<std::fs::File>, String> {
    use std::os::windows::fs::OpenOptionsExt;
    let mut current = std::path::PathBuf::new();
    let mut locks = Vec::new();
    if matches!(path.components().next(), Some(Component::Prefix(_))) && !path.has_root() { return Err("Drive-relative subtitle path".into()); }
    for component in path.components() {
        match component {
            Component::ParentDir => return Err("Parent traversal in subtitle path".into()),
            Component::CurDir => continue,
            Component::Prefix(_) => { current.push(component.as_os_str()); continue; },
            _ => current.push(component.as_os_str()),
        }
        let file = std::fs::OpenOptions::new().read(true).share_mode(3).custom_flags(0x0220_0000).open(&current).map_err(|e| format!("{}: {e}", current.display()))?;
        let metadata = file.metadata().map_err(|e| format!("{}: {e}", current.display()))?;
        if reparse(&metadata) { return Err(format!("Reparse point in subtitle path: {}", current.display())); }
        locks.push(file);
    }
    Ok(locks)
}
#[cfg(not(windows))]
fn check_components(_: &Path) -> Result<Vec<std::fs::File>, String> { Err("Race-safe archive opening requires Windows".into()) }

/// Read `<idx stem>.sub` from `<idx stem>.rar` only when the loose .sub is absent.
/// `None` means an ordinary .sub is present or no companion archive exists.
pub fn read_vobsub(idx: &Path) -> Result<Option<Vec<u8>>, String> {
    if !idx.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("idx")) { return Err("Expected an IDX path".into()); }
    if matches!(idx.components().next(), Some(Component::Prefix(_))) && !idx.has_root() { return Err("Drive-relative subtitle path".into()); }
    let full = if idx.is_absolute() { idx.to_path_buf() } else { std::env::current_dir().map_err(|e| e.to_string())?.join(idx) };
    let idx = full.as_path();
    let _path_locks = check_components(idx)?;
    let idx_meta = std::fs::symlink_metadata(idx).map_err(|e| format!("{}: {e}", idx.display()))?;
    if reparse(&idx_meta) || !idx_meta.is_file() { return Err("IDX must be a regular file".into()); }
    let stem = idx.file_stem().and_then(|s| s.to_str()).ok_or("Unsupported IDX filename")?;
    let expected = format!("{stem}.sub");
    let loose = idx.with_extension("sub");
    match std::fs::symlink_metadata(&loose) {
        Ok(meta) if !reparse(&meta) && meta.is_file() => return Ok(None),
        Ok(_) => return Err("SUB companion must be a regular file".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {},
        Err(e) => return Err(format!("{}: {e}", loose.display())),
    }
    let archive = idx.with_extension("rar");
    match std::fs::symlink_metadata(&archive) {
        Ok(meta) if !reparse(&meta) && meta.is_file() => {},
        Ok(_) => return Err("RAR companion must be a regular file".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", archive.display())),
    }
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().read(true).share_mode(1).custom_flags(0x0020_0000).open(&archive)
    };
    #[cfg(not(windows))]
    let file: std::io::Result<std::fs::File> = Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "Race-safe archive opening requires Windows"));
    let mut file = file.map_err(|e| format!("{}: {e}", archive.display()))?;
    let metadata = file.metadata().map_err(|e| format!("{}: {e}", archive.display()))?;
    if reparse(&metadata) || !metadata.is_file() || metadata.len() > MAX_ARCHIVE { return Err("RAR companion is not a bounded regular file".into()); }
    let mut data = Vec::new();
    (&mut file).take(MAX_ARCHIVE + 1).read_to_end(&mut data).map_err(|e| format!("{}: {e}", archive.display()))?;
    if data.len() as u64 > MAX_ARCHIVE { return Err("RAR companion exceeds size limit".into()); }
    let name = expected.as_bytes();
    let mut info = [0u8; 24];
    if unsafe { redux_sub_archive_probe(data.as_ptr(), data.len(), name.as_ptr(), name.len(), info.as_mut_ptr(), info.len()) } != 24 { return Err("Invalid or unsupported VobSub archive".into()); }
    let value = |i: usize| u64::from_le_bytes(info[i..i + 8].try_into().unwrap());
    let n = usize::try_from(value(0)).ok().filter(|n| *n > 0 && *n <= MAX_ARCHIVE as usize).ok_or("Invalid VobSub member size")?;
    let output = match value(16) {
        0 => unpack(&data, name)?,
        #[cfg(windows)]
        1 => decompress(&archive, n, value(8))?,
        _ => return Err("Unsupported VobSub compression".into()),
    };
    Ok(Some(output))
}

#[cfg(test)]
mod tests {
    use super::*;
    const RAR5: &[u8] = &[82,97,114,33,26,7,1,0,51,146,181,229,10,1,5,6,0,5,1,1,128,128,0,156,228,6,31,37,2,3,11,150,0,4,150,0,32,95,68,118,202,128,0,0,9,109,111,118,105,101,46,115,117,98,10,3,2,72,141,226,1,71,151,221,1,83,121,110,116,104,101,116,105,99,32,86,111,98,83,117,98,32,98,121,116,101,115,29,119,86,81,3,5,4,0];
    #[test]
    fn real_archive_member_is_bounded_and_checked() {
        assert_eq!(unpack(RAR5,b"movie.sub").unwrap(), b"Synthetic VobSub bytes");
        assert_eq!(unpack(RAR5,b"MOVIE.SUB").unwrap(), b"Synthetic VobSub bytes");
        assert!(unpack(RAR5,b"other.sub").is_err());
        assert!(unpack(RAR5,b"../movie.sub").is_err());
        for n in 0..RAR5.len() { assert!(unpack(&RAR5[..n], b"movie.sub").is_err()); }
        let mut altered=RAR5.to_vec(); altered[65] ^= 1; assert!(unpack(&altered,b"movie.sub").is_err());
    }
}
