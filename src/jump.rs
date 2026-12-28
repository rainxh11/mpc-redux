//! MPC-BE "Go To" inputs, converted to DirectShow REFERENCE_TIME.
#[derive(Default)]
pub(crate) struct Jump {
    pub position: i64,
    pub duration: i64,
    pub rate: f64,
    pub error: Option<&'static str>,
}

impl Jump {
    pub fn initial(&self, frames: bool) -> String {
        if !frames {
            let ms = self.position / 10_000;
            let clock = format!(
                "{:02}:{:02}.{:03}",
                ms / 60_000 % 60,
                ms / 1000 % 60,
                ms % 1000
            );
            if self.duration >= 36_000_000_000 {
                return format!("{:02}:{clock}", ms / 3_600_000);
            }
            return clock;
        }
        if self.rate <= 0. {
            return String::new();
        }
        let frame = (self.position as f64 * self.rate / 10_000_000.).floor();
        format!("{frame:.0}, {:.3}", self.rate)
    }

    pub fn target(&self, input: &str, frames: bool) -> Result<i64, &'static str> {
        let ticks = if frames {
            let (number, rate) = input.trim().split_once(',').unwrap_or((input, ""));
            let frame = number
                .trim()
                .parse::<u32>()
                .map_err(|_| "Enter a frame number.")?;
            let rate = if rate.trim().is_empty() {
                self.rate
            } else {
                rate.trim().parse().unwrap_or(0.)
            };
            if !rate.is_finite() || rate <= 0. {
                return Err("Enter a positive frame rate after the comma.");
            }
            (10_000_000. * f64::from(frame) / rate).ceil() as i64
        } else {
            let time = crate::timecode::parse_time(input)
                .filter(|t| *t >= 0)
                .ok_or("Use mm:ss.mmm or hh:mm:ss.mmm.")?;
            i64::from(time) * 10_000
        };
        if ticks > self.duration {
            Err("That position is past the end of this file.")
        } else {
            Ok(ticks)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frame_position_keeps_directshow_precision_and_detected_rate() {
        let jump = Jump {
            position: 10_000_000,
            duration: 600_000_000,
            rate: 24.,
            error: None,
        };
        assert_eq!(jump.initial(true), "24, 24.000");
        assert_eq!(jump.target("1", true), Ok(416_667));
        assert_eq!(jump.target("1500, 25", true), Ok(600_000_000));
        for bad in ["1501,25", "1, NaN", "7,inf", "-1", "2,-1", "1,0", "1 25"] {
            assert!(jump.target(bad, true).is_err());
        }
    }
    #[test]
    fn zero_range_only_accepts_the_start() {
        let jump = Jump::default();
        assert_eq!(jump.target("00:00.000", false), Ok(0));
        assert_eq!(jump.target("0, 25", true), Ok(0));
        assert!(jump.target("00:00.001", false).is_err());
        assert!(jump.target("1, 25", true).is_err());
    }

    #[test]
    fn time_respects_duration_and_format() {
        let mut jump = Jump {
            position: 12_340_000,
            duration: 35_999_999_999,
            ..Default::default()
        };
        assert_eq!(jump.initial(false), "00:01.234");
        assert_eq!(jump.target("00:01.234", false), Ok(jump.position));
        assert!(jump.target("01:00:00", false).is_err());
        assert!(jump.target("-00:01", false).is_err());
        assert!(jump.target("1", true).is_err());
        jump.duration += 1;
        assert_eq!(jump.initial(false), "00:00:01.234");
        assert_eq!(jump.target("01:00:00", false), Ok(jump.duration));
    }
}
