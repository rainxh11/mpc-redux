//! Prepare replacement subtitle streams before changing the live selection.
use super::*;

#[derive(Clone, Copy)]
enum SourceKind { Text, VobSub, Sup }

fn read_track(path: &str, fps: f64, kind: SourceKind) -> Result<Vec<External>, String> {
    let file = std::path::Path::new(path);
    if matches!(kind, SourceKind::VobSub) {
        let mut vobsub = crate::vobsub::VobSub::default();
        vobsub.load(path)?;
        let idx = if file.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("sub")) { file.with_extension("idx") } else { file.to_path_buf() };
        let data = vobsub.index_snapshot().ok_or("VobSub index is unavailable")?.to_vec();
        let forced = idx_forced(&data);
        let labels = parse_idx_tracks(&data).ok_or("Invalid VobSub track labels")?;
        let labels: Vec<_> = labels.into_iter().filter(|(index, _)| vobsub.set_track(*index)).collect();
        let first = labels.first().ok_or("VobSub has no selectable tracks")?.0;
        let default = crate::vobsub::default_track(&data).filter(|id| labels.iter().any(|(index, _)| index == id)).unwrap_or(first);
        if !vobsub.set_track(default) { return Err("VobSub track is unavailable".into()) }
        let vobsub = std::sync::Arc::new(std::sync::Mutex::new(vobsub));
        let basename = idx.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "VobSub".into());
        return Ok(labels.into_iter().map(|(track, language)| External {
            path: path.into(), cues: Vec::new(), styles: Vec::new(), authored_default_style: false,
            encoding: 65001, resolution: (384, 288), vobsub: Some(vobsub.clone()), vob_track: Some(track),
            vob_forced_default: forced, label: format!("{basename} · {language}"), sup: None,
        }).collect());
    }
    let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
    if matches!(kind, SourceKind::Sup) {
        let sup = SupTrack::new(bytes)?;
        return Ok(vec![External { path: path.into(), label: path.into(), cues: Vec::new(), styles: Vec::new(), authored_default_style: false, encoding: 65001, resolution: (384, 288), vobsub: None, vob_track: None, vob_forced_default: None, sup: Some(sup) }]);
    }
    let (text, encoding) = decode_subtitle_bytes(&bytes).ok_or("Subtitle encoding is not supported")?;
    let mut cues = parse(text.as_bytes());
    if cues.is_empty() {
        let ext = file.extension().and_then(|e| e.to_str()).unwrap_or_default();
        if let Some(converted) = crate::caption_text::convert(&text, ext, fps) { cues = parse(converted.as_bytes()); }
    }
    if cues.is_empty() { cues = parse_sami(text.as_bytes()); }
    if cues.is_empty() { cues = parse_microdvd(text.as_bytes(), fps); }
    if cues.is_empty() { return Err("No supported subtitle cues found".into()) }
    let companion = std::fs::read(format!("{path}.style")).ok().and_then(|b| decode_subtitle_bytes(&b).map(|decoded| decoded.0));
    let styles = companion.as_ref().map(|s| parse_styles(s.as_bytes())).unwrap_or_else(|| parse_styles(text.as_bytes()));
    let source = companion.as_deref().unwrap_or(&text);
    let authored_default_style = source.lines().any(|line| line.trim().split_once(':').is_some_and(|(key, rest)| key.eq_ignore_ascii_case("style") && rest.trim().split(',').next().is_some_and(|name| name.trim() == "Default")));
    let resolution = companion.as_ref().map(|s| parse_resolution(s.as_bytes())).unwrap_or_else(|| parse_resolution(text.as_bytes()));
    Ok(vec![External { path: path.into(), label: path.into(), cues, styles, authored_default_style, encoding, resolution, vobsub: None, vob_track: None, vob_forced_default: None, sup: None }])
}

/// 1: every external source reloaded, 0: at least one failed, -1: player changed.
#[unsafe(no_mangle)]
pub extern "C" fn mpc_subtitle_reload() -> i32 {
    let snapshot = crate::with_player(|p| {
        if p.transport.state().load != 2 || !p.subtitles.can_reload() { return None }
        let subs = &p.subtitles;
        let selected = subs.selected.and_then(|i| i.checked_sub(subs.embedded.len())).and_then(|i| subs.external.get(i)).map(|track| (track.path.clone(), track.vob_track));
        let mut paths: Vec<(String, SourceKind)> = Vec::new();
        for track in &subs.external {
            if !paths.iter().any(|(p, _)| p.eq_ignore_ascii_case(&track.path)) {
                let kind = if track.vobsub.is_some() { SourceKind::VobSub } else if track.sup.is_some() { SourceKind::Sup } else { SourceKind::Text };
                paths.push((track.path.clone(), kind));
            }
        }
        Some((p.current_id(), subs.revision, selected, paths, p.metadata.as_ref().map_or(0.0, |m| m.fps)))
    });
    let Some((id, revision, selected, paths, fps)) = snapshot else { return 0 };
    let mut failed = None;
    let mut replacements = Vec::new();
    for (path, kind) in paths {
        let replacement = match read_track(&path, fps, kind) {
            Ok(tracks) if selected.as_ref().is_some_and(|(old, language)| old.eq_ignore_ascii_case(&path) && !tracks.iter().any(|t| t.vob_track == *language)) => {
                failed = Some(format!("{path}: selected subtitle language is unavailable")); None
            }
            Ok(tracks) => Some(tracks),
            Err(error) => { failed = Some(format!("{path}: {error}")); None }
        };
        let succeeded = replacement.is_some();
        replacements.push((path, replacement, succeeded));
    }
    let changed = replacements.iter().any(|(_, _, succeeded)| *succeeded);
    let result = crate::with_player(|p| {
        if p.current_id() != id { return -1 }
        let subs = &mut p.subtitles;
        if subs.revision != revision { return -1 }
        if !changed { return 0 }
        let old_selected = subs.selected;
        let old = std::mem::take(&mut subs.external);
        let mut next = Vec::new();
        for track in old {
            if let Some((_, replacement, succeeded)) = replacements.iter_mut().find(|(path, _, _)| path.eq_ignore_ascii_case(&track.path)) {
                if !*succeeded { next.push(track); continue }
                if let Some(tracks) = replacement.take() {
                    for replacement in tracks {
                        if let (Some(vob), Some(enabled)) = (&replacement.vobsub, subs.forced_override) { vob_lock(vob).set_forced_only(enabled); }
                        next.push(replacement);
                    }
                    continue;
                }
                // The successful replacement consumed this entire source group.
                continue;
            }
            next.push(track);
        }
        subs.external = next;
        if let Some((path, language)) = &selected {
            subs.selected = subs.external.iter().position(|t| t.path.eq_ignore_ascii_case(path) && t.vob_track == *language).map(|i| subs.embedded.len() + i);
            if let Some(i) = subs.selected.and_then(|i| i.checked_sub(subs.embedded.len())) {
                if let (Some(vob), Some(language)) = (&subs.external[i].vobsub, subs.external[i].vob_track) { vob_lock(vob).set_track(language); }
            }
        } else { subs.selected = old_selected; }
        subs.track_generation = subs.track_generation.wrapping_add(1);
        subs.edit_epoch = subs.edit_epoch.wrapping_add(1);
        subs.caption_cursor = None;
        subs.bump();
        p.refresh_video();
        1
    });
    if let Some(error) = failed { crate::set_error(&error); if result == 1 { return 0 } }
    result
}
