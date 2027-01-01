//! Conversion between the settings profile and the real input adapter.
unsafe extern "C" {
    fn redux_settings_mouse_valid(values: *const i32, len: usize) -> i32;
}
pub fn defaults() -> Vec<i32> {
    from_config(crate::input::MouseConfig::default())
}
pub fn from_config(c: crate::input::MouseConfig) -> Vec<i32> {
    let mut v = vec![
        c.left,
        c.double,
        c.right,
        c.easy_move as i32,
        c.recent as i32,
        c.hold as i32,
        c.hold_multiplier,
        c.hold_delay_ms as i32,
    ];
    for row in c.bindings {
        v.extend(row);
    }
    v
}
pub fn valid(v: &[i32]) -> bool {
    unsafe { redux_settings_mouse_valid(v.as_ptr(), v.len()) != 0 }
}
pub fn apply(v: &[i32]) -> bool {
    if !valid(v) {
        return false;
    }
    let mut c = crate::input::MouseConfig::default();
    c.left = v[0];
    c.double = v[1];
    c.right = v[2];
    c.easy_move = v[3] != 0;
    c.recent = v[4] != 0;
    c.hold = v[5] != 0;
    c.hold_multiplier = v[6];
    c.hold_delay_ms = v[7] as u64;
    for row in 0..7 {
        for col in 0..4 {
            c.bindings[row][col] = v[8 + row * 4 + col];
        }
    }
    crate::input::set_mouse_config(c)
}
pub fn parse(text: &str) -> Option<Vec<i32>> {
    let values = text
        .split(',')
        .map(str::parse::<i32>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    valid(&values).then_some(values)
}
pub fn index(id: &str) -> Option<usize> {
    match id {
        "mouse.left" => Some(0),
        "mouse.double" => Some(1),
        "mouse.right" => Some(2),
        "mouse.easy_move" => Some(3),
        "mouse.recent" => Some(4),
        "mouse.hold" => Some(5),
        "mouse.hold_multiplier" => Some(6),
        "mouse.hold_delay" => Some(7),
        _ => {
            let (row, col) = id.strip_prefix("mouse.binding.")?.split_once('.')?;
            let row = row.parse::<usize>().ok()?;
            let col = col.parse::<usize>().ok()?;
            (row < 7 && col < 4).then_some(8 + row * 4 + col)
        }
    }
}
pub fn identity(i: usize) -> (String, String, i32) {
    const IDS: [&str; 8] = [
        "mouse.left",
        "mouse.double",
        "mouse.right",
        "mouse.easy_move",
        "mouse.recent",
        "mouse.hold",
        "mouse.hold_multiplier",
        "mouse.hold_delay",
    ];
    const LABELS: [&str; 8] = [
        "Left click",
        "Double click",
        "Right click",
        "Drag video to move window",
        "Recent files gesture",
        "Hold for faster playback",
        "Hold speed multiplier",
        "Hold delay (ms)",
    ];
    if i < 8 {
        return (
            IDS[i].into(),
            LABELS[i].into(),
            if i < 3 {
                2
            } else if i < 6 {
                0
            } else {
                1
            },
        );
    }
    let r = (i - 8) / 4;
    let c = (i - 8) % 4;
    let names = [
        "Middle button",
        "X1 button",
        "X2 button",
        "Wheel up",
        "Wheel down",
        "Wheel left",
        "Wheel right",
    ];
    let mods = ["normal", "Control", "Shift", "right button"];
    (
        format!("mouse.binding.{r}.{c}"),
        format!("{} · {}", names[r], mods[c]),
        2,
    )
}
