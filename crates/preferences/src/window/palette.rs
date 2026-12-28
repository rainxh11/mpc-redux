use super::*;
use crate::ColorMode;

const MODES: [(ColorMode, &str); 3] = [
    (ColorMode::Light, "Light"),
    (ColorMode::Dark, "Dark"),
    (ColorMode::System, "System"),
];
const PREVIEW_HEIGHT: f32 = 94.;
const PREVIEW_RADIUS: f32 = 13.;
const PREVIEW_BORDER: f32 = 2.;

fn preview_surface(t: &Theme, split: bool, right: bool) -> Div {
    // GPUI clips children to rectangular bounds. Round each painted layer
    // against the inside of the border, leaving the System seam square.
    let radius = px(PREVIEW_RADIUS - PREVIEW_BORDER);
    let right_edge = !split || right;
    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .when(!right, |d| d.rounded_l(radius))
        .when(right_edge, |d| d.rounded_r(radius))
        .bg(rgb(t.base).blend(rgb(t.accent).opacity(0.17)))
        .child(
            div()
                .size_full()
                .pt(px(23.))
                .when(!right, |d| d.pl(relative(if split { 0.24 } else { 0.22 })))
                .child(
                    div()
                        .size_full()
                        .bg(rgb(t.panel))
                        .border_t_1()
                        .border_color(rgb(t.edge).opacity(0.55))
                        .when(!right, |d| d.border_l_1().rounded_tl(px(9.)))
                        .when(right_edge, |d| d.rounded_br(radius))
                        .pt(px(6.))
                        .when(split, |d| d.text_center())
                        .when(!split, |d| d.pl(px(11.)))
                        .text_color(rgb(t.text))
                        .typeset(Type::WindowTitle)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Aa"),
                ),
        )
}

fn preview(mode: ColorMode, palette: &str, checked: bool, t: &Theme) -> Div {
    let split = mode == ColorMode::System;
    row()
        .relative()
        .w_full()
        .h(px(PREVIEW_HEIGHT))
        .flex_none()
        .rounded(px(PREVIEW_RADIUS))
        .overflow_hidden()
        .border(px(PREVIEW_BORDER))
        .border_color(
            rgb(if checked { t.accent } else { t.edge }).opacity(if checked { 1. } else { 0.45 }),
        )
        .when(mode != ColorMode::Light, |d| {
            d.child(preview_surface(
                Theme::palette(palette, false),
                split,
                false,
            ))
        })
        .when(mode != ColorMode::Dark, |d| {
            d.child(preview_surface(Theme::palette(palette, true), split, split))
        })
        .when(checked, |d| {
            d.child(
                row()
                    .absolute()
                    .bottom(px(7.))
                    .right(px(7.))
                    .size(px(22.))
                    .rounded_full()
                    .justify_center()
                    .bg(rgb(t.accent))
                    .child(icon("check", 14., t.on_accent)),
            )
        })
}

#[derive(Clone, Copy)]
enum Toggle {
    Markers,
    Previews,
    Motion,
    Transparency,
    Overrides,
}

impl Settings {
    // Keep previews out of the native profile until the editor accepts the
    // value. The same store drives the player, menus and modeless dialogs.
    pub(super) fn interface_draft(
        &self,
        id: &str,
        text: &str,
        cx: &App,
    ) -> Option<crate::InterfaceStyle> {
        let mut style = self.store.read(cx).snapshot().interface;
        let number = |max: i32| {
            text.trim()
                .parse::<i32>()
                .ok()
                .filter(|v| (0..=max).contains(v))
        };
        match id {
            "catalog.general.brightness" => style.brightness = number(100)?,
            "catalog.general.red" => style.red = number(255)?,
            "catalog.general.green" => style.green = number(255)?,
            "catalog.general.blue" => style.blue = number(255)?,
            "catalog.general.face" => style.face = pickers::parse_rgb(text)?,
            "catalog.general.outline" => style.outline = pickers::parse_rgb(text)?,
            _ => return None,
        }
        Some(style)
    }

    pub(super) fn clear_interface_preview(&self, cx: &mut App) {
        if self.store.read(cx).interface_preview.is_some() {
            self.store.update(cx, |s, cx| s.preview_interface(None, cx));
        }
    }

    fn change_appearance(&mut self, update: impl FnOnce(&mut Appearance), cx: &mut Context<Self>) {
        self.store.update(cx, |store, cx| {
            let before = store.prefs.appearance.clone();
            update(&mut store.prefs.appearance);
            if before != store.prefs.appearance {
                store.changed(cx);
            }
        });
    }

    pub(crate) fn set_slider(&mut self, value: i32, cx: &mut Context<Self>) {
        if self.mode == Mode::Browse {
            self.change_appearance(|a| a.acrylic_opacity = value as f32 / 100., cx);
        } else if matches!(&self.mode, Mode::Edit(s) if s.slider_range().is_some()) {
            self.value
                .update(cx, |v, cx| v.reset(value.to_string(), cx));
            self.error = None;
        }
    }

    fn choose(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.palette, cx);
        self.change_appearance(|a| a.palette.clone_from(&THEMES[index].id), cx);
    }

    fn choose_mode(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        w.focus(&self.color_mode, cx);
        self.change_appearance(
            |a| {
                a.color_mode = MODES[index].0;
                a.use_interface_overrides = false;
            },
            cx,
        );
    }

    fn modes(&self, t: &Theme, a: &Appearance, cx: &Context<Self>) -> Div {
        let selected = MODES
            .iter()
            .position(|(mode, _)| *mode == a.color_mode)
            .unwrap();
        column()
            .gap(px(10.))
            .child(group_heading("Color mode", t))
            .child(
                row()
                    .id("color-modes")
                    .role(Role::RadioGroup)
                    .track_focus(&self.color_mode)
                    .aria_label("Color mode")
                    .aria_value(MODES[selected].1)
                    .rounded(px(12.))
                    .gap(px(12.))
                    .focus_visible(|s| s.bg(rgb(t.accent).opacity(0.12)))
                    .on_key_down(cx.listener(move |this, e: &KeyDownEvent, w, cx| {
                        let index = match e.keystroke.key.as_str() {
                            "left" | "up" => (selected + MODES.len() - 1) % MODES.len(),
                            "right" | "down" => (selected + 1) % MODES.len(),
                            "home" => 0,
                            "end" => MODES.len() - 1,
                            "enter" | "space" => selected,
                            _ => return,
                        };
                        this.choose_mode(index, w, cx);
                        this.active_scroll(cx).set_offset(point(px(0.), px(0.)));
                        cx.stop_propagation();
                    }))
                    .children(MODES.into_iter().enumerate().map(|(index, (mode, label))| {
                        let checked = selected == index;
                        column()
                            .id(("color-mode", index))
                            .debug_selector(move || format!("Color mode {label}"))
                            .role(Role::RadioButton)
                            .aria_label(label)
                            .aria_selected(checked)
                            .aria_toggled(checked.into())
                            .flex_1()
                            .min_w_0()
                            .gap(px(6.))
                            .cursor_pointer()
                            .text_color(rgb(if checked { t.accent } else { t.text }))
                            .hover(|s| s.text_color(rgb(t.accent)))
                            .child(preview(mode, &a.palette, checked, t))
                            .child(
                                div()
                                    .typeset(Type::PaletteName)
                                    .when(checked, |d| d.font_weight(FontWeight::SEMIBOLD))
                                    .child(label),
                            )
                            .on_click(
                                cx.listener(move |this, _, w, cx| this.choose_mode(index, w, cx)),
                            )
                    })),
            )
    }

    fn palettes(
        &self,
        t: &Theme,
        a: &Appearance,
        single: bool,
        show_modes: bool,
        cx: &Context<Self>,
    ) -> Div {
        let selected = THEMES.iter().position(|p| p.id == a.palette).unwrap_or(0);
        let columns = if single { 1 } else { 2 };
        let grid = column()
            .id("palettes")
            .track_focus(&self.palette)
            .role(Role::RadioGroup)
            .aria_label("Color palette")
            .aria_value(THEMES[selected].name.clone())
            .gap(px(10.))
            .rounded(px(10.))
            .focus_visible(|s| s.bg(rgb(t.accent).opacity(0.08)))
            .on_key_down(cx.listener(move |this, e: &KeyDownEvent, window, cx| {
                let last = THEMES.len() - 1;
                let index = match e.keystroke.key.as_str() {
                    "home" => 0,
                    "end" => last,
                    "left" => selected.saturating_sub(1),
                    "right" => (selected + 1).min(last),
                    "up" => selected.saturating_sub(columns),
                    "down" => (selected + columns).min(last),
                    "space" | "enter" => selected,
                    _ => return,
                };
                this.choose(index, window, cx);
                // The whole grid is one tab stop. Keep the active tile visible
                // even when the window is shorter than the five rows.
                let heading = if this.searching(cx) { 62. } else { 30. };
                let modes_height = if show_modes {
                    30. + PREVIEW_HEIGHT + 26. + 24.
                } else {
                    0.
                };
                let start = px(heading + modes_height + 62. * (index / columns) as f32);
                let scroll = this.active_scroll(cx);
                let top = -scroll.offset().y;
                let height = scroll.bounds().size.height;
                let target = top.min(start).max(start + px(52.) - height);
                scroll.set_offset(point(px(0.), -target));
                cx.stop_propagation();
            }))
            .children(THEMES.chunks(columns).enumerate().map(|(r, palettes)| {
                row()
                    .gap(px(10.))
                    .flex_none()
                    .children(palettes.iter().enumerate().map(|(c, p)| {
                        let index = r * columns + c;
                        let checked = selected == index;
                        let p = Theme::palette(&p.id, t.light);
                        row()
                            .id(("palette", index))
                            .debug_selector(|| p.name.clone())
                            .role(Role::RadioButton)
                            .aria_label(p.name.clone())
                            .aria_toggled(checked.into())
                            .aria_selected(checked)
                            .flex_1()
                            .min_w_0()
                            .h(px(52.))
                            .rounded(px(8.))
                            .px(px(10.))
                            .gap(px(8.))
                            .cursor_pointer()
                            .border_2()
                            .border_color(rgb(t.edge))
                            .bg(rgb(t.raised).opacity(0.52))
                            .when(checked, |d| {
                                d.border_color(rgb(t.accent))
                                    .bg(rgb(t.accent).opacity(0.10))
                            })
                            .hover(|s| s.bg(rgb(t.text).opacity(0.09)))
                            .child(row().flex_none().children(
                                [p.base, p.edge, p.accent].into_iter().enumerate().map(
                                    |(i, color)| {
                                        div()
                                            .size(px(18.))
                                            .rounded_full()
                                            .bg(rgb(color))
                                            .border_1()
                                            .border_color(rgba(0x00000030))
                                            .when(i > 0, |d| d.ml(px(-3.)))
                                    },
                                ),
                            ))
                            .child(
                                div()
                                    .typeset(Type::PaletteName)
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(p.name.clone()),
                            )
                            .child(
                                div()
                                    .size(px(17.))
                                    .flex_none()
                                    .when(checked, |d| d.child(icon("check", 17., t.accent))),
                            )
                            .on_click(cx.listener(move |this, _, w, cx| this.choose(index, w, cx)))
                    }))
            }));
        column()
            .gap(px(10.))
            .child(group_heading("Color palette", t))
            .child(grid)
    }

    pub(super) fn appearance(
        &self,
        t: &Theme,
        single: bool,
        filter: search::Filter<'_>,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let a = self.store.read(cx).appearance();
        let mut groups = Vec::new();
        let show_modes =
            filter.matches(&["Color mode", "Theme", "Light", "Dark", "System", "Windows"]);
        if show_modes {
            groups.push(self.modes(t, a, cx).into_any_element());
        }
        if THEMES
            .iter()
            .any(|p| filter.matches(&["Color palette", "Theme", &p.name]))
        {
            groups.push(
                self.palettes(t, a, single, show_modes, cx)
                    .into_any_element(),
            );
        }
        let toggle = |group, key, label: &'static str, hint, on| {
            filter
                .matches(&[group, label, hint])
                .then(|| {
                    gpuikit::switch_row(
                        label,
                        label.into(),
                        column().child(label).child(super::editor::support(hint, t)),
                        on,
                        false,
                        a.reduce_motion || cx.reduce_motion(),
                        t,
                    )
                    .aria_description(hint)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change_appearance(
                            |a| {
                                let target = match key {
                                    Toggle::Markers => &mut a.chapter_markers,
                                    Toggle::Previews => &mut a.seek_previews,
                                    Toggle::Motion => &mut a.reduce_motion,
                                    Toggle::Transparency => &mut a.reduce_transparency,
                                    Toggle::Overrides => &mut a.use_interface_overrides,
                                };
                                *target = !*target;
                            },
                            cx,
                        );
                    }))
                })
                .map(IntoElement::into_any_element)
        };
        let timeline = "Timeline";
        let markers = toggle(
            timeline,
            Toggle::Markers,
            "Chapter markers",
            "Mark chapter starts on the seek bar.",
            a.chapter_markers,
        );
        let previews = toggle(
            timeline,
            Toggle::Previews,
            "Seek previews",
            "Preview a frame when hovering over the seek bar.",
            a.seek_previews,
        );
        if markers.is_some() || previews.is_some() {
            groups.push(
                group_panel(timeline, t)
                    .children(markers)
                    .children(previews)
                    .into_any_element(),
            );
        }
        let background = "Control background";
        let hint = "Show a soft gradient behind playback controls. Choose Windowed only to hide it in fullscreen.";
        let modes = [
            (OverlayMode::Windowed, "Windowed only"),
            (OverlayMode::Always, "Always"),
            (OverlayMode::Never, "Never"),
        ];
        if modes
            .iter()
            .any(|(_, label)| filter.matches(&[background, hint, label]))
        {
            groups.push(
                group_panel(background, t)
                    .child(
                        column()
                            .p(px(12.))
                            .gap(px(10.))
                            .child(super::editor::support(hint, t))
                            .child(
                                row()
                                    .gap(px(4.))
                                    .children(modes.into_iter().enumerate().map(
                                        |(i, (mode, label))| {
                                            let selected = a.overlay == mode;
                                            button(
                                                ("gradient", i),
                                                format!("Control background · {label}"),
                                                t,
                                            )
                                            .min_h(px(36.))
                                            .flex_grow(1.)
                                            .px(px(6.))
                                            .gap(px(4.))
                                            .aria_selected(selected)
                                            .when(selected, |d| {
                                                d.bg(rgb(t.accent).opacity(0.16))
                                                    .text_color(rgb(t.accent))
                                                    .child(icon("check", 14., t.accent))
                                            })
                                            .child(label)
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    this.change_appearance(
                                                        |a| a.overlay = mode,
                                                        cx,
                                                    );
                                                }),
                                            )
                                        },
                                    )),
                            ),
                    )
                    .into_any_element(),
            );
        }
        let window = "Window and motion";
        let percent = (a.acrylic_opacity * 100.).round() as i32;
        let acrylic = filter.matches(&[window, "Acrylic opacity", &format!("{percent}%")]);
        let motion = toggle(
            window,
            Toggle::Motion,
            "Reduce motion",
            "Skip transitions and switch animations.",
            a.reduce_motion,
        );
        let transparency = toggle(
            window,
            Toggle::Transparency,
            "Reduce transparency",
            "Use solid surfaces instead of translucent panels.",
            a.reduce_transparency,
        );
        let overrides = toggle(
            window,
            Toggle::Overrides,
            "Use MPC-BE theme overrides",
            "Allow the switches in Player → Interface to make individual surfaces light in dark mode. Choosing a color mode resets this option.",
            a.use_interface_overrides,
        );
        if acrylic || motion.is_some() || transparency.is_some() || overrides.is_some() {
            groups.push(
                group_panel(window, t)
                    .when(acrylic, |d| {
                        d.child(
                            row()
                                .min_h(px(54.))
                                .px(px(12.))
                                .gap(px(10.))
                                .child(div().flex_1().child("Acrylic opacity"))
                                .child(div().w(relative(0.44)).child(self.slider.render(
                                    "Acrylic opacity",
                                    percent,
                                    (60, 100),
                                    t,
                                    cx,
                                )))
                                .child(
                                    div()
                                        .typeset(Type::Percentage)
                                        .w(px(39.))
                                        .text_right()
                                        .child(format!("{percent}%")),
                                ),
                        )
                    })
                    .children(motion)
                    .children(transparency)
                    .children(overrides)
                    .into_any_element(),
            );
        }
        if filter.matches(&["Reset appearance"]) {
            groups.push(
                button("reset", "Reset appearance", t)
                    .h(px(36.))
                    .gap(px(8.))
                    .border_1()
                    .border_color(rgb(t.edge))
                    .child(icon("reset", 16., t.text))
                    .child("Reset appearance")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.change_appearance(|a| *a = Appearance::default(), cx)
                    }))
                    .into_any_element(),
            );
        }
        (!groups.is_empty()).then(|| column().gap(px(24.)).flex_none().children(groups))
    }
}
