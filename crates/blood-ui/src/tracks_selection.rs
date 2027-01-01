//! Opt-in, per-source stream choices. File I/O and owned descriptors live here;
//! identity matching and ambiguity rejection run in Blood.
use crate::{
    decode::{Track, TrackKind},
    engine::Player,
};
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

unsafe extern "C" {
    fn redux_track_restore_current(
        allowed: i32,
        item: u32,
        saved_item: u32,
        graph: i64,
        saved_graph: i64,
        same_source: i32,
    ) -> i32;
    fn redux_track_external_score(
        external: i32,
        same_path: i32,
        label_empty: i32,
        label_match: i32,
    ) -> i32;
    fn redux_track_external_action(index: i64, valid_path: i32, existing_path: i32) -> i32;
    fn redux_track_store_read(data: *const u8, len: usize, rows: *mut i64, rows_len: usize) -> i32;
    fn redux_track_store_write(
        pool: *const u8,
        pool_len: usize,
        rows: *const i64,
        rows_len: usize,
        out: *mut u8,
        out_len: usize,
    ) -> i64;
    fn redux_tracks_capture_audio(
        external: i64,
        external_valid: i32,
        stream: i64,
        audio_count: i64,
    ) -> i32;
    fn redux_tracks_capture_subtitle(selected: i64, count: i64) -> i32;
    fn redux_tracks_saved_action(
        opt_in: i32,
        loaded: i64,
        disc: i32,
        explicit: i32,
        mode: i32,
    ) -> i32;
    fn redux_tracks_store_preserve(mode: i32) -> i32;
    fn redux_tracks_unique_index(values: *const i64, len: usize, sought: i64) -> i64;
    fn redux_tracks_keep_unresolved(
        unresolved: i32,
        same_graph: i32,
        same_source: i32,
        same_choice: i32,
        explicit_change: i32,
    ) -> i32;
    fn redux_tracks_restore(
        graph: i64,
        saved_graph: i64,
        revision: u64,
        saved_revision: u64,
        index: u64,
        count: u64,
    ) -> i32;
    fn redux_tracks_persistence_allowed(opt_in: i32, loaded: i64, disc: i32, explicit: i32) -> i32;
    fn redux_tracks_identity_score(
        sl: *const u8,
        sln: usize,
        st: *const u8,
        stn: usize,
        sc: *const u8,
        scn: usize,
        l: *const u8,
        ln: usize,
        t: *const u8,
        tn: usize,
        c: *const u8,
        cn: usize,
    ) -> i32;
    fn redux_tracks_identity_choice(scores: *const i32, count: usize) -> i32;
    fn redux_tracks_same_source(a: *const u8, alen: usize, b: *const u8, blen: usize) -> i32;
}
const FILE: &str = "blood-track-selections-v1.dat";
const LIMIT: usize = 4 * 1024 * 1024;
const MAX_FIELD: usize = 32768;
const MAX_ROWS: usize = 200;
static LOCK: Mutex<()> = Mutex::new(());
static NEXT: AtomicU64 = AtomicU64::new(0);
#[derive(Clone)]
struct FallbackGuard {
    source: String,
    graph: i64,
    audio: Option<Choice>,
    subtitle: Option<Choice>,
}
thread_local! { static FALLBACK: std::cell::RefCell<Option<FallbackGuard>> = const { std::cell::RefCell::new(None) }; }

#[derive(Clone, Debug, PartialEq, Eq)]
enum Choice {
    Unknown,
    Off,
    Embedded {
        language: String,
        title: String,
        codec: String,
    },
    External {
        path: String,
        label: String,
    },
}
impl Choice {
    fn mode(&self) -> i32 {
        match self {
            Self::Unknown => 0,
            Self::Off => 1,
            Self::Embedded { .. } => 2,
            Self::External { .. } => 3,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Record {
    source: String,
    audio: Choice,
    subtitle: Choice,
}

/// Call after the selected sidecar subtitle has been loaded, or at close. A
/// pending path must be loaded outside the Player borrow and followed by a
/// guarded retry; explicit user choices always win.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct RestoreResult {
    pub audio_applied: bool,
    pub subtitle_applied: bool,
    pub pending_subtitle: Option<PendingSubtitle>,
}
/// Identity must be rechecked immediately before an out-of-borrow subtitle load.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingSubtitle {
    pub path: String,
    source: String,
    item: u32,
    graph: i64,
    subtitle_revision: u64,
    label: String,
    prior: Option<PreviousSubtitle>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct PreviousSubtitle {
    index: usize,
    label: String,
    external: bool,
    path: String,
    stream: Option<i32>,
}
pub fn pending_subtitle_is_current(p: &Player, pending: &PendingSubtitle) -> bool {
    allowed(p, false)
        && p.current_id() == pending.item
        && unsafe {
            redux_tracks_restore(
                p.transport.state().generation,
                pending.graph,
                p.subtitles.selection_generation(),
                pending.subtitle_revision,
                0,
                1,
            ) != 0
        }
        && canonical(&p.source).is_some_and(|source| same_source(&source, &pending.source))
        && canonical(&pending.path).is_some()
}
fn prior_subtitle(
    p: &Player,
    rows: &[(i32, String, bool, bool, String)],
) -> Option<Option<PreviousSubtitle>> {
    let Some(index) = p.subtitles.selected_index() else {
        return Some(None);
    };
    let (_, label, selected, external, path) = rows.get(index)?;
    if !selected {
        return None;
    }
    let stream = if *external {
        None
    } else {
        Some(
            p.metadata
                .as_ref()?
                .tracks
                .iter()
                .filter(|t| t.kind == TrackKind::Subtitle)
                .nth(index)?
                .stream_index,
        )
    };
    Some(Some(PreviousSubtitle {
        index,
        label: label.clone(),
        external: *external,
        path: path.clone(),
        stream,
    }))
}
/// Complete immediately after the guarded synchronous load. A mismatch or
/// malformed replacement restores the prior subtitle when it is still safe.
pub fn finish_pending_subtitle(p: &mut Player, pending: &PendingSubtitle) -> bool {
    if !allowed(p, false)
        || p.current_id() != pending.item
        || unsafe {
            redux_tracks_restore(
                p.transport.state().generation,
                pending.graph,
                p.subtitles.selection_generation(),
                pending.subtitle_revision.wrapping_add(1),
                0,
                1,
            ) == 0
        }
        || !canonical(&p.source).is_some_and(|source| same_source(&source, &pending.source))
    {
        return false;
    }
    let rows = p.subtitles.track_descriptors();
    let target = match_external(&rows, &pending.path, &pending.label);
    if let Some(index) = target {
        if p.select_embedded_subtitle(None) && p.subtitles.select(Some(index)) {
            FALLBACK.with_borrow_mut(|g| {
                if let Some(g) = g {
                    if g.graph == pending.graph && same_source(&g.source, &pending.source) {
                        g.subtitle = None;
                    }
                }
            });
            return true;
        }
    }
    match &pending.prior {
        None => {
            let _ = p.select_embedded_subtitle(None) && p.subtitles.select(None);
        }
        Some(prior) => {
            let valid = rows
                .get(prior.index)
                .is_some_and(|(_, label, _, external, path)| {
                    label == &prior.label
                        && *external == prior.external
                        && (!prior.external || same_source(path, &prior.path))
                });
            if valid {
                let stream = if prior.external {
                    None
                } else {
                    p.metadata
                        .as_ref()
                        .and_then(|m| {
                            m.tracks
                                .iter()
                                .filter(|t| t.kind == TrackKind::Subtitle)
                                .nth(prior.index)
                        })
                        .map(|t| t.stream_index)
                };
                if (prior.external || stream == prior.stream) && p.select_embedded_subtitle(stream)
                {
                    let _ = p.subtitles.select(Some(prior.index));
                }
            }
        }
    }
    false
}
fn enabled() -> bool {
    crate::settings::get("bRememberSelectedTracks", 0) != 0
}
fn allowed(p: &Player, explicit: bool) -> bool {
    unsafe {
        redux_tracks_persistence_allowed(
            enabled() as i32,
            p.transport.state().load,
            crate::disc::active(&p.source) as i32,
            explicit as i32,
        ) != 0
    }
}
fn canonical(path: &str) -> Option<String> {
    if path.is_empty() || path.contains("://") || path.starts_with(r"\\") || path.starts_with("//")
    {
        return None;
    }
    let path = fs::canonicalize(path).ok()?;
    if !path.is_file() {
        return None;
    }
    Some(path.to_str()?.to_owned())
}
fn same_path(a: &str, b: &str) -> bool {
    canonical(a).zip(canonical(b)).is_some_and(|(a, b)| a == b)
}
fn choice_track(track: &Track) -> Choice {
    Choice::Embedded {
        language: track.language.clone().unwrap_or_default(),
        title: track.title.clone().unwrap_or_default(),
        codec: track.codec.clone(),
    }
}
fn unique_track<'a>(tracks: &'a [Track], kind: TrackKind, stream: i64) -> Option<&'a Track> {
    let candidates: Vec<&Track> = tracks.iter().filter(|t| t.kind == kind).collect();
    let values: Vec<i64> = candidates
        .iter()
        .map(|t| i64::from(t.stream_index))
        .collect();
    let index = usize::try_from(unsafe {
        redux_tracks_unique_index(values.as_ptr(), values.len(), stream)
    })
    .ok()?;
    candidates.get(index).copied()
}
fn capture(p: &Player, source: String) -> Record {
    let meta = p.metadata.as_ref().unwrap();
    let ext = p
        .selected_external
        .and_then(|i| i64::try_from(i).ok())
        .unwrap_or(if p.selected_external.is_some() {
            -2
        } else {
            -1
        });
    let ext_path = p.selected_external.and_then(|i| p.external_audio.get(i));
    let valid = ext_path.is_some_and(|path| canonical(path).is_some());
    let count = meta
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Audio)
        .count();
    let mode = unsafe {
        redux_tracks_capture_audio(
            ext,
            valid as i32,
            p.transport.state().audio,
            i64::try_from(count).unwrap_or(-1),
        )
    };
    let audio = match mode {
        1 => Choice::Off,
        2 => unique_track(&meta.tracks, TrackKind::Audio, p.transport.state().audio)
            .map(choice_track)
            .unwrap_or(Choice::Unknown),
        3 => ext_path
            .map(|path| Choice::External {
                path: path.clone(),
                label: String::new(),
            })
            .unwrap_or(Choice::Unknown),
        _ => Choice::Unknown,
    };
    let rows = p.subtitles.track_descriptors();
    let selected = p
        .subtitles
        .selected_index()
        .map_or(-1, |i| i64::try_from(i).unwrap_or(-2));
    let mode =
        unsafe { redux_tracks_capture_subtitle(selected, i64::try_from(rows.len()).unwrap_or(-1)) };
    let subtitle = match mode {
        1 => Choice::Off,
        2 => match rows.get(selected as usize) {
            Some((_, label, true, true, path)) if canonical(path).is_some() => Choice::External {
                path: path.clone(),
                label: label.clone(),
            },
            Some((_, _, true, false, _)) => meta
                .tracks
                .iter()
                .filter(|t| t.kind == TrackKind::Subtitle)
                .nth(selected as usize)
                .map(choice_track)
                .unwrap_or(Choice::Unknown),
            _ => Choice::Unknown,
        },
        _ => Choice::Unknown,
    };
    Record {
        source,
        audio,
        subtitle,
    }
}
fn score(track: &Track, lang: &str, title: &str, codec: &str) -> i32 {
    let l = track.language.as_deref().unwrap_or("");
    let t = track.title.as_deref().unwrap_or("");
    let c = track.codec.as_str();
    unsafe {
        redux_tracks_identity_score(
            lang.as_ptr(),
            lang.len(),
            title.as_ptr(),
            title.len(),
            codec.as_ptr(),
            codec.len(),
            l.as_ptr(),
            l.len(),
            t.as_ptr(),
            t.len(),
            c.as_ptr(),
            c.len(),
        )
    }
}
fn match_embedded(
    tracks: &[Track],
    kind: TrackKind,
    language: &str,
    title: &str,
    codec: &str,
) -> Option<(usize, i32)> {
    let candidates: Vec<_> = tracks.iter().filter(|t| t.kind == kind).collect();
    let scores: Vec<i32> = candidates
        .iter()
        .map(|t| score(t, language, title, codec))
        .collect();
    let index = unsafe { redux_tracks_identity_choice(scores.as_ptr(), scores.len()) };
    let i = usize::try_from(index).ok()?;
    candidates.get(i).map(|t| (i, t.stream_index))
}
fn same_source(a: &str, b: &str) -> bool {
    unsafe { redux_tracks_same_source(a.as_ptr(), a.len(), b.as_ptr(), b.len()) != 0 }
}
fn unique_choice(scores: &[i32]) -> Option<usize> {
    usize::try_from(unsafe { redux_tracks_identity_choice(scores.as_ptr(), scores.len()) }).ok()
}
fn match_external_audio(paths: &[String], path: &str) -> Option<usize> {
    let scores: Vec<i32> = paths
        .iter()
        .map(|candidate| i32::from(same_path(candidate, path)))
        .collect();
    unique_choice(&scores)
}
fn match_external(
    rows: &[(i32, String, bool, bool, String)],
    path: &str,
    label: &str,
) -> Option<usize> {
    let scores: Vec<i32> = rows
        .iter()
        .map(|(_, name, _, external, other)| unsafe {
            redux_track_external_score(
                *external as i32,
                same_path(path, other) as i32,
                label.is_empty() as i32,
                same_source(name, label) as i32,
            )
        })
        .collect();
    unique_choice(&scores)
}
fn invalid(s: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, s.to_owned())
}

// Rust owns the strings; Blood owns the RDXTRK01 byte layout and validation.
fn pack_text(pool: &mut Vec<u8>, row: &mut [i64], slot: usize, text: &str) -> io::Result<()> {
    if text.len() > MAX_FIELD || pool.len().checked_add(text.len()).is_none_or(|n| n > LIMIT) {
        return Err(invalid("track field too large"));
    }
    row[slot] = pool.len() as i64;
    row[slot + 1] = text.len() as i64;
    pool.extend_from_slice(text.as_bytes());
    Ok(())
}
fn pack_choice(
    pool: &mut Vec<u8>,
    row: &mut [i64],
    slot: usize,
    choice: &Choice,
) -> io::Result<()> {
    row[slot] = i64::from(choice.mode());
    match choice {
        Choice::Unknown | Choice::Off => {}
        Choice::Embedded {
            language,
            title,
            codec,
        } => {
            for (i, text) in [language, title, codec].into_iter().enumerate() {
                pack_text(pool, row, slot + 1 + i * 2, text)?;
            }
        }
        Choice::External { path, label } => {
            for (i, text) in [path, label].into_iter().enumerate() {
                pack_text(pool, row, slot + 1 + i * 2, text)?;
            }
        }
    }
    Ok(())
}
fn encode(rows: &[Record]) -> io::Result<Vec<u8>> {
    if rows.len() > MAX_ROWS {
        return Err(invalid("too many saved tracks"));
    }
    let mut descriptors = vec![0i64; rows.len() * 16];
    let mut pool = Vec::new();
    for (record, row) in rows.iter().zip(descriptors.chunks_exact_mut(16)) {
        pack_text(&mut pool, row, 0, &record.source)?;
        pack_choice(&mut pool, row, 2, &record.audio)?;
        pack_choice(&mut pool, row, 9, &record.subtitle)?;
    }
    let mut bytes = vec![0u8; LIMIT];
    let len = unsafe {
        redux_track_store_write(
            pool.as_ptr(),
            pool.len(),
            descriptors.as_ptr(),
            descriptors.len(),
            bytes.as_mut_ptr(),
            bytes.len(),
        )
    };
    let len = usize::try_from(len).map_err(|_| invalid("invalid saved tracks"))?;
    if len > bytes.len() {
        return Err(invalid("invalid saved tracks length"));
    }
    bytes.truncate(len);
    Ok(bytes)
}
fn unpack_text(bytes: &[u8], row: &[i64], slot: usize) -> io::Result<String> {
    let start = usize::try_from(row[slot]).map_err(|_| invalid("invalid track offset"))?;
    let len = usize::try_from(row[slot + 1]).map_err(|_| invalid("invalid track length"))?;
    let end = start
        .checked_add(len)
        .ok_or_else(|| invalid("invalid track length"))?;
    let field = bytes
        .get(start..end)
        .ok_or_else(|| invalid("invalid track range"))?;
    Ok(std::str::from_utf8(field)
        .map_err(|_| invalid("invalid track text"))?
        .to_owned())
}
fn unpack_choice(bytes: &[u8], row: &[i64], slot: usize) -> io::Result<Choice> {
    match row[slot] {
        0 => Ok(Choice::Unknown),
        1 => Ok(Choice::Off),
        2 => Ok(Choice::Embedded {
            language: unpack_text(bytes, row, slot + 1)?,
            title: unpack_text(bytes, row, slot + 3)?,
            codec: unpack_text(bytes, row, slot + 5)?,
        }),
        3 => Ok(Choice::External {
            path: unpack_text(bytes, row, slot + 1)?,
            label: unpack_text(bytes, row, slot + 3)?,
        }),
        _ => Err(invalid("invalid track choice")),
    }
}
fn decode(bytes: &[u8]) -> io::Result<Vec<Record>> {
    let mut descriptors = vec![0i64; MAX_ROWS * 16];
    let count = unsafe {
        redux_track_store_read(
            bytes.as_ptr(),
            bytes.len(),
            descriptors.as_mut_ptr(),
            descriptors.len(),
        )
    };
    let count = usize::try_from(count).map_err(|_| invalid("invalid saved tracks"))?;
    if count > MAX_ROWS {
        return Err(invalid("invalid saved tracks count"));
    }
    descriptors
        .chunks_exact(16)
        .take(count)
        .map(|row| {
            Ok(Record {
                source: unpack_text(bytes, row, 0)?,
                audio: unpack_choice(bytes, row, 2)?,
                subtitle: unpack_choice(bytes, row, 9)?,
            })
        })
        .collect()
}
fn load(dir: &Path) -> io::Result<Vec<Record>> {
    let path = dir.join(FILE);
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut data = Vec::new();
    file.take((LIMIT + 1) as u64).read_to_end(&mut data)?;
    decode(&data)
}
#[cfg(windows)]
fn replace(source: &Path, dest: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    unsafe extern "system" {
        fn MoveFileExW(a: *const u16, b: *const u16, flags: u32) -> i32;
    }
    let a: Vec<u16> = source.as_os_str().encode_wide().chain([0]).collect();
    let b: Vec<u16> = dest.as_os_str().encode_wide().chain([0]).collect();
    if unsafe { MoveFileExW(a.as_ptr(), b.as_ptr(), 9) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
#[cfg(not(windows))]
fn replace(source: &Path, dest: &Path) -> io::Result<()> {
    fs::rename(source, dest)
}
fn save(dir: &Path, rows: &[Record]) -> io::Result<()> {
    let bytes = encode(rows)?;
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(
        "blood-track-selections.{}.{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)?;
    if let Err(e) = f.write_all(&bytes).and_then(|_| f.sync_all()) {
        drop(f);
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    drop(f);
    if let Err(e) = replace(&tmp, &dir.join(FILE)) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

fn update_records(rows: &mut Vec<Record>, mut record: Record) {
    if let Some(old) = rows.iter().find(|r| same_source(&r.source, &record.source)) {
        if unsafe { redux_tracks_store_preserve(record.audio.mode()) } != 0 {
            record.audio = old.audio.clone();
        }
        if unsafe { redux_tracks_store_preserve(record.subtitle.mode()) } != 0 {
            record.subtitle = old.subtitle.clone();
        }
    }
    rows.retain(|r| !same_source(&r.source, &record.source));
    rows.insert(0, record);
    rows.truncate(MAX_ROWS);
}

/// Call before `Player::unload` clears stream metadata. Disabled by default;
/// only the experimental profile directory is read/written when opted in.
pub fn remember_selection(
    p: &Player,
    explicit_audio_change: bool,
    explicit_subtitle_change: bool,
) -> io::Result<()> {
    if !allowed(p, false) || p.metadata.is_none() {
        return Ok(());
    }
    let Some(source) = canonical(&p.source) else {
        return Ok(());
    };
    let mut record = capture(p, source);
    if matches!(record.audio, Choice::Unknown) && matches!(record.subtitle, Choice::Unknown) {
        return Ok(());
    }
    let fallback = FALLBACK.with_borrow(|slot| slot.clone());
    let _guard = LOCK
        .lock()
        .map_err(|_| invalid("track store lock poisoned"))?;
    let dir = crate::profile_dir();
    let mut rows = load(&dir)?;
    if let (Some(fallback), Some(old)) = (
        fallback,
        rows.iter().find(|r| same_source(&r.source, &record.source)),
    ) {
        let keep = |baseline: &Option<Choice>, current: &Choice, explicit: bool| unsafe {
            redux_tracks_keep_unresolved(
                baseline.is_some() as i32,
                (fallback.graph == p.transport.state().generation) as i32,
                same_source(&fallback.source, &record.source) as i32,
                (baseline.as_ref() == Some(current)) as i32,
                explicit as i32,
            ) != 0
        };
        if keep(&fallback.audio, &record.audio, explicit_audio_change) {
            record.audio = old.audio.clone();
        }
        if keep(
            &fallback.subtitle,
            &record.subtitle,
            explicit_subtitle_change,
        ) {
            record.subtitle = old.subtitle.clone();
        }
    }
    update_records(&mut rows, record);
    save(&dir, &rows)?;
    FALLBACK.with_borrow_mut(|slot| *slot = None);
    Ok(())
}

fn restore_current(p: &Player, source: &str, item: u32, graph: i64) -> bool {
    let same = canonical(&p.source).is_some_and(|current| same_source(&current, source));
    unsafe {
        redux_track_restore_current(
            (allowed(p, false) && p.metadata.is_some()) as i32,
            p.current_id(),
            item,
            p.transport.state().generation,
            graph,
            same as i32,
        ) != 0
    }
}

/// Call after media readiness and discovered attachments. Explicit per-open
/// selections suppress restoration for their respective stream type.
pub fn restore_selection(
    p: &mut Player,
    explicit_audio: bool,
    explicit_subtitle: bool,
) -> io::Result<RestoreResult> {
    let mut result = RestoreResult::default();
    if !allowed(p, false) || p.metadata.is_none() {
        return Ok(result);
    }
    let Some(source) = canonical(&p.source) else {
        return Ok(result);
    };
    let item = p.current_id();
    let graph = p.transport.state().generation;
    let record = {
        let _guard = LOCK
            .lock()
            .map_err(|_| invalid("track store lock poisoned"))?;
        load(&crate::profile_dir())?
            .into_iter()
            .find(|r| same_source(&r.source, &source))
    };
    let Some(record) = record else {
        return Ok(result);
    };
    if !restore_current(p, &source, item, graph) {
        return Ok(result);
    }
    let wanted_audio = record.audio.mode() != 0;
    let wanted_subtitle = record.subtitle.mode() != 0;
    let action = |p: &Player, explicit: bool, choice: &Choice| unsafe {
        redux_tracks_saved_action(
            enabled() as i32,
            p.transport.state().load,
            crate::disc::active(&p.source) as i32,
            explicit as i32,
            choice.mode(),
        )
    };
    if action(p, explicit_audio, &record.audio) != 0 {
        result.audio_applied = match record.audio {
            Choice::Unknown => false,
            Choice::Off => p.select_stream(TrackKind::Audio, None),
            Choice::Embedded {
                language,
                title,
                codec,
            } => {
                let found = match_embedded(
                    &p.metadata.as_ref().unwrap().tracks,
                    TrackKind::Audio,
                    &language,
                    &title,
                    &codec,
                );
                found.is_some_and(|(_, id)| p.select_stream(TrackKind::Audio, Some(id)))
            }
            Choice::External { path, .. } => {
                let index = match_external_audio(&p.external_audio, &path);
                let action = unsafe {
                    redux_track_external_action(
                        index.map_or(-1, |i| i as i64),
                        canonical(&path).is_some() as i32,
                        p.external_audio.iter().any(|s| same_path(s, &path)) as i32,
                    )
                };
                match (action, index) {
                    (1, Some(i)) => p.select_external_audio(i),
                    (2, _) => p.attach_audio(path) == 1,
                    _ => false,
                }
            }
        };
    }
    if !restore_current(p, &source, item, graph) {
        return Ok(result);
    }
    if action(p, explicit_subtitle, &record.subtitle) != 0 {
        match record.subtitle {
            Choice::Unknown => {}
            Choice::Off => {
                result.subtitle_applied =
                    p.select_embedded_subtitle(None) && p.subtitles.select(None);
            }
            Choice::Embedded {
                language,
                title,
                codec,
            } => {
                let found = match_embedded(
                    &p.metadata.as_ref().unwrap().tracks,
                    TrackKind::Subtitle,
                    &language,
                    &title,
                    &codec,
                );
                result.subtitle_applied = found.is_some_and(|(i, id)| {
                    p.select_embedded_subtitle(Some(id)) && p.subtitles.select(Some(i))
                });
            }
            Choice::External { path, label } => {
                let rows = p.subtitles.track_descriptors();
                let index = match_external(&rows, &path, &label);
                let action = unsafe {
                    redux_track_external_action(
                        index.map_or(-1, |i| i as i64),
                        canonical(&path).is_some() as i32,
                        rows.iter().any(|r| r.3 && same_path(&r.4, &path)) as i32,
                    )
                };
                if let (1, Some(i)) = (action, index) {
                    result.subtitle_applied =
                        p.select_embedded_subtitle(None) && p.subtitles.select(Some(i));
                } else if action == 2 {
                    if let Some(prior) = prior_subtitle(p, &rows) {
                        result.pending_subtitle = Some(PendingSubtitle {
                            path,
                            label,
                            source: source.clone(),
                            item: p.current_id(),
                            graph: p.transport.state().generation,
                            subtitle_revision: p.subtitles.selection_generation(),
                            prior,
                        });
                    }
                }
            }
        }
    }
    if !restore_current(p, &source, item, graph) {
        return Ok(result);
    }
    let current = capture(p, source.clone());
    FALLBACK.with_borrow_mut(|slot| {
        if slot.as_ref().is_none_or(|g| {
            g.graph != p.transport.state().generation || !same_source(&g.source, &source)
        }) {
            *slot = Some(FallbackGuard {
                source: source.clone(),
                graph: p.transport.state().generation,
                audio: None,
                subtitle: None,
            });
        }
        let guard = slot.as_mut().unwrap();
        if explicit_audio {
            guard.audio = None;
        } else if wanted_audio {
            guard.audio = (!result.audio_applied).then_some(current.audio);
        }
        if explicit_subtitle {
            guard.subtitle = None;
        } else if wanted_subtitle {
            guard.subtitle = (!result.subtitle_applied).then_some(current.subtitle);
        }
    });
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    unsafe extern "C" {
        fn blood_thread_enter() -> i32;
        fn blood_thread_leave();
    }
    fn track(id: i32, lang: &str, title: &str, codec: &str) -> Track {
        Track {
            format: [0; 7],
            stream_index: id,
            kind: TrackKind::Audio,
            language: Some(lang.into()),
            title: Some(title.into()),
            codec: codec.into(),
        }
    }
    #[test]
    fn identity_ignores_changed_ids_and_rejects_ambiguous_or_lost_tracks() {
        assert_eq!(unsafe { blood_thread_enter() }, 0);
        assert_eq!(unsafe { redux_tracks_persistence_allowed(0, 2, 0, 0) }, 0);
        assert_eq!(unsafe { redux_tracks_persistence_allowed(1, 2, 0, 1) }, 0);
        assert_eq!(unsafe { redux_tracks_persistence_allowed(1, 2, 0, 0) }, 1);
        let rows = vec![
            track(6, "fra", "Français · Commentaire", "aac"),
            track(17, "eng", "English", "aac"),
        ];
        assert_eq!(
            match_embedded(
                &rows,
                TrackKind::Audio,
                "FRA",
                "Français · Commentaire",
                "AAC"
            ),
            Some((0, 6))
        );
        assert_eq!(
            match_embedded(
                &rows,
                TrackKind::Audio,
                "ara",
                "Français · Commentaire",
                "aac"
            ),
            None
        );
        let duplicates = vec![
            track(6, "eng", "English", "aac"),
            track(3, "eng", "English", "aac"),
        ];
        assert_eq!(
            match_embedded(&duplicates, TrackKind::Audio, "eng", "English", "aac"),
            None
        );
        assert_eq!(match_embedded(&rows, TrackKind::Audio, "", "", ""), None);
        let aliases = vec![
            track(25, "fra", "Français · Commentaire", "aac"),
            track(2, "eng", "English", "aac"),
        ];
        assert_eq!(
            match_embedded(
                &aliases,
                TrackKind::Audio,
                "fr",
                "Français · Commentaire",
                "aac"
            ),
            Some((0, 25))
        );
        let ambiguous_aliases = vec![track(3, "fra", "", "aac"), track(7, "fre", "", "aac")];
        assert_eq!(
            match_embedded(&ambiguous_aliases, TrackKind::Audio, "fr", "", "aac"),
            None
        );
        unsafe { blood_thread_leave() };
    }
    #[test]
    fn store_round_trips_unicode_and_rejects_corruption() {
        assert_eq!(unsafe { blood_thread_enter() }, 0);
        let rows = vec![Record {
            source: "C:/فيديو/音.mkv".into(),
            audio: Choice::Embedded {
                language: "ar".into(),
                title: "تعليق · 中文".into(),
                codec: "aac".into(),
            },
            subtitle: Choice::External {
                path: "C:/字幕.idx".into(),
                label: "字幕.idx · Français".into(),
            },
        }];
        let data = encode(&rows).unwrap();
        assert_eq!(decode(&data).unwrap(), rows);
        assert!(decode(&data[..data.len() - 1]).is_err());
        let mut trailing = data.clone();
        trailing.push(0);
        assert!(decode(&trailing).is_err());
        assert!(decode(&vec![0; LIMIT + 1]).is_err());
        let mut duplicate = rows.clone();
        let mut conflicting = rows[0].clone();
        conflicting.subtitle = Choice::Off;
        duplicate.push(conflicting);
        assert!(decode(&encode(&duplicate).unwrap()).is_err());
        let dir = std::path::Path::new(".cache/blood-tracks-blood/store-test");
        save(dir, &rows).unwrap();
        assert_eq!(load(dir).unwrap(), rows);
        let changed = vec![Record {
            source: "other".into(),
            audio: Choice::Off,
            subtitle: Choice::Unknown,
        }];
        save(dir, &changed).unwrap();
        assert_eq!(load(dir).unwrap(), changed);
        unsafe { blood_thread_leave() };
    }
    #[test]
    fn unknown_missing_tracks_do_not_erase_prior_selection_but_off_does() {
        assert_eq!(unsafe { blood_thread_enter() }, 0);
        let previous = Record {
            source: "source".into(),
            audio: Choice::External {
                path: "missing.aac".into(),
                label: String::new(),
            },
            subtitle: Choice::Off,
        };
        let mut rows = vec![previous.clone()];
        update_records(
            &mut rows,
            Record {
                source: "source".into(),
                audio: Choice::Unknown,
                subtitle: Choice::Unknown,
            },
        );
        assert_eq!(rows, vec![previous]);
        update_records(
            &mut rows,
            Record {
                source: "source".into(),
                audio: Choice::Off,
                subtitle: Choice::Unknown,
            },
        );
        assert_eq!(rows[0].audio, Choice::Off);
        unsafe { blood_thread_leave() };
    }
    #[test]
    fn external_match_is_unique_and_requires_existing_path() {
        assert_eq!(unsafe { blood_thread_enter() }, 0);
        let dir = std::path::Path::new(".cache/blood-tracks-blood");
        std::fs::create_dir_all(dir).unwrap();
        let path = dir.join("identity-fixture.txt");
        std::fs::write(&path, b"test fixture").unwrap();
        let path = path.to_str().unwrap().to_owned();
        let rows = vec![
            (0, "لغة عربية".into(), false, true, path.clone()),
            (1, "Français".into(), false, true, path.clone()),
        ];
        assert_eq!(match_external(&rows, &path, "Français"), Some(1));
        assert_eq!(match_external_audio(&[path.clone()], &path), Some(0));
        assert_eq!(
            match_external_audio(&[path.clone(), path.clone()], &path),
            None
        );
        assert_eq!(match_external(&rows, &path, ""), None);
        assert_eq!(match_external(&rows, &path, "日本語"), None);
        let missing = dir.join("missing-fixture.txt");
        assert_eq!(
            match_external(&rows, missing.to_str().unwrap(), "Français"),
            None
        );
        unsafe { blood_thread_leave() };
    }
    #[test]
    fn legacy_store_bytes_and_stale_restore_guards() {
        let _rt = crate::BloodThread::enter().unwrap();
        // Written by the v1 Rust serializer: source, embedded audio, sidecar subtitle.
        let legacy = b"RDXTRK01\x01\0\0\0\x01\0\0\0s\x02\x02\0\0\0en\x01\0\0\0T\x03\0\0\0aac\x03\x03\0\0\0sub\x01\0\0\0L";
        let expected = vec![Record {
            source: "s".into(),
            audio: Choice::Embedded {
                language: "en".into(),
                title: "T".into(),
                codec: "aac".into(),
            },
            subtitle: Choice::External {
                path: "sub".into(),
                label: "L".into(),
            },
        }];
        assert_eq!(decode(legacy).unwrap(), expected);
        assert_eq!(encode(&expected).unwrap(), legacy);
        for end in 0..legacy.len() {
            assert!(
                decode(&legacy[..end]).is_err(),
                "accepted truncated prefix {end}"
            );
        }
        let mut malformed = legacy.to_vec();
        malformed[16] = 0xff;
        assert!(decode(&malformed).is_err());
        malformed = legacy.to_vec();
        malformed[17] = 4;
        assert!(decode(&malformed).is_err());
        malformed = legacy.to_vec();
        malformed[12..16].copy_from_slice(&32769u32.to_le_bytes());
        assert!(decode(&malformed).is_err());
        malformed = legacy.to_vec();
        malformed[8..12].copy_from_slice(&2u32.to_le_bytes());
        malformed.extend_from_slice(&legacy[12..]);
        assert!(decode(&malformed).is_err());
        assert_eq!(
            unsafe { redux_track_restore_current(1, 7, 7, 42, 42, 1) },
            1
        );
        assert_eq!(
            unsafe { redux_track_restore_current(1, 8, 7, 42, 42, 1) },
            0
        );
        assert_eq!(
            unsafe { redux_track_restore_current(1, 7, 7, 43, 42, 1) },
            0
        );
        assert_eq!(
            unsafe { redux_track_restore_current(1, 7, 7, 42, 42, 0) },
            0
        );
    }
    #[test]
    fn subtitle_default_forced_and_off_preferences_remain_distinct() {
        let _rt = crate::BloodThread::enter().unwrap();
        let mut default = track(6, "eng", "Main", "srt");
        default.kind = TrackKind::Subtitle;
        let mut forced = track(9, "eng", "Signs", "srt");
        forced.kind = TrackKind::Subtitle;
        let tracks = [default, forced];
        let flags = [
            crate::languages::Disposition {
                stream_index: 6,
                forced: false,
                default: true,
            },
            crate::languages::Disposition {
                stream_index: 9,
                forced: true,
                default: false,
            },
        ];
        assert_eq!(
            super::super::subtitle_preference(&tracks, &[true, true], "default", &flags),
            Some(0)
        );
        assert_eq!(
            super::super::subtitle_preference(&tracks, &[true, true], "forced", &flags),
            Some(1)
        );
        assert_eq!(
            super::super::subtitle_preference(&tracks, &[true, true], "de [off]", &flags),
            None
        );
        assert_eq!(
            match_embedded(&tracks, TrackKind::Subtitle, "eng", "Signs", "srt"),
            Some((1, 9))
        );
    }
}
