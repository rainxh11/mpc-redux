use std::{
    ffi::c_void,
    fs,
    path::{Path, PathBuf},
    ptr,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

unsafe extern "C" {
    fn redux_playlist_chapter_record(
        index: u64,
        start: u64,
        end: u64,
        has_title: u32,
        title: *const u8,
        title_len: usize,
        out: *mut u8,
        out_len: usize,
    ) -> u64;
    fn redux_playlist_duration_display(ms: i64, out: *mut u8, len: usize) -> u64;
    fn redux_playlist_record_timed(
        format: u32,
        index: u64,
        path: *const u8,
        path_len: usize,
        label: *const u8,
        label_len: usize,
        duration: i64,
        selected: u32,
        out: *mut u8,
        out_len: usize,
    ) -> u64;
    fn redux_playlist_cue_plan(
        data: *const u8,
        len: usize,
        out: *mut u64,
        out_len: usize,
        work: *mut u64,
        work_len: usize,
    ) -> u64;
    fn redux_playlist_cue_groups(paths: *const u8, paths_len: usize, offsets: *const u64, offsets_len: usize, files: *const u32, files_len: usize, times: *const u64, times_len: usize, groups: *mut u32, groups_len: usize, ends: *mut u64, ends_len: usize) -> u32;
    fn redux_playlist_raw_cue_validate(
        data: *const u8,
        len: usize,
        work: *mut u64,
        work_len: usize,
    ) -> i32;
    fn redux_playlist_id_batch(first: u32, count: u64) -> u64;
    fn redux_playlist_frame(
        format: u32,
        count: u64,
        footer: u32,
        out: *mut u8,
        out_len: usize,
    ) -> u64;
    fn redux_playlist_input_kind(path: *const u8, path_len: usize, directory: u32) -> u32;
    fn redux_playlist_folder_media(path: *const u8, path_len: usize, explorer: u32) -> u32;
    fn redux_playlist_order(
        text: *const u8,
        text_len: usize,
        offsets: *const u64,
        offsets_len: usize,
        groups: *const u32,
        groups_len: usize,
        keys: *const u64,
        keys_len: usize,
        mode: u32,
        reverse: u32,
        seed: u64,
        out: *mut u32,
        out_len: usize,
    ) -> u32;
    fn redux_playlist_select(
        live: *const u32,
        live_len: usize,
        requested: *const u32,
        requested_len: usize,
        mask: *mut u8,
        mask_len: usize,
    ) -> i32;
    fn redux_playlist_state_tab_plan(tabs:*const u32, tabs_len:usize, active:u64, id:u32,
        action:u32, name:*const u8, name_len:usize, next_tab:u32, out:*mut u64, out_len:usize)->i32;
    fn redux_playlist_state_open_selection(ids:*const u32,len:usize,requested:u32)->u64;
    fn redux_playlist_state_removed(ids:*const u32,ids_len:usize,removed:*const u8,removed_len:usize,
        current:u32,selected:u32,out:*mut u64,out_len:usize)->u32;
    fn redux_playlist_state_append_selection(flags:*const u8,len:usize,was_empty:u32)->i64;
    fn redux_playlist_state_attachments(text:*const u8,text_len:usize,offsets:*const u64,offsets_len:usize)->u32;
    fn redux_playlist_action_allowed(action: u32, explorer: u32) -> u32;
    #[cfg(test)]
    fn redux_playlist_record_info(format: u32, line: *const u8, len: usize) -> u64;
    fn redux_playlist_indexed_plan(
        data: *const u8,
        len: usize,
        format: u32,
        out: *mut u64,
        out_len: usize,
        work: *mut u64,
        work_len: usize,
    ) -> u64;
    fn redux_playlist_indexed_group(plan: *const u64, plan_len: usize, format: u32, out: *mut u32, out_len: usize) -> u32;
    fn redux_playlist_attachment(
        index: u64,
        subtitle: u32,
        path: *const u8,
        path_len: usize,
        out: *mut u8,
        out_len: usize,
    ) -> u64;
    fn redux_playlist_export_relative(base: *const u8, base_len: usize, paths: *const u8, paths_len: usize, offsets: *const u64, offsets_len: usize, out: *mut u64, out_len: usize) -> u32;
    fn redux_playlist_record(
        format: u32,
        index: u64,
        path: *const u8,
        path_len: usize,
        label: *const u8,
        label_len: usize,
        out: *mut u8,
        out_len: usize,
    ) -> u64;
    fn redux_playlist_navigate(ids: *const u32, ids_len: usize, folders: *const u8, folders_len: usize, current: u32, direction: i32, shuffle: u64) -> u32;
    fn redux_playlist_move(count: u64, index: u64, direction: i32) -> u64;
    fn redux_playlist_m3u_plan(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u64;
    fn redux_playlist_legacy_xml_plan(data:*const u8,len:usize,format:u32,out:*mut u64,out_len:usize)->u64;
    fn redux_playlist_legacy_xml_decode(data:*const u8,len:usize,out:*mut u8,out_len:usize)->u64;
    fn redux_playlist_legacy_uri(data:*const u8,len:usize,format:u32,out:*mut u8,out_len:usize)->u64;
    fn redux_playlist_legacy_xml_self(format:u32,matching:u32)->u32;
    fn redux_playlist_dpl_plan(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u64;
    fn redux_playlist_asx_plan(data: *const u8, len: usize, out: *mut u64, out_len: usize) -> u64;
    fn redux_playlist_asx_unescape(
        value: *const u8,
        len: usize,
        out: *mut u8,
        out_len: usize,
    ) -> u64;
    fn redux_playlist_resolve(
        base: *const u8,
        base_len: usize,
        path: *const u8,
        path_len: usize,
        out: *mut u8,
        out_len: usize,
    ) -> u64;
    fn redux_playlist_path_kind(path: *const u8, len: usize) -> u32;
}

#[derive(Clone, Debug)]
pub struct PlaylistEntry {
    pub id: u32,
    pub path: String,
    pub label: String,
    pub folder: bool,
    pub audio: Vec<String>,
    pub subtitles: Vec<String>,
    pub chapters: Vec<crate::decode::Chapter>,
    pub duration_ms: Option<i64>,
}
#[derive(Clone)]
struct Tab {
    id: u32,
    name: String,
    entries: Vec<PlaylistEntry>,
    explorer: Option<PathBuf>,
    sort: u32,
    reverse: bool,
}
pub struct Playlist {
    tabs: Vec<Tab>,
    active: usize,
    current: Option<u32>,
    playing_path: Option<String>,
    selected: Option<u32>,
    next_id: u32,
    next_tab: u32,
    flags: u32,
}
impl Default for Playlist {
    fn default() -> Self {
        Self {
            tabs: vec![Tab {
                id: 1,
                name: "Playlist".into(),
                entries: vec![],
                explorer: None,
                sort: 1,
                reverse: false,
            }],
            active: 0,
            current: None,
            playing_path: None,
            selected: None,
            next_id: 1,
            next_tab: 2,
            flags: 128 | 256,
        }
    }
}
impl Playlist {
    pub fn entries(&self) -> &[PlaylistEntry] {
        &self.tabs[self.active].entries
    }
    pub fn current_id(&self) -> Option<u32> {
        self.current
    }
    pub fn current_chapters(&self) -> Vec<crate::decode::Chapter> {
        self.current
            .and_then(|id| {
                self.tabs
                    .iter()
                    .flat_map(|t| t.entries.iter())
                    .find(|e| e.id == id)
            })
            .map(|e| e.chapters.clone())
            .unwrap_or_default()
    }
    pub fn selected_id(&self) -> Option<u32> {
        self.selected
    }
    pub fn path(&self) -> Option<&str> {
        self.playing_path.as_deref()
    }
    fn id(&mut self) -> Option<u32> {
        let id = self.next_id;
        let next = unsafe { redux_playlist_id_batch(id, 1) };
        if next == 0 {
            return None;
        }
        self.next_id = next as u32;
        Some(id)
    }
    pub fn append(&mut self, paths: &[String]) -> bool {
        if self.tabs[self.active].explorer.is_some() {
            return false;
        }
        let mut resolved = Vec::new();
        for p in paths {
            if let Err(error) = collect(Path::new(p), &mut resolved) {
                crate::set_error(&error);
                return false;
            }
        }
        let was_empty = self.tabs[self.active].entries.is_empty();
        let flags:Vec<u8>=resolved.iter().map(|e|u8::from(e.selected)).collect();
        let selected=unsafe { redux_playlist_state_append_selection(flags.as_ptr(),flags.len(),u32::from(was_empty)) };
        if selected < 0 {
            crate::set_error("Multiple selected playlist items");
            return false;
        }
        let first = self.next_id;
        let next = unsafe { redux_playlist_id_batch(first, resolved.len() as u64) };
        if next == 0 {
            return false;
        }
        self.next_id = next as u32;
        for (offset, source) in resolved.into_iter().enumerate() {
            let id = first + offset as u32;
            let path = source.path;
            if selected == offset as i64 + 1 {
                self.selected = Some(id);
            }
            let label = source.label.unwrap_or_else(|| {
                Path::new(&path)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&path)
                    .to_owned()
            });
            self.tabs[self.active].entries.push(PlaylistEntry {
                id,
                path,
                label,
                folder: false,
                audio: source.audio,
                subtitles: source.subtitles,
                chapters: source.chapters,
                duration_ms: source.duration_ms,
            });
        }
        true
    }
    /// Append one media item with explicit companion files transactionally.
    pub fn append_group(
        &mut self,
        source: String,
        audio: Vec<String>,
        subtitles: Vec<String>,
    ) -> bool {
        if self.tabs[self.active].explorer.is_some()
            || !playlist_attachment_paths_valid(&audio,&subtitles)
        {
            return false;
        }
        let mut staged = Playlist {
            next_id: self.next_id,
            ..Playlist::default()
        };
        if !staged.append(&[source]) || staged.entries().len() != 1 {
            return false;
        }
        let mut entry = staged.tabs[0].entries.remove(0);
        entry.audio.extend(audio);
        entry.subtitles.extend(subtitles);
        self.next_id = staged.next_id;
        self.tabs[self.active].entries.push(entry);
        true
    }
    /// Replace the active list with one media item and explicit companions.
    /// On failure, playlist entries, selection, playback and counters remain unchanged.
    pub fn open_group(
        &mut self,
        source: String,
        audio: Vec<String>,
        subtitles: Vec<String>,
    ) -> bool {
        if !playlist_attachment_paths_valid(&audio,&subtitles) {
            return false;
        }
        let mut staged = Playlist {
            next_id: self.next_id,
            ..Playlist::default()
        };
        if !staged.open(&[source]) || staged.entries().len() != 1 {
            return false;
        }
        staged.tabs[0].entries[0].audio.extend(audio);
        staged.tabs[0].entries[0].subtitles.extend(subtitles);
        self.next_id = staged.next_id;
        self.current = staged.current;
        self.selected = staged.selected;
        self.playing_path = staged.playing_path;
        self.tabs[self.active].entries = std::mem::take(&mut staged.tabs[0].entries);
        true
    }
    pub fn open(&mut self, paths: &[String]) -> bool {
        let mut tmp = Playlist {
            next_id: self.next_id,
            ..Playlist::default()
        };
        if !tmp.append(paths) {
            return false;
        }
        self.next_id = tmp.next_id;
        self.tabs[self.active].entries = std::mem::take(&mut tmp.tabs[0].entries);
        let ids:Vec<u32>=self.tabs[self.active].entries.iter().map(|e|e.id).collect();
        let index=unsafe { redux_playlist_state_open_selection(ids.as_ptr(),ids.len(),tmp.selected.unwrap_or(0)) };
        let selected=index.checked_sub(1).and_then(|i|usize::try_from(i).ok()).and_then(|i|self.tabs[self.active].entries.get(i));
        self.current = selected.map(|e| e.id);
        self.playing_path = selected.map(|e| e.path.clone());
        self.selected = self.current;
        true
    }
    pub fn play(&mut self, id: u32) -> bool {
        let Some(path) = self
            .entries()
            .iter()
            .find(|e| e.id == id && !e.folder)
            .map(|e| e.path.clone())
        else {
            return false;
        };
        self.current = Some(id);
        self.playing_path = Some(path);
        self.selected = Some(id);
        true
    }
    fn step(&mut self, direction: i32) -> bool {
        // Blood owns eligibility and stable-id navigation; Rust supplies a
        // compact snapshot without borrowing self across playback mutation.
        let ids: Vec<u32> = self.entries().iter().map(|e| e.id).collect();
        let folders: Vec<u8> = self.entries().iter().map(|e| u8::from(e.folder)).collect();
        static SEED: AtomicU64 = AtomicU64::new(1);
        let shuffle = if self.flags & 2 != 0 {
            let time = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos() as u64;
            (time ^ SEED.fetch_add(1, Ordering::Relaxed)) | 1
        } else {
            0
        };
        let next = unsafe {
            redux_playlist_navigate(ids.as_ptr(), ids.len(), folders.as_ptr(), folders.len(), self.current.unwrap_or(0), direction, shuffle)
        };
        next != 0 && self.play(next)
    }
    pub fn next(&mut self) -> bool {
        self.step(1)
    }
    pub fn previous(&mut self) -> bool {
        self.step(-1)
    }
    fn load_explorer(&mut self, path: PathBuf) -> bool {
        let Ok(list) = fs::read_dir(&path) else {
            return false;
        };
        let mut rows = Vec::new();
        if let Some(parent) = path.parent() {
            rows.push((parent.to_path_buf(), true, "Parent folder".to_owned()));
        }
        let mut children: Vec<_> = list
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let metadata = entry.file_type().ok()?;
                if !metadata.is_dir() && !metadata.is_file() {
                    return None;
                }
                if metadata.is_file() {
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    if unsafe { redux_playlist_folder_media(name.as_ptr(), name.len(), 1) } == 0 { return None; }
                }
                Some((
                    entry.path(),
                    metadata.is_dir(),
                    entry.file_name().to_string_lossy().into_owned(),
                ))
            })
            .collect();
        let sort = self.tabs[self.active].sort;
        let names = children.iter().map(|row| row.2.clone()).collect();
        let groups = children.iter().map(|row| u32::from(!row.1)).collect();
        let keys = children
            .iter()
            .map(|row| {
                let metadata = fs::metadata(&row.0).ok();
                match sort {
                    2 => metadata
                        .and_then(|m| m.modified().ok())
                        .and_then(|v| v.duration_since(UNIX_EPOCH).ok())
                        .map(|v| v.as_nanos().min((u64::MAX - 1) as u128) as u64 + 1)
                        .unwrap_or(0),
                    3 => metadata
                        .and_then(|m| m.created().ok())
                        .and_then(|v| v.duration_since(UNIX_EPOCH).ok())
                        .map(|v| v.as_nanos().min((u64::MAX - 1) as u128) as u64 + 1)
                        .unwrap_or(0),
                    4 => metadata.map(|m| m.len().saturating_add(1)).unwrap_or(0),
                    _ => 0,
                }
            })
            .collect();
        if !playlist_reorder(
            &mut children,
            names,
            groups,
            keys,
            if sort == 1 { 6 } else { 7 },
            self.tabs[self.active].reverse,
            0,
        ) {
            return false;
        }
        rows.extend(children);
        if rows.len() > (u32::MAX - self.next_id) as usize {
            return false;
        }
        let mut entries = Vec::with_capacity(rows.len());
        for (path, folder, label) in rows {
            let Some(id) = self.id() else { return false };
            entries.push(PlaylistEntry {
                id,
                path: path.to_string_lossy().into_owned(),
                label,
                folder,
                audio: Vec::new(),
                subtitles: Vec::new(),
                chapters: Vec::new(),
                duration_ms: None,
            });
        }
        self.tabs[self.active].entries = entries;
        self.tabs[self.active].explorer = Some(path);
        self.selected = None;
        true
    }
    fn active_id(&self) -> u32 {
        self.tabs[self.active].id
    }
}

// Blood decides the permutation; the host moves owned entries only after the
// complete permutation has been validated.
fn playlist_reorder<T>(
    items: &mut Vec<T>,
    names: Vec<String>,
    groups: Vec<u32>,
    keys: Vec<u64>,
    mode: u32,
    reverse: bool,
    seed: u64,
) -> bool {
    let n = items.len();
    if names.len() != n || groups.len() != n || keys.len() != n || n > u32::MAX as usize {
        return false;
    }
    let mut text = Vec::new();
    let mut offsets = Vec::with_capacity(n + 1);
    offsets.push(0u64);
    for name in names {
        text.extend_from_slice(name.as_bytes());
        offsets.push(text.len() as u64);
    }
    let mut order = vec![0u32; n];
    if unsafe {
        redux_playlist_order(
            text.as_ptr(),
            text.len(),
            offsets.as_ptr(),
            offsets.len(),
            groups.as_ptr(),
            groups.len(),
            keys.as_ptr(),
            keys.len(),
            mode,
            u32::from(reverse),
            seed,
            order.as_mut_ptr(),
            order.len(),
        )
    } != 1
    {
        return false;
    }
    let mut seen = vec![false; n];
    for &index in &order {
        let i = index as usize;
        if i >= n || seen[i] {
            return false;
        }
        seen[i] = true;
    }
    let mut owned: Vec<Option<T>> = std::mem::take(items).into_iter().map(Some).collect();
    *items = order
        .into_iter()
        .map(|i| owned[i as usize].take().expect("validated permutation"))
        .collect();
    true
}
fn playlist_selection(entries: &[PlaylistEntry], ids: &[u32]) -> Result<Vec<u8>, i32> {
    let live: Vec<u32> = entries.iter().map(|e| e.id).collect();
    let mut mask = vec![0u8; live.len()];
    let result = unsafe {
        redux_playlist_select(
            live.as_ptr(),
            live.len(),
            ids.as_ptr(),
            ids.len(),
            mask.as_mut_ptr(),
            mask.len(),
        )
    };
    if result == 1 { Ok(mask) } else { Err(result) }
}
fn playlist_attachment_paths_valid(audio:&[String],subtitles:&[String])->bool {
    let mut text=Vec::new();
    let mut offsets=vec![0u64];
    for path in audio.iter().chain(subtitles) {
        text.extend_from_slice(path.as_bytes());
        offsets.push(text.len() as u64);
    }
    unsafe { redux_playlist_state_attachments(text.as_ptr(),text.len(),offsets.as_ptr(),offsets.len()) == 1 }
}
fn removed_identities(entries:&[PlaylistEntry],mask:&[u8],current:Option<u32>,selected:Option<u32>)->Option<(bool,bool)> {
    let ids:Vec<u32>=entries.iter().map(|e|e.id).collect();
    let mut out=[0u64;2];
    let ok=unsafe { redux_playlist_state_removed(ids.as_ptr(),ids.len(),mask.as_ptr(),mask.len(),
        current.unwrap_or(0),selected.unwrap_or(0),out.as_mut_ptr(),out.len()) };
    (ok==1).then_some((out[0]!=0,out[1]!=0))
}
fn path_kind(s: &str) -> u32 {
    unsafe { redux_playlist_path_kind(s.as_ptr(), s.len()) }
}
fn is_url(s: &str) -> bool {
    path_kind(s) == 1
}
#[cfg(windows)]
fn decode_ansi(bytes: &[u8]) -> Option<String> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MultiByteToWideChar(
            code: u32,
            flags: u32,
            input: *const u8,
            len: i32,
            out: *mut u16,
            capacity: i32,
        ) -> i32;
    }
    let len = i32::try_from(bytes.len()).ok()?;
    if len == 0 {
        return Some(String::new());
    }
    let size = unsafe { MultiByteToWideChar(0, 0, bytes.as_ptr(), len, std::ptr::null_mut(), 0) };
    if size <= 0 {
        return None;
    }
    let mut output = vec![0u16; size as usize];
    if unsafe { MultiByteToWideChar(0, 0, bytes.as_ptr(), len, output.as_mut_ptr(), size) } != size
    {
        return None;
    }
    String::from_utf16(&output).ok()
}
#[cfg(windows)]
fn encode_ansi(text: &str) -> Option<Vec<u8>> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn WideCharToMultiByte(
            code: u32,
            flags: u32,
            input: *const u16,
            len: i32,
            out: *mut u8,
            capacity: i32,
            default: *const u8,
            used: *mut i32,
        ) -> i32;
    }
    let words: Vec<u16> = text.encode_utf16().collect();
    let len = i32::try_from(words.len()).ok()?;
    if len == 0 {
        return Some(Vec::new());
    }
    let size = unsafe {
        WideCharToMultiByte(
            0,
            0,
            words.as_ptr(),
            len,
            std::ptr::null_mut(),
            0,
            std::ptr::null(),
            std::ptr::null_mut(),
        )
    };
    if size <= 0 {
        return None;
    }
    let mut output = vec![0; size as usize];
    if unsafe {
        WideCharToMultiByte(
            0,
            0,
            words.as_ptr(),
            len,
            output.as_mut_ptr(),
            size,
            std::ptr::null(),
            std::ptr::null_mut(),
        )
    } != size
    {
        return None;
    }
    Some(output)
}
struct SourceEntry {
    path: String,
    label: Option<String>,
    audio: Vec<String>,
    subtitles: Vec<String>,
    chapters: Vec<crate::decode::Chapter>,
    duration_ms: Option<i64>,
    selected: bool,
}
#[path = "playlist_import_dispatch.rs"]
mod playlist_import_dispatch;
#[cfg(test)]
#[path = "playlist_import_tests.rs"]
mod playlist_import_tests;
impl SourceEntry {
    fn plain(path: String) -> Self {
        Self {
            path,
            label: None,
            audio: Vec::new(),
            subtitles: Vec::new(),
            chapters: Vec::new(),
            duration_ms: None,
            selected: false,
        }
    }
}
fn asx_unescape(value: &str) -> Result<String, String> {
    let mut out = vec![0u8; value.len()];
    let size = unsafe {
        redux_playlist_asx_unescape(value.as_ptr(), value.len(), out.as_mut_ptr(), out.len())
    };
    if size == 0 || size - 1 > out.len() as u64 {
        return Err("Invalid ASX character reference".into());
    }
    out.truncate((size - 1) as usize);
    if out.contains(&0) {
        return Err("ASX text contains NUL".into());
    }
    String::from_utf8(out).map_err(|_| "Invalid ASX UTF-8".into())
}
fn resolve_reference(base: &Path, v: String) -> Result<String, String> {
    if playlist_import_dispatch::reference(&v)? {return Ok(v)}
    let base = base.to_string_lossy();
    let cap = base
        .len()
        .checked_add(v.len())
        .and_then(|n| n.checked_add(1))
        .ok_or("Playlist path too long")?;
    let mut resolved = vec![0; cap];
    let n = unsafe {
        redux_playlist_resolve(
            base.as_ptr(),
            base.len(),
            v.as_ptr(),
            v.len(),
            resolved.as_mut_ptr(),
            resolved.len(),
        )
    } as usize;
    if n == 0 || n > resolved.len() {
        return Err("Unsupported playlist path".into());
    }
    String::from_utf8(resolved[..n].to_vec()).map_err(|e| e.to_string())
}
fn parse_cue(text: &str, base: &Path) -> Result<Vec<SourceEntry>, String> {
    let bytes = text.trim_start_matches('\u{feff}').as_bytes();
    let mut work = [0u64; 11];
    let count = unsafe {
        redux_playlist_cue_plan(
            bytes.as_ptr(),
            bytes.len(),
            std::ptr::NonNull::<u64>::dangling().as_ptr(),
            0,
            work.as_mut_ptr(),
            work.len(),
        )
    };
    if playlist_import_dispatch::count(0,count)==0 {
        return Err("Malformed or unsupported CUE sheet".into());
    }
    let count = usize::try_from(count).map_err(|_| "CUE track count too large")?;
    let size = count
        .checked_mul(8)
        .and_then(|n| n.checked_add(5))
        .ok_or("CUE track count too large")?;
    let mut plan = vec![0u64; size];
    if unsafe {
        redux_playlist_cue_plan(
            bytes.as_ptr(),
            bytes.len(),
            plan.as_mut_ptr(),
            plan.len(),
            work.as_mut_ptr(),
            work.len(),
        )
    } != count as u64
    {
        return Err("Invalid CUE sheet".into());
    }
    let field = |start: u64, len: u64| -> Result<&str, String> {
        let start = usize::try_from(start).map_err(|_| "Invalid CUE offset")?;
        let len = usize::try_from(len).map_err(|_| "Invalid CUE length")?;
        let end = start.checked_add(len).ok_or("Invalid CUE length")?;
        std::str::from_utf8(bytes.get(start..end).ok_or("Invalid CUE text")?)
            .map_err(|_| "Invalid CUE UTF-8".into())
    };
    let album = field(plan[1], plan[2])?;
    let album_performer = field(plan[3], plan[4])?;
    // Resolve each FILE reference once, then let Blood group equal resolved
    // paths and calculate chapter boundaries without hashing untrusted names.
    let rows: Vec<_> = plan[5..].chunks_exact(8).collect();
    let mut references = std::collections::HashMap::<(u64, u64), u32>::new();
    let mut paths = Vec::<String>::new();
    let mut files = Vec::<u32>::with_capacity(count);
    let mut times = Vec::<u64>::with_capacity(count);
    for row in &rows {
        let key = (row[0], row[1]);
        let file = if let Some(index) = references.get(&key) { *index } else {
            let path = resolve_reference(base, field(row[0], row[1])?.to_owned())?;
            if unsafe { redux_playlist_input_kind(path.as_ptr(), path.len(), 0) } == 9 {
                return Err("Raw CD image files require a supported CUE sheet".into());
            }
            let index = u32::try_from(paths.len()).map_err(|_| "Too many CUE files")?;
            paths.push(path);
            references.insert(key, index);
            index
        };
        files.push(file);
        times.push(row[3]);
    }
    let mut names = Vec::new();
    let mut offsets = vec![0u64];
    for path in &paths {
        names.try_reserve(path.len()).map_err(|_| "CUE paths are too large")?;
        names.extend_from_slice(path.as_bytes());
        offsets.push(names.len() as u64);
    }
    let mut groups = vec![0u32; count];
    let mut ends = vec![0u64; count];
    if unsafe { redux_playlist_cue_groups(names.as_ptr(), names.len(), offsets.as_ptr(), offsets.len(), files.as_ptr(), files.len(), times.as_ptr(), times.len(), groups.as_mut_ptr(), groups.len(), ends.as_mut_ptr(), ends.len()) } != 1 {
        return Err("CUE track times are not increasing".into());
    }
    let mut output: Vec<SourceEntry> = Vec::new();
    for (i, row) in rows.into_iter().enumerate() {
        let index = groups[i] as usize;
        if index == output.len() {
            let mut entry = SourceEntry::plain(paths[files[i] as usize].clone());
            if !album.is_empty() {
                entry.label = Some(if album_performer.is_empty() {
                    album.to_owned()
                } else {
                    format!("{album_performer} - {album}")
                })
            }
            output.push(entry);
        }
        let entry = output.get_mut(index).ok_or("Invalid CUE group")?;
        let start = i64::try_from(row[3]).map_err(|_| "CUE time too large")?;
        let title = field(row[4], row[5])?;
        let performer = field(row[6], row[7])?;
        let title = if title.is_empty() {
            format!("Track {}", row[2])
        } else if performer.is_empty() {
            title.to_owned()
        } else {
            format!("{performer} - {title}")
        };
        entry.chapters.push(crate::decode::Chapter {
            start_ms: start,
            end_ms: ends[i] as i64,
            title: Some(title),
        });
    }
    Ok(output)
}
// Refuse remote and redirected sources before probing them as folders or
// recursively opening them. HTTP(S) entries are preserved separately as data.
#[cfg(windows)]
fn local_source_allowed(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    let full = if path.is_absolute() {
        path.to_path_buf()
    } else {
        match std::env::current_dir() {
            Ok(cwd) => cwd.join(path),
            Err(_) => return false,
        }
    };
    let value = full.to_string_lossy();
    let b = value.as_bytes();
    if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' || !matches!(b[2], b'\\' | b'/') {
        return false;
    }
    let root = crate::wide(&format!("{}:\\", b[0] as char));
    if unsafe { GetDriveTypeW(root.as_ptr()) } == 4 {
        return false;
    }
    let mut ancestors: Vec<_> = full.ancestors().collect();
    ancestors.reverse();
    for ancestor in ancestors {
        if let Ok(meta) = fs::symlink_metadata(ancestor) {
            if meta.file_attributes() & 0x400 != 0 {
                return false;
            }
        }
    }
    true
}
#[cfg(not(windows))]
fn local_source_allowed(path: &Path) -> bool {
    let mut ancestors: Vec<_> = path.ancestors().collect();
    ancestors.reverse();
    ancestors
        .into_iter()
        .all(|p| fs::symlink_metadata(p).map_or(true, |m| !m.file_type().is_symlink()))
}
enum CollectionLoad {
    Leaves(Vec<SourceEntry>),
    References { values: Vec<SourceEntry>, base: PathBuf, canonical: PathBuf, xml: u32 },
}
struct CollectionFrame {
    values: Vec<Option<SourceEntry>>, base: PathBuf, canonical: PathBuf, xml: u32, inherited: Option<SourceEntry>,
}
unsafe extern "C" {
    fn redux_playlist_collection_push(state:*mut u64,n:usize,count:u64,start:u64,xml:u32,flags:u32)->i32;
    fn redux_playlist_collection_next(state:*mut u64,n:usize,count:u64,result:*mut u64,result_n:usize)->i32;
    fn redux_playlist_collection_leaf(start:u64,count:u64,flags:u32)->i32;
}
fn collection_flags(value: &SourceEntry) -> u32 {
    u32::from(value.label.is_some()) | (u32::from(value.duration_ms.is_some()) << 1) | (u32::from(value.selected) << 2) | (u32::from(!value.audio.is_empty()) << 3) | (u32::from(!value.subtitles.is_empty()) << 4)
}
fn collection_error(code: i32) -> String {
    match code { -1 => "Playlist nesting limit exceeded", -4 => "Empty XML playlist", -5 => "Nested playlist is empty", -6 => "Nested playlist metadata cannot be applied to multiple entries", _ => "Invalid playlist collection state" }.into()
}
fn collection_merge(out: &mut [SourceEntry], start: usize, value: SourceEntry, decision: i32) -> Result<(), String> {
    if decision < 0 { return Err(collection_error(decision)); }
    if decision == 1 {
        let entry = out.get_mut(start).ok_or("Invalid playlist collection result")?;
        if value.label.is_some() { entry.label = value.label; }
        if value.duration_ms.is_some() { entry.duration_ms = value.duration_ms; }
        entry.selected |= value.selected;
        entry.audio.extend(value.audio);
        entry.subtitles.extend(value.subtitles);
    }
    Ok(())
}
fn collect(path: &Path, out: &mut Vec<SourceEntry>) -> Result<(), String> {
    let mut state = [0u64; 81];
    let mut frames = Vec::<CollectionFrame>::new();
    let mut stack = Vec::<PathBuf>::new();
    let mut pending = Some((path.to_path_buf(), None::<SourceEntry>));
    loop {
        if let Some((path, inherited)) = pending.take() {
            match collect_load(&path, &stack)? {
                CollectionLoad::Leaves(leaves) => {
                    let start = out.len();
                    out.extend(leaves);
                    if !playlist_import_dispatch::entries(out.len()) { return Err("Too many playlist entries".into()); }
                    if let Some(value) = inherited {
                        let decision = unsafe { redux_playlist_collection_leaf(start as u64, out.len() as u64, collection_flags(&value)) };
                        collection_merge(out, start, value, decision)?;
                    } else if frames.is_empty() { return Ok(()); }
                }
                CollectionLoad::References { values, base, canonical, xml } => {
                    let flags = inherited.as_ref().map_or(0, collection_flags);
                    let result = unsafe { redux_playlist_collection_push(state.as_mut_ptr(), state.len(), values.len() as u64, out.len() as u64, u32::from(xml != 0), flags) };
                    if result != 1 { return Err(collection_error(result)); }
                    stack.push(canonical.clone());
                    frames.push(CollectionFrame { values: values.into_iter().map(Some).collect(), base, canonical, xml, inherited });
                }
            }
            continue;
        }
        let mut result = [0u64; 2];
        let action = unsafe { redux_playlist_collection_next(state.as_mut_ptr(), state.len(), out.len() as u64, result.as_mut_ptr(), result.len()) };
        match action {
            0 => return Ok(()),
            1 => {
                let frame = frames.last_mut().ok_or("Invalid playlist frame")?;
                let index = usize::try_from(result[0]).map_err(|_| "Invalid playlist row")?;
                let mut value = frame.values.get_mut(index).and_then(Option::take).ok_or("Invalid playlist row")?;
                if value.label.as_deref().is_some_and(|label| !playlist_import_dispatch::label(label)) { return Err("Playlist label contains NUL".into()); }
                value.path = resolve_reference(&frame.base, value.path)?;
                value.audio = value.audio.into_iter().map(|v| resolve_reference(&frame.base, v)).collect::<Result<Vec<_>, _>>()?;
                value.subtitles = value.subtitles.into_iter().map(|v| resolve_reference(&frame.base, v)).collect::<Result<Vec<_>, _>>()?;
                if playlist_import_dispatch::nested(&value.path)? {
                    let source = Path::new(&value.path);
                    let same = frame.xml != 0 && local_source_allowed(source) && fs::canonicalize(source).ok().as_ref() == Some(&frame.canonical);
                    if unsafe { redux_playlist_legacy_xml_self(frame.xml, u32::from(same)) } == 0 { pending = Some((source.to_path_buf(), Some(value))); }
                } else {
                    out.push(value);
                    if !playlist_import_dispatch::entries(out.len()) { return Err("Too many playlist entries".into()); }
                }
            }
            2 => {
                let frame = frames.pop().ok_or("Invalid playlist frame")?;
                stack.pop().ok_or("Invalid playlist stack")?;
                let value = frame.inherited.ok_or("Invalid nested playlist frame")?;
                let start = usize::try_from(result[0]).map_err(|_| "Invalid playlist output")?;
                collection_merge(out, start, value, result[1] as i32)?;
            }
            _ => return Err(collection_error(action)),
        }
    }
}

fn collect_load(path: &Path, stack: &[PathBuf]) -> Result<CollectionLoad, String> {
    let raw = path.to_string_lossy();
    let udp = stack.is_empty() && crate::library::copy_udp::parse(&raw).is_some();
    if playlist_import_dispatch::preflight(&raw,stack.len(),udp)? {
        return Ok(CollectionLoad::Leaves(vec![SourceEntry::plain(raw.into_owned())]));
    }
    let allowed=local_source_allowed(path);
    let kind=playlist_import_dispatch::local(&raw,allowed,allowed && path.is_dir())?;
    if kind == 2 {
        let mut files: Vec<_> = fs::read_dir(path)
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .filter_map(|entry| {
                entry
                    .file_type()
                    .ok()
                    .filter(|kind| kind.is_file() && !kind.is_symlink())
                    .map(|_| entry.path())
            })
            .collect();
        let names = files
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let groups = vec![0; files.len()];
        let keys = vec![0; files.len()];
        if !playlist_reorder(&mut files, names, groups, keys, 6, false, 0) {
            return Err("Could not order folder".into());
        }
        let mut out = Vec::new();
        for p in files {
            let path = p.to_string_lossy().into_owned();
            if unsafe { redux_playlist_folder_media(path.as_ptr(), path.len(), 0) } != 0 {
                out.push(SourceEntry::plain(path));
            }
        }
        return Ok(CollectionLoad::Leaves(out));
    }
    if playlist_import_dispatch::is_playlist(kind) {
        let canonical = fs::canonicalize(path).map_err(|e| e.to_string())?;
        if playlist_import_dispatch::cycle(stack,&canonical) {
            return Err("Recursive playlist cycle".into());
        }
        if !playlist_import_dispatch::size(fs::metadata(path).map_err(|e| e.to_string())?.len()) {
            return Err("Playlist is too large".into());
        }
        use std::io::Read;
        let mut bytes=Vec::new();
        fs::File::open(path).map_err(|e|e.to_string())?.take(playlist_import_dispatch::read_limit())
            .read_to_end(&mut bytes).map_err(|e|e.to_string())?;
        if !playlist_import_dispatch::size(bytes.len() as u64) {return Err("Playlist is too large".into())}
        // The raw CD-image adapter supports UTF-8 and UTF-16 BOM, but not
        // the ANSI fallback used by ordinary media playlists.
        let encoding=playlist_import_dispatch::encoding(&bytes,std::str::from_utf8(&bytes).is_ok());
        let raw_cue_encoding=playlist_import_dispatch::cue_encoding(encoding);
        let text = if encoding==1 || encoding==2 {
            let le = encoding==1;
            let words: Vec<u16> = bytes[2..]
                .chunks_exact(2)
                .map(|c| {
                    if le {
                        u16::from_le_bytes([c[0], c[1]])
                    } else {
                        u16::from_be_bytes([c[0], c[1]])
                    }
                })
                .collect();
            String::from_utf16(&words).map_err(|e| e.to_string())?
        } else if encoding== -1 {
            return Err("Invalid UTF-16 playlist".into());
        } else {
            match String::from_utf8(bytes) {
                Ok(text) => text,
                Err(error) => {
                    #[cfg(windows)]
                    {
                        decode_ansi(error.as_bytes()).ok_or("Invalid ANSI playlist")?
                    }
                    #[cfg(not(windows))]
                    {
                        return Err(error.to_string());
                    }
                }
            }
        };
        let base = path.parent().unwrap_or(Path::new("."));
        if kind == 8 {
            let bytes = text.trim_start_matches('\u{feff}').as_bytes();
            let mut work = [0u64; 9];
            let raw_kind = unsafe {
                redux_playlist_raw_cue_validate(
                    bytes.as_ptr(),
                    bytes.len(),
                    work.as_mut_ptr(),
                    work.len(),
                )
            };
            if raw_kind < 0 {
                return Err("Malformed or unsupported raw audio CUE".into());
            }
            if raw_kind == 1 {
                if !raw_cue_encoding {
                    return Err("Raw audio CUE must use UTF-8 or UTF-16 BOM".into());
                }
                return Ok(CollectionLoad::Leaves(vec![SourceEntry::plain(raw.into_owned())]));
            }
            return Ok(CollectionLoad::Leaves(parse_cue(&text, base)?));
        }
        let mut values: Vec<SourceEntry> = Vec::new();
        if kind == 11 || kind == 12 {
            let format = if kind == 11 { 1 } else { 2 };
            let bytes = text.trim_start_matches('\u{feff}').as_bytes();
            let count = unsafe { redux_playlist_legacy_xml_plan(bytes.as_ptr(),bytes.len(),format,std::ptr::NonNull::<u64>::dangling().as_ptr(),0) };
            if playlist_import_dispatch::count(0,count)==0 { return Err("Malformed or empty XML playlist".into()); }
            let count=usize::try_from(count).map_err(|_| "XML playlist too large")?;
            let mut plan=vec![0u64;count.checked_mul(2).ok_or("XML playlist too large")?];
            if unsafe {redux_playlist_legacy_xml_plan(bytes.as_ptr(),bytes.len(),format,plan.as_mut_ptr(),plan.len())}!=count as u64 {return Err("Invalid XML playlist".into())}
            for row in plan.chunks_exact(2) {
                let start=usize::try_from(row[0]).map_err(|_| "Invalid XML offset")?;
                let end=start.checked_add(usize::try_from(row[1]).map_err(|_| "Invalid XML length")?).ok_or("Invalid XML length")?;
                let value=bytes.get(start..end).ok_or("Invalid XML value")?;
                let mut decoded=vec![0u8;value.len()];
                let n=unsafe {redux_playlist_legacy_xml_decode(value.as_ptr(),value.len(),decoded.as_mut_ptr(),decoded.len())};
                if n==0 || n-1>decoded.len() as u64 {return Err("Invalid XML entity".into())}
                decoded.truncate((n-1) as usize);
                let decoded=std::str::from_utf8(&decoded).map_err(|_| "Invalid XML UTF-8")?.trim();
                let mut uri=vec![0u8;decoded.len()];
                let n=unsafe {redux_playlist_legacy_uri(decoded.as_ptr(),decoded.len(),format,uri.as_mut_ptr(),uri.len())};
                if n==0 || n-1>uri.len() as u64 {return Err("Invalid playlist URI".into())}
                uri.truncate((n-1) as usize);
                values.push(SourceEntry::plain(String::from_utf8(uri).map_err(|_| "Invalid playlist URI UTF-8")?));
            }
        } else if kind == 10 {
            let bytes = text.trim_start_matches('\u{feff}').as_bytes();
            let count = unsafe { redux_playlist_dpl_plan(bytes.as_ptr(), bytes.len(), std::ptr::NonNull::<u64>::dangling().as_ptr(), 0) };
            if playlist_import_dispatch::count(0, count) == 0 { return Err("Malformed or empty DPL playlist".into()); }
            let count = usize::try_from(count).map_err(|_| "DPL entry count too large")?;
            let mut plan = vec![0u64; count.checked_mul(5).ok_or("DPL entry count too large")?];
            if unsafe { redux_playlist_dpl_plan(bytes.as_ptr(), bytes.len(), plan.as_mut_ptr(), plan.len()) } != count as u64 { return Err("Invalid DPL playlist".into()); }
            let field = |offset: u64, len: u64| -> Result<&str, String> {
                let start = usize::try_from(offset).map_err(|_| "Invalid DPL offset")?;
                let end = start.checked_add(usize::try_from(len).map_err(|_| "Invalid DPL length")?).ok_or("Invalid DPL length")?;
                std::str::from_utf8(bytes.get(start..end).ok_or("Invalid DPL record")?).map_err(|_| "Invalid DPL UTF-8".into())
            };
            for row in plan.chunks_exact(5) {
                let mut entry = SourceEntry::plain(field(row[0], row[1])?.to_owned());
                if row[4] != 0 { entry.label = Some(field(row[2], row[3])?.to_owned()); }
                values.push(entry);
            }
        } else if kind == 6 {
            let bytes = text.as_bytes();
            let count = unsafe {
                redux_playlist_asx_plan(
                    bytes.as_ptr(),
                    bytes.len(),
                    std::ptr::NonNull::<u64>::dangling().as_ptr(),
                    0,
                )
            };
            if playlist_import_dispatch::count(0,count)==0 {
                return Err("Malformed or empty ASX playlist".into());
            }
            let count = usize::try_from(count).map_err(|_| "ASX entry count too large")?;
            let mut plan = vec![0u64; count.checked_mul(7).ok_or("ASX entry count too large")?];
            if unsafe {
                redux_playlist_asx_plan(bytes.as_ptr(), bytes.len(), plan.as_mut_ptr(), plan.len())
            } != count as u64
            {
                return Err("Invalid ASX playlist".into());
            }
            let field = |offset: u64, len: u64| -> Result<&str, String> {
                let start = usize::try_from(offset).map_err(|_| "Invalid ASX offset")?;
                let len = usize::try_from(len).map_err(|_| "Invalid ASX length")?;
                let end = start.checked_add(len).ok_or("Invalid ASX length")?;
                std::str::from_utf8(bytes.get(start..end).ok_or("Invalid ASX text")?)
                    .map_err(|_| "Invalid ASX UTF-8".into())
            };
            for row in plan.chunks_exact(7) {
                let value = asx_unescape(field(row[0], row[1])?)?;
                playlist_import_dispatch::asx_reference(&value,row[6]!=0)?;
                let mut entry = SourceEntry::plain(value);
                if row[4] != 0 {
                    entry.label = Some(asx_unescape(field(row[2], row[3])?)?)
                }
                if row[5] != 0 {
                    entry.duration_ms =
                        Some(i64::try_from(row[5] - 1).map_err(|_| "ASX duration too large")?)
                }
                values.push(entry);
            }
        } else if kind == 5 || kind == 4 {
            let format = if kind == 5 { 1 } else { 2 };
            let bytes = text.trim_start_matches('\u{feff}').as_bytes();
            let mut work = [0u64; 4];
            let count = unsafe {
                redux_playlist_indexed_plan(
                    bytes.as_ptr(),
                    bytes.len(),
                    format,
                    std::ptr::NonNull::<u64>::dangling().as_ptr(),
                    0,
                    work.as_mut_ptr(),
                    work.len(),
                )
            };
            if playlist_import_dispatch::count(1,count)==0 {
                return Err("Malformed or empty indexed playlist".into());
            }
            let count = usize::try_from(count).map_err(|_| "Playlist too large")?;
            let size = count
                .checked_mul(8)
                .and_then(|n| n.checked_add(2))
                .ok_or("Playlist too large")?;
            let mut plan = vec![0u64; size];
            if unsafe {
                redux_playlist_indexed_plan(
                    bytes.as_ptr(),
                    bytes.len(),
                    format,
                    plan.as_mut_ptr(),
                    plan.len(),
                    work.as_mut_ptr(),
                    work.len(),
                )
            } != count as u64
            {
                return Err("Invalid indexed playlist".into());
            }
            #[derive(Default)]
            struct Record {
                path: Option<String>,
                label: Option<String>,
                audio: Vec<String>,
                subtitles: Vec<String>,
                duration: Option<i64>,
                selected: bool,
                chapters: Vec<crate::decode::Chapter>,
            }
            let mut order = vec![0u32; count];
            if unsafe { redux_playlist_indexed_group(plan.as_ptr(), plan.len(), format, order.as_mut_ptr(), order.len()) } != 1 {
                return Err("Invalid indexed playlist items".into());
            }
            let mut records = Vec::<(u32, Record)>::new();
            for row_index in order {
                let row = &plan[2 + row_index as usize * 8..][..8];
                let start = usize::try_from(row[2]).map_err(|_| "Invalid playlist offset")?;
                let len = usize::try_from(row[3]).map_err(|_| "Invalid playlist length")?;
                let end = start.checked_add(len).ok_or("Invalid playlist length")?;
                let value =
                    std::str::from_utf8(bytes.get(start..end).ok_or("Invalid playlist record")?)
                        .map_err(|_| "Invalid playlist UTF-8")?;
                let index = row[0] as u32;
                if records.last().is_none_or(|(id, _)| *id != index) {
                    records.push((index, Record::default()));
                }
                let record = &mut records.last_mut().unwrap().1;
                match playlist_import_dispatch::field(row[1],record.path.is_some()) {
                    1 => record.path = Some(value.to_owned()),
                    2 => record.audio.push(value.to_owned()),
                    3 => record.label = Some(value.to_owned()),
                    4 => (),
                    5 => record.subtitles.push(value.to_owned()),
                    6 => {
                        record.duration = if row[4] == 0 {
                            None
                        } else {
                            Some(i64::try_from(row[4] - 1).map_err(|_| "Duration too large")?)
                        }
                    }
                    7 => record.selected = row[4] != 0,
                    8 => {
                        let title_start =
                            usize::try_from(row[7]).map_err(|_| "Invalid chapter title")?;
                        let title = std::str::from_utf8(
                            bytes.get(title_start..end).ok_or("Invalid chapter title")?,
                        )
                        .map_err(|_| "Invalid chapter title UTF-8")?;
                        record.chapters.push(crate::decode::Chapter {
                            start_ms: row[4] as i64,
                            end_ms: row[5] as i64,
                            title: (row[6] != 0).then(|| title.to_owned()),
                        })
                    }
                    _ => return Err("Unsupported indexed playlist field".into()),
                }
            }
            for (_, record) in records {
                let path = record.path.ok_or("Playlist item has no file")?;
                values.push(SourceEntry {
                    path,
                    label: record.label,
                    audio: record.audio,
                    subtitles: record.subtitles,
                    chapters: record.chapters,
                    duration_ms: record.duration,
                    selected: record.selected,
                });
            }
        } else {
            let bytes = text.trim_start_matches('\u{feff}').as_bytes();
            let count = unsafe {
                redux_playlist_m3u_plan(
                    bytes.as_ptr(),
                    bytes.len(),
                    std::ptr::NonNull::<u64>::dangling().as_ptr(),
                    0,
                )
            };
            let count_policy=playlist_import_dispatch::count(3,count);
            if count_policy==2 {
                return Ok(CollectionLoad::Leaves(vec![SourceEntry::plain(raw.into_owned())]));
            }
            if count_policy==0 {
                return Err("Malformed or empty M3U playlist".into());
            }
            let count = usize::try_from(count).map_err(|_| "M3U entry count too large")?;
            let mut plan = vec![0u64; count.checked_mul(6).ok_or("M3U entry count too large")?];
            if unsafe {
                redux_playlist_m3u_plan(bytes.as_ptr(), bytes.len(), plan.as_mut_ptr(), plan.len())
            } != count as u64
            {
                return Err("Invalid M3U playlist".into());
            }
            let field = |offset: u64, len: u64| -> Result<&str, String> {
                let start = usize::try_from(offset).map_err(|_| "Invalid M3U offset")?;
                let len = usize::try_from(len).map_err(|_| "Invalid M3U length")?;
                let end = start.checked_add(len).ok_or("Invalid M3U length")?;
                std::str::from_utf8(bytes.get(start..end).ok_or("Invalid M3U text")?)
                    .map_err(|_| "Invalid M3U UTF-8".into())
            };
            for row in plan.chunks_exact(6) {
                let mut entry = SourceEntry::plain(field(row[0], row[1])?.to_owned());
                if row[4] != 0 {
                    entry.label = Some(field(row[2], row[3])?.to_owned())
                }
                if row[5] != 0 {
                    entry.duration_ms =
                        Some(i64::try_from(row[5] - 1).map_err(|_| "M3U duration too large")?)
                }
                values.push(entry)
            }
        }
        return Ok(CollectionLoad::References { values, base: base.to_path_buf(), canonical, xml: if kind == 11 { 1 } else if kind == 12 { 2 } else { 0 } });
    }
    Ok(CollectionLoad::Leaves(vec![SourceEntry::plain(raw.into_owned())]))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_open(path: *const u16) -> i32 {
    if path.is_null() {
        return 0;
    }
    let path = unsafe { crate::wide_string(path) };
    if path.is_empty() {
        return 0;
    }
    if let Some(result) = crate::disc::try_authored(&path) { return result; }
    crate::with_player(|p| {
        if !p.playlist.open(&[path]) {
            return 0;
        }
        i32::from(p.load_current(-1))
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_files(
    paths: *const *const u16,
    count: usize,
    append: i32,
    start: i64,
) -> i32 {
    if paths.is_null()
        || count == 0
        || count > isize::MAX as usize / std::mem::size_of::<*const u16>()
    {
        return 0;
    }
    let mut items = Vec::with_capacity(count);
    for &p in unsafe { std::slice::from_raw_parts(paths, count) } {
        if p.is_null() {
            return 0;
        }
        let s = unsafe { crate::wide_string(p) };
        if s.is_empty() {
            return 0;
        }
        items.push(s);
    }
    crate::with_player(|p| {
        if append != 0 {
            return i32::from(p.playlist.append(&items));
        }
        if !p.playlist.open(&items) {
            return 0;
        }
        i32::from(p.load_current(if start < 0 { -1 } else { start / 10_000 }))
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_playlist(
    ctx: *mut c_void,
    visit: Option<unsafe extern "C" fn(*mut c_void, u32, *const u16, *const u16, i32, *const u16)>,
) {
    let Some(visit) = visit else { return };
    let rows = crate::with_player(|p| p.playlist.entries().to_vec());
    for e in rows {
        let label = crate::wide(&e.label);
        let path = crate::wide(&e.path);
        let mut duration_bytes = [0u8; 64];
        let duration_len = e
            .duration_ms
            .map(|ms| unsafe {
                redux_playlist_duration_display(
                    ms,
                    duration_bytes.as_mut_ptr(),
                    duration_bytes.len(),
                )
            } as usize)
            .unwrap_or(0);
        let duration = crate::wide(
            std::str::from_utf8(duration_bytes.get(..duration_len).unwrap_or_default())
                .unwrap_or(""),
        );
        unsafe {
            visit(
                ctx,
                e.id,
                label.as_ptr(),
                duration.as_ptr(),
                i32::from(e.folder),
                path.as_ptr(),
            )
        }
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_play_item(id: u32) -> i32 {
    crate::with_player(|p| {
        if !p.playlist.play(id) {
            return 0;
        }
        i32::from(p.load_current(-1))
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_item_path(id: u32, out: *mut u16, cap: usize) -> i32 {
    let path = crate::with_player(|p| {
        p.playlist
            .entries()
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.path.clone())
    });
    match path {
        Some(s) => unsafe { crate::write_wide(&s, out, cap) },
        None => 0,
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_get_path(out: *mut u16, cap: usize) -> i32 {
    let path = crate::with_player(|p| p.playlist.path().map(str::to_owned));
    match path {
        Some(s) => unsafe { crate::write_wide(&s, out, cap) },
        None => 0,
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_playlist_options(
    tab: *mut u32,
    flags: *mut u32,
    sort: *mut u32,
) -> i32 {
    if tab.is_null() || flags.is_null() || sort.is_null() {
        return 0;
    }
    let (t, f, order) = crate::with_player(|p| {
        let pl = &p.playlist;
        let tab = &pl.tabs[pl.active];
        (
            pl.active_id(),
            pl.flags | u32::from(tab.explorer.is_some()) | if tab.reverse { 4 } else { 0 },
            if tab.explorer.is_some() { tab.sort } else { 0 },
        )
    });
    unsafe {
        *tab = t;
        *flags = f;
        *sort = order;
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_playlist_tabs(
    ctx: *mut c_void,
    visit: Option<unsafe extern "C" fn(*mut c_void, u32, u32, usize, *const u16)>,
) -> i32 {
    let Some(visit) = visit else { return 0 };
    let (tabs, active) = crate::with_player(|p| (p.playlist.tabs.clone(), p.playlist.active));
    for (i, t) in tabs.iter().enumerate() {
        let name = crate::wide(&t.name);
        unsafe {
            visit(
                ctx,
                t.id,
                u32::from(i == active) | if t.explorer.is_some() { 2 } else { 0 },
                t.entries.len(),
                name.as_ptr(),
            )
        }
    }
    for (action, name) in [(0x1000a, "New playlist"), (0x1000b, "New explorer")] {
        let s = crate::wide(name);
        unsafe { visit(ctx, 0, action, 0, s.as_ptr()) }
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_playlist_tab_change(action: u32, id: u32, name: *const u16) -> i32 {
    let name = if name.is_null() {
        String::new()
    } else {
        unsafe { crate::wide_string(name) }
    };
    crate::with_player(|p| {
        let pl = &mut p.playlist;
        let ids:Vec<u32>=pl.tabs.iter().map(|t|t.id).collect();
        let mut plan=[0u64;1];
        let decision=unsafe { redux_playlist_state_tab_plan(ids.as_ptr(),ids.len(),pl.active as u64,id,action,
            name.as_ptr(),name.len(),pl.next_tab,plan.as_mut_ptr(),plan.len()) };
        if decision != 1 { return decision; }
        if action == 0x10009 {
            pl.active=plan[0] as usize;
            pl.selected=None;
            return 1;
        }
        match action {
            0x1000a | 0x1000b => {
                let Some(next) = pl.next_tab.checked_add(1) else {
                    return 0;
                };
                pl.tabs.push(Tab {
                    id: pl.next_tab,
                    name,
                    entries: vec![],
                    explorer: None,
                    sort: 1,
                    reverse: false,
                });
                pl.next_tab = next;
                pl.active = pl.tabs.len() - 1;
                if action == 0x1000b {
                    let path = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
                    if !pl.load_explorer(path) {
                        pl.tabs.pop();
                        pl.active = 0;
                        return 0;
                    }
                }
                1
            }
            0x1000c => {
                pl.tabs[pl.active].name = name;
                1
            }
            0x1000d => {
                let mask=vec![1;pl.tabs[pl.active].entries.len()];
                let Some((playing,_))=removed_identities(&pl.tabs[pl.active].entries,&mask,pl.current,pl.selected) else { return 0 };
                pl.tabs.remove(pl.active);
                if playing {
                    pl.current = None;
                    pl.playing_path = None;
                    p.close();
                }
                p.playlist.active = 0;
                1
            }
            0x1000e => {
                let i = pl.active;
                pl.tabs.swap(i, i - 1);
                pl.active -= 1;
                1
            }
            0x1000f => {
                let i = pl.active;
                pl.tabs.swap(i, i + 1);
                pl.active += 1;
                1
            }
            _ => {
                crate::set_error("Playlist tab action unsupported");
                0
            }
        }
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_playlist_navigate(id: u32) -> i32 {
    crate::with_player(|p| {
        let pl = &mut p.playlist;
        if pl.tabs[pl.active].explorer.is_none() {
            return 0;
        }
        let Some(path) = pl
            .entries()
            .iter()
            .find(|e| e.id == id && e.folder)
            .map(|e| PathBuf::from(&e.path))
        else {
            return 0;
        };
        i32::from(pl.load_explorer(path))
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_playlist_rename(tab: u32, id: u32, label: *const u16) -> i32 {
    if label.is_null() {
        return 0;
    }
    let label = unsafe { crate::wide_string(label) };
    if label.contains(['\r', '\n']) {
        return 0;
    }
    crate::with_player(|p| {
        let pl = &mut p.playlist;
        if pl.active_id() != tab {
            return -1;
        }
        if pl.tabs[pl.active].explorer.is_some() {
            return 0;
        }
        match pl.tabs[pl.active].entries.iter_mut().find(|e| e.id == id) {
            Some(e) => {
                e.label = label;
                1
            }
            None => -1,
        }
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_playlist_remove(tab: u32, ids: *const u32, count: u32) -> i32 {
    if ids.is_null() || count == 0 {
        return 0;
    }
    let ids = unsafe { std::slice::from_raw_parts(ids, count as usize) };
    crate::with_player(|p| {
        let pl = &mut p.playlist;
        if pl.active_id() != tab {
            return -1;
        }
        if pl.tabs[pl.active].explorer.is_some() {
            return 0;
        }
        let mask = match playlist_selection(pl.entries(), ids) {
            Ok(mask) => mask,
            Err(code) => return code,
        };
        let Some((playing,selected))=removed_identities(pl.entries(),&mask,pl.current,pl.selected) else { return 0 };
        if selected {
            pl.selected = None;
        }
        let mut index = 0usize;
        pl.tabs[pl.active].entries.retain(|_| {
            let keep = mask[index] == 0;
            index += 1;
            keep
        });
        if playing {
            pl.current = None;
            pl.playing_path = None;
            p.close();
            return 2;
        }
        1
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_playlist_edit(tab: u32, action: u32, id: u32) -> i32 {
    crate::with_player(|p| {
        let pl = &mut p.playlist;
        if pl.active_id() != tab {
            return -1;
        }
        let i = pl.active;
        if unsafe {
            redux_playlist_action_allowed(action, u32::from(pl.tabs[i].explorer.is_some()))
        } == 0
        {
            crate::set_error("Action unavailable for this playlist");
            return 0;
        }
        if let Some(dir) = pl.tabs[i].explorer.clone() {
            match action {
                1..=4 => {
                    pl.tabs[i].sort = action;
                    return i32::from(pl.load_explorer(dir));
                }
                6 => {
                    pl.tabs[i].reverse = !pl.tabs[i].reverse;
                    return i32::from(pl.load_explorer(dir));
                }
                10 => return i32::from(pl.load_explorer(dir)),
                9 | 14 | 15 | 17 | 18 | 19 => (),
                _ => {
                    crate::set_error("Action unavailable for Explorer tab");
                    return 0;
                }
            }
        }
        match action {
            1 | 5 | 6 | 7 | 8 => {
                let entries = &mut pl.tabs[i].entries;
                let names = entries
                    .iter()
                    .map(|e| {
                        if action == 5 {
                            e.path.clone()
                        } else {
                            e.label.clone()
                        }
                    })
                    .collect();
                let groups = vec![0; entries.len()];
                let keys = entries.iter().map(|e| e.id as u64).collect();
                let mode = match action {
                    6 => 2,
                    7 => 3,
                    8 => 1,
                    _ => 0,
                };
                let seed = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos() as u64;
                if !playlist_reorder(entries, names, groups, keys, mode, action == 6, seed) {
                    return 0;
                }
            }
            9 => pl.flags ^= 2,
            14..=19 => pl.flags ^= 1 << (action - 11),
            11 => {
                let current = pl
                    .current
                    .filter(|id| pl.tabs[i].entries.iter().any(|e| e.id == *id));
                pl.tabs[i]
                    .entries
                    .retain(|e| is_url(&e.path) || Path::new(&e.path).exists());
                if current
                    .is_some_and(|id| !pl.tabs.iter().any(|t| t.entries.iter().any(|e| e.id == id)))
                {
                    pl.current = None;
                    pl.playing_path = None;
                    p.close();
                    return 2;
                }
            }
            12 => {
                let mask=vec![1;pl.tabs[i].entries.len()];
                let Some((playing,_))=removed_identities(&pl.tabs[i].entries,&mask,pl.current,pl.selected) else { return 0 };
                pl.tabs[i].entries.clear();
                pl.selected = None;
                if playing {
                    pl.current = None;
                    pl.playing_path = None;
                    p.close();
                    return 2;
                }
            }
            13 => {
                let Some(n) = pl.entries().iter().position(|e| e.id == id) else {
                    return -1;
                };
                let mut mask=vec![0;pl.entries().len()]; mask[n]=1;
                let Some((playing,selected))=removed_identities(pl.entries(),&mask,pl.current,pl.selected) else { return 0 };
                pl.tabs[i].entries.remove(n);
                if selected {
                    pl.selected = None;
                }
                if playing {
                    pl.current = None;
                    pl.playing_path = None;
                    p.close();
                    return 2;
                }
            }
            20 | 21 => {
                let Some(n) = pl.entries().iter().position(|e| e.id == id) else {
                    return -1;
                };
                let target = unsafe {
                    redux_playlist_move(
                        pl.entries().len() as u64,
                        n as u64,
                        if action == 20 { -1 } else { 1 },
                    )
                };
                if target == 0 {
                    return 0;
                }
                pl.tabs[i].entries.swap(n, target as usize - 1)
            }
            _ => {
                crate::set_error("Playlist action unsupported");
                return 0;
            }
        }
        1
    })
}
#[cfg(windows)]
mod clipboard {
    use std::ffi::c_void;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(owner: *mut c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn GetClipboardData(format: u32) -> *mut c_void;
        fn SetClipboardData(format: u32, h: *mut c_void) -> *mut c_void;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
        fn GlobalLock(h: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(h: *mut c_void) -> i32;
        fn GlobalFree(h: *mut c_void) -> *mut c_void;
        fn GlobalSize(h: *mut c_void) -> usize;
    }
    pub fn write(s: &str) -> bool {
        unsafe {
            let v = crate::wide(s);
            let Some(bytes) = v.len().checked_mul(2) else {
                return false;
            };
            let h = GlobalAlloc(2, bytes);
            if h.is_null() {
                return false;
            }
            let data = GlobalLock(h).cast::<u16>();
            if data.is_null() {
                GlobalFree(h);
                return false;
            }
            std::ptr::copy_nonoverlapping(v.as_ptr(), data, v.len());
            GlobalUnlock(h);
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                GlobalFree(h);
                return false;
            }
            let ok = EmptyClipboard() != 0 && !SetClipboardData(13, h).is_null();
            CloseClipboard();
            if !ok {
                GlobalFree(h);
            }
            ok
        }
    }
    pub fn read() -> Option<String> {
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return None;
            }
            let h = GetClipboardData(13);
            let mut result = None;
            if !h.is_null() {
                let size = GlobalSize(h);
                if size <= 16 * 1024 * 1024 {
                    let p = GlobalLock(h).cast::<u16>();
                    if !p.is_null() {
                        let v = std::slice::from_raw_parts(p, size / 2);
                        if let Some(n) = v.iter().position(|c| *c == 0) {
                            result = String::from_utf16(&v[..n]).ok();
                        }
                        GlobalUnlock(h);
                    }
                }
            }
            CloseClipboard();
            result
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_playlist_copy(tab: u32, ids: *const u32, count: u32) -> i32 {
    if ids.is_null() || count == 0 {
        return 0;
    }
    let ids = unsafe { std::slice::from_raw_parts(ids, count as usize) };
    let snapshot = crate::with_player(|p| {
        let pl = &p.playlist;
        if pl.active_id() != tab {
            return Err(-1);
        }
        let mask = playlist_selection(pl.entries(), ids)?;
        let paths: Vec<_> = pl
            .entries()
            .iter()
            .zip(mask)
            .filter(|(_, m)| *m != 0)
            .map(|(e, _)| e.path.clone())
            .collect();
        if paths.iter().any(|p| is_url(p)) {
            return Err(0);
        }
        Ok(paths.join("\r\n"))
    });
    let value = match snapshot {
        Ok(v) => v,
        Err(code) => return code,
    };
    #[cfg(windows)]
    {
        return i32::from(clipboard::write(&value));
    }
    #[cfg(not(windows))]
    {
        let _ = value;
        crate::set_error("Clipboard is unsupported");
        0
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_playlist_paste(tab: u32) -> i32 {
    #[cfg(windows)]
    let value = clipboard::read();
    #[cfg(not(windows))]
    let value: Option<String> = None;
    let Some(value) = value else {
        crate::set_error("Clipboard does not contain text");
        return 0;
    };
    let paths: Vec<String> = value
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    crate::with_player(|p| {
        if p.playlist.active_id() != tab {
            return -1;
        }
        i32::from(p.playlist.append(&paths))
    })
}
#[cfg(windows)]
mod playlist_shell {
    use std::os::windows::fs::MetadataExt;
    use std::{ffi::c_void, path::Path, ptr};
    #[repr(C)]
    struct Guid {
        a: u32,
        b: u16,
        c: u16,
        d: [u8; 8],
    }
    const CLSID: Guid = Guid {
        a: 0x3ad05575,
        b: 0x8857,
        c: 0x4850,
        d: [0x92, 0x77, 0x11, 0xb8, 0x5b, 0xdb, 0x8e, 0x09],
    };
    const IID_OP: Guid = Guid {
        a: 0x947aab5f,
        b: 0x0a5c,
        c: 0x4c13,
        d: [0xb4, 0xd6, 0x4b, 0xf7, 0x83, 0x6f, 0xc9, 0xf8],
    };
    const IID_ITEM: Guid = Guid {
        a: 0x43826d1e,
        b: 0xe718,
        c: 0x42ee,
        d: [0xbc, 0x55, 0xa1, 0xe2, 0x61, 0xc3, 0x7b, 0xfe],
    };
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, flags: u32) -> i32;
        fn CoUninitialize();
        fn CoCreateInstance(
            cls: *const Guid,
            outer: *mut c_void,
            context: u32,
            iid: *const Guid,
            out: *mut *mut c_void,
        ) -> i32;
        fn CoTaskMemFree(p: *mut c_void);
    }
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHCreateItemFromParsingName(
            path: *const u16,
            bc: *mut c_void,
            iid: *const Guid,
            out: *mut *mut c_void,
        ) -> i32;
        fn SHParseDisplayName(
            path: *const u16,
            bc: *mut c_void,
            pidl: *mut *mut c_void,
            attrs: u32,
            out: *mut u32,
        ) -> i32;
        fn SHOpenFolderAndSelectItems(
            pidl: *const c_void,
            count: u32,
            items: *const *const c_void,
            flags: u32,
        ) -> i32;
    }
    struct Com(*mut c_void);
    impl Drop for Com {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let v = *(self.0 as *mut *const *const c_void);
                    let release: unsafe extern "system" fn(*mut c_void) -> u32 =
                        std::mem::transmute(*v.add(2));
                    release(self.0);
                }
            }
        }
    }
    struct Apartment(bool);
    impl Apartment {
        fn new() -> Option<Self> {
            let hr = unsafe { CoInitializeEx(ptr::null_mut(), 2) };
            if hr >= 0 {
                Some(Self(true))
            } else if hr as u32 == 0x80010106 {
                Some(Self(false))
            } else {
                None
            }
        }
    }
    impl Drop for Apartment {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() }
            }
        }
    }
    pub fn local_file(path: &str) -> bool {
        let b = path.as_bytes();
        if b.len() < 3
            || !b[0].is_ascii_alphabetic()
            || b[1] != b':'
            || !matches!(b[2], b'\\' | b'/')
        {
            return false;
        }
        let root = crate::wide(&format!("{}:\\", b[0] as char));
        if unsafe { GetDriveTypeW(root.as_ptr()) } != 3 {
            return false;
        }
        let Ok(meta) = std::fs::symlink_metadata(Path::new(path)) else {
            return false;
        };
        if !meta.is_file() || meta.file_attributes() & 0x400 != 0 {
            return false;
        }
        // Reject junctions and symlinked ancestors rather than crossing into a
        // remote or otherwise redirected tree during a file operation.
        for ancestor in Path::new(path).ancestors().skip(1) {
            match std::fs::symlink_metadata(ancestor) {
                Ok(m) if m.file_attributes() & 0x400 == 0 => (),
                _ => return false,
            }
        }
        true
    }
    pub fn reveal(path: &str) -> bool {
        if !local_file(path) {
            return false;
        }
        let Some(_apt) = Apartment::new() else {
            return false;
        };
        let path = crate::wide(path);
        let mut pidl = ptr::null_mut();
        unsafe {
            if SHParseDisplayName(
                path.as_ptr(),
                ptr::null_mut(),
                &mut pidl,
                0,
                ptr::null_mut(),
            ) < 0
                || pidl.is_null()
            {
                return false;
            }
            let ok = SHOpenFolderAndSelectItems(pidl, 0, ptr::null(), 0) >= 0;
            CoTaskMemFree(pidl);
            ok
        }
    }
    pub fn recycle(path: &str) -> bool {
        if !local_file(path) {
            return false;
        }
        let Some(_apt) = Apartment::new() else {
            return false;
        };
        let wide = crate::wide(path);
        let mut raw = ptr::null_mut();
        unsafe {
            if CoCreateInstance(&CLSID, ptr::null_mut(), 1, &IID_OP, &mut raw) < 0 || raw.is_null()
            {
                return false;
            }
            let op = Com(raw);
            let v = *(op.0 as *mut *const *const c_void);
            let flags: unsafe extern "system" fn(*mut c_void, u32) -> i32 =
                std::mem::transmute(*v.add(5));
            let delete: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> i32 =
                std::mem::transmute(*v.add(18));
            let perform: unsafe extern "system" fn(*mut c_void) -> i32 =
                std::mem::transmute(*v.add(21));
            let aborted: unsafe extern "system" fn(*mut c_void, *mut i32) -> i32 =
                std::mem::transmute(*v.add(22));
            // RECYCLEONDELETE, EARLYFAILURE, NO_CONNECTED_ELEMENTS, and silent flags.
            if flags(
                op.0,
                0x80000 | 0x100000 | 0x2000 | 0x40 | 0x4 | 0x10 | 0x400,
            ) < 0
            {
                return false;
            }
            let mut item = ptr::null_mut();
            if SHCreateItemFromParsingName(wide.as_ptr(), ptr::null_mut(), &IID_ITEM, &mut item) < 0
                || item.is_null()
            {
                return false;
            }
            let item = Com(item);
            if delete(op.0, item.0, ptr::null_mut()) < 0 || perform(op.0) < 0 {
                return false;
            }
            let mut was_aborted = 1;
            aborted(op.0, &mut was_aborted) >= 0 && was_aborted == 0
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn mpc_playlist_reveal(tab: u32, id: u32) -> i32 {
    let path = crate::with_player(|p| {
        let pl = &p.playlist;
        if pl.active_id() != tab {
            return Err(-1);
        }
        let Some(e) = pl.entries().iter().find(|e| e.id == id) else {
            return Err(-1);
        };
        if e.folder {
            return Err(0);
        }
        Ok(e.path.clone())
    });
    let path = match path {
        Ok(p) => p,
        Err(code) => return code,
    };
    #[cfg(windows)]
    {
        i32::from(playlist_shell::reveal(&path))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        0
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_playlist_files(
    tab: u32,
    ids: *const u32,
    count: u32,
    ctx: *mut c_void,
    visit: Option<unsafe extern "C" fn(*mut c_void, *const u16)>,
) -> i32 {
    if ids.is_null() || count == 0 {
        return 0;
    }
    let Some(visit) = visit else { return 0 };
    let ids = unsafe { std::slice::from_raw_parts(ids, count as usize) };
    let snapshot = crate::with_player(|p| {
        let pl = &p.playlist;
        if pl.active_id() != tab {
            return Err(-1);
        }
        if pl.tabs[pl.active].explorer.is_some() {
            return Err(0);
        }
        let mask = playlist_selection(pl.entries(), ids)?;
        let paths: Vec<String> = pl
            .entries()
            .iter()
            .zip(mask)
            .filter(|(_, m)| *m != 0)
            .flat_map(|(e, _)| {
                std::iter::once(e.path.clone())
                    .chain(e.audio.iter().cloned())
                    .chain(e.subtitles.iter().cloned())
            })
            .collect();
        Ok(paths)
    });
    let paths = match snapshot {
        Ok(p) => p,
        Err(code) => return code,
    };
    #[cfg(windows)]
    if paths.iter().any(|p| {
        !playlist_shell::local_file(p)
            || matches!(
                Path::new(p)
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .as_str(),
                "ifo" | "bdmv" | "mpls"
            )
    }) {
        return 0;
    }
    #[cfg(not(windows))]
    return 0;
    #[cfg(windows)]
    {
        for path in paths {
            let wide = crate::wide(&path);
            unsafe { visit(ctx, wide.as_ptr()) }
        }
        1
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_playlist_delete_local(path: *const u16) -> i32 {
    if path.is_null() {
        return 0;
    }
    let path = unsafe { crate::wide_string(path) };
    #[cfg(windows)]
    {
        i32::from(playlist_shell::recycle(&path))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        0
    }
}

struct PlaylistExport {
    tab: u32,
    ids: Vec<u32>,
    directory: Vec<u16>,
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_playlist_export_open(
    count: *mut usize,
    directory: *mut *const u16,
) -> *mut c_void {
    if count.is_null() || directory.is_null() {
        return ptr::null_mut();
    }
    let (tab, ids) = crate::with_player(|p| {
        if p.playlist.tabs[p.playlist.active].explorer.is_some() {
            return (0, Vec::new());
        }
        (
            p.playlist.active_id(),
            p.playlist
                .entries()
                .iter()
                .map(|e| e.id)
                .collect::<Vec<_>>(),
        )
    });
    if ids.is_empty() {
        return ptr::null_mut();
    }
    let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut handle = Box::new(PlaylistExport {
        tab,
        ids,
        directory: crate::wide(&dir.to_string_lossy()),
    });
    unsafe {
        *count = handle.ids.len();
        *directory = handle.directory.as_mut_ptr()
    };
    Box::into_raw(handle).cast()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_playlist_export_close(source: *mut c_void) {
    if !source.is_null() {
        drop(unsafe { Box::from_raw(source.cast::<PlaylistExport>()) })
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_playlist_export_save(
    source: *mut c_void,
    filename: *const u16,
    format: i32,
    encoding: u32,
    replace: i32,
) -> i32 {
    if source.is_null() || filename.is_null() {
        return 0;
    }
    let snap = unsafe { &*source.cast::<PlaylistExport>() };
    let entries = crate::with_player(|p| {
        let pl = &p.playlist;
        if pl.active_id() != snap.tab
            || pl
                .entries()
                .iter()
                .map(|e| e.id)
                .ne(snap.ids.iter().copied())
        {
            None
        } else {
            Some((pl.entries().to_vec(), pl.current_id()))
        }
    });
    let Some((entries, current)) = entries else {
        return -1;
    };
    if !(1..=4).contains(&format) || !matches!(encoding, 65001 | 1200 | 1201 | 20127) {
        crate::set_error("Requested playlist format or encoding is unsupported");
        return 0;
    }
    if format != 1
        && entries
            .iter()
            .any(|e| !e.audio.is_empty() || !e.subtitles.is_empty() || !e.chapters.is_empty())
    {
        crate::set_error("This playlist format cannot retain attachments or chapters");
        return 0;
    }
    let mut path = PathBuf::from(unsafe { crate::wide_string(filename) });
    if path.as_os_str().is_empty() {
        return 0;
    }
    let added = path.extension().is_none();
    if added {
        path.set_extension(match format {
            1 => "mpcpl",
            2 => "pls",
            3 => "m3u",
            _ => "asx",
        });
        if path.exists() && replace == 0 {
            return 2;
        }
    }
    // The native MPCPL writer strips paths only when the destination folder
    // contains every primary and attached file. Blood owns that decision.
    let mut relative_offsets = Vec::new();
    if format == 1 {
        let base = path.parent().unwrap_or(Path::new(".")).to_string_lossy();
        let mut bytes = Vec::new();
        let mut offsets = vec![0u64];
        for entry in &entries {
            for value in std::iter::once(&entry.path).chain(&entry.audio).chain(&entry.subtitles) {
                bytes.extend_from_slice(value.as_bytes());
                offsets.push(bytes.len() as u64);
            }
        }
        relative_offsets.resize(offsets.len() - 1, 0u64);
        if unsafe { redux_playlist_export_relative(base.as_ptr(), base.len(), bytes.as_ptr(), bytes.len(), offsets.as_ptr(), offsets.len(), relative_offsets.as_mut_ptr(), relative_offsets.len()) } != 1 {
            return 0;
        }
    }
    let mut relative_index = 0usize;
    let mut frame = [0u8; 128];
    let n = unsafe {
        redux_playlist_frame(
            format as u32,
            entries.len() as u64,
            0,
            frame.as_mut_ptr(),
            frame.len(),
        )
    } as usize;
    if n == 0 || n > frame.len() {
        return 0;
    }
    let Ok(header) = std::str::from_utf8(&frame[..n]) else {
        return 0;
    };
    let mut text = header.to_owned();
    for (i, e) in entries.iter().enumerate() {
        let Some(cap) = e
            .path
            .len()
            .checked_add(e.label.len())
            .and_then(|n| n.checked_mul(6))
            .and_then(|n| n.checked_add(256))
        else {
            return 0;
        };
        let mut record = vec![0u8; cap];
        let media_path = if format == 1 {
            let offset = relative_offsets[relative_index] as usize;
            relative_index += 1;
            &e.path[offset..]
        } else { &e.path };
        let written = unsafe {
            redux_playlist_record_timed(
                format as u32,
                (i + 1) as u64,
                media_path.as_ptr(),
                media_path.len(),
                e.label.as_ptr(),
                e.label.len(),
                e.duration_ms.unwrap_or(-1),
                u32::from(entries.len() > 1 && current == Some(e.id)),
                record.as_mut_ptr(),
                record.len(),
            )
        } as usize;
        if written == 0 || written > record.len() {
            return 0;
        }
        let Ok(record) = std::str::from_utf8(&record[..written]) else {
            return 0;
        };
        text.push_str(record);
        if format == 1 {
            for chapter in &e.chapters {
                if chapter.start_ms < 0 || chapter.end_ms <= chapter.start_ms {
                    return 0;
                }
                let title = chapter.title.as_deref().unwrap_or("");
                let Some(cap) = title.len().checked_add(128) else {
                    return 0;
                };
                let mut extra = vec![0u8; cap];
                let n = unsafe {
                    redux_playlist_chapter_record(
                        (i + 1) as u64,
                        chapter.start_ms as u64,
                        chapter.end_ms as u64,
                        u32::from(chapter.title.is_some()),
                        title.as_ptr(),
                        title.len(),
                        extra.as_mut_ptr(),
                        extra.len(),
                    )
                } as usize;
                if n == 0 || n > extra.len() {
                    return 0;
                }
                let Ok(extra) = std::str::from_utf8(&extra[..n]) else {
                    return 0;
                };
                text.push_str(extra);
            }
            for (is_subtitle, path) in e
                .audio
                .iter()
                .map(|p| (0, p))
                .chain(e.subtitles.iter().map(|p| (1, p)))
            {
                let offset = relative_offsets[relative_index] as usize;
                relative_index += 1;
                let path = &path[offset..];
                let Some(cap) = path.len().checked_add(64) else {
                    return 0;
                };
                let mut extra = vec![0; cap];
                let n = unsafe {
                    redux_playlist_attachment(
                        (i + 1) as u64,
                        is_subtitle,
                        path.as_ptr(),
                        path.len(),
                        extra.as_mut_ptr(),
                        extra.len(),
                    )
                } as usize;
                if n == 0 || n > extra.len() {
                    return 0;
                }
                let Ok(extra) = std::str::from_utf8(&extra[..n]) else {
                    return 0;
                };
                text.push_str(extra);
            }
        }
    }
    let n = unsafe {
        redux_playlist_frame(
            format as u32,
            entries.len() as u64,
            1,
            frame.as_mut_ptr(),
            frame.len(),
        )
    } as usize;
    if n > frame.len() || (matches!(format, 2 | 4) && n == 0) {
        return 0;
    }
    let Ok(footer) = std::str::from_utf8(&frame[..n]) else {
        return 0;
    };
    text.push_str(footer);
    let bytes = match encoding {
        1200 | 1201 => {
            let mut v = if encoding == 1200 {
                vec![255, 254]
            } else {
                vec![254, 255]
            };
            for c in text.encode_utf16() {
                v.extend_from_slice(&if encoding == 1200 {
                    c.to_le_bytes()
                } else {
                    c.to_be_bytes()
                })
            }
            v
        }
        20127 => {
            #[cfg(windows)]
            {
                let Some(bytes) = encode_ansi(&text) else {
                    return 0;
                };
                bytes
            }
            #[cfg(not(windows))]
            {
                return 0;
            }
        }
        _ => text.into_bytes(),
    };
    // Create a unique sibling, then replace atomically through Windows' move API.
    let parent = path.parent().unwrap_or(Path::new("."));
    let mut tmp = None;
    for n in 0..64 {
        let candidate = parent.join(format!(".redux-playlist-{}-{n}.tmp", std::process::id()));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(mut f) => {
                use std::io::Write;
                if f.write_all(&bytes).and_then(|_| f.sync_all()).is_err() {
                    let _ = fs::remove_file(&candidate);
                    return 0;
                }
                drop(f);
                tmp = Some(candidate);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return 0,
        }
    }
    let Some(tmp) = tmp else { return 0 };
    #[cfg(windows)]
    let ok = {
        use std::os::windows::ffi::OsStrExt;
        unsafe extern "system" {
            fn MoveFileExW(a: *const u16, b: *const u16, flags: u32) -> i32;
        }
        let a: Vec<_> = tmp.as_os_str().encode_wide().chain([0]).collect();
        let b: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        unsafe {
            MoveFileExW(
                a.as_ptr(),
                b.as_ptr(),
                8 | if !added || replace != 0 { 1 } else { 0 },
            ) != 0
        }
    };
    #[cfg(not(windows))]
    let ok = if added && replace == 0 && path.exists() {
        false
    } else {
        fs::rename(&tmp, &path).is_ok()
    };
    if !ok {
        let _ = fs::remove_file(tmp);
        return 0;
    }
    1
}
#[cfg(test)]
#[path = "playlist_tests.rs"]
mod tests;

#[path = "playlist_persistence.rs"]
mod persistence;
pub use persistence::{restore, save};
