//! Resolve authored disc stream numbers to actual decoder indices.
use crate::{
    decode::{Track, TrackKind},
    disc::AuthoredTrack,
    engine::Player,
};
use std::path::Path;
unsafe extern "C" {
    fn redux_tracks_subtitle_selected(
        current_ordinal: i64,
        candidate_ordinal: i64,
        current_stream: i64,
        candidate_stream: i64,
    ) -> i32;
    fn redux_tracks_disc_map(
        auth: *const i64,
        auth_len: usize,
        meta: *const i64,
        meta_len: usize,
        ids: *const i64,
        ids_len: usize,
        kind: i32,
        out: *mut i64,
        out_len: usize,
    ) -> i32;
    fn redux_tracks_unique_index(values: *const i64, len: usize, sought: i64) -> i64;
    fn redux_tracks_external_id(base: i64, index: i64) -> i64;
    fn redux_tracks_external_index(base: i64, id: i64, count: i64) -> i64;
    fn redux_tracks_audio_selected(
        stream: i64,
        current: i64,
        external: i32,
        ordinal: i32,
        selected_external: i32,
    ) -> i32;
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct DvdInfo {
    kind: u32,
    logical: u32,
    language: Option<String>,
    coding: Option<u32>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct Mapped {
    id: i32,
    stream: i32,
    label: String,
}

// Return only unambiguous, decoder-backed authored identities. Preserve gaps.
fn mapping(
    authored: &[AuthoredTrack],
    ids: &[(i32, i32)],
    tracks: &[Track],
    kind: TrackKind,
    dvd_info: &[DvdInfo],
) -> (Vec<Mapped>, i32) {
    let which = match kind {
        TrackKind::Audio => 1,
        TrackKind::Subtitle => 2,
        _ => return (vec![], 0),
    };
    if authored.len() > 1024 || tracks.len() > 2048 || ids.len() > 4096 {
        return (vec![], -1);
    }
    let mut fields = Vec::<i64>::with_capacity(authored.len() * 10);
    let mut languages = Vec::with_capacity(authored.len());
    for item in authored {
        match item {
            AuthoredTrack::Dvd(row) => {
                let info = dvd_info
                    .iter()
                    .find(|v| v.kind == row.kind && v.logical == row.logical);
                let coding = info
                    .and_then(|v| v.coding)
                    .map(|v| i64::from(i32::try_from(v).unwrap_or(i32::MAX)))
                    .unwrap_or(-1);
                fields.extend_from_slice(&[1, i64::from(row.kind), i64::from(row.logical)]);
                let physical = row.native_id.map_or(row.physical, |v| [Some(v), None, None, None]);
                fields.extend(physical.iter().map(|v| v.map(i64::from).unwrap_or(-1)));
                fields.extend_from_slice(&[0, 0, coding]);
                languages.push(info.and_then(|v| v.language.as_deref()));
            }
            AuthoredTrack::BluRay(row) => {
                fields.extend_from_slice(&[
                    0,
                    i64::from(row.kind),
                    -1,
                    -1,
                    -1,
                    -1,
                    -1,
                    i64::from(row.pid),
                    i64::from(row.stream_type),
                    -1,
                ]);
                languages.push(row.language.as_deref());
            }
        }
    }
    let meta: Vec<i64> = tracks
        .iter()
        .flat_map(|t| {
            [
                i64::from(t.stream_index),
                match t.kind {
                    TrackKind::Audio => 1,
                    TrackKind::Subtitle => 2,
                    _ => 0,
                },
            ]
        })
        .collect();
    let native: Vec<i64> = ids
        .iter()
        .flat_map(|(i, n)| [i64::from(*i), i64::from(*n)])
        .collect();
    let Some(size) = authored
        .len()
        .checked_mul(3)
        .and_then(|n| n.checked_add(tracks.len()))
        .and_then(|n| n.checked_add(1))
    else {
        return (vec![], -1);
    };
    let mut out = vec![-1i64; size];
    let ok = unsafe {
        redux_tracks_disc_map(
            fields.as_ptr(),
            fields.len(),
            meta.as_ptr(),
            meta.len(),
            native.as_ptr(),
            native.len(),
            which,
            out.as_mut_ptr(),
            out.len(),
        )
    };
    if ok == 0 {
        return (vec![], -1);
    }
    let Ok(base) = i32::try_from(out[0]) else {
        return (vec![], -1);
    };
    let mut rows = Vec::new();
    for (i, language) in languages.into_iter().enumerate() {
        let (Ok(id), Ok(stream)) = (i32::try_from(out[1 + i * 2]), i32::try_from(out[2 + i * 2]))
        else {
            continue;
        };
        if id < 0 || stream < 0 {
            continue;
        }
        let Some(track) = tracks
            .iter()
            .find(|t| t.stream_index == stream && t.kind == kind)
        else {
            continue;
        };
        let mut label = format!(
            "{} {}",
            if which == 1 { "Audio" } else { "Subtitle" },
            id + 1
        );
        if let Some(text) = track.title.as_deref().filter(|v| !v.is_empty()) {
            label.push_str(" · ");
            label.push_str(text);
        }
        if let Some(text) = language
            .or(track.language.as_deref())
            .filter(|v| !v.is_empty())
        {
            label.push_str(" · ");
            label.push_str(text);
        }
        if !track.codec.is_empty() {
            label.push_str(" · ");
            label.push_str(&track.codec);
        }
        rows.push(Mapped { id, stream, label });
    }
    (rows, base)
}
fn external_id(base: i32, index: usize) -> Option<i32> {
    let id = unsafe { redux_tracks_external_id(i64::from(base), i64::try_from(index).ok()?) };
    i32::try_from(id).ok().filter(|n| *n >= 0)
}
fn external_index(base: i32, id: i32, count: usize) -> Option<usize> {
    let i = unsafe {
        redux_tracks_external_index(i64::from(base), i64::from(id), i64::try_from(count).ok()?)
    };
    usize::try_from(i).ok()
}
fn mapped(p: &Player, kind: TrackKind) -> Option<(Vec<Mapped>, i32)> {
    if !crate::disc::active(&p.source) {
        return None;
    }
    let Some(metadata) = p.metadata.as_ref() else {
        return Some((Vec::new(), 0));
    };
    let tracks = &metadata.tracks;
    let authored = crate::disc::authored_tracks();
    let info: Vec<DvdInfo> = authored
        .iter()
        .filter_map(|track| match track {
            AuthoredTrack::Dvd(row) => Some(DvdInfo {
                kind: row.kind,
                logical: row.logical,
                language: crate::disc::dvd_track_language(row.kind, row.logical),
                coding: (row.kind == 1)
                    .then(|| crate::disc::dvd_audio_coding(row.logical))
                    .flatten(),
            }),
            _ => None,
        })
        .collect();
    Some(mapping(&authored, &p.stream_ids, tracks, kind, &info))
}
fn subtitle_index(p: &Player, stream: i32) -> Option<usize> {
    let values: Vec<i64> = p
        .metadata
        .as_ref()?
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Subtitle)
        .map(|t| i64::from(t.stream_index))
        .collect();
    usize::try_from(unsafe {
        redux_tracks_unique_index(values.as_ptr(), values.len(), i64::from(stream))
    })
    .ok()
}
pub(super) fn audio_rows(p: &Player) -> Option<Vec<(i32, String, bool, bool, String)>> {
    let (mapped, base) = mapped(p, TrackKind::Audio)?;
    let mut rows: Vec<_> = mapped
        .into_iter()
        .map(|m| {
            (
                m.id,
                m.label,
                unsafe {
                    redux_tracks_audio_selected(
                        i64::from(m.stream),
                        p.transport.state().audio,
                        0,
                        -1,
                        p.selected_external
                            .map_or(-1, |i| i32::try_from(i).unwrap_or(-2)),
                    ) != 0
                },
                false,
                String::new(),
            )
        })
        .collect();
    for (i, path) in p.external_audio.iter().enumerate() {
        let Some(id) = external_id(base, i) else {
            break;
        };
        let label = Path::new(path)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        rows.push((
            id,
            label,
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
    Some(rows)
}
fn mapped_by_id(rows: &[Mapped], id: i32) -> Option<&Mapped> {
    let ids: Vec<i64> = rows.iter().map(|row| i64::from(row.id)).collect();
    let index = usize::try_from(unsafe {
        redux_tracks_unique_index(ids.as_ptr(), ids.len(), i64::from(id))
    })
    .ok()?;
    rows.get(index)
}
fn mapped_by_stream(rows: &[Mapped], stream: i32) -> Option<&Mapped> {
    let ids: Vec<i64> = rows.iter().map(|row| i64::from(row.stream)).collect();
    let index = usize::try_from(unsafe {
        redux_tracks_unique_index(ids.as_ptr(), ids.len(), i64::from(stream))
    })
    .ok()?;
    rows.get(index)
}
pub(super) fn select_audio(p: &mut Player, id: i32) -> Option<bool> {
    let (mapped, base) = mapped(p, TrackKind::Audio)?;
    if let Some(row) = mapped_by_id(&mapped, id) {
        return Some(p.select_stream(TrackKind::Audio, Some(row.stream)));
    }
    let i = external_index(base, id, p.external_audio.len());
    Some(i.is_some_and(|i| p.select_external_audio(i)))
}
/// Return only real authored decoder-backed rows, plus loaded external subtitles.
pub fn disc_subtitle_rows(p: &Player) -> Option<Vec<(i32, String, bool, bool, String)>> {
    let (mapped, base) = mapped(p, TrackKind::Subtitle)?;
    let descriptors = p.subtitles.track_descriptors();
    let mut rows = Vec::new();
    for row in mapped {
        let Some(index) = subtitle_index(p, row.stream) else {
            continue;
        };
        if index >= descriptors.len() {
            continue;
        }
        rows.push((
            row.id,
            row.label,
            unsafe {
                redux_tracks_subtitle_selected(
                    p.subtitles
                        .selected_index()
                        .and_then(|i| i64::try_from(i).ok())
                        .unwrap_or(-1),
                    i64::try_from(index).unwrap_or(-1),
                    p.transport.state().subtitle,
                    i64::from(row.stream),
                ) != 0
            },
            false,
            String::new(),
        ));
    }
    for (ordinal, (_, name, selected, external, path)) in
        descriptors.iter().filter(|r| r.3).enumerate()
    {
        let Some(id) = external_id(base, ordinal) else {
            break;
        };
        rows.push((id, name.clone(), *selected, *external, path.clone()));
    }
    Some(rows)
}
pub(super) fn subtitle_id_for_index(p: &Player, index: usize) -> Option<i32> {
    let (mapped, base) = mapped(p, TrackKind::Subtitle)?;
    let desc = p.subtitles.track_descriptors();
    let (_, _, _, external, _) = desc.get(index)?;
    if *external {
        let ordinal = desc.iter().take(index).filter(|row| row.3).count();
        return external_id(base, ordinal);
    }
    let stream = p
        .metadata
        .as_ref()?
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Subtitle)
        .nth(index)?
        .stream_index;
    mapped_by_stream(&mapped, stream).map(|row| row.id)
}
/// `Some(false)` means disc mode but no safe mapping; `None` is not a disc.
pub fn select_disc_subtitle(p: &mut Player, id: i32) -> Option<bool> {
    let (mapped, base) = mapped(p, TrackKind::Subtitle)?;
    if let Some(row) = mapped_by_id(&mapped, id) {
        let index = subtitle_index(p, row.stream);
        return Some(index.is_some_and(|index| super::select_subtitle(p, index)));
    }
    let desc = p.subtitles.track_descriptors();
    let count = desc.iter().filter(|r| r.3).count();
    let index = external_index(base, id, count);
    let ordinal = index.and_then(|i| {
        desc.iter()
            .enumerate()
            .filter(|(_, r)| r.3)
            .nth(i)
            .map(|(n, _)| n)
    });
    Some(ordinal.is_some_and(|i| super::select_subtitle(p, i)))
}

#[cfg(test)]
mod tests {
    use super::*;
    unsafe extern "C" {
        fn blood_thread_enter() -> i32;
        fn blood_thread_leave();
    }
    fn track(index: i32, kind: TrackKind, codec: &str, lang: Option<&str>) -> Track {
        Track {
            format: [0; 7],
            stream_index: index,
            kind,
            codec: codec.into(),
            language: lang.map(str::to_owned),
            title: None,
        }
    }
    #[test]
    fn dvd_maps_physical_audio_and_subpictures_without_guessing() {
        assert_eq!(unsafe { blood_thread_enter() }, 0);
        let auth = vec![AuthoredTrack::Dvd(crate::disc::dvd::TrackMap {
            native_id: None,
            kind: 1,
            logical: 3,
            physical: [Some(1), None, None, None],
            language: None,
            coding: None,
        })];
        let meta = vec![
            track(7, TrackKind::Audio, "ac3", None),
            track(8, TrackKind::Audio, "ac3", None),
        ];
        let (rows, base) = mapping(&auth, &[(7, 0x81), (8, 0x80)], &meta, TrackKind::Audio, &[]);
        assert_eq!(base, 4);
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].id, rows[0].stream), (3, 7));
        assert_eq!(
            mapping(&auth, &[(7, 0x81), (7, 0x81)], &meta, TrackKind::Audio, &[])
                .0
                .len(),
            0
        );
        let reused = vec![
            track(7, TrackKind::Audio, "ac3", None),
            track(8, TrackKind::Audio, "dts", None),
        ];
        let ids = [(7, 0x81), (8, 0x89)];
        assert!(
            mapping(&auth, &ids, &reused, TrackKind::Audio, &[])
                .0
                .is_empty()
        );
        let info = [DvdInfo {
            kind: 1,
            logical: 3,
            language: Some("日本語".into()),
            coding: Some(6),
        }];
        let rows = mapping(&auth, &ids, &reused, TrackKind::Audio, &info).0;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].stream, 8);
        assert!(rows[0].label.contains("日本語"));
        let invalid = [DvdInfo {
            kind: 1,
            logical: 3,
            language: None,
            coding: Some(u32::MAX),
        }];
        assert!(
            mapping(&auth, &[(7, 0x81)], &meta, TrackKind::Audio, &invalid)
                .0
                .is_empty()
        );
        let sub = vec![AuthoredTrack::Dvd(crate::disc::dvd::TrackMap {
            native_id: None,
            kind: 2,
            logical: 2,
            physical: [Some(3), Some(4), None, None],
            language: None,
            coding: None,
        })];
        let subs = vec![
            track(2, TrackKind::Subtitle, "dvd_subtitle", Some("eng")),
            track(4, TrackKind::Subtitle, "dvd_subtitle", None),
        ];
        assert_eq!(
            mapping(&sub, &[(2, 0x23)], &subs, TrackKind::Subtitle, &[]).0[0].stream,
            2
        );
        assert!(
            mapping(
                &sub,
                &[(2, 0x23), (4, 0x24)],
                &subs,
                TrackKind::Subtitle,
                &[]
            )
            .0
            .is_empty()
        );
        unsafe { blood_thread_leave() };
    }
    #[test]
    fn bluray_pids_preserve_language_and_reject_shared_or_secondary_ids() {
        assert_eq!(unsafe { blood_thread_enter() }, 0);
        let row = crate::disc::bluray::TrackMap {
            kind: 2,
            pid: 0x1100,
            coding: 0x81,
            language: Some("fra".into()),
            stream_type: 1,
        };
        let auth = vec![AuthoredTrack::BluRay(row.clone())];
        let meta = vec![track(5, TrackKind::Audio, "ac3", None)];
        let (mapped, base) = mapping(&auth, &[(5, 0x1100)], &meta, TrackKind::Audio, &[]);
        assert_eq!(base, 1);
        assert_eq!((mapped[0].id, mapped[0].stream), (0, 5));
        assert!(mapped[0].label.contains("fra"));
        let dup = vec![
            AuthoredTrack::BluRay(row.clone()),
            AuthoredTrack::BluRay(row.clone()),
        ];
        assert!(
            mapping(&dup, &[(5, 0x1100)], &meta, TrackKind::Audio, &[])
                .0
                .is_empty()
        );
        let mut secondary = row;
        secondary.stream_type = 2;
        assert!(
            mapping(
                &[AuthoredTrack::BluRay(secondary)],
                &[(5, 0x1100)],
                &meta,
                TrackKind::Audio,
                &[]
            )
            .0
            .is_empty()
        );
        unsafe { blood_thread_leave() };
    }
}
