// A module copied into the frozen export only by menu-trace-overlay.ps1.
// Numeric events only: 1 capture, 2 press-before, 3 press-after,
// 4 focused-row replacement, 5 focused-row truncation, 6 explicit clear,
// 7 panel transition. 8/9 queue keydown/keyup: a=VK, b=32-bit lParam,
// c=modifier/focus bits, d=0. 10 hook lifecycle: a=1 install or 2 removal,
// b=success, c=Win32 error, d=0. Indices use -1 for no focus. Timestamps are ns.
use std::io::Write;
use std::sync::{Mutex, Once, OnceLock};
use std::time::Instant;

const CAPACITY: usize = 65536;
#[derive(Clone, Copy, Default)]
struct Event { ns: u64, kind: u8, a: i64, b: i64, c: i64, d: i64 }
struct Ring { events: [Event; CAPACITY], next: usize, total: u64 }
static RING: Mutex<Ring> = Mutex::new(Ring {
    events: [Event { ns: 0, kind: 0, a: 0, b: 0, c: 0, d: 0 }; CAPACITY],
    next: 0, total: 0,
});
static START: OnceLock<Instant> = OnceLock::new();
static REGISTER: Once = Once::new();

unsafe extern "C" { fn atexit(callback: extern "C" fn()) -> i32; }
extern "C" fn dump_at_exit() {
    // Never unwind across the C ABI. No trace output is attempted without an
    // explicit path, and no input text or row labels are stored in the ring.
    let _ = std::panic::catch_unwind(|| {
        let Some(path) = std::env::var_os("MPC_MENU_TRACE_FILE") else { return };
        let Ok(ring) = RING.lock() else { return };
        let Ok(file) = std::fs::File::create(path) else { return };
        let mut out = std::io::BufWriter::new(file);
        let _ = writeln!(out, "total={} capacity={}", ring.total, CAPACITY);
        let len = (ring.total as usize).min(CAPACITY);
        let start = if ring.total as usize >= CAPACITY { ring.next } else { 0 };
        for i in 0..len {
            let e = ring.events[(start + i) % CAPACITY];
            let _ = writeln!(out, "{} {} {} {} {} {}", e.ns, e.kind, e.a, e.b, e.c, e.d);
        }
        let _ = out.flush();
    });
}

pub(super) fn index(i: Option<usize>) -> i64 { i.map_or(-1, |i| i as i64) }
pub(super) fn key(key: &str) -> i64 {
    match key { "down" => 1, "up" => 2, "home" => 3, "end" => 4,
        "pagedown" => 5, "pageup" => 6, "left" => 7, "right" => 8,
        "enter" => 9, "escape" => 10, "tab" => 11, _ => 0 }
}
pub(super) fn record(kind: u8, a: i64, b: i64, c: i64, d: i64) {
    REGISTER.call_once(|| { unsafe { atexit(dump_at_exit); } });
    let ns = START.get_or_init(Instant::now).elapsed().as_nanos().min(u64::MAX as u128) as u64;
    if let Ok(mut ring) = RING.lock() {
        let next = ring.next;
        ring.events[next] = Event { ns, kind, a, b, c, d };
        ring.next = (next + 1) % CAPACITY;
        ring.total += 1;
    }
}

// Private native overlay only. The callback supplies already-filtered numeric
// navigation messages; it never passes pointers, text, HWNDs, or other input.
#[unsafe(no_mangle)]
pub extern "C" fn canopy_menu_trace_queue(kind: u32, a: u32, b: u32, c: u32) {
    if matches!(kind, 8..=10) {
        let _ = std::panic::catch_unwind(|| record(kind as u8, a as i64, b as i64, c as i64, 0));
    }
}
