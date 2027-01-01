//! Configurable input state. The settings adapter can edit and persist these
//! values via the public functions; no settings or player borrow crosses a call.
use std::{
    cell::{Cell, RefCell},
    time::{Duration, Instant},
};

unsafe extern "C" {
    fn redux_input_config_valid(
        multiplier: i32,
        delay: i64,
        left: i32,
        double: i32,
        right: i32,
        bindings: *const i32,
        len: usize,
    ) -> i32;
    fn redux_input_hold_poll(
        active: i32,
        due: i32,
        load: i32,
        generation: i64,
        expected: i64,
    ) -> i32;
    fn redux_input_mouse_resolve(
        action: i32,
        flags: i32,
        left: i32,
        double: i32,
        right: i32,
        easy: i32,
        recent: i32,
        bindings: *const i32,
        len: usize,
    ) -> i32;
    fn redux_input_hold_allowed(enabled: i32, flags: i32, load: i32, rate: i64) -> i32;
    fn redux_input_hold_restore(
        load: i32,
        generation: i64,
        expected_generation: i64,
        current: i64,
        target: i64,
    ) -> i32;

}
#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub left: i32,
    pub double: i32,
    pub right: i32,
    pub easy_move: bool,
    pub recent: bool,
    pub hold: bool,
    pub hold_multiplier: i32,
    pub hold_delay_ms: u64,
    /// Rows map middle, x1, x2, wheel up, down, left, right;
    /// columns map normal, control, shift and right-button chords.
    pub bindings: [[i32; 4]; 7],
}
impl Default for Config {
    fn default() -> Self {
        Self {
            left: 889,
            double: 830,
            right: 0,
            easy_move: true,
            recent: false,
            hold: false,
            hold_multiplier: 2,
            hold_delay_ms: 300,
            bindings: [
                [0, 0, 0, 0],
                [921, 0, 0, 0],
                [922, 0, 0, 0],
                [907, 0, 0, 0],
                [908, 0, 0, 0],
                [0, 0, 0, 0],
                [0, 0, 0, 0],
            ],
        }
    }
}
#[derive(Clone, Copy)]
struct Hold {
    deadline: Instant,
    generation: i64,
    previous: i64,
    target: i64,
    active: bool,
}
thread_local! { static CONFIG:RefCell<Config>=RefCell::new(Config::default()); static HOLD:RefCell<Option<Hold>>=const {RefCell::new(None)}; static CANCEL:Cell<bool>=const {Cell::new(false)}; }
pub fn config() -> Config {
    CONFIG.with_borrow(|c| *c)
}
/// Reject invalid configuration instead of silently accepting unsupported speed.
pub fn set_config(c: Config) -> bool {
    let bindings = c.bindings.as_flattened();
    let delay = i64::try_from(c.hold_delay_ms).unwrap_or(i64::MAX);
    if unsafe {
        redux_input_config_valid(
            c.hold_multiplier,
            delay,
            c.left,
            c.double,
            c.right,
            bindings.as_ptr(),
            bindings.len(),
        )
    } == 0
    {
        return false;
    }
    let disabled = CONFIG.with_borrow(|v| v.hold && !c.hold);
    CONFIG.with_borrow_mut(|v| *v = c);
    if disabled {
        request_cancel();
    }
    true
}
pub fn mouse(action: i32, flags: i32) -> i32 {
    let c = config();
    let bindings = c.bindings.as_flattened();
    unsafe {
        redux_input_mouse_resolve(
            action,
            flags,
            c.left,
            c.double,
            c.right,
            c.easy_move as i32,
            c.recent as i32,
            bindings.as_ptr(),
            bindings.len(),
        )
    }
}
/// Begin or cancel. Polling is performed by mpc_next_command on the UI thread.
pub fn hold(start: i32, flags: i32) -> i32 {
    CANCEL.set(false);
    if start == 0 {
        return cancel();
    }
    cancel();
    let c = config();
    let (load, rate, generation) = crate::with_player(|p| {
        let s = p.transport.state();
        (s.load, s.rate, s.generation)
    });
    if unsafe { redux_input_hold_allowed(c.hold as i32, flags, load as i32, rate) } == 0 {
        return 0;
    }
    HOLD.with_borrow_mut(|h| {
        *h = Some(Hold {
            deadline: Instant::now() + Duration::from_millis(c.hold_delay_ms),
            generation,
            previous: rate,
            target: i64::from(c.hold_multiplier) * 20,
            active: false,
        })
    });
    0
}
pub fn request_cancel() {
    CANCEL.set(true);
}
pub fn poll() {
    if CANCEL.replace(false) {
        cancel();
        return;
    }
    let next = HOLD.with_borrow(|h| *h);
    let Some(mut h) = next else { return };
    let due = Instant::now() >= h.deadline;
    // Check readiness before taking any player borrow, as in the original poll.
    if unsafe { redux_input_hold_poll(h.active as i32, due as i32, 2, h.generation, h.generation) }
        == 0
    {
        return;
    }
    let (load, generation, current_rate) = crate::with_player(|p| {
        let s = p.transport.state();
        (s.load, s.generation, s.rate)
    });
    if unsafe {
        redux_input_hold_poll(
            h.active as i32,
            due as i32,
            load as i32,
            generation,
            h.generation,
        )
    } == 1
    {
        HOLD.with_borrow_mut(|v| *v = None);
        return;
    }
    h.previous = current_rate;
    if crate::commands::mpc_set_playback_rate(h.target as i32) != 0 {
        h.active = true;
        HOLD.with_borrow_mut(|v| *v = Some(h));
    } else {
        HOLD.with_borrow_mut(|v| *v = None);
    }
}
pub fn cancel() -> i32 {
    let Some(h) = HOLD.with_borrow_mut(|v| v.take()) else {
        return 0;
    };
    if !h.active {
        return 0;
    }
    let (load, generation, current_rate) = crate::with_player(|p| {
        let s = p.transport.state();
        (s.load, s.generation, s.rate)
    });
    if unsafe {
        redux_input_hold_restore(
            load as i32,
            generation,
            h.generation,
            current_rate,
            h.target,
        )
    } != 0
    {
        let _ = crate::commands::mpc_set_playback_rate(h.previous as i32);
    }
    1
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hold_changes_and_restores_real_transport_rate() {
        let mut c = Config::default();
        c.hold = true;
        c.hold_delay_ms = 300;
        assert!(set_config(c));
        crate::with_player(|p| {
            let generation = p.transport.open();
            assert!(p.transport.ready(generation, 60000, 0));
        });
        assert_eq!(hold(1, 0), 0);
        poll();
        assert_eq!(crate::with_player(|p| p.transport.state().rate), 20);
        std::thread::sleep(Duration::from_millis(320));
        poll();
        assert_eq!(crate::with_player(|p| p.transport.state().rate), 40);
        assert_eq!(hold(0, 0), 1);
        assert_eq!(crate::with_player(|p| p.transport.state().rate), 20);
        assert_eq!(hold(0, 0), 0);
    }
    #[test]
    fn hold_preserves_manual_changes_and_source_replacement() {
        let mut c = Config::default();
        c.hold = true;
        assert!(set_config(c));
        crate::with_player(|p| {
            let generation = p.transport.open();
            assert!(p.transport.ready(generation, 60000, 0));
        });
        hold(1, 0);
        HOLD.with_borrow_mut(|v| v.as_mut().unwrap().deadline = Instant::now());
        assert_eq!(crate::commands::mpc_set_playback_rate(30), 1);
        poll();
        assert_eq!(crate::with_player(|p| p.transport.state().rate), 40);
        assert_eq!(hold(0, 0), 1);
        assert_eq!(crate::with_player(|p| p.transport.state().rate), 30);
        hold(1, 0);
        HOLD.with_borrow_mut(|v| v.as_mut().unwrap().deadline = Instant::now());
        poll();
        assert_eq!(crate::commands::mpc_set_playback_rate(50), 1);
        assert_eq!(hold(0, 0), 1);
        assert_eq!(crate::with_player(|p| p.transport.state().rate), 50);
        hold(1, 0);
        HOLD.with_borrow_mut(|v| v.as_mut().unwrap().deadline = Instant::now());
        poll();
        crate::with_player(|p| {
            let generation = p.transport.open();
            assert!(p.transport.ready(generation, 60000, 0));
        });
        assert_eq!(hold(0, 0), 1);
        assert_eq!(crate::with_player(|p| p.transport.state().rate), 20);
    }
    #[test]
    fn focus_cancellation_restores_without_window_messages() {
        let mut c = Config::default();
        c.hold = true;
        assert!(set_config(c));
        crate::with_player(|p| {
            let generation = p.transport.open();
            assert!(p.transport.ready(generation, 60000, 0));
        });
        assert_eq!(crate::commands::mpc_set_playback_rate(30), 1);
        hold(1, 0);
        HOLD.with_borrow_mut(|v| v.as_mut().unwrap().deadline = Instant::now());
        poll();
        assert_eq!(crate::with_player(|p| p.transport.state().rate), 40);
        request_cancel();
        poll();
        assert_eq!(crate::with_player(|p| p.transport.state().rate), 30);
        assert_eq!(hold(0, 0), 0);
    }
    #[test]
    fn synthetic_real_command_hold_cancel_and_mouse_dispatch() {
        let mut c = Config::default();
        c.hold = true;
        c.bindings[1] = [921, 925, 0, 0];
        assert!(set_config(c));
        crate::with_player(|p| {
            let generation = p.transport.open();
            assert!(p.transport.ready(generation, 60000, 0));
        });
        assert_eq!(super::super::mpc_mouse(5, 8), 925);
        assert_eq!(super::super::mpc_hold(1, 0), 0);
        HOLD.with_borrow_mut(|v| v.as_mut().unwrap().deadline = Instant::now());
        assert_eq!(super::super::mpc_next_command(), 0);
        assert_eq!(crate::with_player(|p| p.transport.state().rate), 40);
        // The real editing ABI defers cancellation to the next command poll.
        super::super::mpc_editing(1, 0, 0, 0);
        assert_eq!(super::super::mpc_next_command(), 0);
        assert_eq!(crate::with_player(|p| p.transport.state().rate), 20);
        assert_eq!(super::super::mpc_hold(0, 0), 0);
        super::super::mpc_editing(0, 0, 0, 0);
        assert!(set_config(Config::default()));
    }
    #[test]
    fn chord_selection_uses_real_blood_and_rejects_bad_config() {
        let mut c = Config::default();
        c.bindings[1] = [921, 44, 45, 46];
        assert!(set_config(c));
        assert_eq!(mouse(5, 14), 44);
        assert_eq!(mouse(5, 4), 45);
        c.bindings[1][1] = 0;
        assert!(set_config(c));
        assert_eq!(mouse(5, 8), 921);
        c.hold_multiplier = 8;
        assert!(!set_config(c));
    }
}
