//! Session preview state is distinct from persisted smart-seek preference.
use std::cell::Cell;
unsafe extern "C" {
    fn redux_settings_timeline_pair(previews: i32, markers: i32, out: *mut i32, len: usize) -> i32;
    fn redux_settings_timeline_session(
        event: i32,
        configured: i32,
        eligible: i32,
        current: i32,
    ) -> i32;
}
thread_local! { static PREVIEW: Cell<i32> = const { Cell::new(0) }; }
fn transition(event: i32, eligible: bool) -> i32 {
    let configured = super::get("fSmartSeek", 0);
    PREVIEW.with(|current| unsafe {
        redux_settings_timeline_session(event, configured, i32::from(eligible), current.get())
    })
}
/// Initialize or reinitialize a source's preview visibility after eligibility is known.
pub fn preview_reset(eligible: bool) -> bool {
    let value = transition(0, eligible);
    PREVIEW.set(value.max(0));
    value == 1
}
/// Toggle the temporary preview state without changing stored preferences.
pub fn preview_toggle(eligible: bool) -> Option<bool> {
    let value = transition(1, eligible);
    if value < 0 {
        return None;
    }
    PREVIEW.set(value);
    Some(value == 1)
}
/// Query the temporary state, gated by the current preference and eligibility.
pub fn preview_visible(eligible: bool) -> bool {
    transition(2, eligible) == 1
}
/// Clear the temporary state when a source closes.
pub fn preview_clear() {
    PREVIEW.set(0);
}
/// Normalize both preference values using Blood policy.
pub(super) fn normalize_pair(previews: i32, markers: i32) -> [i32; 2] {
    let mut pair = [0; 2];
    let ok =
        unsafe { redux_settings_timeline_pair(previews, markers, pair.as_mut_ptr(), pair.len()) };
    assert_eq!(ok, 1, "invalid internal timeline pair");
    pair
}
