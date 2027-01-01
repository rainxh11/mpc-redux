use super::{Playlist, PlaylistEntry, Tab};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const MAX: usize = 16 * 1024 * 1024;
const FILE: &str = "blood-playlist-v1.dat";

unsafe extern "C" {
    fn redux_playlist_state_encode(rows:*const u64, rows_len:usize, text:*const u8, text_len:usize,
        remember:u32, out:*mut u8, out_len:usize)->u64;
    fn redux_playlist_state_restore_kind(kind:u32, tab_index:u64, remember:u32)->u32;
    fn redux_playlist_persist_next(
        data: *const u8,
        data_len: usize,
        pos: u64,
        meta: *mut u64,
        meta_len: usize,
    ) -> u64;
    fn redux_playlist_persist_valid(data: *const u8, data_len: usize) -> u32;
    fn redux_playlist_persist_include(tab_index: u64, remember: u32) -> u32;
    fn redux_playlist_persist_identity(
        tabs: *const u32, tabs_len: usize, ids: *const u32, ids_len: usize,
        owners: *const u32, owners_len: usize, folders: *const u8, folders_len: usize,
        active: u32, current: u32, selected: u32, remember: u32, playable: u32,
        out: *mut u64, out_len: usize,
    ) -> u32;
}
fn included(index: usize, remember: bool) -> bool {
    unsafe { redux_playlist_persist_include(index as u64, u32::from(remember)) != 0 }
}
// Flatten only stable identifiers and row kinds; Blood decides which session
// identities survive the remembered-items policy.
fn identities(tabs: &[Tab], active: u32, current: Option<u32>, selected: Option<u32>, remember: bool, playable: bool) -> Result<(usize, Option<u32>, Option<u32>), String> {
    let mut tab_ids = Vec::with_capacity(tabs.len());
    let mut ids = Vec::new();
    let mut owners = Vec::new();
    let mut folders = Vec::new();
    for (index, tab) in tabs.iter().enumerate() {
        let index = u32::try_from(index).map_err(|_| "Too many playlist tabs")?;
        tab_ids.push(tab.id);
        for entry in &tab.entries {
            ids.push(entry.id);
            owners.push(index);
            folders.push(u8::from(entry.folder));
        }
    }
    let mut out = [0u64; 3];
    let ok = unsafe { redux_playlist_persist_identity(
        tab_ids.as_ptr(), tab_ids.len(), ids.as_ptr(), ids.len(), owners.as_ptr(), owners.len(),
        folders.as_ptr(), folders.len(), active, current.unwrap_or(0), selected.unwrap_or(0),
        u32::from(remember), u32::from(playable), out.as_mut_ptr(), out.len(),
    ) };
    if ok != 1 { return Err("Invalid playlist session identity".into()); }
    Ok((out[0] as usize, (out[1] != 0).then_some(out[1] as u32), (out[2] != 0).then_some(out[2] as u32)))
}
fn emit(
    rows: &mut Vec<u64>, text: &mut Vec<u8>, tab_index: usize,
    kind: u32,
    fields: [u32; 6],
    first: &str,
    second: &str,
) -> Result<(), String> {
    let needed=text.len().checked_add(first.len()).and_then(|n|n.checked_add(second.len())).ok_or("Playlist profile too large")?;
    if needed > MAX { return Err("Playlist profile too large".into()); }
    let a=text.len();
    text.extend_from_slice(first.as_bytes());
    let b=text.len();
    text.extend_from_slice(second.as_bytes());
    rows.push(u64::from(kind));
    rows.extend(fields.map(u64::from));
    rows.extend([a as u64,first.len() as u64,b as u64,second.len() as u64,tab_index as u64]);
    Ok(())
}
fn valid(data: &[u8]) -> bool {
    unsafe { redux_playlist_persist_valid(data.as_ptr(), data.len()) == 1 }
}
fn encode(pl: &Playlist, remember: bool) -> Result<Vec<u8>, String> {
    let Some(active) = pl.tabs.get(pl.active) else {
        return Err("Invalid active playlist tab".into());
    };
    let (_, current, selected) = identities(&pl.tabs, active.id, pl.current, pl.selected, remember, false)?;
    let current = current.unwrap_or(0);
    let selected = selected.unwrap_or(0);
    let mut rows = Vec::new();
    let mut text = Vec::new();
    emit(
        &mut rows, &mut text, 0,
        1,
        [
            active.id,
            current,
            selected,
            pl.next_id,
            pl.next_tab,
            pl.flags,
        ],
        "",
        "",
    )?;
    for (index, tab) in pl.tabs.iter().enumerate() {
        let directory = match &tab.explorer {
            Some(path) => path.to_str().ok_or("Explorer path cannot be encoded")?,
            None => "",
        };
        emit(
            &mut rows, &mut text, index,
            2,
            [
                tab.id,
                u32::from(tab.explorer.is_some()),
                tab.sort,
                u32::from(tab.reverse),
                0,
                0,
            ],
            &tab.name,
            directory,
        )?;
        if !included(index, remember) { continue; }
        for entry in &tab.entries {
            emit(
                &mut rows, &mut text, index,
                3,
                [entry.id, tab.id, u32::from(entry.folder), 0, 0, 0],
                &entry.path,
                &entry.label,
            )?;
            for path in &entry.subtitles {
                emit(&mut rows, &mut text, index, 5, [entry.id, 0, 0, 0, 0, 0], path, "")?;
            }
            for path in &entry.audio {
                emit(&mut rows, &mut text, index, 4, [entry.id, 0, 0, 0, 0, 0], path, "")?;
            }
            for chapter in &entry.chapters {
                let start = chapter.start_ms as u64;
                let end = chapter.end_ms as u64;
                emit(
                    &mut rows, &mut text, index,
                    7,
                    [
                        entry.id,
                        start as u32,
                        (start >> 32) as u32,
                        end as u32,
                        (end >> 32) as u32,
                        u32::from(chapter.title.is_some()),
                    ],
                    chapter.title.as_deref().unwrap_or(""),
                    "",
                )?;
            }
            if let Some(duration) = entry.duration_ms {
                let value = duration as u64;
                emit(
                    &mut rows, &mut text, index,
                    8,
                    [entry.id, value as u32, (value >> 32) as u32, 0, 0, 0],
                    "",
                    "",
                )?;
            }

        }
    }
    let mut empty=[];
    let size = unsafe { redux_playlist_state_encode(rows.as_ptr(), rows.len(), text.as_ptr(), text.len(), u32::from(remember), empty.as_mut_ptr(), 0) };
    let size=usize::try_from(size).ok().filter(|n| *n>0 && *n<=MAX).ok_or("Playlist state is not valid for persistence")?;
    let mut out=vec![0u8;size];
    let written=unsafe { redux_playlist_state_encode(rows.as_ptr(), rows.len(), text.as_ptr(), text.len(), u32::from(remember), out.as_mut_ptr(), out.len()) };
    if written != size as u64 {
        return Err("Playlist state is not valid for persistence".into());
    }
    Ok(out)
}
fn text(data: &[u8], at: u64, len: u64) -> Result<String, String> {
    let at = usize::try_from(at).map_err(|_| "Invalid profile offset")?;
    let len = usize::try_from(len).map_err(|_| "Invalid profile length")?;
    let end = at.checked_add(len).ok_or("Invalid profile length")?;
    Ok(
        std::str::from_utf8(data.get(at..end).ok_or("Invalid profile string")?)
            .map_err(|_| "Invalid UTF-8 profile")?
            .to_owned(),
    )
}
fn decode(data: &[u8], remember: bool) -> Result<Playlist, String> {
    if !valid(data) {
        return Err("Invalid playlist profile".into());
    }
    let mut tabs: Vec<Tab> = Vec::new();
    let mut active_id = 0;
    let mut current = None;
    let mut selected = None;
    let mut next_id = 1;
    let mut next_tab = 2;
    let mut flags = 0;
    let mut pos = 8u64;
    while (pos as usize) < data.len() {
        let mut meta = [0u64; 11];
        let end = unsafe {
            redux_playlist_persist_next(
                data.as_ptr(),
                data.len(),
                pos,
                meta.as_mut_ptr(),
                meta.len(),
            )
        };
        if end <= pos || end > data.len() as u64 {
            return Err("Invalid playlist profile record".into());
        }
        let first = text(data, meta[7], meta[8])?;
        let second = text(data, meta[9], meta[10])?;
        let restore_kind=unsafe { redux_playlist_state_restore_kind(meta[0] as u32,tabs.len().saturating_sub(1) as u64,u32::from(remember)) };
        match restore_kind {
            0 => (),
            1 => {
                active_id = meta[1] as u32;
                current = (meta[2] != 0).then_some(meta[2] as u32);
                selected = (meta[3] != 0).then_some(meta[3] as u32);
                next_id = meta[4] as u32;
                next_tab = meta[5] as u32;
                flags = meta[6] as u32;
            }
            2 => tabs.push(Tab {
                id: meta[1] as u32,
                name: first,
                entries: Vec::new(),
                explorer: (meta[2] != 0).then(|| PathBuf::from(second)),
                sort: meta[3] as u32,
                reverse: meta[4] != 0,
            }),
            3 => {
                let index = tabs.len().checked_sub(1).ok_or("Item without tab")?;
                tabs[index].entries.push(PlaylistEntry {
                        id: meta[1] as u32,
                        path: first,
                        label: second,
                        folder: meta[3] != 0,
                        audio: Vec::new(),
                        subtitles: Vec::new(),
                        chapters: Vec::new(),
                        duration_ms: None,
                });
            }
            8 => {
                let index = tabs.len().checked_sub(1).ok_or("Duration without tab")?;
                let entry = tabs[index]
                        .entries
                        .last_mut()
                        .ok_or("Duration without item")?;
                entry.duration_ms = Some((meta[2] | (meta[3] << 32)) as i64);
            }
            7 => {
                let index = tabs.len().checked_sub(1).ok_or("Chapter without tab")?;
                let entry = tabs[index]
                        .entries
                        .last_mut()
                        .ok_or("Chapter without item")?;
                    let start = (meta[2] | (meta[3] << 32)) as i64;
                    let end = (meta[4] | (meta[5] << 32)) as i64;
                entry.chapters.push(crate::decode::Chapter {
                        start_ms: start,
                        end_ms: end,
                        title: (meta[6] != 0).then_some(first),
                });
            }
            4 | 5 => {
                let index = tabs.len().checked_sub(1).ok_or("Attachment without tab")?;
                let entry = tabs[index]
                        .entries
                        .last_mut()
                        .ok_or("Attachment without item")?;
                if restore_kind == 4 { entry.audio.push(first) } else { entry.subtitles.push(first) }
            }
            6 => (),
            _ => return Err("Invalid playlist profile record".into()),
        }
        pos = end;
    }
    let (active, restored_current, restored_selected) = identities(&tabs, active_id, current, selected, remember, true)?;
    current = restored_current;
    selected = restored_selected;
    let lookup = |id: u32| {
        tabs.iter().flat_map(|t| t.entries.iter()).find(|entry| entry.id == id)
    };
    let playing_path = current.and_then(|id| lookup(id).map(|e| e.path.clone()));
    Ok(Playlist {
        tabs,
        active,
        current,
        playing_path,
        selected,
        next_id,
        next_tab,
        flags,
    })
}
fn load_from(dir: &Path, remember: bool) -> Result<Option<Playlist>, String> {
    let file = match fs::File::open(dir.join(FILE)) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("Cannot read playlist profile: {e}")),
    };
    let mut data = Vec::new();
    file.take((MAX + 1) as u64)
        .read_to_end(&mut data)
        .map_err(|e| format!("Cannot read playlist profile: {e}"))?;
    if data.len() > MAX {
        return Err("Playlist profile too large".into());
    }
    decode(&data, remember).map(Some)
}
fn save_to(dir: &Path, pl: &Playlist, remember: bool) -> Result<(), String> {
    save_with(dir, pl, remember, |file, data| file.write_all(data).and_then(|_| file.sync_all()))
}
fn save_with(dir: &Path, pl: &Playlist, remember: bool, write: impl FnOnce(&mut fs::File, &[u8])->std::io::Result<()>) -> Result<(), String> {
    let data = encode(pl, remember)?;
    fs::create_dir_all(dir)
        .map_err(|e| format!("Cannot create playlist profile directory: {e}"))?;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut temporary = None;
    let mut write = Some(write);
    for _ in 0..64 {
        let path = dir.join(format!(
            ".blood-playlist-{}-{}.tmp",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                let result = write.take().expect("writer used once")(&mut file, &data);
                drop(file);
                if let Err(e) = result {
                    let _ = fs::remove_file(&path);
                    return Err(format!("Cannot write playlist profile: {e}"));
                }
                temporary = Some(path);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Cannot create playlist profile: {e}")),
        }
    }
    let temp = temporary.ok_or("Cannot create a unique playlist profile")?;
    let dest = dir.join(FILE);
    #[cfg(windows)]
    let ok = {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
        }
        let from: Vec<_> = temp.as_os_str().encode_wide().chain([0]).collect();
        let to: Vec<_> = dest.as_os_str().encode_wide().chain([0]).collect();
        unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 1 | 8) != 0 }
    };
    #[cfg(not(windows))]
    let ok = fs::rename(&temp, &dest).is_ok();
    if !ok {
        let _ = fs::remove_file(&temp);
        return Err("Cannot replace playlist profile".into());
    }
    Ok(())
}

// Commit the replacement only after the entire profile has been validated.
fn restore_from(playlist: &mut Playlist, dir: &Path, remember: bool) -> Result<(), String> {
    if let Some(restored) = load_from(dir, remember)? {
        *playlist = restored;
    }
    Ok(())
}
/// Restore the isolated playlist profile without opening media or fetching paths.
pub fn restore(player: &mut crate::engine::Player) {
    let remember = crate::settings::get("bRememberPlaylistItems", 1) != 0;
    if let Err(error) = restore_from(&mut player.playlist, &crate::profile_dir(), remember) {
        crate::set_error(&error)
    }
}
/// Atomically save playlist tabs and the current selection to the isolated profile.
pub fn save(player: &crate::engine::Player) {
    let remember = crate::settings::get("bRememberPlaylistItems", 1) != 0;
    if let Err(error) = save_to(&crate::profile_dir(), &player.playlist, remember) {
        crate::set_error(&error)
    }
}

#[cfg(test)]
#[path = "playlist_persistence_tests.rs"]
mod tests;
