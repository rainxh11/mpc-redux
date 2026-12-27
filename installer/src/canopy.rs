//! Canopy palette and FontPlan 1.1 roles for setup's GPUI Kit controls.
use super::*;
use crate::gpuikit::{button, input_field, progress, toggle};
use std::borrow::Cow;

pub struct Assets;
impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        let bytes: &'static [u8] = match path {
            "logo.png" => include_bytes!("../../assets/logo.png"),
            "folder" => include_bytes!("../../assets/icons/folder.svg"),
            "install" => include_bytes!("../../assets/icons/download.svg"),
            "check" => include_bytes!("../../assets/icons/check.svg"),
            "warning" => include_bytes!("../../assets/icons/warning.svg"),
            _ => return Ok(None),
        };
        Ok(Some(Cow::Borrowed(bytes)))
    }
    fn list(&self, _: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Theme {
    pub(crate) base: u32,
    pub(crate) panel: u32,
    pub(crate) raised: u32,
    pub(crate) text: u32,
    pub(crate) muted: u32,
    pub(crate) accent: u32,
    pub(crate) ink: u32,
    pub(crate) edge: u32,
    ui: &'static str,
    mono: &'static str,
}
impl Global for Theme {}

pub fn init(cx: &mut App) {
    let fonts = cx.text_system();
    let geist = include_bytes!("../../ui-design-system/FontPlan/fonts/Geist/Geist.ttf");
    let jetbrains = include_bytes!(
        "../../ui-design-system/FontPlan/fonts/JetBrainsMono/JetBrainsMonoNerdFontMono-Regular.ttf"
    );
    let ui = if fonts.add_fonts(vec![Cow::Borrowed(geist)]).is_ok() {
        "Geist"
    } else {
        "Segoe UI"
    };
    let mono = if fonts.add_fonts(vec![Cow::Borrowed(jetbrains)]).is_ok() {
        "JetBrainsMono Nerd Font Mono"
    } else {
        "Consolas"
    };
    let tokens: serde_json::Value =
        serde_json::from_str(include_str!("../../ui-design-system/tokens/themes.json"))
            .expect("theme tokens");
    let color = |role: &str| -> u32 {
        let hex = tokens["canopy"][role].as_str().expect("Canopy role");
        u32::from_str_radix(&hex[1..], 16).expect("Canopy RGB")
    };
    let p = Theme {
        base: color("base"),
        panel: color("panel"),
        raised: color("raised"),
        text: color("text"),
        muted: color("muted"),
        accent: color("accent"),
        ink: color("onAccent"),
        edge: color("edge"),
        ui,
        mono,
    };
    cx.set_global(p);
}

pub(crate) fn icon(path: &'static str, color: u32) -> impl IntoElement {
    svg()
        .path(path)
        .size(px(18.))
        .text_color(rgb(color))
        .flex_none()
}

impl Render for Setup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *cx.global::<Theme>();
        let locked = self.installing || self.installed || self.choosing;
        let heading = if self.installed {
            "MPC-REDUX installed"
        } else if self.installing {
            "Installing MPC-REDUX"
        } else {
            "Install MPC-REDUX"
        };
        let header = div()
            .flex()
            .items_center()
            .gap(px(16.))
            .px(px(24.))
            .py(px(20.))
            .child(img("logo.png").size(px(64.)).object_fit(ObjectFit::Contain))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(22.))
                            .line_height(px(28.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(heading),
                    )
                    .child(
                        div()
                            .text_color(rgb(p.muted))
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .child(format!(
                                "Version {}   ·   Windows x64   ·   {:.1} MiB required",
                                self.manifest.version,
                                self.manifest.total_bytes as f64 / 1048576.
                            )),
                    ),
            );
        let body = div()
            .flex()
            .flex_col()
            .flex_1()
            .p(px(24.))
            .bg(rgb(p.panel))
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Installation folder"),
            )
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .items_center()
                    .mt(px(8.))
                    .mb(px(18.))
                    .child(input_field(&self.destination, locked, p, window, cx))
                    .child(button("browse", "Browse", locked, Setup::browse, cx)),
            )
            .child(toggle(
                "desktop",
                "Create a desktop shortcut",
                self.desktop_shortcut,
                locked,
                |s, v| s.desktop_shortcut = v,
                cx,
            ))
            .child(div().h(px(1.)).bg(rgb(p.text).opacity(0.14)))
            .child(toggle(
                "launch",
                "Launch MPC-REDUX after installation",
                self.launch,
                locked,
                |s, v| s.launch = v,
                cx,
            ));
        let action = if self.installing {
            button(
                "cancel",
                "Cancel",
                self.cancel.load(Ordering::Relaxed),
                |s, _, cx| {
                    s.cancel.store(true, Ordering::Relaxed);
                    s.status = "Canceling…".into();
                    cx.notify();
                },
                cx,
            )
        } else if self.installed {
            button("finish", "Close", false, |_, _, cx| cx.quit(), cx)
        } else {
            button("install", "Install", self.choosing, Setup::start, cx)
        };
        let warning = !self.installing
            && !matches!(
                self.status.as_str(),
                READY | COMPLETE | "Installation canceled."
            );
        let message = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .flex_1()
            .min_w_0()
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(rgb(p.muted))
            .when(warning, |s| s.child(icon("warning", 0xff9292)))
            .when(self.installed && !warning, |s| {
                s.child(icon("check", p.accent))
            })
            .child(div().flex_1().child(self.status.clone()))
            .when(self.installing, |s| {
                s.child(
                    div()
                        .font_family(p.mono)
                        .text_color(rgb(p.accent))
                        .child(format!("{:.0}%", self.progress * 100.)),
                )
            });
        let footer = div()
            .flex()
            .flex_col()
            .px(px(24.))
            .py(px(20.))
            .gap(px(12.))
            .when(self.installing || self.installed, |s| {
                s.child(progress(self.progress, p))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(20.))
                    .child(message)
                    .child(action),
            );
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(p.base))
            .text_color(rgb(p.text))
            .font_family(p.ui)
            .text_size(px(14.))
            .line_height(px(20.))
            .child(header)
            .child(body)
            .child(footer)
    }
}
