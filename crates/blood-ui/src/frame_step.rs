//! Bounded, cancellable neighboring decoded presentation timestamps.
use crate::decode::{Cancel, Decoder, Frame, TrackKind};
use std::{
    path::Path,
    time::{Duration, Instant},
};

#[repr(C)]
struct State {
    anchor: i64,
    direction: i64,
    best: i64,
    max_seen: i64,
    tail: i64,
    unordered: i64,
    frames: i64,
}
unsafe extern "C" {
    fn redux_frame_step_video_stream(rows:*const i64,n:usize,id:i64,selected:i64,required:i64)->i64;
    fn redux_frame_step_disc_anchor(rows:*const i64,n:usize,index:i64,direction:i64,first:i64,from:i64)->i64;
    fn redux_frame_step_next_rows(rows:*const i64,n:usize,index:i64,direction:i64)->i64;
    fn redux_frame_step_title_time(start:i64,length:i64,local:i64)->i64;
    fn redux_frame_step_edge_observe(s:*mut Window, pts:i64, key:i64, key_only:i64) -> i32;
    fn redux_frame_step_init(s: *mut State, anchor: i64, direction: i64) -> i32;
    fn redux_frame_step_observe(s: *mut State, pts: i64) -> i32;
    fn redux_frame_step_target(anchor: i64, span: i64, duration: i64) -> i64;
    fn redux_frame_step_window_init(s: *mut Window, anchor: i64, direction: i64, target: i64) -> i32;
    fn redux_frame_step_window_observe(s: *mut Window, pts: i64) -> i32;
    fn redux_frame_step_key_observe(s: *mut Window, pts: i64, key: i64) -> i32;
    fn redux_frame_step_window_finish(s: *const Window, eof: i64) -> i32;
    fn redux_frame_step_disc_clock(start: i64, end: i64, duration: i64, origin: i64, out: *mut i64, out_len: usize) -> i32;
    fn redux_frame_step_disc_time(pts: i64, offset: i64, len: i64) -> i64;
    fn redux_frame_step_disc_seek(local: i64, offset: i64) -> i64;
}

#[repr(C)]
#[derive(Default)]
struct Window {
    anchor: i64, direction: i64, target: i64, first: i64,
    last: i64, best: i64, frames: i64, after: i64,
}

/// Return a neighboring decoded presentation timestamp in milliseconds.
/// Short near-origin clips retain the original full scan. Longer media uses
/// bounded earlier seeks and monotonic decoded evidence around the anchor.
pub fn neighbor(
    source: &str,
    stream: i32,
    from: i64,
    direction: i32,
    cancel: &Cancel,
) -> Result<Option<i64>, String> {
    if !(0..=1_000_000_000_000).contains(&from) || !matches!(direction, -1 | 1) || stream < 0 {
        return Err("invalid frame-step request".into());
    }
    if cancel.cancelled() { return Err("frame-step scan cancelled".into()); }
    let path = Path::new(source);
    if source.contains("://") || source.starts_with(r"\\") || path.extension().is_some_and(|s| {
        ["m3u", "m3u8", "cue", "cda"].iter().any(|ext| s.eq_ignore_ascii_case(ext))
    }) { return Err("frame stepping requires a local regular media file".into()); }
    let file = std::fs::metadata(path).map_err(|_| "frame stepping requires a local regular media file".to_owned())?;
    if !file.is_file() || file.len() == 0 || file.len() > 512 * 1024 * 1024 {
        return Err("frame-step source is empty or exceeds its size budget".into());
    }
    let began = Instant::now();
    let mut decoder = Decoder::open_media(source, cancel, false)?;
    if !decoder.seekable() { return Err("frame stepping requires a seekable source".into()); }
    decoder.select_track(TrackKind::Video, Some(stream))?;
    decoder.select_track(TrackKind::Audio, None)?;
    decoder.select_track(TrackKind::Subtitle, None)?;
    let duration = decoder.metadata().duration_ms.filter(|d| (1..=1_000_000_000_000).contains(d));
    if duration.is_some_and(|d| d <= 12_000) && from <= 12_000 {
        return scan_short(&mut decoder, from, direction, cancel, began);
    }
    scan_windows(&mut decoder, from, direction, duration, cancel, began, None, false, false)
}

/// Search only the currently authored segment. `from` and the result use the
/// segment-local clock used by playback, not the title or container clock.
pub fn neighbor_disc(
    source: &str,
    segment: &crate::disc::Segment,
    stream: i32,
    from: i64,
    direction: i32,
    cancel: &Cancel,
) -> Result<Option<i64>, String> {
    neighbor_disc_impl(source, segment, stream, from, direction, cancel, false, false)
}

/// Find the nearest confirmed decoded keyframe inside the authored segment.
pub fn neighbor_disc_keyframe(
    source: &str, segment: &crate::disc::Segment, stream: i32, from: i64,
    direction: i32, cancel: &Cancel,
) -> Result<Option<i64>, String> {
    neighbor_disc_impl(source, segment, stream, from, direction, cancel, true, false)
}

fn neighbor_disc_impl(
    source: &str, segment: &crate::disc::Segment, stream: i32, from: i64,
    direction: i32, cancel: &Cancel, keyframes: bool, edge: bool,
) -> Result<Option<i64>, String> {
    if stream < 0 || from < 0 || from > 1_000_000_000_000 || !matches!(direction, -1 | 1) { return Err("invalid frame-step request".into()); }
    if cancel.cancelled() { return Err("frame-step scan cancelled".into()); }
    let began = Instant::now();
    let mut decoder = if segment.ranges.is_empty() {
        if segment.end_ms < 0 { return Err("unbounded frame-step disc segment".into()); }
        checked_local_file(source)?;
        Decoder::open_options(source, cancel, false)?
    } else {
        if segment.ranges.len() > 1024 { return Err("frame-step range limit exceeded".into()); }
        let mut total = 0u64;
        for (path, offset, length) in &segment.ranges {
            budget(cancel, began, 0)?;
            let size = checked_local_file(path)?;
            if *length == 0 || offset.checked_add(*length).is_none_or(|end| end > size) { return Err("invalid frame-step source range".into()); }
            total = total.checked_add(*length).ok_or("frame-step range limit exceeded")?;
            if total > 512 * 1024 * 1024 { return Err("frame-step range limit exceeded".into()); }
        }
        Decoder::open_disc_ranges(&segment.ranges, cancel, false)?
    };
    if !decoder.seekable() { return Err("frame stepping requires a seekable source".into()); }
    decoder.select_track(TrackKind::Video, Some(stream))?;
    decoder.select_track(TrackKind::Audio, None)?;
    decoder.select_track(TrackKind::Subtitle, None)?;
    let mut clock = [0i64; 2];
    if unsafe { redux_frame_step_disc_clock(segment.start_ms, segment.end_ms, segment.duration_ms, decoder.origin_ms(), clock.as_mut_ptr(), clock.len()) } != 1 || from > clock[1] {
        return Err("invalid frame-step disc interval".into());
    }
    scan_windows(&mut decoder, from, direction, Some(clock[1]), cancel, began, Some((clock[0], clock[1])), keyframes, edge)
}

/// Immutable title snapshot supplied by the disc session on its owning thread.
/// Each stream must already be resolved for that segment's selected video.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscStepSegment {
    pub source: String,
    pub segment: crate::disc::Segment,
    pub title_start_ms: i64,
    pub video_stream: i32,
    pub video_id: i32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiscStepTarget { pub index: usize, pub local_ms: i64, pub title_ms: i64 }

/// Search a snapshot of the selected linear title. The caller must construct it
/// without menus or alternate angles, and revalidate identity before applying.
pub fn neighbor_disc_across(
    segments: &[DiscStepSegment], current: usize, from: i64, direction: i32,
    keyframes: bool, cancel: &Cancel,
) -> Result<Option<DiscStepTarget>, String> {
    if segments.is_empty() || segments.len() > 32 || current >= segments.len() || !matches!(direction, -1 | 1) {
        return Err("invalid authored step snapshot".into());
    }
    let began = Instant::now();
    let rows:Vec<i64>=segments.iter().flat_map(|item| {
        let length=if item.segment.end_ms == -1 {item.segment.duration_ms} else {item.segment.end_ms.checked_sub(item.segment.start_ms).unwrap_or(-1)};
        [item.title_start_ms,length]
    }).collect();
    let mut index = current;
    let mut first = true;
    loop {
        budget(cancel, began, 0)?;
        let item = &segments[index];
        let length=rows[index*2+1];
        let anchor=unsafe{redux_frame_step_disc_anchor(rows.as_ptr(),rows.len(),index as i64,direction.into(),i64::from(first),from)};
        if anchor<0 {return Err("invalid authored step interval".into())}
        let stream=resolve_disc_stream(item,cancel)?;
        budget(cancel, began, 0)?;
        let found = neighbor_disc_impl(&item.source, &item.segment, stream, anchor, direction, cancel, keyframes, !first && direction > 0)?;
        budget(cancel, began, 0)?;
        if let Some(local_ms) = found {
            let title_ms=unsafe{redux_frame_step_title_time(item.title_start_ms,length,local_ms)};
            if title_ms<0 {return Err("invalid authored step interval".into())}
            return Ok(Some(DiscStepTarget {index, local_ms, title_ms}));
        }
        let planned=unsafe{redux_frame_step_next_rows(rows.as_ptr(),rows.len(),index as i64,direction.into())};
        if planned == -1 { return Ok(None); }
        if planned < 0 { return Err("authored step segments are invalid or noncontiguous".into()); }
        index = planned as usize;
        first = false;
    }
}

fn resolve_disc_stream(item:&DiscStepSegment,cancel:&Cancel)->Result<i32,String> {
    if cancel.cancelled() {return Err("frame-step scan cancelled".into())}
    let decoder=if item.segment.ranges.is_empty() {
        checked_local_file(&item.source)?;
        Decoder::open_options(&item.source,cancel,false)?
    } else {
        if item.segment.ranges.len()>1024 {return Err("frame-step range limit exceeded".into())}
        let mut total=0u64;
        for (path,offset,length) in &item.segment.ranges {
            let size=checked_local_file(path)?;
            if *length==0 || offset.checked_add(*length).is_none_or(|end|end>size) {return Err("invalid frame-step source range".into())}
            total=total.checked_add(*length).ok_or("frame-step range limit exceeded")?;
            if total>512*1024*1024 {return Err("frame-step range limit exceeded".into())}
        }
        Decoder::open_disc_ranges(&item.segment.ranges,cancel,false)?
    };
    let rows:Vec<i64>=decoder.metadata().tracks.iter().filter(|t|t.kind==TrackKind::Video)
        .flat_map(|t|[i64::from(t.stream_index),i64::from(decoder.stream_id(t.stream_index))]).collect();
    let selected=decoder.selected_track(TrackKind::Video).map_or(-1,i64::from);
    let stream=unsafe{redux_frame_step_video_stream(rows.as_ptr(),rows.len(),i64::from(item.video_id),selected,i64::from(item.video_stream))};
    i32::try_from(stream).ok().filter(|n|*n>=0).ok_or_else(||"disc video stream identity is ambiguous or differs from playback".into())
}

fn checked_local_file(source: &str) -> Result<u64, String> {
    if source.contains("://") || source.starts_with(r"\\") { return Err("frame stepping requires a local regular media file".into()); }
    let meta = std::fs::metadata(source).map_err(|_| "frame stepping requires a local regular media file".to_owned())?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > 64 * 1024 * 1024 * 1024 { return Err("frame-step source is empty or exceeds its size budget".into()); }
    Ok(meta.len())
}

fn budget(cancel: &Cancel, began: Instant, frames: u32) -> Result<(), String> {
    if cancel.cancelled() { return Err("frame-step scan cancelled".into()); }
    if began.elapsed() > Duration::from_secs(15) { return Err("frame-step scan exceeded its time budget".into()); }
    if frames > 4096 { return Err("frame-step scan exceeded its frame budget".into()); }
    Ok(())
}

fn scan_short(decoder: &mut Decoder, from: i64, direction: i32, cancel: &Cancel, began: Instant) -> Result<Option<i64>, String> {
    let mut state = State { anchor:0, direction:0, best:0, max_seen:0, tail:0, unordered:0, frames:0 };
    if unsafe { redux_frame_step_init(&mut state, from, direction.into()) } == 0 { return Err("invalid frame-step request".into()); }
    let mut decoded = 0u32;
    loop {
        budget(cancel, began, decoded)?;
        match decoder.next_frame()? {
            None => break,
            Some(Frame::Video { timestamp_ms, .. }) => {
                decoded += 1;
                budget(cancel, began, decoded)?;
                if !decoder.video_clock_known() { return Err("video frame has no presentation timestamp".into()); }
                if timestamp_ms < 0 { continue; }
                if unsafe { redux_frame_step_observe(&mut state, timestamp_ms) } < 0 { return Err("frame-step scan encountered invalid timestamps".into()); }
            }
            Some(_) => {}
        }
    }
    budget(cancel, began, decoded)?;
    Ok((state.best >= 0).then_some(state.best))
}

fn scan_windows(decoder: &mut Decoder, from: i64, direction: i32, duration: Option<i64>, cancel: &Cancel, began: Instant, disc: Option<(i64, i64)>, keyframes: bool, edge: bool) -> Result<Option<i64>, String> {
    let mut span = 10_000i64;
    let mut total = 0u32;
    let mut initial = true;
    loop {
        budget(cancel, began, total)?;
        let target = unsafe { redux_frame_step_target(from, span, duration.unwrap_or(-1)) };
        if target < 0 { return Err("invalid frame-step search window".into()); }
        let seek_target = if let Some((offset, _)) = disc {
            unsafe { redux_frame_step_disc_seek(target, offset) }
        } else { target };
        if seek_target < 0 { return Err("invalid frame-step disc seek".into()); }
        if seek_target != 0 || !initial {
            if let Err(e) = decoder.seek(seek_target) {
                budget(cancel, began, total)?;
                if target == 0 || span >= 120_000 { return Err(e); }
                span = (span * 4).min(120_000);
                initial = false;
                continue;
            }
        }
        initial = false;
        let mut state = Window::default();
        if unsafe { redux_frame_step_window_init(&mut state, from, direction.into(), target) } != 1 { return Err("invalid frame-step search window".into()); }
        let mut eof = false;
        let mut retry = false;
        loop {
            budget(cancel, began, total)?;
            match decoder.next_frame()? {
                None => { eof = true; break; }
                Some(Frame::Video { timestamp_ms, .. }) => {
                    total += 1;
                    budget(cancel, began, total)?;
                    if !decoder.video_clock_known() { return Err("video frame has no presentation timestamp".into()); }
                    let pts = if let Some((offset, length)) = disc {
                        match unsafe { redux_frame_step_disc_time(timestamp_ms, offset, length) } {
                            -1 => { if state.frames > 0 { return Err("frame-step scan encountered discontinuous timestamps".into()); } continue; }
                            -2 => { eof = true; break; }
                            n if n >= 0 => n,
                            _ => return Err("frame-step scan encountered invalid timestamps".into()),
                        }
                    } else { timestamp_ms };
                    if pts < 0 {
                        if state.frames > 0 { return Err("frame-step scan encountered discontinuous timestamps".into()); }
                        continue;
                    }
                    // Inspect the actual decoded frame; inferred time alone
                    // cannot place a keyframe that lacks its original PTS.
                    let key = keyframes && decoder.current_video_keyframe();
                    if key && !decoder.video_timestamp_known() {
                        return Err("keyframe scan encountered a keyframe without a source presentation timestamp".into());
                    }
                    let observed = if edge {
                        unsafe { redux_frame_step_edge_observe(&mut state, pts, i64::from(key), i64::from(keyframes)) }
                    } else if keyframes {
                        unsafe { redux_frame_step_key_observe(&mut state, pts, i64::from(key)) }
                    } else { unsafe { redux_frame_step_window_observe(&mut state, pts) } };
                    match observed {
                        -2 => { retry = true; break; }
                        -1 => return Err("frame-step scan encountered discontinuous or invalid timestamps".into()),
                        1 => break,
                        0 => {},
                        _ => return Err("frame-step scan failed".into()),
                    }
                }
                Some(_) => {}
            }
        }
        budget(cancel, began, total)?;
        if !retry {
            match unsafe { redux_frame_step_window_finish(&state, i64::from(eof)) } {
                1 => return Ok((state.best >= 0).then_some(state.best)),
                0 => retry = true,
                _ => return Err("frame-step scan could not confirm a neighbor".into()),
            }
        }
        if retry {
            if target == 0 || span >= 120_000 { return Err("frame-step seek did not cover the neighboring frame".into()); }
            span = (span * 4).min(120_000);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disc_clock_clips_at_exclusive_end() {
        let _blood = crate::BloodThread::enter().expect("Blood runtime");
        let mut clock = [0i64; 2];
        assert_eq!(unsafe { redux_frame_step_disc_clock(5000, 8000, 3000, 2000, clock.as_mut_ptr(), clock.len()) }, 1);
        assert_eq!(clock, [3000, 3000]);
        assert_eq!(unsafe { redux_frame_step_disc_time(2999, clock[0], clock[1]) }, -1);
        assert_eq!(unsafe { redux_frame_step_disc_time(3000, clock[0], clock[1]) }, 0);
        assert_eq!(unsafe { redux_frame_step_disc_time(6000, clock[0], clock[1]) }, -2);
        assert_eq!(unsafe { redux_frame_step_disc_seek(100, clock[0]) }, 3100);
    }
    #[test]
    fn window_requires_coverage_and_rejects_discontinuities() {
        let _blood = crate::BloodThread::enter().expect("Blood runtime");
        let mut state = Window::default();
        assert_eq!(unsafe { redux_frame_step_window_init(&mut state, 100, -1, 50) }, 1);
        assert_eq!(unsafe { redux_frame_step_window_finish(&state, 1) }, 0);
        assert_eq!(unsafe { redux_frame_step_window_observe(&mut state, 51) }, -2);
        assert_eq!(unsafe { redux_frame_step_window_init(&mut state, 100, -1, 50) }, 1);
        for pts in [50, 80, 80, 100, 120] { assert_eq!(unsafe { redux_frame_step_window_observe(&mut state, pts) }, 0); }
        assert_eq!(state.best, 80);
        assert_eq!(unsafe { redux_frame_step_window_observe(&mut state, 110) }, -1);
    }
    #[test]
    #[ignore = "requires REDUX_TEST_FFMPEG"]
    fn generated_files_have_real_neighbor_timestamps() {
        let _blood = crate::BloodThread::enter().expect("Blood runtime");

        for (name, expected) in [
            (
                "frame-step-cfr.mkv",
                vec![0, 100, 200, 300, 400, 500, 600, 700, 800, 900],
            ),
            (
                "frame-step-vfr.mkv",
                vec![0, 100, 300, 600, 1000, 1500, 2100, 2800, 3600, 4500],
            ),
        ] {
            let filter = if name.ends_with("vfr.mkv") { "setpts=N*(N+1)/2" } else { "null" };
            let file = crate::fixtures::Media::new(name, &[
                "-f", "lavfi", "-i", "testsrc2=size=64x48:rate=10:duration=1",
                "-vf", filter, "-fps_mode", "vfr", "-c:v", "ffv1",
            ]);
            let source = file.0.to_str().unwrap();
            let token = Cancel::default();
            for pair in expected.windows(2) {
                assert_eq!(
                    neighbor(source, 0, pair[0], 1, &token).unwrap(),
                    Some(pair[1])
                );
                assert_eq!(
                    neighbor(source, 0, pair[1], -1, &token).unwrap(),
                    Some(pair[0])
                );
            }
            assert_eq!(neighbor(source, 0, expected[0], -1, &token).unwrap(), None);
            assert_eq!(
                neighbor(source, 0, *expected.last().unwrap(), 1, &token).unwrap(),
                None
            );
            let token = Cancel::default();
            token.cancel();
            assert!(neighbor(source, 0, 0, 1, &token).is_err());
        }
    }
}


