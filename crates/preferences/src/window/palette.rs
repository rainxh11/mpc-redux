use super::*;

#[derive(Clone, Copy)]
enum Toggle {
    Markers,
    Previews,
    Motion,
    Transparency,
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
        } else if matches!(self.mode, Mode::Edit(_)) {
            self.value
                .update(cx, |v, cx| v.reset(value.to_string(), cx));
            self.error = None;
        }
    }

    fn choose(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.palette, cx);
        self.change_appearance(|a| a.palette.clone_from(&THEMES[index].id), cx);
    }

    fn palettes(&self, t: &Theme, a: &Appearance, single: bool, cx: &Context<Self>) -> Div {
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
                let start = px(heading + 62. * (index / columns) as f32);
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
            .when(t.id != a.palette, |view| {
                let disabled = self.store.read(cx).snapshot().interface.dark == 0;
                view.child(super::editor::support(if disabled {
                    "Turn on Use dark theme in Player → Interface to display the selected dark palette."
                } else {
                    "Settings uses a light palette. Turn on Dark dialogs in Player → Interface to match the player."
                }, t))
            })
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
        if THEMES
            .iter()
            .any(|p| filter.matches(&["Color palette", "Theme", &p.name]))
        {
            groups.push(self.palettes(t, a, single, cx).into_any_element());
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
        if acrylic || motion.is_some() || transparency.is_some() {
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
