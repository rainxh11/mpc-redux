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

/// Return UTF-8 byte ranges for GPUI and millisecond offsets for the seek API.
pub(crate) fn description_links(text: &str, duration: i64) -> Vec<(std::ops::Range<usize>, u64)> {
    let mut links = Vec::new();
    let mut offset = 0;
    for word in text.split_inclusive(char::is_whitespace) {
        let start = offset;
        offset += word.len();
        if word.contains("://") || !word.contains(':') {
            continue;
        }
        let mut cursor = 0;
        while let Some(n) = word[cursor..].find(|c: char| c.is_ascii_digit()) {
            let i = cursor + n;
            cursor = i + word[i..]
                .bytes()
                .take_while(|b| b.is_ascii_digit() || *b == b':')
                .count();
            let token = word[i..cursor].trim_end_matches(':');
            let adjacent = |c: char| c.is_alphanumeric() || c == '_';
            if word[..i].ends_with(adjacent) || word[cursor..].starts_with(adjacent) {
                continue;
            }
            let mut parts = token.split(':');
            let Some(first) = parts.next().and_then(|s| s.parse::<u32>().ok()) else {
                continue;
            };
            let subunit = |s: &str| {
                (s.len() == 2)
                    .then(|| s.parse::<u32>().ok())
                    .flatten()
                    .filter(|&x| x < 60)
            };
            let Some(second) = parts.next().and_then(subunit) else {
                continue;
            };
            let mut seconds = u64::from(first) * 60 + u64::from(second);
            if let Some(last) = parts.next() {
                let Some(last) = subunit(last) else { continue };
                seconds = seconds * 60 + u64::from(last);
            }
            let ms = seconds * 1000;
            if parts.next().is_none() && ms < duration.max(0) as u64 {
                links.push((start + i..start + i + token.len(), ms));
            }
        }
    }
    links
}

#[cfg(test)]
mod tests {
    use super::{parse_time, timestamp};

    #[test]
    fn description_timestamps_preserve_unicode_offsets_and_respect_duration() {
        let text = "📈 0:00 Intro\n[1:53] résumé (3:03–4:14) 1:02:03 62:03";
        let actual = super::description_links(text, 4_000_000)
            .into_iter()
            .map(|(range, ms)| (&text[range], ms))
            .collect::<Vec<_>>();
        assert_eq!(
            actual,
            [
                ("0:00", 0),
                ("1:53", 113000),
                ("3:03", 183000),
                ("4:14", 254000),
                ("1:02:03", 3723000),
                ("62:03", 3723000)
            ]
        );
        let invalid = "https://example.org/1:23 v2:34 3:01a 4:60 2:1 1:60:00 4:00 1:00:00:01 9999999999999:00";
        assert!(super::description_links(invalid, 240_000).is_empty());
    }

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
