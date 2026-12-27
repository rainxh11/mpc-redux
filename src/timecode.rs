pub(crate) fn timestamp(ms: i64) -> String {
    let sign = if ms < 0 { "-" } else { "" };
    let n = ms.unsigned_abs();
    format!(
        "{sign}{:02}:{:02}:{:02}.{:03}",
        n / 3_600_000,
        n / 60_000 % 60,
        n / 1000 % 60,
        n % 1000
    )
}

// Accept both SRT commas and period-delimited fractions. Preserve a minus
// sign even when the hours component is zero.
pub(crate) fn parse_time(value: &str) -> Option<i32> {
    let value = value.trim();
    let (sign, value) = value.strip_prefix('-').map_or((1i64, value), |s| (-1, s));
    let (whole, fraction) = value.split_once(['.', ',']).unwrap_or((value, ""));
    let component = |s: &str| {
        if !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse::<u32>().ok().map(i64::from)
    };
    let millis = match fraction.len() {
        0 if whole == value => 0,
        1..=3 => component(fraction)? * 10i64.pow(3 - fraction.len() as u32),
        _ => return None,
    };
    let mut parts = whole.rsplit(':');
    let seconds = component(parts.next()?)?;
    let minutes = component(parts.next()?)?;
    let hours = component(parts.next().unwrap_or("0"))?;
    if seconds >= 60 || minutes >= 60 || parts.next().is_some() {
        return None;
    }
    i32::try_from(sign * (((hours * 60 + minutes) * 60 + seconds) * 1000 + millis)).ok()
}

#[cfg(test)]
mod tests {
    use super::{parse_time, timestamp};

    #[test]
    fn cue_times_round_trip_and_reject_overflow() {
        for n in [i32::MIN, -1250, -1, 0, 42, 3_600_000, i32::MAX] {
            assert_eq!(parse_time(&timestamp(n.into())), Some(n));
        }
        assert_eq!(parse_time("01:02,34"), Some(62_340));
        for invalid in [
            "",
            "12",
            "1:60",
            "60:00.00",
            "00:00.",
            "1:02.0000",
            "00:00:0a",
            "596:31:23.648",
        ] {
            assert_eq!(parse_time(invalid), None);
        }
    }
}
