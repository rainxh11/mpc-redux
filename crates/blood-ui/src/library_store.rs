use std::{
    fs, io,
    path::{Path, PathBuf},
};

unsafe extern "C" {
    fn redux_library_store_encode(folder:*const u8,folder_len:usize,text:*const u8,text_len:usize,spans:*const u64,spans_len:usize,positions:*const i64,positions_len:usize,paste:i32,remember:i32,relative:i32,out:*mut u8,out_len:usize)->u64;
    fn redux_library_store_decode(input:*const u8,input_len:usize,out:*mut u8,out_len:usize,meta:*mut u64,meta_len:usize,positions:*mut i64,positions_len:usize,needed:*mut u64,needed_len:usize)->i32;
    fn redux_library_mutation_allowed(op:i32,title:*const u8,title_len:usize,path:*const u8,path_len:usize,relative:i32,current:i32,remember:i32,timing:i32)->i32;
    fn redux_library_allowed(p: *const u8, n: usize) -> i32;
    fn redux_library_remote(p: *const u8, n: usize) -> i32;
    fn redux_library_glob(p: *const u8, pn: usize, t: *const u8, tn: usize) -> i32;
    fn redux_library_copy_policy(
        a: *const u8,
        an: usize,
        b: *const u8,
        bn: usize,
        exists: i32,
        overwrite: i32,
        merge: i32,
    ) -> i32;
    fn redux_library_equal(a: *const u8, an: usize, b: *const u8, bn: usize) -> i32;
    fn redux_library_position(ms: i64, duration: i64) -> i64;
    fn redux_library_title_valid(title: *const u8, len: usize, nonblank: i32) -> i32;
    fn redux_library_history_find(
        bytes: *const u8,
        bytes_len: usize,
        offsets: *const u64,
        offsets_len: usize,
        path: *const u8,
        path_len: usize,
    ) -> i64;
    fn redux_library_duplicate(
        a: *const u8,
        an: usize,
        ta: *const u8,
        tan: usize,
        pa: i64,
        b: *const u8,
        bn: usize,
        tb: *const u8,
        tbn: usize,
        pb: i64,
    ) -> i32;
    fn redux_library_play_start(tab: i32, position: i64) -> i64;
    fn redux_library_favorite_position(remember: i32, position: i64, duration: i64) -> i64;
    fn redux_library_view(mode: i32, keep: i32, limit: i32, count: i64, field: i32) -> i64;
    fn redux_library_action(op: i32, tab: i32, count: u64, selected: u64, mode: i32) -> i32;
    fn redux_library_change_plan(text:*const u8,text_len:usize,spans:*const u64,spans_len:usize,
        positions:*const i64,positions_len:usize,total:u64,visible:u64,selected:*const u64,selected_len:usize,
        present:*const u8,present_len:usize,op:i32,tab:i32,mode:i32,down:u32,out:*mut u64,out_len:usize)->u32;
    fn redux_library_history_order(count:u64,found:i64,out:*mut u64,out_len:usize)->u64;
    fn redux_library_history_position_plan(found:i64,ms:i64,duration:i64,out:*mut i64,out_len:usize)->u32;
    fn redux_library_history_resume(position:i64)->i64;
    fn redux_library_selection_valid(indices:*const u64,len:usize,count:u64)->u32;
    fn redux_library_subtitle_match(stem: *const u8, sn: usize, name: *const u8, nn: usize) -> i32;
}
pub fn mutation_allowed(op:i32,title:&str,path:&str,relative:bool,current:bool,remember:bool,timing:bool)->bool {
    unsafe { redux_library_mutation_allowed(op,title.as_ptr(),title.len(),path.as_ptr(),path.len(),relative.into(),current.into(),remember.into(),timing.into()) == 1 }
}
pub fn glob(pattern: &str, text: &str) -> bool {
    unsafe { redux_library_glob(pattern.as_ptr(), pattern.len(), text.as_ptr(), text.len()) != 0 }
}
pub fn remote(s: &str) -> bool {
    unsafe { redux_library_remote(s.as_ptr(), s.len()) != 0 }
}
pub fn copy_policy(
    source: &str,
    destination: &str,
    exists: bool,
    overwrite: i32,
    merge: i32,
) -> i32 {
    unsafe {
        redux_library_copy_policy(
            source.as_ptr(),
            source.len(),
            destination.as_ptr(),
            destination.len(),
            exists.into(),
            overwrite,
            merge,
        )
    }
}
pub fn allowed(s: &str) -> bool {
    unsafe { redux_library_allowed(s.as_ptr(), s.len()) != 0 }
}
pub fn title_valid(title: &str, nonblank: bool) -> bool {
    unsafe { redux_library_title_valid(title.as_ptr(), title.len(), nonblank.into()) != 0 }
}
pub fn same(a: &str, b: &str) -> bool {
    unsafe { redux_library_equal(a.as_ptr(), a.len(), b.as_ptr(), b.len()) != 0 }
}
pub fn position(ms: i64, duration: i64) -> i64 {
    unsafe { redux_library_position(ms, duration) }
}
pub fn action(op: i32, tab: i32, count: usize, selected: usize, mode: i32) -> bool {
    unsafe { redux_library_action(op, tab, count as u64, selected as u64, mode) != 0 }
}
pub fn subtitle_match(stem: &str, name: &str) -> bool {
    unsafe {
        redux_library_subtitle_match(stem.as_ptr(), stem.len(), name.as_ptr(), name.len()) != 0
    }
}

/// Blood performs the matching policy; Rust owns the borrowed packed buffers.
pub fn history_find(rows: &[Row], path: &str) -> Result<Option<usize>, ()> {
    if rows.len() > 10000 {
        return Err(());
    }
    let size = rows
        .iter()
        .try_fold(0usize, |n, r| n.checked_add(r.path.len()))
        .ok_or(())?;
    if size > 16 * 1024 * 1024 {
        return Err(());
    }
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(size).map_err(|_| ())?;
    let mut offsets = Vec::new();
    offsets.try_reserve_exact(rows.len() + 1).map_err(|_| ())?;
    offsets.push(0_u64);
    for row in rows {
        bytes.extend_from_slice(row.path.as_bytes());
        offsets.push(bytes.len() as u64);
    }
    let i = unsafe {
        redux_library_history_find(
            bytes.as_ptr(),
            bytes.len(),
            offsets.as_ptr(),
            offsets.len(),
            path.as_ptr(),
            path.len(),
        )
    };
    if i == -1 {
        Ok(None)
    } else {
        usize::try_from(i).map(Some).map_err(|_| ())
    }
}
pub fn duplicate(a: &Row, b: &Row) -> bool {
    unsafe {
        redux_library_duplicate(
            a.path.as_ptr(),
            a.path.len(),
            a.title.as_ptr(),
            a.title.len(),
            a.position,
            b.path.as_ptr(),
            b.path.len(),
            b.title.as_ptr(),
            b.title.len(),
            b.position,
        ) != 0
    }
}
pub fn play_start(tab: i32, position: i64) -> Option<i64> {
    let result = unsafe { redux_library_play_start(tab, position) };
    (result >= -1).then_some(result)
}
pub fn favorite_position(remember: bool, position: i64, duration: i64) -> Option<i64> {
    let result = unsafe { redux_library_favorite_position(remember.into(), position, duration) };
    (result >= 0).then_some(result)
}
pub fn view_field(mode: i32, keep: bool, limit: i32, count: usize, field: i32) -> Option<usize> {
    let count = i64::try_from(count).ok()?;
    usize::try_from(unsafe { redux_library_view(mode, keep.into(), limit, count, field) }).ok()
}
pub fn selection_valid(selected:&[usize],count:usize)->bool {
    let values:Vec<u64>=selected.iter().map(|&i|i as u64).collect();
    unsafe { redux_library_selection_valid(values.as_ptr(),values.len(),count as u64) == 1 }
}

// The host supplies copied row values and filesystem observations; Blood
// validates snapshot identities and returns the surviving row permutation.
pub fn change_plan(rows:&[Row],baseline:&[Row],visible:usize,selected:&[usize],present:&[u8],op:i32,tab:i32,mode:i32,down:bool)->Option<Vec<usize>> {
    let mut text=Vec::new();
    let mut spans=Vec::new();
    let mut positions=Vec::new();
    for row in rows.iter().chain(baseline) {
        let p=text.len(); text.extend_from_slice(row.path.as_bytes());
        let t=text.len(); text.extend_from_slice(row.title.as_bytes());
        spans.extend([p as u64,row.path.len() as u64,t as u64,row.title.len() as u64]);
        positions.push(row.position);
    }
    let selected:Vec<u64>=selected.iter().map(|&i|i as u64).collect();
    let mut out=vec![0u64;rows.len()+1];
    let ok=unsafe { redux_library_change_plan(text.as_ptr(),text.len(),spans.as_ptr(),spans.len(),
        positions.as_ptr(),positions.len(),rows.len() as u64,visible as u64,selected.as_ptr(),selected.len(),
        present.as_ptr(),present.len(),op,tab,mode,u32::from(down),out.as_mut_ptr(),out.len()) };
    if ok != 1 { return None; }
    let n=usize::try_from(out[0]).ok().filter(|&n|n<=rows.len())?;
    let mut seen=vec![false;rows.len()];
    out[1..=n].iter().map(|&v| {
        let i=usize::try_from(v).ok()?;
        if i>=seen.len() || seen[i] { return None; }
        seen[i]=true;
        Some(i)
    }).collect()
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub title: String,
    pub path: String,
    pub position: i64,
}
#[derive(Clone, Debug, Default)]
pub struct Data {
    pub history: Vec<Row>,
    pub files: Vec<Row>,
    pub dvds: Vec<Row>,
    pub folder: String,
    pub paste: bool,
    pub fav_remember: bool,
    pub fav_relative: bool,
}
impl Data {
    pub fn remember(&mut self, path: &str, title: &str) -> bool {
        if !allowed(path) || !title_valid(title, false) {
            return false;
        }
        let found = match history_find(&self.history, path) {
            Ok(i) => i,
            Err(()) => return false,
        };
        let mut order=vec![0u64;self.history.len()];
        let n=unsafe { redux_library_history_order(self.history.len() as u64,found.map_or(-1,|i|i as i64),order.as_mut_ptr(),order.len()) };
        let Ok(n)=usize::try_from(n) else { return false };
        if n>self.history.len() { return false; }
        let old_position=found.map_or(0,|i|self.history[i].position);
        let mut old:Vec<_>=std::mem::take(&mut self.history).into_iter().map(Some).collect();
        self.history=Vec::with_capacity(n+1);
        self.history.insert(
            0,
            Row {
                title: title.to_owned(),
                path: path.to_owned(),
                position: old_position,
            },
        );
        for &i in &order[..n] {
            self.history.push(old[i as usize].take().expect("Blood history permutation"));
        }
        if !path.contains("://") {
            if let Some(dir) = Path::new(path).parent() {
                self.folder = dir.to_string_lossy().into_owned();
            }
        }
        true
    }
    pub fn save_position(&mut self, path: &str, ms: i64, duration: i64) -> bool {
        if !allowed(path) {
            return false;
        }
        let Ok(found)=history_find(&self.history,path) else { return false };
        let mut result=[0i64;1];
        if unsafe { redux_library_history_position_plan(found.map_or(-1,|i|i as i64),ms,duration,result.as_mut_ptr(),result.len()) } != 1 { return false; }
        self.history[found.unwrap()].position=result[0];
        true
    }
    pub fn resume(&self, path: &str) -> Option<i64> {
        let i = history_find(&self.history, path).ok()??;
        let value=unsafe { redux_library_history_resume(self.history[i].position) };
        (value>=0).then_some(value)
    }
}
#[cfg(test)]
fn hex(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        use std::fmt::Write;
        let _ = write!(out, "{b:02x}");
    }
    out
}
#[cfg(test)]
fn unhex(s: &str) -> Option<String> {
    if s.len() % 2 != 0 || s.len() > 65536 {
        return None;
    }
    let mut b = Vec::with_capacity(s.len() / 2);
    for x in s.as_bytes().chunks_exact(2) {
        b.push(u8::from_str_radix(std::str::from_utf8(x).ok()?, 16).ok()?);
    }
    String::from_utf8(b).ok()
}
#[cfg(test)]
fn legacy_encode(data: &Data) -> String {
    let mut text = format!(
        "BLOOD-LIBRARY-1\nS\t{}\t{}\t{}\t{}\n",
        u8::from(data.paste),
        u8::from(data.fav_remember),
        u8::from(data.fav_relative),
        hex(&data.folder)
    );
    for (tag, rows) in [("H", &data.history), ("F", &data.files), ("D", &data.dvds)] {
        for r in rows {
            text.push_str(&format!(
                "{tag}\t{}\t{}\t{}\n",
                hex(&r.title),
                hex(&r.path),
                r.position
            ));
        }
    }
    text
}
#[cfg(test)]
fn legacy_decode(text: &str) -> io::Result<Data> {
    let bad = || io::Error::new(io::ErrorKind::InvalidData, "Invalid library data");
    let mut lines = text.lines();
    if lines.next() != Some("BLOOD-LIBRARY-1") {
        return Err(bad());
    }
    let mut out = Data::default();
    let mut setting = false;
    for line in lines {
        let p: Vec<_> = line.split('\t').collect();
        if p.first() == Some(&"S") && p.len() == 5 && !setting {
            let b = |s: &str| match s {
                "0" => Some(false),
                "1" => Some(true),
                _ => None,
            };
            out.paste = b(p[1]).ok_or_else(bad)?;
            out.fav_remember = b(p[2]).ok_or_else(bad)?;
            out.fav_relative = b(p[3]).ok_or_else(bad)?;
            out.folder = unhex(p[4]).ok_or_else(bad)?;
            setting = true;
        } else if p.len() == 4 && matches!(p[0], "H" | "F" | "D") {
            let row = Row {
                title: unhex(p[1]).ok_or_else(bad)?,
                path: unhex(p[2]).ok_or_else(bad)?,
                position: p[3].parse::<i64>().map_err(|_| bad())?,
            };
            if !allowed(&row.path) || row.position < 0 {
                return Err(bad());
            }
            let rows = match p[0] {
                "H" => &mut out.history,
                "F" => &mut out.files,
                _ => &mut out.dvds,
            };
            if rows.len() >= 10000 {
                return Err(bad());
            }
            rows.push(row);
        } else {
            return Err(bad());
        }
    }
    if !setting {
        return Err(bad());
    }
    Ok(out)
}
fn invalid_data() -> io::Error { io::Error::new(io::ErrorKind::InvalidData, "Invalid library data") }
fn encode(data: &Data) -> io::Result<Vec<u8>> {
    let mut text=Vec::new();
    let mut spans=Vec::new();
    let mut positions=Vec::new();
    for (tag,rows) in [(1_u64,&data.history),(2,&data.files),(3,&data.dvds)] {
        for row in rows {
            let title=text.len(); text.extend_from_slice(row.title.as_bytes());
            let path=text.len(); text.extend_from_slice(row.path.as_bytes());
            spans.extend([tag,title as u64,row.title.len() as u64,path as u64,row.path.len() as u64]);
            positions.push(row.position);
        }
    }
    let call=|out:*mut u8,len:usize| unsafe { redux_library_store_encode(data.folder.as_ptr(),data.folder.len(),text.as_ptr(),text.len(),spans.as_ptr(),spans.len(),positions.as_ptr(),positions.len(),data.paste.into(),data.fav_remember.into(),data.fav_relative.into(),out,len) };
    let len=usize::try_from(call(std::ptr::null_mut(),0)).map_err(|_| invalid_data())?;
    if len == usize::MAX { return Err(invalid_data()); }
    let mut result=vec![0;len];
    if call(result.as_mut_ptr(),result.len()) != len as u64 { return Err(invalid_data()); }
    Ok(result)
}
fn decode(text: &str) -> io::Result<Data> {
    let mut needed=[0_u64;3];
    let status=unsafe { redux_library_store_decode(text.as_ptr(),text.len(),std::ptr::null_mut(),0,std::ptr::null_mut(),0,std::ptr::null_mut(),0,needed.as_mut_ptr(),needed.len()) };
    if status != 2 { return Err(invalid_data()); }
    let bytes_len=usize::try_from(needed[0]).map_err(|_|invalid_data())?;
    let words_len=usize::try_from(needed[1]).map_err(|_|invalid_data())?;
    let rows_len=usize::try_from(needed[2]).map_err(|_|invalid_data())?;
    if bytes_len>16*1024*1024 || rows_len>30000 || words_len != 6+rows_len*5 { return Err(invalid_data()); }
    let mut bytes=vec![0;bytes_len]; let mut words=vec![0;words_len]; let mut positions=vec![0;rows_len];
    let status=unsafe { redux_library_store_decode(text.as_ptr(),text.len(),bytes.as_mut_ptr(),bytes.len(),words.as_mut_ptr(),words.len(),positions.as_mut_ptr(),positions.len(),needed.as_mut_ptr(),needed.len()) };
    if status != 1 || needed != [bytes_len as u64,words_len as u64,rows_len as u64] || words[5] != rows_len as u64 { return Err(invalid_data()); }
    let field=|a:u64,n:u64| -> io::Result<String> {
        let a=usize::try_from(a).map_err(|_|invalid_data())?; let n=usize::try_from(n).map_err(|_|invalid_data())?;
        let end=a.checked_add(n).ok_or_else(invalid_data)?;
        String::from_utf8(bytes.get(a..end).ok_or_else(invalid_data)?.to_vec()).map_err(|_|invalid_data())
    };
    if words[..3].iter().any(|&v|v>1) { return Err(invalid_data()); }
    let mut data=Data { paste:words[0]!=0,fav_remember:words[1]!=0,fav_relative:words[2]!=0,folder:field(words[3],words[4])?,..Data::default() };
    for (i,chunk) in words[6..].chunks_exact(5).enumerate() {
        let row=Row { title:field(chunk[1],chunk[2])?,path:field(chunk[3],chunk[4])?,position:positions[i] };
        match chunk[0] { 1=>data.history.push(row),2=>data.files.push(row),3=>data.dvds.push(row),_=>return Err(invalid_data()) }
    }
    Ok(data)
}
pub fn load(dir: &Path) -> io::Result<Data> {
    let path = dir.join("blood-library-v1.dat");
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() > 16 * 1024 * 1024 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Library too large",
            ));
        }
    }
    match fs::read_to_string(path) {
        Ok(s) if s.len() <= 16 * 1024 * 1024 => decode(&s),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Library too large",
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Data::default()),
        Err(e) => Err(e),
    }
}
pub fn save(dir: &Path, data: &Data) -> io::Result<()> {
    let encoded = encode(data)?;
    fs::create_dir_all(dir)?;
    let path = dir.join("blood-library-v1.dat");
    use std::{
        io::Write,
        sync::atomic::{AtomicU64, Ordering},
    };
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let tmp: PathBuf = dir.join(format!(
        "blood-library-v1.{}.{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)?;
    if let Err(error) = file
        .write_all(&encoded)
        .and_then(|_| file.sync_all())
    {
        drop(file);
        let _ = fs::remove_file(&tmp);
        return Err(error);
    }
    drop(file);
    // Keep the previous snapshot as a recovery copy.
    let backup = dir.join("blood-library-v1.bak");
    if path.exists() {
        if let Err(e)=fs::copy(&path, &backup) { let _=fs::remove_file(&tmp); return Err(e); }
    }
    if let Err(e) = replace(&tmp, &path) {
        let _=fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

#[cfg(windows)]
fn replace(source: &Path, destination: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    unsafe extern "system" {
        fn MoveFileExW(a: *const u16, b: *const u16, flags: u32) -> i32;
    }
    let a: Vec<_> = source.as_os_str().encode_wide().chain([0]).collect();
    let b: Vec<_> = destination.as_os_str().encode_wide().chain([0]).collect();
    if unsafe { MoveFileExW(a.as_ptr(), b.as_ptr(), 9) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
#[cfg(not(windows))]
fn replace(source: &Path, destination: &Path) -> io::Result<()> {
    fs::rename(source, destination)
}

// The temporary file is owned by this transfer and only published on success.
pub fn copy_local(
    source: &Path,
    destination: &Path,
    overwrite: bool,
    cancel: &std::sync::atomic::AtomicBool,
    mut progress: impl FnMut(usize),
) -> io::Result<bool> {
    use std::{
        io::{Read, Write},
        sync::atomic::{AtomicU64, Ordering},
    };
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if copy_policy(
        &source.to_string_lossy(),
        &destination.to_string_lossy(),
        destination.exists(),
        overwrite.into(),
        0,
    ) != 1
    {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Invalid or existing destination",
        ));
    }
    if destination.exists() && same_file(source, destination)? {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Source and destination are the same",
        ));
    }
    let mut src = fs::File::open(source)?;
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let temp = parent.join(format!(
        ".blood-copy-{}-{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let result = (|| -> io::Result<bool> {
        let mut buf = vec![0; 256 * 1024];
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Ok(false);
            }
            let n = src.read(&mut buf)?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])?;
            progress(n);
        }
        out.sync_all()?;
        drop(out);
        if cancel.load(Ordering::Relaxed) {
            return Ok(false);
        }
        copy_replace(&temp, destination, overwrite)?;
        Ok(true)
    })();
    if !matches!(result, Ok(true)) {
        let _ = fs::remove_file(&temp);
    }
    result
}
#[cfg(windows)]
pub fn same_file(a: &Path, b: &Path) -> io::Result<bool> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    fn identity(path: &Path) -> io::Result<(u32, u32, u32)> {
        let file = fs::File::open(path)?;
        let mut data = BY_HANDLE_FILE_INFORMATION::default();
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut data) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((
            data.dwVolumeSerialNumber,
            data.nFileIndexHigh,
            data.nFileIndexLow,
        ))
    }
    Ok(identity(a)? == identity(b)?)
}
#[cfg(unix)]
pub fn same_file(a: &Path, b: &Path) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let a = fs::metadata(a)?;
    let b = fs::metadata(b)?;
    Ok((a.dev(), a.ino()) == (b.dev(), b.ino()))
}
#[cfg(windows)]
fn copy_replace(source: &Path, destination: &Path, overwrite: bool) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    unsafe extern "system" {
        fn MoveFileExW(a: *const u16, b: *const u16, flags: u32) -> i32;
    }
    let a: Vec<_> = source.as_os_str().encode_wide().chain([0]).collect();
    let b: Vec<_> = destination.as_os_str().encode_wide().chain([0]).collect();
    if unsafe { MoveFileExW(a.as_ptr(), b.as_ptr(), if overwrite { 9 } else { 8 }) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
#[cfg(not(windows))]
fn copy_replace(source: &Path, destination: &Path, overwrite: bool) -> io::Result<()> {
    if overwrite {
        fs::rename(source, destination)
    } else {
        fs::hard_link(source, destination)?;
        fs::remove_file(source)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    fn scratch() -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let base = std::env::var_os("BLOOD_LIBRARY_TEST_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!(
            "blood-library-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        dir
    }
    #[test]
    fn v1_codec_matches_independent_bytes_and_legacy_truncations() {
        let _runtime=crate::BloodThread::enter().unwrap();
        let fixture="BLOOD-LIBRARY-1\nS\t1\t0\t1\t\nH\td985\t432e6d6b76\t42\nF\t\t782e6d6b76\t0\n";
        let data=decode(fixture).unwrap();
        assert_eq!(data.history[0],Row{title:"م".into(),path:"C.mkv".into(),position:42});
        assert_eq!(data.files[0],Row{title:"".into(),path:"x.mkv".into(),position:0});
        assert_eq!(encode(&data).unwrap(),fixture.as_bytes());
        assert_eq!(encode(&data).unwrap(),legacy_encode(&data).as_bytes());
        for i in 0..=fixture.len() {
            let part=&fixture[..i];
            let old=legacy_decode(part); let new=decode(part);
            assert_eq!(old.is_ok(),new.is_ok(),"truncation at {i}: {part:?}");
            if let (Ok(old),Ok(new))=(old,new) { assert_eq!(legacy_encode(&old),legacy_encode(&new)); }
        }
        for input in [
            "BLOOD-LIBRARY-1\r\nS\t0\t0\t0\t\r\nH\t\t78\t+0001\r\n",
            "BLOOD-LIBRARY-1\nH\t\t78\t-0\nS\t0\t1\t0\t",
            "BLOOD-LIBRARY-1\nS\t0\t0\t0\t\nH\t+1\t78\t0\n",
            "BLOOD-LIBRARY-1\nS\t0\t0\t0\t\nH\tff\t78\t0\n",
            "BLOOD-LIBRARY-1\nS\t0\t0\t0\t\nH\t\t78\t9223372036854775808\n",
            "BLOOD-LIBRARY-1\nS\t0\t0\t0\t\nS\t0\t0\t0\t\n",
        ] {
            let old=legacy_decode(input); let new=decode(input);
            assert_eq!(old.is_ok(),new.is_ok(),"{input:?}");
            if let (Ok(old),Ok(new))=(old,new) { assert_eq!(legacy_encode(&old),legacy_encode(&new)); }
        }
    }
    #[test]
    fn disk_history_deduplicates_and_restores_positions() {
        let _runtime = crate::BloodThread::enter().expect("Blood runtime");
        let dir = scratch();
        let mut data = load(&dir).unwrap();
        assert!(data.remember(r"D:\Movies\épisode.mkv", "First"));
        assert!(data.save_position(r"d:/movies/épisode.mkv", 5_500, 50_000));
        assert!(data.remember(r"D:\Movies\Second.mkv", "Second"));
        assert!(data.remember(r"d:/movies/épisode.mkv", "Renamed"));
        assert!(!data.remember("http://127.0.0.1/movie?token=secret", "Private"));
        save(&dir, &data).unwrap();
        let mut data = load(&dir).unwrap();
        assert_eq!(data.history.len(), 2);
        assert_eq!(data.history[0].title, "Renamed");
        assert_eq!(data.resume(r"D:\Movies\épisode.mkv"), Some(5_500));
        assert!(data.save_position(r"D:\Movies\épisode.mkv", 50_000, 50_000));
        save(&dir, &data).unwrap();
        assert_eq!(load(&dir).unwrap().resume(r"D:\Movies\épisode.mkv"), None);
        fs::remove_file(dir.join("blood-library-v1.dat")).unwrap();
        fs::remove_file(dir.join("blood-library-v1.bak")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn corrupted_profile_is_rejected_without_rewriting() {
        let _runtime = crate::BloodThread::enter().expect("Blood runtime");
        let dir = scratch();
        let path = dir.join("blood-library-v1.dat");
        let bytes = b"BLOOD-LIBRARY-1\nH\tbroken\n";
        fs::write(&path, bytes).unwrap();
        assert!(load(&dir).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn actual_copy_cancel_overwrite_and_hardlink() {
        let _runtime = crate::BloodThread::enter().expect("Blood runtime");
        let dir = scratch();
        let source = dir.join("source.bin");
        let target = dir.join("target.bin");
        let alias = dir.join("alias.bin");
        let bytes = vec![42u8; 600_000];
        fs::write(&source, &bytes).unwrap();
        let cancel = AtomicBool::new(false);
        let mut written = 0;
        assert!(copy_local(&source, &target, false, &cancel, |n| written += n).unwrap());
        assert_eq!(written, bytes.len());
        assert_eq!(fs::read(&target).unwrap(), bytes);
        fs::write(&target, b"original").unwrap();
        assert!(copy_local(&source, &target, false, &cancel, |_| {}).is_err());
        cancel.store(true, Ordering::Relaxed);
        assert!(!copy_local(&source, &target, true, &cancel, |_| {}).unwrap());
        assert_eq!(fs::read(&target).unwrap(), b"original");
        cancel.store(false, Ordering::Relaxed);
        assert!(copy_local(&source, &target, true, &cancel, |_| {}).unwrap());
        assert_eq!(fs::read(&target).unwrap(), bytes);
        fs::hard_link(&source, &alias).unwrap();
        assert!(same_file(&source, &alias).unwrap());
        assert!(copy_local(&source, &alias, true, &cancel, |_| {}).is_err());
        fs::remove_file(source).unwrap();
        fs::remove_file(target).unwrap();
        fs::remove_file(alias).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn route_privacy_and_matching_are_backed_by_blood() {
        let _runtime = crate::BloodThread::enter().expect("Blood runtime");
        assert!(allowed("https://example.org/video"));
        assert!(!allowed("https://example.org/video?token=secret"));
        assert!(!allowed("http://foo.localhost./video"));
        assert!(!allowed("http://127.0.0.1/video"));
        assert!(!same("https://example.org/A", "https://example.org/a"));
        assert!(subtitle_match("Film", "film.en.srt"));
        assert!(!subtitle_match("Film", "film2.srt"));
        assert!(glob("*subs", "EnglishSUBS"));
        assert!(!glob("*sub", "subs"));
        assert_eq!(copy_policy(r"D:\a", r"D:\b", true, 0, 0), 2);
        assert_eq!(copy_policy(r"D:\a", r"d:/A", true, 1, 0), 0);
    }
}

#[cfg(test)]
mod session_policy_tests {
    use super::*;

    #[test]
    fn session_roundtrip_uses_blood_identity_and_duration_policy() {
        let _runtime = crate::BloodThread::enter().expect("Blood runtime");
        let base = std::env::var_os("BLOOD_LIBRARY_TEST_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!("session-roundtrip-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut data = Data::default();
        assert!(data.remember(r"D:\Media\مرحبا-épisode.mkv", "عنوان"));
        assert!(data.save_position(r"d:/media/مرحبا-épisode.mkv", 500, 30001));
        assert!(data.remember(r"d:/media/مرحبا-épisode.mkv", "Renamed"));
        assert_eq!(data.history.len(), 1);
        assert_eq!(data.resume(r"D:\MEDIA\مرحبا-épisode.mkv"), Some(500));
        assert!(data.remember(r"D:\Media\another.mkv", "Another"));
        assert_eq!(data.history[0].title, "Another");
        save(&dir, &data).unwrap();
        let mut reopened = load(&dir).unwrap();
        assert_eq!(reopened.resume(r"D:\Media\مرحبا-épisode.mkv"), Some(500));
        assert!(reopened.save_position(r"D:\Media\مرحبا-épisode.mkv", 10000, 30000));
        assert_eq!(reopened.resume(r"D:\Media\مرحبا-épisode.mkv"), None);
        save(&dir, &reopened).unwrap();
        assert_eq!(
            load(&dir).unwrap().resume(r"D:\Media\مرحبا-épisode.mkv"),
            None
        );
        assert_eq!(favorite_position(true, 12345, 50000), Some(12345));
        assert_eq!(favorite_position(false, 12345, 50000), Some(0));
        assert_eq!(play_start(0, 0), Some(-1));
        assert_eq!(play_start(1, 0), Some(0));
        let a = Row {
            path: "é".into(),
            title: "عنوان".into(),
            position: 1500,
        };
        let b = Row {
            position: 1999,
            ..a.clone()
        };
        assert!(duplicate(&a, &b));
        assert_eq!(view_field(1, true, 1, 2, 1), Some(1));
        assert_eq!(view_field(0, false, 1, 2, 1), Some(2));
        fs::remove_file(dir.join("blood-library-v1.dat")).unwrap();
        fs::remove_file(dir.join("blood-library-v1.bak")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn session_views_reject_ambiguous_rows_and_preserve_unicode() {
        let _runtime = crate::BloodThread::enter().expect("Blood runtime");
        assert!(title_valid("ملف é", true));
        assert!(!title_valid("   ", true));
        assert!(!title_valid("a\u{85}b", false));
        assert!(!allowed("   "));
        let mut data = Data::default();
        assert!(data.remember(r"C:\Film\É.mkv", "ملف"));
        assert!(data.remember(r"c:/film/É.mkv", "Edited"));
        assert_eq!(data.history.len(), 1);
        assert!(!data.remember(r"C:\Film\bad.mkv", "bad\nname"));
        let row = Row {
            title: "عنوان".into(),
            path: r"C:\Film\É.mkv".into(),
            position: 1500,
        };
        assert!(duplicate(
            &row,
            &Row {
                position: 1999,
                ..row.clone()
            }
        ));
        assert!(!duplicate(
            &row,
            &Row {
                position: 2000,
                ..row.clone()
            }
        ));
        assert_eq!(view_field(3, true, 20, 50, 1), Some(20));
        assert_eq!(view_field(1, false, 20, 50, 1), Some(0));
        assert_eq!(favorite_position(true, 50001, 50000), None);
    }
}
