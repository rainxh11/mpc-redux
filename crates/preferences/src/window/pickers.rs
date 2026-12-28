use super::*;
#[path = "wheel.rs"]
mod wheel;
pub use wheel::Wheel;

impl Setting {
    pub(super) fn slider_range(&self) -> Option<(i32, i32)> {
        if !matches!(self.value, Value::Int(_)) {
            return None;
        }
        if self.id == "catalog.general.playlistfont" {
            return Some((100, 200));
        }
        match (self.group.as_str(), self.label.as_str()) {
            ("Mouse › Buttons", "Hold speed multiplier") => Some((2, 8)),
            ("Color correction", "Brightness" | "Contrast" | "Saturation")
            | ("Audio", "Balance") => Some((-100, 100)),
            ("Color correction", "Hue") => Some((-180, 180)),
            ("Audio", "Volume")
            | ("Processing", "Normalization level")
            | ("Interface", "Theme brightness") => Some((0, 100)),
            ("Subtitle colors", _)
            | ("Interface", "Theme red" | "Theme green" | "Theme blue")
            | ("On-screen display", "OSD transparency") => Some((0, 255)),
            ("Subtitle font", "Rotation (degrees)") => Some((0, 359)),
            ("Rendering", "Horizontal position (%)" | "Vertical position (%)") => Some((-10, 110)),
            _ => None,
        }
    }

    pub(super) fn font_picker(&self) -> bool {
        matches!(self.value, Value::Text(_))
            && matches!(self.label.as_str(), "Font family" | "Font")
            && self.page != Page::Hotkeys
    }

    pub(super) fn color_picker(&self) -> bool {
        matches!(self.value, Value::Text(_))
            && (self.label.ends_with(" color")
                || matches!(
                    self.label.as_str(),
                    "OSD gradient start" | "OSD gradient end"
                ))
            && self.page != Page::Hotkeys
    }
}

pub(super) fn parse_rgb(text: &str) -> Option<u32> {
    let digits = text.trim().strip_prefix('#')?;
    (digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(digits, 16).ok())
        .flatten()
}

pub(super) fn swatch(color: u32, t: &Theme) -> Div {
    div()
        .flex_none()
        .size(px(18.))
        .rounded(px(5.))
        .bg(rgb(color))
        .border_1()
        .border_color(rgb(t.text).opacity(0.35))
}

impl Settings {
    pub(super) fn colors(&self, t: &Theme, cx: &Context<Self>) -> Div {
        const COLORS: [u32; 9] = [
            0xffffff, 0x000000, 0xff0000, 0xff8800, 0xffff00, 0x00ff00, 0x00ffff, 0x0088ff,
            0xff00ff,
        ];
        let selected = parse_rgb(&self.value.read(cx).content);
        let view = cx.weak_entity();
        column()
            .items_center()
            .gap(px(10.))
            .child(self.wheel.control(selected, t, move |color, _, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.error = None;
                    this.value
                        .update(cx, |input, cx| input.reset(format!("#{color:06X}"), cx));
                });
            }))
            .child(
                row()
                    .w_full()
                    .max_w(px(280.))
                    .gap(px(3.))
                    .children(COLORS.into_iter().map(|color| {
                        let hex = format!("#{color:06X}");
                        let checked = selected == Some(color);
                        button_base(("swatch", color as usize), hex.clone(), t)
                            .flex_1()
                            .h(px(29.))
                            .aria_selected(checked)
                            .when(checked, |d| d.border_color(rgb(t.accent)))
                            .hover(|d| d.border_color(rgb(t.text)))
                            .child(
                                swatch(color, t)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .w_full()
                                    .h(px(23.))
                                    .when(checked, |d| {
                                        let luma = (color >> 16) * 299
                                            + ((color >> 8) & 255) * 587
                                            + (color & 255) * 114;
                                        d.child(icon(
                                            "check",
                                            16.,
                                            if luma > 140_000 { 0 } else { 0xffffff },
                                        ))
                                    }),
                            )
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.value
                                    .update(cx, |input, cx| input.reset(hex.clone(), cx));
                                this.error = None;
                                w.focus(&this.value.read(cx).focus.clone(), cx);
                            }))
                    })),
            )
    }

    // Draw only the visible range, even on workstations with thousands of fonts.
    pub(super) fn families(&self, t: &Theme, cx: &Context<Self>) -> Div {
        let current = &self.value.read(cx).content;
        let filter = current.trim().to_lowercase();
        let fonts = self.fonts.as_deref().unwrap_or_default();
        let exact = fonts.iter().any(|name| name == current);
        let items: Vec<_> = fonts
            .iter()
            .filter(|name| exact || name.to_lowercase().contains(&filter))
            .map(|name| (name.clone(), name == current))
            .collect();
        let hint = if items.is_empty() {
            "No matching installed font. You can save a family name directly."
        } else {
            "Type to filter installed fonts or enter a family name."
        };
        let t = t.clone();
        let entity = cx.weak_entity();
        column()
            .gap(px(8.))
            .child(editor::support(hint, &t))
            .when(!items.is_empty(), |d| {
                let height = px(items.len().min(5) as f32 * 40.);
                d.child(
                    uniform_list("font-list", items.len(), move |range, _, _| {
                        range
                            .map(|index| {
                                let (name, selected) = &items[index];
                                let name = name.clone();
                                let entity = entity.clone();
                                button(("family", index), format!("Use {name}"), &t)
                                    .w_full()
                                    .h(px(40.))
                                    .px(px(8.))
                                    .gap(px(8.))
                                    .aria_selected(*selected)
                                    .when(*selected, |d| d.bg(rgb(t.accent).opacity(0.16)))
                                    .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                                    .when(*selected, |d| d.child(icon("check", 16., t.accent)))
                                    .on_click(move |_, w, cx| {
                                        let _ = entity.update(cx, |this, cx| {
                                            this.value
                                                .update(cx, |v, cx| v.reset(name.clone(), cx));
                                            w.focus(&this.value.read(cx).focus.clone(), cx);
                                        });
                                    })
                            })
                            .collect()
                    })
                    .track_scroll(&self.font_scroll)
                    .h(height),
                )
            })
    }
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::{Page, Setting, Settings, Snapshot, Store, Value};
    use gpui::{
        AppContext, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px, size,
    };

    #[test]
    fn wheel_edits_a_draft_and_saves_dragged_color_from_the_popup() {
        use crate::appearance::{click, option, show_store};
        let data = Snapshot {
            options: vec![option(
                Page::Subtitles,
                "Subtitle colors",
                "Primary color",
                Value::Text("#FFFFFF".into()),
            )],
            ..Snapshot::default()
        };
        let (_dir, store, mut cx) = show_store(|path| Store::new(path, data, |_, _| Ok(())));
        click(&mut cx, "Subtitles");
        click(&mut cx, "Primary color · #FFFFFF");
        cx.update(|w, cx| w.draw(cx).clear(cx));
        let center = cx.debug_bounds("Color wheel").unwrap().center();
        let cyan = center + point(px(0.), px(92.));
        cx.simulate_click(cyan, Modifiers::default());
        cx.simulate_mouse_down(center, MouseButton::Left, Modifiers::default());
        let corner = center + point(px(74.), px(-74.));
        cx.simulate_mouse_move(corner, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(corner, MouseButton::Left, Modifiers::default());
        let saved = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| store.read(cx).snapshot().options[0].value.clone())
        };
        assert_eq!(saved(&mut cx), Value::Text("#FFFFFF".into()));
        click(&mut cx, "Save");
        assert_eq!(saved(&mut cx), Value::Text("#00FFFF".into()));
    }

    #[test]
    fn installed_fonts_are_filtered_and_selected_from_a_virtual_list() {
        let mut app = TestAppContext::single();
        let dir = tempfile::tempdir().unwrap();
        let data = Snapshot {
            options: vec![Setting {
                page: Page::Subtitles,
                group: "Subtitle font".into(),
                label: "Font family".into(),
                description: String::new(),
                value: Value::Text("Family 0".into()),
                default: Value::Text("Family 0".into()),
                id: "family".into(),
                choices: vec![],
                unavailable: None,
            }],
            ..Snapshot::default()
        };
        let store = app.update(|cx| {
            cx.new(|_| Store::new(dir.path().join("prefs.json"), data, |_, _| Ok(())))
        });
        let (_, cx) = app.add_window_view(|w, cx| {
            let mut ui = Settings::new(store.clone(), Page::Subtitles, w, cx);
            ui.fonts = Some((0..750).map(|i| format!("Family {i}")).collect());
            ui
        });
        cx.simulate_resize(size(px(660.), px(800.)));
        let click = |cx: &mut VisualTestContext, label| {
            cx.update(|w, cx| w.draw(cx).clear(cx));
            let bounds = cx
                .debug_bounds(label)
                .unwrap_or_else(|| panic!("Missing {label}"));
            cx.simulate_click(bounds.center(), Modifiers::default());
        };
        click(cx, "Font family · Family 0");
        cx.simulate_keystrokes("7 4 2");
        click(cx, "Use Family 742");
        click(cx, "Save");
        assert_eq!(
            cx.update(|_, cx| store.read(cx).snapshot().options[0].value.clone()),
            Value::Text("Family 742".into())
        );
    }
}
