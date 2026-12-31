use super::{FAMILIES, MONO, MONO_FALLBACK, Type, UI, UI_FALLBACK};
use gpui::{App, TextSystem, px};
use std::{borrow::Cow, fmt::Write};

const GEIST: &[u8] = include_bytes!("../../../ui-design-system/FontPlan/fonts/Geist/Geist.ttf");
pub const JETBRAINS: &[u8] = include_bytes!(
    "../../../ui-design-system/FontPlan/fonts/JetBrainsMono/JetBrainsMonoNerdFontMono-Regular.ttf"
);
/// The bundled face's legacy family name (name ID 1), used by GDI.
pub const MONO_LEGACY: &str = "JetBrainsMono NFM";

fn families(names: &[String], ui_ok: bool, mono_ok: bool) -> (&'static str, &'static str) {
    let available = |name: &str| names.iter().any(|n| n == name);
    let ui = if ui_ok && available(UI) {
        UI
    } else {
        UI_FALLBACK
    };
    let mono = if mono_ok && available(MONO) {
        MONO
    } else if mono_ok && available(MONO_LEGACY) {
        MONO_LEGACY
    } else {
        MONO_FALLBACK
    };
    (ui, mono)
}

/// Called during app initialization before any window resolves a font. The
/// Windows DirectWrite collection retains both in-memory registrations.
pub fn register(cx: &App) {
    let system = cx.text_system();
    let install = |family: &str, bytes: &'static [u8]| {
        if let Err(err) = system.add_fonts(vec![Cow::Borrowed(bytes)]) {
            eprintln!("MPC-REDUX failed to register {family}. Using a system font. {err:#}");
            return false;
        }
        true
    };
    let ui_ok = install(UI, GEIST);
    let mono_ok = install(MONO, JETBRAINS);
    let _ = FAMILIES.set(families(&system.all_font_names(), ui_ok, mono_ok));
    if let Some(path) = std::env::var_os("CANOPY_FONT_REPORT") {
        if let Err(err) = std::fs::write(path, report(system)) {
            eprintln!("Could not write font report. {err}")
        }
    }
}
fn report(system: &TextSystem) -> String {
    let mut text = String::new();
    for role in [
        Type::Label,
        Type::WindowTitle,
        Type::PageHeading,
        Type::ElapsedTotal,
    ] {
        let face = role.font();
        let id = system.resolve_font(&face);
        let resolved = system.get_font_for_id(id);
        let _ = writeln!(
            text,
            "{role:?} requested {} {} resolved {:?} {id:?}",
            face.family,
            face.weight.0,
            resolved.as_ref().map(|f| (&f.family, f.weight.0))
        );
        for word in if matches!(role, Type::ElapsedTotal) {
            ["11:11", "08:08"]
        } else {
            ["Appearance", "Porcelain"]
        } {
            let width: f32 = word
                .chars()
                .map(|ch| f32::from(system.layout_width(id, px(14.), ch)))
                .sum();
            let _ = writeln!(text, "  {word} advance at 14 DIP = {width}");
        }
    }
    text
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn appearance_registration_failure_only_changes_the_affected_role() {
        let names = [UI.into(), MONO.into(), "JetBrainsMono NFM".into()];
        assert_eq!(families(&names, true, true), (UI, MONO));
        assert_eq!(families(&names, false, true), (UI_FALLBACK, MONO));
        assert_eq!(families(&names, true, false), (UI, MONO_FALLBACK));
        assert_eq!(
            families(&names[2..], true, true),
            (UI_FALLBACK, "JetBrainsMono NFM")
        );
    }
}
