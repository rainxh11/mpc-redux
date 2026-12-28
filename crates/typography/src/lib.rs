//! Canopy 1.1 text roles, in logical pixels. Native subtitle fonts are independent.
use gpui::{Font, FontFeatures, FontWeight, Styled, TextRun, Window, font, px};
use std::sync::OnceLock;
pub mod fonts;

pub const UI: &str = "Geist";
pub const MONO: &str = "JetBrainsMono Nerd Font Mono";
const UI_FALLBACK: &str = ".SystemUIFont";
const MONO_FALLBACK: &str = "Consolas";
static FAMILIES: OnceLock<(&str, &str)> = OnceLock::new();

#[derive(Clone, Copy, Debug)]
pub enum Type {
    PageHeading,
    WindowTitle,
    GroupHeading,
    Navigation,
    Button,
    Label,
    PaletteName,
    Help,
    Tooltip,
    ElapsedTotal,
    PreviewTime,
    ChapterTime,
    Speed,
    Percentage,
}
impl Type {
    fn metrics(self) -> (f32, f32, FontWeight) {
        use Type::*;
        match self {
            PageHeading => (22., 28., FontWeight::SEMIBOLD),
            WindowTitle => (16., 22., FontWeight::MEDIUM),
            GroupHeading => (15., 20., FontWeight::SEMIBOLD),
            Navigation | Button => (14., 20., FontWeight::MEDIUM),
            Label | PaletteName | ElapsedTotal => (14., 20., FontWeight::NORMAL),
            Help | PreviewTime | ChapterTime | Speed | Percentage => (13., 18., FontWeight::NORMAL),
            Tooltip => (12., 16., FontWeight::MEDIUM),
        }
    }
    fn scaled_size(self, scale: f32) -> (f32, f32) {
        let (size, line, _) = self.metrics();
        (size * scale, line * scale)
    }
    fn numeric(self) -> bool {
        matches!(
            self,
            Self::ElapsedTotal
                | Self::PreviewTime
                | Self::ChapterTime
                | Self::Speed
                | Self::Percentage
        )
    }
    pub fn font(self) -> Font {
        let &(ui, mono) = FAMILIES.get().unwrap_or(&(UI, MONO));
        let mut face = font(if self.numeric() { mono } else { ui });
        face.weight = self.metrics().2;
        if self.numeric() {
            face.features = FontFeatures::disable_ligatures();
        }
        face
    }
    pub fn width(self, window: &Window, text: &str) -> f32 {
        let run = TextRun {
            len: text.len(),
            font: self.font(),
            color: gpui::white(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        window
            .text_system()
            .shape_line(text.to_owned().into(), px(self.metrics().0), &[run], None)
            .width
            .into()
    }
}
pub trait Typeset: Styled {
    fn typeset(self, role: Type) -> Self {
        self.typeset_scaled(role, 1.)
    }
    fn typeset_scaled(self, role: Type, scale: f32) -> Self {
        let (size, line) = role.scaled_size(scale);
        self.font(role.font())
            .text_size(px(size))
            .line_height(px(line))
    }
}
impl<T: Styled> Typeset for T {}

pub fn clock(ms: u64, duration: u64) -> String {
    let t = ms / 1000;
    if duration.max(ms) >= 3_600_000 {
        let width = (duration / 3_600_000).to_string().len().max(2);
        format!("{:0width$}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    } else {
        format!("{:02}:{:02}", t / 60, t % 60)
    }
}

pub fn pair(ms: u64, duration: Option<u64>, live: bool) -> String {
    status_time(ms, duration, live, true, false)
}

/// MPC-BE only pads a zero hour when the file itself is at least an hour
/// long. Remaining time counts down from duration and uses a minus prefix.
pub fn status_time(
    ms: u64,
    duration: Option<u64>,
    live: bool,
    zero_hours: bool,
    remaining: bool,
) -> String {
    status_time_precise(ms, duration, live, zero_hours, remaining, false)
}

pub fn status_time_precise(
    ms: u64,
    duration: Option<u64>,
    live: bool,
    zero_hours: bool,
    remaining: bool,
    milliseconds: bool,
) -> String {
    let stamp = |time, width_hint| {
        let mut value = clock(time, width_hint);
        if milliseconds {
            use std::fmt::Write;
            write!(value, ".{:03}", time % 1000).unwrap();
        }
        value
    };
    match duration {
        Some(d) if d > 0 => {
            let position = if remaining {
                d.saturating_sub(ms)
            } else {
                ms.min(d)
            };
            let prefix = if remaining { "- " } else { "" };
            let now = stamp(position, if zero_hours { d } else { position });
            format!("{prefix}{now} / {}", stamp(d, d))
        }
        _ if live => "LIVE".into(),
        _ => format!("{} / --:--", stamp(ms, ms)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn precise_playback_time_preserves_fractional_countdown_and_hours() {
        let stamp =
            |ms, d, pad, remaining| status_time_precise(ms, Some(d), false, pad, remaining, true);
        assert_eq!(stamp(1_002, 9_750, true, false), "00:01.002 / 00:09.750");
        assert_eq!(stamp(1_998, 9_007, false, true), "- 00:07.009 / 00:09.007");
        assert_eq!(
            stamp(1, 3_600_000, true, true),
            "- 00:59:59.999 / 01:00:00.000"
        );
        assert_eq!(
            stamp(1, 3_600_000, false, true),
            "- 59:59.999 / 01:00:00.000"
        );
        assert_eq!(stamp(9_050, 9_000, true, true), "- 00:00.000 / 00:09.000");
        assert_eq!(
            status_time_precise(12, None, false, true, true, true),
            "00:00.012 / --:--"
        );
        assert_eq!(
            status_time_precise(12, None, true, false, false, true),
            "LIVE"
        );
    }
    #[test]
    fn playlist_sizes_scale_font_and_line_height() {
        assert_eq!(Type::Label.scaled_size(1.), (14., 20.));
        assert_eq!(Type::Label.scaled_size(1.5), (21., 30.));
        assert_eq!(Type::ChapterTime.scaled_size(1.5), (19.5, 27.));
        assert_eq!(Type::ChapterTime.scaled_size(2.), (26., 36.));
    }
    #[test]
    fn timeline_fontplan_fixtures() {
        for (elapsed, duration, expected) in [
            (797999, 2068000, "13:17 / 34:28"),
            (3599999, 3599999, "59:59 / 59:59"),
            (1000, 3600000, "00:00:01 / 01:00:00"),
            (360000000, 360000000, "100:00:00 / 100:00:00"),
            (7000, 5000, "00:05 / 00:05"),
        ] {
            assert_eq!(pair(elapsed, Some(duration), false), expected);
        }
        assert_eq!(pair(0, None, false), "00:00 / --:--");
        assert_eq!(pair(7000, None, true), "LIVE");
        assert_eq!(clock(1_241_000, 2_068_000), "20:41");
    }
    #[test]
    fn appearance_roles_match_design_tokens() {
        use Type::*;
        let tokens: serde_json::Value = serde_json::from_str(include_str!(
            "../../../ui-design-system/FontPlan/tokens/typography.json"
        ))
        .unwrap();
        for role in [
            PageHeading,
            WindowTitle,
            GroupHeading,
            Navigation,
            Button,
            Label,
            PaletteName,
            Help,
            Tooltip,
            ElapsedTotal,
            PreviewTime,
            ChapterTime,
            Speed,
            Percentage,
        ] {
            let mut name = format!("{role:?}");
            name[..1].make_ascii_lowercase();
            let expected = &tokens["roles"][name.as_str()];
            let (size, line, weight) = role.metrics();
            assert_eq!(expected["size"], size as u32);
            assert_eq!(expected["lineHeight"], line as u32);
            assert_eq!(expected["weight"], weight.0 as u32);
            assert_eq!(
                expected["family"],
                if role.numeric() { "time" } else { "ui" }
            );
        }
    }
}
