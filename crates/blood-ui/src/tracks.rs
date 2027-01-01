//! Track and chapter ABI. Callbacks receive owned snapshots outside player borrows.
use crate::{decode::TrackKind, engine::Player};
use std::{cell::RefCell, ffi::c_void, path::Path};

unsafe extern "C" {
    fn redux_audio_delay_step(active:i64, command:i32, available:i32) -> i32;
    fn redux_audio_delay_toggle(enabled:i32, delay:i32, available:i32) -> i32;
    fn redux_tracks_unique_index(values: *const i64, len: usize, sought: i64) -> i64;
    fn redux_tracks_chapter_id(prefix: i64, ordinal: i64) -> i64;
    fn redux_tracks_external_index(base: i64, id: i64, count: i64) -> i64;
    fn redux_tracks_disc_command(title_count: i64, chapter_count: i64, id: i64) -> i64;
    fn redux_tracks_angle(current: i32, count: i32, id: i32) -> i32;
    fn redux_tracks_active(points: *const i64, len: usize, position: i64) -> i32;
    fn redux_tracks_cycle_dir(count: i32, current: i32, direction: i32, minimum: i32) -> i32;
    fn redux_tracks_key_seek(
        load: i64,
        play: i64,
        video: i64,
        position: i64,
        duration: i64,
        forward: i32,
        disc: i32,
    ) -> i32;
    fn redux_tracks_audio_selected(
        stream: i64,
        current: i64,
        external: i32,
        ordinal: i32,
        selected_external: i32,
    ) -> i32;
    fn redux_tracks_restore(
        graph: i64,
        saved_graph: i64,
        revision: u64,
        saved_revision: u64,
        index: u64,
        count: u64,
    ) -> i32;
    fn redux_tracks_gain(value: i32, id: i32) -> i32;
    fn redux_tracks_title_position(local: i64, offset: i64) -> i64;
    fn redux_tracks_dvd_route(points: *const i64, len: usize, position: i64, forward: i32) -> i32;
    fn redux_tracks_disc_id(titles: i32, chapters: i32, kind: i32, id: i32, dvd: i32) -> i32;
    fn redux_tracks_chapter_route(
        points: *const i64,
        len: usize,
        position: i64,
        duration: i64,
        forward: i32,
    ) -> i32;
    fn redux_tracks_menu(id: i32, loaded: i32, play: i32, rate: i64, video: i32) -> i32;
}
type TrackVisitor = unsafe extern "C" fn(*mut c_void, i32, *const u16, i32, i32, *const u16);
type MenuVisitor = unsafe extern "C" fn(*mut c_void, u32, *const u16, i32);
type JumpVisitor = unsafe extern "C" fn(*mut c_void, i32, u32, *const u16, i64, i32, i32);
#[derive(Clone, PartialEq)]
struct Jump {
    generation: i64,
    item: u32,
    chapters: Vec<(i64, String)>,
    disc: Option<DiscSnapshot>,
}
#[derive(Clone, PartialEq, Debug)]
struct DiscSnapshot {
    dvd: bool,
    selected: usize,
    titles: Vec<(String, Vec<u64>)>,
    chapter_enabled: Vec<bool>,
    dvd_catalog: Vec<crate::disc::dvd::TitleInfo>,
    dvd_count: Option<usize>,
}
thread_local! {
    static JUMP: RefCell<Option<Jump>> = const { RefCell::new(None) };
    static DISABLED_SUBTITLE: RefCell<Option<(i64, u64, usize)>> = const { RefCell::new(None) };
}
fn loaded(p: &Player) -> bool {
    p.transport.state().load == 2 && p.metadata.is_some()
}
fn disc_snapshot(p: &Player) -> Option<DiscSnapshot> {
    if !crate::disc::active(&p.source) {
        return None;
    }
    let titles = crate::disc::titles();
    let selected = crate::disc::current_title()?;
    titles.get(selected)?;
    if titles
        .iter()
        .any(|(_, chapters)| chapters.iter().any(|ms| *ms > i64::MAX as u64))
    {
        return None;
    }
    let chapter_enabled = (0..titles[selected].1.len())
        .map(crate::disc::can_select_chapter)
        .collect();
    let dvd = crate::disc::is_dvd();
    let dvd_catalog = if dvd {
        crate::disc::dvd_title_catalog()
    } else {
        Vec::new()
    };
    let dvd_count = if dvd {
        crate::disc::dvd_declared_title_count()
    } else {
        None
    };
    Some(DiscSnapshot {
        dvd,
        selected,
        titles,
        chapter_enabled,
        dvd_catalog,
        dvd_count,
    })
}
fn title_chapters(disc: &DiscSnapshot) -> Vec<(i64, String)> {
    disc.titles
        .get(disc.selected)
        .map(|(_, chapters)| {
            chapters
                .iter()
                .enumerate()
                .filter_map(|(i, ms)| {
                    i64::try_from(*ms)
                        .ok()
                        .map(|ms| (ms, format!("Chapter {}", i + 1)))
                })
                .collect()
        })
        .unwrap_or_default()
}
fn chapter_rows(p: &Player) -> Vec<(i64, String)> {
    if crate::disc::active(&p.source) {
        return disc_snapshot(p).map_or_else(Vec::new, |disc| title_chapters(&disc));
    }
    p.metadata
        .as_ref()
        .map(|m| {
            m.chapters
                .iter()
                .map(|c| {
                    (
                        c.start_ms,
                        c.title.clone().unwrap_or_default().replace('\t', " "),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}
// Transport seeks remain segment-relative; only authored chapter lookup uses title time.
fn title_position(p: &Player) -> i64 {
    let local = p.transport.state().position;
    if crate::disc::active(&p.source) {
        return crate::disc::timeline_offset_ms()
            .and_then(|x| i64::try_from(x).ok())
            .map(|offset| unsafe { redux_tracks_title_position(local, offset) })
            .unwrap_or(-1);
    }
    local
}
fn select_disc_angle(p: &mut Player, angle: usize) -> bool {
    let now = p.now();
    let serial = p.transport.state().serial;
    p.transport.tick(now);
    if serial != p.transport.state().serial {
        p.sync_transport();
    }
    if !loaded(p) {
        return false;
    }
    let position = title_position(p);
    position >= 0 && crate::disc::select_angle(p, angle, position)
}
fn chapter_id(prefix: usize, ordinal: usize) -> Option<u32> {
    let prefix = i64::try_from(prefix).ok()?;
    let ordinal = i64::try_from(ordinal).ok()?;
    u32::try_from(unsafe { redux_tracks_chapter_id(prefix, ordinal) }).ok()
}
fn unique_title(catalog: &[crate::disc::dvd::TitleInfo], ordinal: i64) -> Option<usize> {
    let ids: Vec<i64> = catalog
        .iter()
        .map(|row| i64::from(row.number) - 1)
        .collect();
    usize::try_from(unsafe { redux_tracks_unique_index(ids.as_ptr(), ids.len(), ordinal) }).ok()
}
fn disc_target(disc: &DiscSnapshot, kind: i32, id: u32) -> Option<(bool, usize)> {
    let count = i32::try_from(if disc.dvd {
        disc.dvd_count?
    } else {
        disc.titles.len()
    })
    .ok()?;
    let chapters = i32::try_from(disc.titles.get(disc.selected)?.1.len()).ok()?;
    let id = i32::try_from(id).ok()?;
    let ordinal = unsafe { redux_tracks_disc_id(count, chapters, kind, id, disc.dvd as i32) };
    if ordinal < 0 {
        None
    } else if ordinal < count {
        if disc.dvd {
            let index = unique_title(&disc.dvd_catalog, i64::from(ordinal))?;
            Some((true, disc.dvd_catalog.get(index)?.session_index?))
        } else {
            Some((true, ordinal as usize))
        }
    } else {
        Some((false, (ordinal - count) as usize))
    }
}
fn active(rows: &[(i64, String)], position: i64) -> i32 {
    let points: Vec<i64> = rows.iter().map(|r| r.0).collect();
    unsafe { redux_tracks_active(points.as_ptr(), points.len(), position) }
}
fn track_label(t: &crate::decode::Track, n: usize) -> String {
    let mut parts = Vec::new();
    if let Some(s) = t.title.as_ref().filter(|s| !s.is_empty()) {
        parts.push(s.clone());
    }
    if let Some(s) = t.language.as_ref().filter(|s| !s.is_empty()) {
        parts.push(s.clone());
    }
    if !t.codec.is_empty() {
        parts.push(t.codec.clone());
    }
    if parts.is_empty() {
        format!("Track {}", n + 1)
    } else {
        parts.join(" · ")
    }
}
fn audio_rows(p: &Player) -> Vec<(i32, String, bool, bool, String)> {
    if let Some(rows) = disc_tracks::audio_rows(p) {
        return rows;
    }
    let mut rows = Vec::new();
    if let Some(m) = &p.metadata {
        for t in m.tracks.iter().filter(|t| t.kind == TrackKind::Audio) {
            let n = rows.len();
            rows.push((
                n as i32,
                track_label(t, n),
                unsafe {
                    redux_tracks_audio_selected(
                        i64::from(t.stream_index),
                        p.transport.state().audio,
                        0,
                        -1,
                        p.selected_external
                            .map_or(-1, |i| i32::try_from(i).unwrap_or(-2)),
                    ) != 0
                },
                false,
                String::new(),
            ));
        }
    }
    for (i, path) in p.external_audio.iter().enumerate() {
        let name = Path::new(path)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        rows.push((
            rows.len() as i32,
            name,
            unsafe {
                redux_tracks_audio_selected(
                    -1,
                    p.transport.state().audio,
                    1,
                    i32::try_from(i).unwrap_or(-1),
                    p.selected_external
                        .map_or(-1, |i| i32::try_from(i).unwrap_or(-2)),
                ) != 0
            },
            true,
            path.clone(),
        ));
    }
    rows
}
fn select_audio(p: &mut Player, index: usize) -> bool {
    if let Ok(id) = i32::try_from(index) {
        if let Some(result) = disc_tracks::select_audio(p, id) {
            return result;
        }
    }
    if !loaded(p) {
        return false;
    }
    let streams: Vec<i32> = p
        .metadata
        .as_ref()
        .unwrap()
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Audio)
        .map(|t| t.stream_index)
        .collect();
    if let Some(stream) = streams.get(index) {
        p.select_stream(TrackKind::Audio, Some(*stream))
    } else {
        let Ok(base) = i64::try_from(streams.len()) else {
            return false;
        };
        let Ok(id) = i64::try_from(index) else {
            return false;
        };
        let Ok(count) = i64::try_from(p.external_audio.len()) else {
            return false;
        };
        let ext = unsafe { redux_tracks_external_index(base, id, count) };
        usize::try_from(ext)
            .ok()
            .is_some_and(|i| p.select_external_audio(i))
    }
}
fn select_subtitle(p: &mut Player, index: usize) -> bool {
    if index >= p.subtitles.track_count() {
        return false;
    }
    let stream = p
        .metadata
        .as_ref()
        .and_then(|m| {
            m.tracks
                .iter()
                .filter(|t| t.kind == TrackKind::Subtitle)
                .nth(index)
        })
        .map(|t| t.stream_index);
    p.select_embedded_subtitle(stream) && p.subtitles.select(Some(index))
}
// The decoder's dispositions are part of language ranking.  On disc media
// only authored, selectable rows are candidates; unmapped decoder streams
// must not mask a later matching authored stream.
fn preferred_subtitle(p: &Player) -> Option<usize> {
    let tracks = &p.metadata.as_ref()?.tracks;
    let disc = crate::disc::active(&p.source);
    let allowed: Vec<bool> = tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Subtitle)
        .enumerate()
        .map(|(index, _)| {
            index < p.subtitles.track_count()
                && (!disc || disc_tracks::subtitle_id_for_index(p, index).is_some())
        })
        .collect();
    subtitle_preference(
        tracks,
        &allowed,
        &crate::settings::languages(false),
        &p.dispositions,
    )
}
fn subtitle_preference(
    tracks: &[crate::decode::Track],
    allowed: &[bool],
    preferred: &str,
    dispositions: &[crate::languages::Disposition],
) -> Option<usize> {
    let candidates: Vec<_> = tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Subtitle)
        .enumerate()
        .filter(|(index, _)| allowed.get(*index).copied().unwrap_or(false))
        .map(|(_, track)| track.clone())
        .collect();
    let selected = crate::languages::choose_with_dispositions(
        &candidates,
        TrackKind::Subtitle,
        preferred,
        None,
        dispositions,
    )?;
    tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Subtitle)
        .position(|t| t.stream_index == selected)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_audio_tracks(ctx: *mut c_void, visit: Option<TrackVisitor>) -> i32 {
    let Some(visit) = visit else { return 0 };
    let rows = crate::with_player(|p| loaded(p).then(|| audio_rows(p)));
    let Some(rows) = rows else { return 0 };
    for (id, name, selected, external, path) in rows {
        unsafe {
            visit(
                ctx,
                id,
                crate::wide(&name).as_ptr(),
                selected as i32,
                external as i32,
                crate::wide(&path).as_ptr(),
            )
        }
    }
    1
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_select_audio_track(index: i32) -> i32 {
    crate::with_player(|p| {
        usize::try_from(index)
            .ok()
            .is_some_and(|i| select_audio(p, i)) as i32
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_load_audio(
    id: u32,
    paths: *const *const u16,
    count: usize,
    results: *mut u8,
) {
    if results.is_null() {
        return;
    }
    let out = unsafe { std::slice::from_raw_parts_mut(results, count) };
    out.fill(0);
    if paths.is_null() {
        return;
    }
    let paths = unsafe { std::slice::from_raw_parts(paths, count) };
    let paths: Vec<String> = paths
        .iter()
        .map(|&s| unsafe { crate::wide_string(s) })
        .collect();
    crate::with_player(|p| {
        if !loaded(p) {
            return;
        }
        if p.current_id() != id {
            out.fill(4);
            return;
        }
        let video = p
            .metadata
            .as_ref()
            .is_some_and(|m| m.tracks.iter().any(|t| t.kind == TrackKind::Video));
        if !video || crate::disc::active(&p.source) {
            return;
        }
        for (path, status) in paths.into_iter().zip(out.iter_mut()) {
            if !path.is_empty() {
                *status = p.attach_audio(path);
            }
        }
    });
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_get_track_controls(out: *mut crate::abi::TrackControls) -> i32 {
    if out.is_null() {
        return 0;
    }
    let controls = crate::with_player(|p| {
        if !loaded(p) {
            return None;
        }
        let mut c = crate::abi::TrackControls::default();
        // The adjustment commands require an active audio source, not merely
        // a listed (possibly missing or disabled) embedded/sidecar track.
        let audio = audio_rows(p).iter().any(|row| row.2);
        let video = p
            .metadata
            .as_ref()
            .unwrap()
            .tracks
            .iter()
            .any(|t| t.kind == TrackKind::Video);
        c.can_load_audio = (video && !crate::disc::active(&p.source)) as i32;
        c.can_audio = audio as i32;
        c.audio_delay = i32::try_from(p.audio.time_shift_ms).unwrap_or(0);
        c.audio_shift = crate::settings::get("bAudioTimeShift",0);
        c.auto_volume = p.audio.auto_gain as i32;
        c.gain = p.audio.gain_db as f64;
        c.subtitle_delay = p.subtitles.delay_ms();
        c.subtitle_step = crate::settings::get("SubDelayInterval", 500);
        c.enabled = p.subtitles.selected_index().is_some() as i32;
        c.forced_only = p.subtitles.forced_only() as i32;
        c.can_style = p.subtitles.can_style() as i32;
        c.can_delay = (p.subtitles.track_count() > 0) as i32;
        c.can_reload = (p.subtitles.can_reload() && !crate::disc::active(&p.source)) as i32;
        c.can_load_subtitle = video as i32;
        Some(c)
    });
    if let Some(c) = controls {
        unsafe { *out = c };
        1
    } else {
        0
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_playback_menu(ctx: *mut c_void, visit: Option<MenuVisitor>) -> f64 {
    let (rate, rows) = crate::with_player(|p| {
        if !loaded(p) {
            return (1.0, Vec::new());
        }
        let s = p.transport.state();
        let video: Vec<_> = p
            .metadata
            .as_ref()
            .unwrap()
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Video)
            .collect();
        let mut rows: Vec<(u32, Option<String>, i32)> =
            [887, 888, 889, 890, 891, 892, 894, 895, 896, 967]
                .into_iter()
                .filter(|&id| unsafe {
                    redux_tracks_menu(
                        id,
                        1,
                        s.play as i32,
                        s.rate,
                        (video.iter().any(|t| s.video == i64::from(t.stream_index))
                            && p.fps().is_finite()
                            && p.fps() > 0.0) as i32,
                    ) != 0
                })
                .map(|id| {
                    (
                        id as u32,
                        None,
                        if id == 967 {
                            crate::settings::get("fLoopForever",0)
                        } else {
                            0
                        },
                    )
                })
                .collect();
        let disc = crate::disc::active(&p.source);
        let angles = if disc { crate::disc::angles() } else { None };
        if let Some((selected, count)) = angles.filter(|(_, count)| *count > 1) {
            for i in 0..count.min(100) {
                rows.push((
                    2400 + i as u32,
                    Some(format!("Angle {}", i + 1)),
                    (i == selected) as i32,
                ));
            }
        } else if !disc || !crate::disc::is_dvd() {
            for (i, t) in video.iter().take(100).enumerate() {
                rows.push((
                    2400 + i as u32,
                    Some(track_label(t, i)),
                    (s.video == i64::from(t.stream_index)) as i32,
                ));
            }
        }
        (s.rate as f64 / 20.0, rows)
    });
    if let Some(visit) = visit {
        for (id, name, selected) in rows {
            let wide = name.as_deref().map(crate::wide);
            unsafe {
                visit(
                    ctx,
                    id,
                    wide.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
                    selected,
                )
            }
        }
    }
    rate
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_chapter_count() -> i32 {
    crate::with_player(|p| {
        if loaded(p) {
            chapter_rows(p).len().min(i32::MAX as usize) as i32
        } else {
            0
        }
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_chapter(index: i32, ms: *mut i64, name: *mut u16, cap: usize) -> i32 {
    if ms.is_null() {
        return 0;
    }
    let row = crate::with_player(|p| {
        if loaded(p) {
            usize::try_from(index)
                .ok()
                .and_then(|i| chapter_rows(p).get(i).cloned())
        } else {
            None
        }
    });
    let Some((pos, title)) = row else { return 0 };
    unsafe {
        *ms = pos;
        crate::write_wide(&title, name, cap)
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_jump_targets(ctx: *mut c_void, visit: Option<JumpVisitor>) -> i32 {
    JUMP.with_borrow_mut(|s| *s = None);
    let Some(visit) = visit else { return 0 };
    let data = crate::with_player(|p| {
        if loaded(p) && (!crate::disc::active(&p.source) || disc_snapshot(p).is_some()) {
            Some((
                Jump {
                    generation: p.transport.state().generation,
                    item: p.current_id(),
                    chapters: chapter_rows(p),
                    disc: disc_snapshot(p),
                },
                title_position(p),
            ))
        } else {
            None
        }
    });
    let Some((snapshot, position)) = data else {
        return 0;
    };
    JUMP.with_borrow_mut(|s| *s = Some(snapshot.clone()));
    let title_count = match &snapshot.disc {
        Some(d) if d.dvd => match d.dvd_count {
            Some(count) => count,
            None => {
                JUMP.with_borrow_mut(|s| *s = None);
                return 0;
            }
        },
        Some(d) => d.titles.len(),
        None => 0,
    };
    if let Some(disc) = &snapshot.disc {
        if disc.dvd {
            for (_, row) in disc
                .dvd_catalog
                .iter()
                .enumerate()
                .filter(|(i, row)| {
                    row.number > 0
                        && (row.number as usize) <= title_count
                        && unique_title(&disc.dvd_catalog, i64::from(row.number) - 1) == Some(*i)
                })
                .take(1_000_001)
            {
                let label = format!("Title {}", row.number);
                unsafe {
                    visit(
                        ctx,
                        4,
                        row.number - 1,
                        crate::wide(&label).as_ptr(),
                        -1,
                        (row.session_index == Some(disc.selected)) as i32,
                        row.session_index.is_some() as i32,
                    )
                }
            }
        } else {
            for (i, (name, _)) in disc.titles.iter().enumerate().take(1_000_001) {
                unsafe {
                    visit(
                        ctx,
                        1,
                        i as u32,
                        crate::wide(name).as_ptr(),
                        -1,
                        (i == disc.selected) as i32,
                        1,
                    )
                }
            }
        }
    }
    if snapshot.chapters.len() > 1 || snapshot.disc.as_ref().is_some_and(|disc| disc.dvd) {
        let selected = active(&snapshot.chapters, position);
        for (i, (ms, name)) in snapshot.chapters.iter().enumerate() {
            let Some(id) = chapter_id(title_count, i) else {
                break;
            };
            let kind = snapshot
                .disc
                .as_ref()
                .map_or(3, |disc| if disc.dvd { 5 } else { 3 });
            unsafe {
                visit(
                    ctx,
                    kind,
                    id,
                    crate::wide(name).as_ptr(),
                    *ms,
                    (i as i32 == selected) as i32,
                    snapshot.disc.as_ref().map_or(1, |disc| {
                        disc.chapter_enabled.get(i).copied().unwrap_or(false) as i32
                    }),
                )
            }
        }
    }
    1
}
fn matching_snapshot(p: &Player) -> Option<Jump> {
    JUMP.with_borrow(|s| s.clone()).filter(|s| {
        loaded(p)
            && s.generation == p.transport.state().generation
            && s.item == p.current_id()
            && s.chapters == chapter_rows(p)
            && s.disc == disc_snapshot(p)
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_jump_chapter() -> i32 {
    crate::with_player(|p| {
        matching_snapshot(p).map_or(-1, |s| {
            if s.disc.as_ref().is_some_and(|d| d.dvd) {
                return -1;
            }
            let selected = active(&s.chapters, title_position(p));
            if selected < 0 {
                return -1;
            }
            let prefix = s.disc.as_ref().map_or(0, |d| d.titles.len());
            usize::try_from(selected)
                .ok()
                .and_then(|selected| chapter_id(prefix, selected))
                .and_then(|id| i32::try_from(id).ok())
                .unwrap_or(-1)
        })
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_jump_select(kind: i32, id: u32) -> i32 {
    crate::with_player(|p| {
        let Some(snapshot) = matching_snapshot(p) else {
            return 0;
        };
        if id > 1_000_000 {
            return 0;
        }
        if let Some(disc) = &snapshot.disc {
            let Some((title, index)) = disc_target(disc, kind, id) else {
                return 0;
            };
            if title {
                return if index == disc.selected {
                    1
                } else {
                    crate::disc::select_title(p, index) as i32
                };
            }
            if (!disc.dvd && snapshot.chapters.len() < 2)
                || !disc.chapter_enabled.get(index).copied().unwrap_or(false)
            {
                return 0;
            }
            return crate::disc::select_chapter(p, index) as i32;
        }
        if kind != 3 || snapshot.chapters.len() < 2 {
            return 0;
        }
        let Some((ms, _)) = snapshot.chapters.get(id as usize) else {
            return 0;
        };
        let now = p.now();
        let ok = p.transport.seek(*ms, now);
        if ok {
            p.sync_transport();
        }
        ok as i32
    })
}
/// Execute navigation directly on the borrowed player; never reenter with_player.
pub fn command(p: &mut Player, id: u32) -> bool {
    if !loaded(p) || (crate::disc::active(&p.source) && disc_snapshot(p).is_none()) {
        return false;
    }
    match id {
        897 | 898 => {
            let now = p.now();
            let serial = p.transport.state().serial;
            p.transport.tick(now);
            if p.transport.state().serial != serial {
                p.sync_transport();
            }
            let state = p.transport.state();
            let (position,duration)=if crate::disc::active(&p.source) && !crate::disc::in_menu() {p.timeline()} else {(state.position,state.duration)};
            let allowed = unsafe {
                redux_tracks_key_seek(
                    state.load,
                    state.play,
                    state.video,
                    position,
                    duration,
                    (id == 898) as i32,
                    (crate::disc::active(&p.source) && crate::disc::segment(&p.source).is_none()) as i32,
                )
            };
            allowed != 0 && p.seek_keyframe(id == 898)
        }
        919..=922 => {
            if let Some(disc) = disc_snapshot(p) {
                if id <= 920 {
                    if disc.dvd {
                        return false;
                    }
                    let next = if id == 919 {
                        disc.selected.checked_sub(1)
                    } else {
                        disc.selected
                            .checked_add(1)
                            .filter(|&i| i < disc.titles.len())
                    };
                    return next.is_some_and(|i| crate::disc::select_title(p, i));
                }
                let points: Vec<i64> = title_chapters(&disc).iter().map(|r| r.0).collect();
                let now = p.now();
                p.transport.tick(now);
                let position = title_position(p);
                if position < 0 || points.first().is_none_or(|first| position < *first) {
                    return false;
                }
                let index = unsafe {
                    if disc.dvd {
                        redux_tracks_dvd_route(
                            points.as_ptr(),
                            points.len(),
                            position,
                            (id == 922) as i32,
                        )
                    } else {
                        redux_tracks_chapter_route(
                            points.as_ptr(),
                            points.len(),
                            position,
                            0,
                            (id == 922) as i32,
                        )
                    }
                };
                if let Ok(index) = usize::try_from(index) {
                    return disc.chapter_enabled.get(index).copied().unwrap_or(false)
                        && crate::disc::select_chapter(p, index);
                }
                if disc.dvd {
                    let destination = if id == 921 {
                        disc.selected.checked_sub(1).and_then(|title| {
                            disc.titles[title]
                                .1
                                .len()
                                .checked_sub(1)
                                .map(|chapter| (title, chapter))
                        })
                    } else {
                        disc.selected
                            .checked_add(1)
                            .filter(|&title| {
                                title < disc.titles.len() && !disc.titles[title].1.is_empty()
                            })
                            .map(|title| (title, 0))
                    };
                    return destination.is_some_and(|(title, chapter)| {
                        crate::disc::select_title_chapter(p, title, chapter)
                    });
                }
                return false;
            }
            if id >= 921 {
                let points: Vec<i64> = chapter_rows(p).iter().map(|r| r.0).collect();
                let now = p.now();
                p.transport.tick(now);
                let state = p.transport.state();
                let index = unsafe {
                    redux_tracks_chapter_route(
                        points.as_ptr(),
                        points.len(),
                        state.position,
                        state.duration,
                        (id == 922) as i32,
                    )
                };
                if let Some(target) = usize::try_from(index).ok().and_then(|i| points.get(i)) {
                    if p.transport.seek(*target, now) {
                        p.sync_transport();
                        return true;
                    }
                    return false;
                }
            }
            let moved = if id == 919 || id == 921 {
                p.playlist.previous()
            } else {
                p.playlist.next()
            };
            moved && p.load_current(0)
        }
        4400..=4699 => {
            if let Some(disc) = disc_snapshot(p) {
                let nav = (id - 4400) as usize;
                let Some(prefix) = (if disc.dvd {
                    disc.dvd_count
                } else {
                    Some(disc.titles.len())
                }) else {
                    return false;
                };
                let nav = unsafe {
                    redux_tracks_disc_command(
                        prefix as i64,
                        disc.chapter_enabled.len() as i64,
                        nav as i64,
                    )
                };
                let Ok(nav) = usize::try_from(nav) else {
                    return false;
                };
                if nav < prefix {
                    if disc.dvd {
                        return u32::try_from(nav)
                            .ok()
                            .and_then(|id| disc_target(&disc, 4, id))
                            .is_some_and(|(title, index)| {
                                title && crate::disc::select_title(p, index)
                            });
                    }
                    return crate::disc::select_title(p, nav);
                }
                let chapter = unsafe {
                    redux_tracks_external_index(
                        prefix as i64,
                        nav as i64,
                        disc.chapter_enabled.len() as i64,
                    )
                };
                let Ok(chapter) = usize::try_from(chapter) else {
                    return false;
                };
                if !disc.chapter_enabled.get(chapter).copied().unwrap_or(false) {
                    return false;
                }
                return crate::disc::select_chapter(p, chapter);
            }
            let target = chapter_rows(p).get((id - 4400) as usize).map(|r| r.0);
            if let Some(ms) = target {
                let now = p.now();
                let ok = p.transport.seek(ms, now);
                if ok {
                    p.sync_transport();
                }
                ok
            } else {
                false
            }
        }
        2200..=2299 => select_audio(p, (id - 2200) as usize),
        2400..=2499 => {
            if crate::disc::active(&p.source) {
                if let Some((current, count)) =
                    crate::disc::angles().filter(|(_, count)| *count > 1)
                {
                    let next =
                        unsafe { redux_tracks_angle(current as i32, count as i32, id as i32) };
                    if next < 0 {
                        return false;
                    }
                    if next as usize == current {
                        return true;
                    }
                    return select_disc_angle(p, next as usize);
                }
                if crate::disc::is_dvd() {
                    return false;
                }
            }
            let stream = p
                .metadata
                .as_ref()
                .and_then(|m| {
                    m.tracks
                        .iter()
                        .filter(|t| t.kind == TrackKind::Video)
                        .nth((id - 2400) as usize)
                })
                .map(|t| t.stream_index);
            stream.is_some_and(|i| p.select_stream(TrackKind::Video, Some(i)))
        }
        1033 | 1034 => {
            p.queued.push_back(if id == 1033 { 1001 } else { 1000 });
            true
        }
        952 | 953 => {
            let rows = audio_rows(p);
            let current = rows.iter().position(|r| r.2).map_or(-1, |i| i as i32);
            let next = unsafe {
                redux_tracks_cycle_dir(
                    rows.len() as i32,
                    current,
                    if id == 952 { 1 } else { -1 },
                    1,
                )
            };
            usize::try_from(next)
                .ok()
                .and_then(|i| rows.get(i))
                .and_then(|r| usize::try_from(r.0).ok())
                .is_some_and(|id| select_audio(p, id))
        }
        961 | 962 => {
            if crate::disc::active(&p.source) {
                if let Some((current, count)) =
                    crate::disc::angles().filter(|(_, count)| *count > 1)
                {
                    let next = unsafe {
                        redux_tracks_cycle_dir(
                            count as i32,
                            current as i32,
                            if id == 961 { 1 } else { -1 },
                            2,
                        )
                    };
                    return next >= 0 && select_disc_angle(p, next as usize);
                }
            }
            if crate::disc::active(&p.source) && crate::disc::is_dvd() {
                return false;
            }
            let streams: Vec<i32> = p
                .metadata
                .as_ref()
                .unwrap()
                .tracks
                .iter()
                .filter(|t| t.kind == TrackKind::Video)
                .map(|t| t.stream_index)
                .collect();
            let current = streams
                .iter()
                .position(|i| i64::from(*i) == p.transport.state().video)
                .map_or(-1, |i| i as i32);
            let next = unsafe {
                redux_tracks_cycle_dir(
                    streams.len() as i32,
                    current,
                    if id == 961 { 1 } else { -1 },
                    2,
                )
            };
            usize::try_from(next)
                .ok()
                .and_then(|i| streams.get(i))
                .is_some_and(|&stream| p.select_stream(TrackKind::Video, Some(stream)))
        }
        954 | 955 => {
            if let Some(rows) = disc_tracks::disc_subtitle_rows(p) {
                let current = rows.iter().position(|r| r.2).map_or(-1, |i| i as i32);
                let next = unsafe {
                    redux_tracks_cycle_dir(
                        rows.len() as i32,
                        current,
                        if id == 954 { 1 } else { -1 },
                        2,
                    )
                };
                return usize::try_from(next)
                    .ok()
                    .and_then(|i| rows.get(i))
                    .is_some_and(|r| disc_tracks::select_disc_subtitle(p, r.0) == Some(true));
            }
            let count = p.subtitles.track_count();
            let current = p.subtitles.selected_index().map_or(-1, |i| i as i32);
            let next = unsafe {
                redux_tracks_cycle_dir(count as i32, current, if id == 954 { 1 } else { -1 }, 2)
            };
            next >= 0 && select_subtitle(p, next as usize)
        }
        2300..=2399 => {
            let index = (id - 2300) as i32;
            disc_tracks::select_disc_subtitle(p, index)
                .unwrap_or_else(|| select_subtitle(p, index as usize))
        }
        956 | 1171 => {
            if let Some(index) = p.subtitles.selected_index() {
                if !p.select_embedded_subtitle(None) || !p.subtitles.select(None) {
                    return false;
                }
                DISABLED_SUBTITLE.with_borrow_mut(|value| {
                    *value = Some((
                        p.transport.state().generation,
                        p.subtitles.selection_generation(),
                        index,
                    ))
                });
                true
            } else {
                if p.subtitles.track_count() == 0 {
                    return false;
                }
                let generation = p.transport.state().generation;
                let saved = DISABLED_SUBTITLE.with_borrow(|value| {
                    value
                        .filter(|(g, revision, i)| unsafe {
                            redux_tracks_restore(
                                generation,
                                *g,
                                p.subtitles.selection_generation(),
                                *revision,
                                *i as u64,
                                p.subtitles.track_count() as u64,
                            ) != 0
                        })
                        .map(|(_, _, i)| i)
                });
                let index = saved.or_else(|| preferred_subtitle(p)).unwrap_or(0);
                if crate::disc::active(&p.source) {
                    let id = disc_tracks::subtitle_id_for_index(p, index)
                        .or_else(|| disc_tracks::disc_subtitle_rows(p)?.first().map(|row| row.0));
                    return id
                        .is_some_and(|id| disc_tracks::select_disc_subtitle(p, id) == Some(true));
                }
                select_subtitle(p, index)
            }
        }
        1176 => {
            if p.subtitles.track_count() == 0 {
                return false;
            }
            let on = !p.subtitles.forced_only();
            p.subtitles.set_forced_only(on);
            crate::settings::set("fForcedSubtitles", i32::from(on));
            true
        }
        905 | 906 => {
            let available=p.transport.state().audio >= 0 || p.selected_external.is_some();
            let delay=unsafe{redux_audio_delay_step(p.audio.time_shift_ms,id as i32,available.into())};
            if delay == i32::MIN { return false }
            p.set_audio_delay(delay, true);
            true
        }
        994 => {
            if p.transport.state().audio < 0 && p.selected_external.is_none() {
                return false;
            }
            p.audio.auto_gain = !p.audio.auto_gain;
            crate::settings::set("bAudioAutoVolumeControl", p.audio.auto_gain as i32);
            true
        }
        995 => {
            let available=p.transport.state().audio >= 0 || p.selected_external.is_some();
            let configured=crate::settings::get("bAudioTimeShift",0);
            let amount=crate::settings::get("iAudioTimeShift",0);
            let next=unsafe{redux_audio_delay_toggle(configured,amount,available.into())};
            if next < 0 { return false }
            if let Err(error)=crate::settings::save_audio_shift_enabled(next!=0) { crate::set_error(&error); return false }
            p.apply_configured_audio_delay();
            true
        }
        970..=973 => {
            if (p.transport.state().audio < 0 && p.selected_external.is_none()) || p.audio.auto_gain
            {
                return false;
            }
            let gain = (p.audio.gain_db * 100.0).round() as i32;
            let gain = unsafe { redux_tracks_gain(gain.clamp(-300, 1000), id as i32) };
            p.audio.gain_db = gain as f32 / 100.0;
            crate::settings::set("audio_gain_cdb", gain);
            true
        }
        24000 | 24001 => {
            if p.subtitles.track_count() == 0 {
                return false;
            }
            let step = crate::settings::get("SubDelayInterval", 500).clamp(1, 60_000);
            let delay =
                p.subtitles
                    .delay_ms()
                    .saturating_add(if id == 24000 { -step } else { step });
            p.subtitles.set_delay_ms(delay);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn labels_keep_unnamed_tracks_and_metadata() {
        let mut t = crate::decode::Track {
            format: [0; 7],
            stream_index: 8,
            kind: TrackKind::Audio,
            codec: String::new(),
            language: None,
            title: None,
        };
        assert_eq!(track_label(&t, 2), "Track 3");
        t.title = Some("Commentary".into());
        t.language = Some("eng".into());
        t.codec = "aac".into();
        assert_eq!(track_label(&t, 0), "Commentary · eng · aac");
    }
}

#[cfg(test)]
mod disc_tests {
    use super::*;
    unsafe extern "C" {
        fn blood_thread_enter() -> i32;
        fn blood_thread_leave();
    }
    #[test]
    fn dvd_title_gaps_preserve_declared_offsets_and_reject_unsupported() {
        assert_eq!(unsafe { blood_thread_enter() }, 0);
        let snapshot = DiscSnapshot {
            dvd: true,
            selected: 0,
            titles: vec![("playable".into(), vec![0, 1000])],
            chapter_enabled: vec![true, true],
            dvd_count: Some(4),
            dvd_catalog: vec![
                crate::disc::dvd::TitleInfo {
                    number: 1,
                    set: 1,
                    set_title: 1,
                    chapters: 1,
                    angles: 2,
                    session_index: None,
                },
                crate::disc::dvd::TitleInfo {
                    number: 3,
                    set: 1,
                    set_title: 2,
                    chapters: 2,
                    angles: 1,
                    session_index: Some(0),
                },
            ],
        };
        assert_eq!(disc_target(&snapshot, 4, 0), None);
        assert_eq!(disc_target(&snapshot, 4, 1), None);
        assert_eq!(disc_target(&snapshot, 4, 2), Some((true, 0)));
        assert_eq!(disc_target(&snapshot, 5, 4), Some((false, 0)));
        assert_eq!(disc_target(&snapshot, 5, 3), None);
        unsafe { blood_thread_leave() };
    }
    #[test]
    fn disc_title_chapter_ids_and_title_clock_use_real_blood() {
        assert_eq!(unsafe { blood_thread_enter() }, 0);
        let mut snapshot = DiscSnapshot {
            dvd: false,
            selected: 1,
            titles: vec![
                ("first".into(), vec![0]),
                ("second".into(), vec![0, 10000, 20000]),
            ],
            chapter_enabled: vec![true; 3],
            dvd_catalog: vec![],
            dvd_count: None,
        };
        assert_eq!(disc_target(&snapshot, 1, 0), Some((true, 0)));
        assert_eq!(disc_target(&snapshot, 3, 3), Some((false, 1)));
        assert_eq!(disc_target(&snapshot, 5, 3), None);
        let rows = title_chapters(&snapshot);
        let position = unsafe { redux_tracks_title_position(2000, 10000) };
        assert_eq!(active(&rows, position), 1);
        snapshot.dvd = true;
        snapshot.dvd_count = Some(2);
        snapshot.dvd_catalog = vec![
            crate::disc::dvd::TitleInfo {
                number: 1,
                set: 1,
                set_title: 1,
                chapters: 1,
                angles: 1,
                session_index: Some(0),
            },
            crate::disc::dvd::TitleInfo {
                number: 2,
                set: 1,
                set_title: 2,
                chapters: 3,
                angles: 1,
                session_index: Some(1),
            },
        ];
        assert_eq!(disc_target(&snapshot, 4, 1), Some((true, 1)));
        assert_eq!(disc_target(&snapshot, 5, 3), Some((false, 1)));
        assert_eq!(disc_target(&snapshot, 3, 3), None);
        assert_eq!(disc_target(&snapshot, 5, 5), None);
        unsafe { blood_thread_leave() };
    }
}

#[cfg(test)]
mod state_tests {
    use super::*;
    unsafe extern "C" {
        fn blood_thread_enter() -> i32;
        fn blood_thread_leave();
    }
    #[test]
    fn cycling_and_favorite_subtitles_use_blood_policy() {
        assert_eq!(unsafe { blood_thread_enter() }, 0);
        assert_eq!(unsafe { redux_tracks_cycle_dir(3, 0, -1, 1) }, 2);
        assert_eq!(unsafe { redux_tracks_cycle_dir(3, -1, 1, 2) }, -1);
        assert_eq!(unsafe { redux_tracks_audio_selected(3, 3, 0, 0, 0) }, 0);
        assert_eq!(unsafe { redux_tracks_audio_selected(-1, 3, 1, 0, 0) }, 1);
        assert_eq!(
            unsafe { redux_tracks_key_seek(2, 0, 3, 500, 1000, 1, 0) },
            0
        );
        let tracks = vec![
            crate::decode::Track {
                format: [0; 7],
                stream_index: 8,
                kind: TrackKind::Subtitle,
                codec: String::new(),
                language: Some("eng".into()),
                title: None,
            },
            crate::decode::Track {
                format: [0; 7],
                stream_index: 6,
                kind: TrackKind::Subtitle,
                codec: String::new(),
                language: Some("fra".into()),
                title: None,
            },
        ];
        assert_eq!(
            crate::languages::choose(&tracks, TrackKind::Subtitle, "fr,en", None),
            Some(6)
        );
        assert_eq!(
            crate::languages::choose(&tracks, TrackKind::Subtitle, "de,[off]", Some(8)),
            None
        );
        unsafe { blood_thread_leave() };
    }
    #[test]
    fn subtitle_preference_uses_dispositions_and_skips_unmapped_disc_rows() {
        assert_eq!(unsafe { blood_thread_enter() }, 0);
        let make = |stream_index, language: &str| crate::decode::Track {
            format: [0; 7],
            stream_index,
            kind: TrackKind::Subtitle,
            codec: "srt".into(),
            language: Some(language.into()),
            title: None,
        };
        let tracks = [make(8, "eng"), make(6, "fra"), make(4, "fra")];
        let dispositions = [crate::languages::Disposition {
            stream_index: 4,
            forced: true,
            default: false,
        }];
        assert_eq!(
            subtitle_preference(&tracks, &[true, true, true], "de", &dispositions),
            Some(2)
        );
        assert_eq!(
            subtitle_preference(&tracks, &[true, true, false], "fr,en", &dispositions),
            Some(1)
        );
        assert_eq!(
            subtitle_preference(&tracks, &[true, false, true], "fr,en", &dispositions),
            Some(2)
        );
        assert_eq!(
            subtitle_preference(&tracks, &[true, true, true], "de [off]", &dispositions),
            None
        );
        let reordered = [tracks[2].clone(), tracks[0].clone(), tracks[1].clone()];
        assert_eq!(
            subtitle_preference(&reordered, &[true, true, true], "de", &dispositions),
            Some(0)
        );
        unsafe { blood_thread_leave() };
    }
}

#[path = "tracks_selection.rs"]
mod selection;
pub use selection::{
    finish_pending_subtitle, pending_subtitle_is_current, remember_selection, restore_selection,
};

#[path = "tracks_disc.rs"]
mod disc_tracks;
pub use disc_tracks::{disc_subtitle_rows, select_disc_subtitle};
