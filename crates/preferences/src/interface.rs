use super::{Appearance, Theme};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorMode {
    Light,
    Dark,
    #[default]
    System,
}

impl ColorMode {
    pub fn is_light(self, system: gpui::WindowAppearance) -> bool {
        self.light(matches!(
            system,
            gpui::WindowAppearance::Light | gpui::WindowAppearance::VibrantLight
        ))
    }

    fn light(self, system_light: bool) -> bool {
        match self {
            Self::System => system_light,
            Self::Dark => false,
            Self::Light => true,
        }
    }
}

/// Compact native snapshot, also available before the full Settings catalog
/// has been requested. Keep this layout in sync with mpc_interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct InterfaceStyle {
    pub dark: i32,
    pub menus: i32,
    pub title: i32,
    pub dialogs: i32,
    pub brightness: i32,
    pub red: i32,
    pub green: i32,
    pub blue: i32,
    pub face: u32,
    pub outline: u32,
}

impl Default for InterfaceStyle {
    fn default() -> Self {
        Self {
            dark: 1,
            menus: 1,
            title: 1,
            dialogs: 1,
            brightness: 15,
            red: 255,
            green: 255,
            blue: 255,
            face: 0xffffff,
            outline: 0x868686,
        }
    }
}

pub struct InterfaceThemes {
    pub player: Theme,
    pub menu: Theme,
    pub dialog: Theme,
    pub light_title: Option<(u32, u32)>,
    pub icon_face: Option<u32>,
    pub icon_outline: Option<u32>,
}

impl InterfaceStyle {
    // MPC-BE adds brightness before applying each channel multiplier. Center
    // the scale on its defaults so an untouched palette keeps its exact tokens.
    fn tint(self, rgb: u32, dialog: bool) -> u32 {
        let offset = self.brightness.clamp(0, 100) - 15;
        let channel = |shift: u32, gain: i32| {
            let component = ((rgb >> shift) & 255) as i32;
            // DarkTheme::DialogThemeRGB keeps the controls distinguishable
            // when a profile turns down all three channels.
            let gain = gain.clamp(if dialog { 50 } else { 0 }, 255);
            (((component + offset).max(0) * gain + 127) / 255).min(255) as u32
        };
        channel(16, self.red) << 16 | channel(8, self.green) << 8 | channel(0, self.blue)
    }

    fn surface(self, base: &Theme, dialog: bool) -> Theme {
        let mut t = base.clone();
        if !base.light {
            t.base = self.tint(base.base, dialog);
            t.panel = self.tint(base.panel, dialog);
            t.raised = self.tint(base.raised, dialog);
            t.scrim = self.tint(base.scrim, dialog);
        }
        t
    }

    pub(super) fn resolve(self, prefs: &Appearance, system_light: bool) -> InterfaceThemes {
        // Imported MPC profiles often have DarkDialogs off. Only honor
        // the old per-surface switches when the user explicitly opts in.
        let overrides = prefs.use_interface_overrides;
        let dark = !prefs.color_mode.light(system_light) && (!overrides || self.dark != 0);
        let light = Theme::palette(&prefs.palette, true);
        let selected = Theme::palette(&prefs.palette, !dark);
        let player = self.surface(selected, false);
        let menu = if overrides && self.menus == 0 {
            light.clone()
        } else {
            player.clone()
        };
        let dialog = self.surface(
            if overrides && self.dialogs == 0 {
                light
            } else {
                selected
            },
            true,
        );
        let defaults = Self::default();
        InterfaceThemes {
            player,
            menu,
            dialog,
            light_title: (!dark || (overrides && self.title == 0))
                .then_some((light.panel, light.text)),
            icon_face: (dark && self.face != defaults.face).then_some(self.face),
            icon_outline: (dark && self.outline != defaults.outline).then_some(self.outline),
        }
    }
}
