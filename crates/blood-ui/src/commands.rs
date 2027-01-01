//! Command ABI and dispatch. Policy and ID classification live in Blood.
use crate::engine::Player;

thread_local! {
    static GOTO_BY_FRAME: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static AFTER_ONCE: std::cell::Cell<u32> = const { std::cell::Cell::new(948) };
}

unsafe extern "C" {
    fn redux_commands_route(id: i64) -> i32;
    fn redux_commands_loop_value(current: i32) -> i32;
    fn redux_commands_loop_transport(enabled: i32, disc: i32, live: i32) -> i32;
    fn redux_commands_ab_allowed(id: i64, load: i64, disc: i32, live: i32) -> i32;
    fn redux_commands_transport_route(id: i64, load: i64) -> i32;
    fn redux_commands_seek_begin(load: i64, position: i64) -> i32;
    fn redux_commands_enabled(kind: i32, load: i64, video: i32, subtitle: i32, disc: i32) -> i32;
    fn redux_commands_optical_enabled(id: i64, mask: i64) -> i32;
    fn redux_commands_volume(current: i64, step: i64, direction: i64) -> i64;
    fn redux_commands_goto_ms(ticks: i64, duration: i64) -> i64;
    fn redux_commands_rate_valid(ticks: i32) -> i32;
    fn redux_commands_after_select(id: i64) -> i32;
    fn redux_commands_after_action(once: i64, every: i64) -> i32;
    fn redux_commands_seek_target(
        id: i64,
        position: i64,
        duration: i64,
        small: i64,
        medium: i64,
        large: i64,
    ) -> i64;
    fn redux_commands_direction(id: i64) -> i32;
    fn redux_commands_disc_fallback(id: i64) -> i32;
    fn redux_commands_valid(id: i64) -> i32;
    fn redux_commands_wheel(delta: i32) -> i32;
    fn redux_commands_caption_action(id: i64) -> i32;
    fn redux_commands_caption_delta(action: i32) -> i64;
    fn redux_commands_after_checked(id: i64, once: i64, every: i64) -> i32;
    fn redux_commands_after_once(id: i64, group: i32) -> i64;
    fn redux_commands_after_event(action: i32) -> i32;
    fn redux_commands_frame_index(
        points: *const i64,
        len: usize,
        anchor: i64,
        duration: i64,
        forward: i32,
    ) -> i64;
    fn redux_commands_caption_index(
        starts: *const i64,
        starts_len: usize,
        ends: *const i64,
        ends_len: usize,
        position: i64,
        forward: i32,
    ) -> i64;
}

fn enabled(p: &Player, kind: i32) -> bool {
    let video = if kind == 17 {
        p.transport.state().video >= 0
    } else {
        p.metadata
            .as_ref()
            .is_some_and(|m| m.width > 0 && m.height > 0)
    };
    unsafe {
        redux_commands_enabled(
            kind,
            p.transport.state().load,
            video.into(),
            p.subtitles.selected_index().is_some().into(),
            crate::disc::active(&p.source).into(),
        ) != 0
    }
}

fn player_command(p: &mut Player, id: u32) -> bool {
    let after_group = unsafe { redux_commands_after_select(id.into()) };
    if after_group != 0 {
        AFTER_ONCE.with(|once| {
            once.set(unsafe { redux_commands_after_once(id.into(), after_group) } as u32)
        });
        if after_group == 2 {
            p.after = id;
        }
        return true;
    }
    let route = unsafe { redux_commands_route(id.into()) };
    match route {
        1 => {
            if !enabled(p, 1) {
                return false;
            }
            p.close();
            true
        }
        3 => p.step_frame(unsafe { redux_commands_direction(id.into()) } > 0),
        4 => {
            if !enabled(p, 4) {
                return false;
            }
            p.queued.push_back(0x10001);
            true
        }
        5 => match unsafe { redux_commands_transport_route(id.into(), p.transport.state().load) } {
            2 => p.load_current(0),
            _ => p.transport_command(id),
        },
        6 => {
            let now = p.now();
            if !enabled(p, 6) {
                return false;
            }
            p.transport.tick(now);
            let (position, duration) = p.timeline();
            let target = unsafe {
                redux_commands_seek_target(
                    id.into(),
                    position,
                    duration,
                    crate::settings::output_value("nJumpDistS", 1000).into(),
                    crate::settings::output_value("nJumpDistM", 5000).into(),
                    crate::settings::output_value("nJumpDistL", 20000).into(),
                )
            };
            let ok = target >= 0 && p.seek_timeline(target, 0);
            // The clock tick can itself wrap an A/B loop even when a jump is invalid.
            p.sync_transport();
            ok
        }
        7 => {
            let direction = unsafe { redux_commands_direction(id.into()) };
            let step = crate::settings::get("nVolumeStep", 5);
            let volume = unsafe {
                redux_commands_volume(p.transport.state().volume, step.into(), direction.into())
            };
            let ok = p.transport.control(0, volume);
            if ok {
                p.sync_transport();
            }
            ok
        }
        8 | 11 => crate::tracks::command(p, id),
        9 => {
            crate::settings::menu::clock(&mut p.show_ms, true);
            true
        }
        10 => false,
        12 => enabled(p, 12) && crate::tracks::command(p, id),
        13 => caption_command(p, id),
        14 => crate::settings::menu::view(id, &mut p.caption_mode, &mut p.bars),
        15 => enabled(p, 20) && crate::framing::command(p, id),
        16 => {
            (unsafe {
                redux_commands_optical_enabled(id.into(), crate::disc::mpc_dvd_commands().into())
                    != 0
            }) && crate::disc::command(p, id)
        }
        17 => {
            if !enabled(p, 6) {
                return false;
            }
            p.transport.tick(p.now());
            let position = p.timeline().0;
            p.sync_transport();
            (unsafe { redux_commands_seek_begin(p.transport.state().load, position) != 0 })
                && p.seek_timeline(0, 0)
        }
        18 => {
            let next =
                unsafe { redux_commands_loop_value(crate::settings::get("fLoopForever", 0)) };
            let disc = crate::disc::active(&p.source);
            let live = crate::devices::is_broadcast(&p.source);
            let state = *p.transport.state();
            if state.load == 2 {
                let repeat =
                    unsafe { redux_commands_loop_transport(next, disc.into(), live.into()) } != 0;
                if !p.transport.repeat(state.repeat_a, state.repeat_b, repeat) {
                    return false;
                }
                p.sync_transport();
            }
            crate::settings::set("fLoopForever", next);
            true
        }
        19 => {
            if !p.can_repeat() { return false; }
            if crate::disc::active(&p.source) { return p.title_ab_command(id); }
            let allowed = unsafe {
                redux_commands_ab_allowed(
                    id.into(),
                    p.transport.state().load,
                    crate::disc::active(&p.source).into(),
                    crate::devices::is_broadcast(&p.source).into(),
                )
            };
            allowed != 0 && p.transport_command(id)
        }
        _ => {
            crate::tracks::command(p, id)
                || crate::framing::command(p, id)
                || (unsafe { redux_commands_disc_fallback(id.into()) } != 0
                    && crate::disc::command(p, id))
        }
    }
}

/// Step using a decoder-provided, strictly ordered title-clock frame index.
/// Caller guarantees the index and displayed timestamp belong to the current
/// source generation and selected video stream. Missing neighbors fail closed.
pub fn step_from_timestamps(
    p: &mut Player,
    displayed_ms: i64,
    points: &[i64],
    forward: bool,
) -> bool {
    if !enabled(p, 17) {
        return false;
    }
    let now = p.now();
    p.transport.tick(now);
    p.sync_transport();
    let (position, duration) = p.timeline();
    let index = unsafe {
        redux_commands_frame_index(
            points.as_ptr(),
            points.len(),
            displayed_ms,
            duration,
            forward.into(),
        )
    };
    let Some(target) = usize::try_from(index)
        .ok()
        .and_then(|i| points.get(i))
        .copied()
    else {
        return false;
    };
    let Some(delta) = target.checked_sub(position).filter(|&d| d != 0) else {
        return false;
    };
    p.seek_timeline(position, delta)
}

/// Navigate a current subtitle cue snapshot. Caller supplies edited start/end
/// times on the media clock for the selected text track and revalidates its
/// graph, track generation and revision before applying later cue edits.
pub fn seek_caption_cue(
    p: &mut Player,
    starts: &[i64],
    ends: &[i64],
    forward: bool,
) -> Option<usize> {
    if !enabled(p, 18) {
        return None;
    }
    let now = p.now();
    p.transport.tick(now);
    p.sync_transport();
    let position = p.timeline().0;
    let index = unsafe {
        redux_commands_caption_index(
            starts.as_ptr(),
            starts.len(),
            ends.as_ptr(),
            ends.len(),
            position,
            forward.into(),
        )
    };
    let index = usize::try_from(index).ok()?;
    let target = *starts.get(index)?;
    if !p.seek_timeline(target, 0) {
        return None;
    }
    Some(index)
}
fn caption_command(p: &mut Player, id: u32) -> bool {
    if !enabled(p, 13) {
        p.subtitles.clear_caption_cursor();
        return false;
    }
    match unsafe { redux_commands_caption_action(id.into()) } {
        action @ (1 | 2) => {
            p.subtitles.clear_caption_cursor();
            let Some(snapshot) = p.subtitles.caption_snapshot() else {
                return false;
            };
            let Some(index) = seek_caption_cue(p, &snapshot.starts, &snapshot.ends, action == 2)
            else {
                return false;
            };
            p.subtitles.remember_caption(&snapshot, index)
        }
        action @ (3 | 4) => {
            let Some(plan) = p
                .subtitles
                .prepare_caption_shift(unsafe { redux_commands_caption_delta(action) })
            else {
                return false;
            };
            if !p.seek_timeline(plan.target, 0) {
                return false;
            }
            p.subtitles.commit_caption_shift(plan)
        }
        _ => false,
    }
}
/// Dispatch only recognized, executable commands. The auto-save path must run
/// outside the player borrow because the stills adapter acquires its own state.
pub fn dispatch(id: u32) -> bool {
    if unsafe { redux_commands_valid(id.into()) } == 0 {
        return false;
    }
    if unsafe { redux_commands_route(id.into()) } == 2 {
        return crate::stills::snapshot_default();
    }
    if unsafe { redux_commands_route(id.into()) } == 20 {
        if !crate::with_player(|p| p.transport.state().load == 2 && p.subtitles.can_reload() && !crate::disc::active(&p.source)) { return false }
        return crate::subtitles::mpc_subtitle_reload() == 1;
    }
    crate::with_player(|p| player_command(p, id))
}

#[unsafe(no_mangle)]
pub extern "C" fn mpc_command(id: u32) -> i32 {
    dispatch(id).into()
}

#[unsafe(no_mangle)]
pub extern "C" fn mpc_toggle_playback() -> i32 {
    crate::with_player(|p| {
        let before = p.transport.state().play;
        if p.transport.state().load != 2 {
            player_command(p, 889);
            return -1;
        }
        if !player_command(p, 889) {
            return -1;
        }
        p.sync_transport();
        before as i32
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mpc_seek(ms: i64) -> i32 {
    crate::with_player(|p| p.seek_timeline(ms, 0).into())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_goto_info(
    position: *mut i64,
    duration: *mut i64,
    fps: *mut f64,
) -> i32 {
    if position.is_null() || duration.is_null() || fps.is_null() {
        return 0;
    }
    crate::with_player(|p| {
        let now = p.now();
        p.transport.tick(now);
        let (pos, total) = p.timeline();
        unsafe {
            *position = pos.saturating_mul(10000);
            *duration = total.saturating_mul(10000);
            *fps = p.fps();
        }
        GOTO_BY_FRAME.with(|value| value.get().into())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mpc_goto_seek(ticks: i64, by_frame: i32) -> i32 {
    crate::with_player(|p| {
        if !enabled(p, 19) {
            return 0;
        }
        let ms = unsafe { redux_commands_goto_ms(ticks, p.timeline().1) };
        if ms < 0 {
            return 0;
        }
        if !p.seek_timeline(ms, 0) {
            return 0;
        }
        GOTO_BY_FRAME.with(|value| value.set(by_frame != 0));
        1
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mpc_set_volume(volume: i32) -> i32 {
    crate::with_player(|p| {
        let ok = p.transport.control(0, volume.into());
        if ok {
            p.sync_transport();
        }
        ok.into()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_volume_wheel(fallback: i32) {
    let delta = crate::input::volume_wheel_delta(fallback);
    let id = unsafe { redux_commands_wheel(delta) };
    if id != 0 {
        dispatch(id as u32);
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_set_mute(muted: i32) -> i32 {
    crate::with_player(|p| {
        let ok = p.transport.control(1, (muted != 0).into());
        if ok {
            p.sync_transport();
        }
        ok.into()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_set_playback_rate(ticks: i32) -> i32 {
    if unsafe { redux_commands_rate_valid(ticks) } == 0 {
        return 0;
    }
    crate::with_player(|p| {
        let now = p.now();
        let ok = p.transport.rate(ticks.into(), now);
        if ok {
            p.sync_transport();
        }
        ok.into()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_after_playback_checked(id: u32) -> i32 {
    crate::with_player(|p| {
        let once = AFTER_ONCE.with(|value| value.get());
        unsafe { redux_commands_after_checked(id.into(), once.into(), p.after.into()) }
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_toggle_flybar_pin() {
    crate::with_player(|p| crate::settings::menu::pin(&mut p.flybar_pinned));
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_toggle_clock(milliseconds: i32) -> i32 {
    crate::with_player(|p| {
        let flag = if milliseconds != 0 {
            &mut p.show_ms
        } else {
            &mut p.remaining
        };
        crate::settings::menu::clock(flag, milliseconds != 0)
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_toggle_preview() -> i32 {
    let visible = crate::with_player(|p| crate::host::preview_toggle(p));
    if !visible { crate::stills::mpc_end_preview(); }
    visible.into()
}

/// Execute the selected end-of-playback action on the UI thread. Returns true
/// when an exit or close was performed or queued, so the caller can stop its
/// usual end-of-playback processing. It must not be called while reborrowed.
pub fn completed(p: &mut Player) -> bool {
    let once = AFTER_ONCE.with(|value| {
        let current = value.get();
        value.set(948);
        current
    });
    let action = unsafe { redux_commands_after_action(once.into(), p.after.into()) };
    let event = unsafe { redux_commands_after_event(action) };
    if event == 0 {
        return false;
    }
    if action != 1 {
        p.close();
    }
    p.queued.push_back(event);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn after_playback_selects_two_groups_and_clears_one_shot() {
        let _blood = crate::BloodThread::enter().expect("Blood runtime");
        let mut p = Player::default();
        assert_eq!(unsafe { redux_commands_after_select(913) }, 0);
        assert!(player_command(&mut p, 1078));
        assert!(player_command(&mut p, 912));
        assert!(completed(&mut p));
        assert_eq!(p.queued.pop_front(), Some(816));
        assert_eq!(AFTER_ONCE.with(|v| v.get()), 948);
        assert!(completed(&mut p));
        assert_eq!(p.queued.pop_front(), Some(0x10011));
        assert!(player_command(&mut p, 1081));
        assert!(!completed(&mut p));
    }
    #[test]
    fn persisted_menu_preferences_initialize_and_both_clock_paths_update_them() {
        let _blood = crate::BloodThread::enter().expect("Blood runtime");
        for (key, value) in [
            ("iCaptionMenuMode", 3),
            ("nCS", 3),
            ("bShowMilliSecs", 1),
            ("bRemainingTime", 1),
            ("fFlybarOnTop", 1),
        ] {
            crate::settings::set(key, value);
        }
        crate::with_player(|p| {
            assert_eq!(
                (
                    p.caption_mode,
                    p.bars,
                    p.show_ms,
                    p.remaining,
                    p.flybar_pinned
                ),
                (3, 3, true, true, true)
            )
        });
        assert_eq!(mpc_command(1200), 1);
        assert_eq!(crate::settings::get("bShowMilliSecs", 1), 0);
        assert_eq!(mpc_toggle_clock(1), 1);
        assert_eq!(crate::settings::get("bShowMilliSecs", 0), 1);
        assert_eq!(mpc_toggle_clock(0), 0);
        assert_eq!(crate::settings::get("bRemainingTime", 1), 0);
        mpc_toggle_flybar_pin();
        assert_eq!(crate::settings::get("fFlybarOnTop", 1), 0);
        assert_eq!(mpc_command(817), 1);
        assert_eq!(crate::settings::get("iCaptionMenuMode", 3), 0);
        assert_eq!(mpc_command(822), 1);
        assert_eq!(crate::settings::get("nCS", 3), 19);
        assert_eq!(mpc_command(827), 1);
        assert_eq!(
            (
                crate::settings::get("iCaptionMenuMode", 0),
                crate::settings::get("nCS", 19)
            ),
            (3, 0)
        );
        assert_eq!(mpc_command(828), 1);
        assert_eq!(
            (
                crate::settings::get("iCaptionMenuMode", 0),
                crate::settings::get("nCS", 19)
            ),
            (2, 3)
        );
        assert_eq!(mpc_command(829), 1);
        assert_eq!(
            (
                crate::settings::get("iCaptionMenuMode", 2),
                crate::settings::get("nCS", 3)
            ),
            (0, 19)
        );
    }
    #[test]
    fn status_clock_command_toggles_the_snapshot_flag() {
        let _blood = crate::BloodThread::enter().expect("Blood runtime");
        let mut p = Player::default();
        assert!(!p.show_ms);
        assert!(player_command(&mut p, 1200));
        assert!(p.show_ms);
        assert!(player_command(&mut p, 1200));
        assert!(!p.show_ms);
    }
}

#[cfg(test)]
mod command_transport_parity_tests {
    use super::*;

    #[test]
    fn commands_use_real_player_transport_and_empty_playlist() {
        let _blood = crate::BloodThread::enter().expect("Blood runtime");
        let mut p = Player::default();
        assert!(!player_command(&mut p, 887));
        assert!(!player_command(&mut p, 889));
        assert!(!player_command(&mut p, 1085));
        let generation = p.transport.open();
        let now = p.now();
        assert!(p.transport.ready(generation, 10_000, now));
        assert!(!player_command(&mut p, 1085));
        let now = p.now();
        assert!(p.transport.seek(2_000, now));
        assert!(player_command(&mut p, 1085));
        assert_eq!(p.timeline().0, 0);
        assert!(!player_command(&mut p, 1085));
        assert!(player_command(&mut p, 887));
        assert_eq!(p.transport.state().play, 2);
        assert!(player_command(&mut p, 889));
        assert_eq!(p.transport.state().play, 1);
    }
}

#[cfg(test)]
#[path="preview_state_tests.rs"]
mod preview_state_tests;
