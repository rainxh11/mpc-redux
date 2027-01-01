//! Local, unencrypted VOD HLS adapter for the existing byte-range decoder.
use std::{fs::{self, File}, io::{Read, Seek, SeekFrom}, path::{Path, PathBuf}};

unsafe extern "C" {
    fn redux_hls_parse_timed(source:*const u8, source_len:usize, paths:*mut u8, paths_len:usize, rows:*mut u64, rows_len:usize, timing:*mut u64, timing_len:usize)->u64;
    fn redux_hls_stream_kind(data:*const u8, len:usize, state:u32, is_map:u32)->u32;
    fn redux_hls_classify(source:*const u8, source_len:usize, m3u8:u32)->u32;
    fn redux_hls_oversized(source:*const u8, source_len:usize, m3u:u32, m3u8:u32, category:u32)->u32;
    fn redux_hls_master(source:*const u8, source_len:usize, paths:*mut u8, paths_len:usize, rows:*mut u64, rows_len:usize, result:*mut u64, result_len:usize)->u32;
    fn redux_hls_master_item(choice:*const u64, choice_len:usize, index:u64)->u32;
    fn redux_hls_uri_span(row:*const u64, row_len:usize, paths_len:u64, out:*mut u64, out_len:usize)->u32;
    fn redux_hls_extent(row:*const u64, row_len:usize, file_size:u64, total:u64, out:*mut u64, out_len:usize)->u32;
    fn redux_hls_start_spec(source:*const u8, source_len:usize, out:*mut u64, out_len:usize)->u32;
    fn redux_hls_start_target(master:*const u64, master_len:usize, media:*const u64, media_len:usize, rows:*const u64, rows_len:usize, timing:*const u64, timing_len:usize, count:u64, out:*mut u64, out_len:usize)->u32;
}

#[cfg(windows)]
fn local_drive(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    #[link(name="kernel32")]
    unsafe extern "system" { fn GetDriveTypeW(root: *const u16) -> u32; }
    let drive = match path.components().next() {
        Some(Component::Prefix(p)) => match p.kind() { Prefix::Disk(d) | Prefix::VerbatimDisk(d) => d, _ => return false },
        _ => return false,
    };
    let root = [drive as u16, b':' as u16, b'\\' as u16, 0];
    // DRIVE_FIXED, DRIVE_REMOVABLE, DRIVE_CDROM and DRIVE_RAMDISK are local.
    matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 5 | 6)
}
#[cfg(not(windows))]
fn local_drive(_: &Path) -> bool { true }

fn no_links(path: &Path) -> bool {
    let mut ancestors: Vec<&Path> = path.ancestors().collect();
    ancestors.reverse();
    for component in ancestors {
        let Ok(meta) = fs::symlink_metadata(component) else { return false };
        if meta.file_type().is_symlink() { return false; }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 { return false; }
        }
    }
    true
}
fn absolute(path: &Path) -> Option<PathBuf> {
    if path.is_absolute() { Some(path.to_path_buf()) }
    else {
        #[cfg(windows)]
        if matches!(path.components().next(), Some(std::path::Component::Prefix(_))) { return None; }
        Some(std::env::current_dir().ok()?.join(path))
    }
}

const MAX_MANIFEST: u64 = 1024 * 1024;
fn read_prefix(path:&Path) -> Result<(Vec<u8>,bool),String> {
    let mut input=File::open(path).map_err(|_| "Cannot open local playlist".to_owned())?;
    let meta=input.metadata().map_err(|_| "Cannot inspect local playlist".to_owned())?;
    if !meta.is_file() { return Err("Playlist is not a regular local file".into()); }
    let mut source=Vec::with_capacity(meta.len().min(MAX_MANIFEST + 1) as usize);
    (&mut input).take(MAX_MANIFEST + 1).read_to_end(&mut source).map_err(|_| "Cannot read local playlist".to_owned())?;
    let oversized=meta.len()>MAX_MANIFEST || source.len() as u64>MAX_MANIFEST;
    source.truncate(MAX_MANIFEST as usize);
    Ok((source,oversized))
}
fn classify(source:&[u8], m3u8:bool)->u32 {
    unsafe { redux_hls_classify(source.as_ptr(),source.len(),u32::from(m3u8)) }
}
fn local_target(root:&Path, base:&Path, relative:&str)->Option<PathBuf> {
    let target=base.join(relative);
    if !local_drive(&target) || !no_links(&target) { return None; }
    let target=fs::canonicalize(target).ok()?;
    if !local_drive(&target) || !target.starts_with(root) || !fs::metadata(&target).ok()?.is_file() { return None; }
    Some(target)
}
fn row_path<'a>(paths:&'a [u8],row:&[u64])->Option<&'a str> {
    let mut span=[0u64;2];
    if unsafe { redux_hls_uri_span(row.as_ptr(),row.len(),paths.len() as u64,span.as_mut_ptr(),span.len()) } != 1 { return None; }
    let begin=usize::try_from(span[0]).ok()?;
    let end=begin.checked_add(usize::try_from(span[1]).ok()?)?;
    std::str::from_utf8(paths.get(begin..end)?).ok()
}
#[derive(Debug)]
pub struct ResolvedHls { pub ranges: Vec<(String,u64,u64)>, pub start_ms: Option<i64>, pub precise: bool }
fn start_spec(source:&[u8])->Option<[u64;4]> {
    let mut spec=[0;4];
    if unsafe { redux_hls_start_spec(source.as_ptr(),source.len(),spec.as_mut_ptr(),spec.len()) } != 1 { return None; }
    Some(spec)
}
// A reasserted MAP may use another local URI or extent. Concatenating another
// initialization section is unsafe; only omit it after a bounded byte check.
fn same_map(first:&(String,u64,u64), file:&mut File, offset:u64, length:u64, budget:&mut u64)->Option<bool> {
    if length != first.2 || length > *budget { return None; }
    *budget -= length;
    let mut initial=File::open(&first.0).ok()?;
    initial.seek(SeekFrom::Start(first.1)).ok()?;
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut left=length;
    let mut a=[0u8;8192]; let mut b=[0u8;8192];
    while left>0 {
        let n=left.min(a.len() as u64) as usize;
        initial.read_exact(&mut a[..n]).ok()?;
        file.read_exact(&mut b[..n]).ok()?;
        if a[..n] != b[..n] { return Some(false); }
        left-=n as u64;
    }
    Some(true)
}
fn media_ranges(source:&[u8], root:&Path, base:&Path, master:&[u64;4])->Option<ResolvedHls> {
    let mut paths = vec![0u8; source.len()];
    let mut rows = vec![0u64; 4096 * 5];
    let mut timing = vec![0u64; 4096 * 3];
    let count = unsafe { redux_hls_parse_timed(source.as_ptr(), source.len(), paths.as_mut_ptr(), paths.len(), rows.as_mut_ptr(), rows.len(), timing.as_mut_ptr(), timing.len()) };
    if count == 0 || count > 4096 { return None; }
    let media=start_spec(source)?;
    let mut target=[0u64;3];
    if unsafe { redux_hls_start_target(master.as_ptr(),master.len(),media.as_ptr(),media.len(),rows.as_ptr(),rows.len(),timing.as_ptr(),timing.len(),count,target.as_mut_ptr(),target.len()) } != 1 { return None; }
    let mut stream_kind = 0u32;
    let mut ranges = Vec::with_capacity(count as usize);
    let mut total = 0u64;
    let mut first_map:Option<(String,u64,u64)>=None;
    let mut map_budget=32u64*1024*1024;
    for row in rows.chunks_exact(5).take(count as usize) {
        let target=local_target(root,base,row_path(&paths,row)?)?;
        let mut file = File::open(&target).ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_file() { return None; }
        let mut extent=[0u64;4];
        if unsafe { redux_hls_extent(row.as_ptr(),row.len(),meta.len(),total,extent.as_mut_ptr(),extent.len()) } != 1 { return None; }
        let (offset,length)=(extent[0],extent[1]);
        if extent[3]==1 {
            if let Some(first)=&first_map {
                if !same_map(first,&mut file,offset,length,&mut map_budget)? { return None; }
                continue;
            }
            first_map=Some((target.to_str()?.to_owned(),offset,length));
        }
        total=extent[2];
        let mut prefix = [0u8;512];
        let size = length.min(prefix.len() as u64) as usize;
        file.seek(SeekFrom::Start(offset)).ok()?;
        file.read_exact(&mut prefix[..size]).ok()?;
        stream_kind = unsafe { redux_hls_stream_kind(prefix.as_ptr(), size, stream_kind, extent[3] as u32) };
        if stream_kind == 0 { return None; }
        ranges.push((target.to_str()?.to_owned(), offset, length));
    }
    let start_ms=if target[0]==1 { Some(i64::try_from(target[1]/1_000_000).ok()?) } else { None };
    Some(ResolvedHls { ranges, start_ms, precise: target[2]==1 })
}

/// Distinguish ordinary local files/playlists from accepted or rejected HLS.
/// Master playlists choose the highest declared BANDWIDTH, first on ties.
pub fn resolve_with_start(path:&str)->Result<Option<ResolvedHls>,String> {
    let input=absolute(Path::new(path)).ok_or("Invalid local path")?;
    if !local_drive(&input) || !no_links(&input) { return Err("Unsafe or nonlocal path".into()); }
    let input=fs::canonicalize(input).map_err(|_| "Cannot resolve local path")?;
    if !local_drive(&input) { return Err("Nonlocal path".into()); }
    let ext=input.extension().and_then(|s|s.to_str()).unwrap_or("");
    let m3u8=ext.eq_ignore_ascii_case("m3u8");
    let m3u=ext.eq_ignore_ascii_case("m3u");
    let (source,oversized)=read_prefix(&input)?;
    let category=classify(&source,m3u8);
    if oversized {
        if unsafe { redux_hls_oversized(source.as_ptr(),source.len(),u32::from(m3u),u32::from(m3u8),category) } != 0 { return Err("Playlist exceeds size limit".into()); }
        return Ok(None);
    }
    let root=input.parent().ok_or("Playlist has no local directory")?;
    match category {
        0 => Ok(None),
        1 => media_ranges(&source,root,root,&[0;4]).map(Some).ok_or_else(|| "Invalid, unsupported or unsafe local HLS media playlist".into()),
        2 => {
            let mut paths=vec![0u8;source.len()];
            let mut rows=vec![0u64;64*5];
            let mut choice=[0u64;2];
            let valid=unsafe { redux_hls_master(source.as_ptr(),source.len(),paths.as_mut_ptr(),paths.len(),rows.as_mut_ptr(),rows.len(),choice.as_mut_ptr(),choice.len()) };
            if valid != 1 || unsafe { redux_hls_master_item(choice.as_ptr(),choice.len(),0) } == 0 { return Err("Invalid or unsupported local HLS master playlist".into()); }
            let mut selected=None;
            for (i,row) in rows.chunks_exact(5).take(choice[1] as usize).enumerate() {
                let disposition=unsafe { redux_hls_master_item(choice.as_ptr(),choice.len(),i as u64) };
                if disposition==0 { return Err("Invalid master rendition selection".into()); }
                let relative=row_path(&paths,row).ok_or("Invalid master rendition path")?;
                let target=local_target(root,root,relative).ok_or("Unsafe, missing or nonlocal master rendition")?;
                if disposition==2 { selected=Some(target); }
            }
            let selected=selected.ok_or("Missing master rendition")?;
            let (media,too_large)=read_prefix(&selected)?;
            if too_large || classify(&media,true) != 1 { return Err("Selected rendition is not a supported local HLS media playlist".into()); }
            let base=selected.parent().ok_or("Rendition has no local directory")?;
            let master=start_spec(&source).ok_or("Invalid HLS master start")?;
            media_ranges(&media,root,base,&master).map(Some).ok_or_else(|| "Invalid, unsupported or unsafe selected HLS rendition".into())
        },
        _ => Err("Invalid or ambiguous HLS playlist".into()),
    }
}
/// Range-only callers cannot honor a nonzero start until they adopt the start-aware API.
pub fn resolve(path:&str)->Result<Option<Vec<(String,u64,u64)>>,String> {
    match resolve_with_start(path)? {
        Some(media) if media.start_ms.is_some_and(|ms|ms != 0) => Err("HLS start requires start-aware playback".into()),
        Some(media) => Ok(Some(media.ranges)),
        None => Ok(None),
    }
}
/// Compatibility wrapper for callers that do not need classification details.
pub fn local_ranges(path:&str)->Option<Vec<(String,u64,u64)>> { resolve(path).ok().flatten() }
