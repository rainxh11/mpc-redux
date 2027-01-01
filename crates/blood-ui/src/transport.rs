#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct TransportState {
    pub generation: i64,
    pub load: i64,
    pub error: i64,
    pub play: i64,
    pub position: i64,
    pub duration: i64,
    pub clock: i64,
    pub remainder: i64,
    pub rate: i64,
    pub ended: i64,
    pub repeat_forever: i64,
    pub repeat_a: i64,
    pub repeat_b: i64,
    pub volume: i64,
    pub muted: i64,
    pub delay: i64,
    pub audio: i64,
    pub subtitle: i64,
    pub video: i64,
    pub serial: i64,
    pub queued: i64,
    pub dropped: i64,
}

unsafe extern "C" {
    fn redux_graph_finish(s: *mut TransportState);
    fn redux_graph_resync(s: *mut TransportState);
    fn redux_transport_init(s: *mut TransportState);
    fn redux_transport_open(s: *mut TransportState) -> i64;
    fn redux_transport_ready(
        s: *mut TransportState,
        generation: i64,
        duration: i64,
        now: i64,
    ) -> i32;
    fn redux_transport_fail(s: *mut TransportState, generation: i64, code: i64) -> i32;
    fn redux_transport_close(s: *mut TransportState);
    fn redux_transport_tick(s: *mut TransportState, now: i64);
    fn redux_transport_correct(s: *mut TransportState, delta: i64, previous: i64);
    fn redux_transport_action(s: *mut TransportState, action: i64, now: i64) -> i32;
    fn redux_transport_seek(s: *mut TransportState, position: i64, now: i64) -> i32;
    fn redux_transport_rate(s: *mut TransportState, rate: i64, now: i64) -> i32;
    fn redux_transport_repeat(s: *mut TransportState, a: i64, b: i64, forever: i64) -> i32;
    fn redux_transport_control(s: *mut TransportState, which: i64, value: i64) -> i32;
    fn redux_transport_schedule(
        s: *mut TransportState,
        serial: i64,
        pts: i64,
        now: i64,
        late: i64,
    ) -> i32;
    fn redux_transport_route(
        s: *mut TransportState,
        points: *const i64,
        len: usize,
        mode: i64,
        now: i64,
    ) -> i32;
    fn redux_transport_step(s: *mut TransportState, delta: i64, now: i64) -> i32;
    fn redux_transport_command(s: *mut TransportState, id: i64, now: i64) -> i32;
}

pub struct Transport {
    state: TransportState,
}
impl Default for Transport {
    fn default() -> Self {
        Self::new()
    }
}
impl Transport {
    pub fn finish(&mut self) {
        unsafe { redux_graph_finish(&mut self.state) }
    }
    pub fn resync(&mut self) {
        unsafe { redux_graph_resync(&mut self.state) }
    }
    pub fn new() -> Self {
        // Blood initializes each field before it returns.
        let mut state: TransportState = unsafe { std::mem::zeroed() };
        unsafe {
            redux_transport_init(&mut state);
            Self { state }
        }
    }
    pub fn state(&self) -> &TransportState {
        &self.state
    }
    pub fn open(&mut self) -> i64 {
        unsafe { redux_transport_open(&mut self.state) }
    }
    pub fn ready(&mut self, generation: i64, duration_ms: i64, now_ms: i64) -> bool {
        unsafe { redux_transport_ready(&mut self.state, generation, duration_ms, now_ms) != 0 }
    }
    pub fn fail(&mut self, generation: i64, code: i64) -> bool {
        unsafe { redux_transport_fail(&mut self.state, generation, code) != 0 }
    }
    pub fn close(&mut self) {
        unsafe { redux_transport_close(&mut self.state) }
    }
    pub fn tick(&mut self, now_ms: i64) {
        unsafe { redux_transport_tick(&mut self.state, now_ms) }
    }
    pub fn correct(&mut self, delta: i64, previous: i64) {
        unsafe { redux_transport_correct(&mut self.state, delta, previous) }
    }
    fn action(&mut self, action: i64, now_ms: i64) -> bool {
        unsafe { redux_transport_action(&mut self.state, action, now_ms) != 0 }
    }
    pub fn play(&mut self, now_ms: i64) -> bool {
        self.action(0, now_ms)
    }
    pub fn pause(&mut self, now_ms: i64) -> bool {
        self.action(1, now_ms)
    }
    pub fn stop(&mut self, now_ms: i64) -> bool {
        self.action(2, now_ms)
    }
    pub fn toggle(&mut self, now_ms: i64) -> bool {
        self.action(3, now_ms)
    }
    pub fn seek(&mut self, position_ms: i64, now_ms: i64) -> bool {
        unsafe { redux_transport_seek(&mut self.state, position_ms, now_ms) != 0 }
    }
    pub fn rate(&mut self, twentieths: i64, now_ms: i64) -> bool {
        unsafe { redux_transport_rate(&mut self.state, twentieths, now_ms) != 0 }
    }
    pub fn repeat(&mut self, a: i64, b: i64, forever: bool) -> bool {
        unsafe { redux_transport_repeat(&mut self.state, a, b, forever.into()) != 0 }
    }
    pub fn control(&mut self, which: i64, value: i64) -> bool {
        unsafe { redux_transport_control(&mut self.state, which, value) != 0 }
    }
    pub fn schedule(&mut self, serial: i64, pts_ms: i64, now_ms: i64, late_ms: i64) -> i32 {
        unsafe { redux_transport_schedule(&mut self.state, serial, pts_ms, now_ms, late_ms) }
    }
    /// Routes across sorted keyframe or chapter timestamps; modes are documented in interface.md.
    pub fn route(&mut self, points: &[i64], mode: i64, now_ms: i64) -> bool {
        unsafe {
            redux_transport_route(&mut self.state, points.as_ptr(), points.len(), mode, now_ms) != 0
        }
    }
    pub fn step(&mut self, delta_ms: i64, now_ms: i64) -> bool {
        unsafe { redux_transport_step(&mut self.state, delta_ms, now_ms) != 0 }
    }
    pub fn command(&mut self, id: u32, now_ms: i64) -> bool {
        unsafe { redux_transport_command(&mut self.state, i64::from(id), now_ms) != 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::Transport;

    #[test]
    fn generation_clock_and_discontinuities_cross_the_abi() {
        let mut t = Transport::new();
        assert_eq!(t.state().volume, 100);
        let stale = t.open();
        let current = t.open();
        assert!(!t.ready(stale, 10_000, 100));
        assert!(t.ready(current, 10_000, 100));
        assert!(t.play(100));
        t.tick(1_100);
        assert_eq!(t.state().position, 1_000);
        let serial = t.state().serial;
        assert!(t.step(40, 1_100));
        assert_eq!(t.state().position, 1_040);
        assert_ne!(t.state().serial, serial);
        assert_eq!(t.schedule(serial, 1_000, 1_100, 0), -1);
        assert!(t.route(&[0, 2_000, 4_000], 3, 1_100));
        assert_eq!(t.state().position, 2_000);
        assert!(!t.route(&[2_000, 1_000], 3, 1_100));
        t.close();
        assert!(!t.play(1_100));
    }
}
