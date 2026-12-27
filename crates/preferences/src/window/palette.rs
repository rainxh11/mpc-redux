use super::*;

#[derive(Clone, Copy)]
enum Toggle {
    Markers,
    Previews,
    Motion,
    Transparency,
}

impl Settings {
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
        if self.page == Page::Appearance {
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

    pub(super) fn appearance(
        &self,
        t: &Theme,
        a: &Appearance,
        single: bool,
        cx: &Context<Self>,
    ) -> Div {
        let selected = THEMES.iter().position(|p| p.id == a.palette).unwrap_or(0);
        let columns = if single { 1 } else { 2 };
        let grid = column()
            .id("palettes")
            .track_focus(&self.palette)
            .role(Role::RadioGroup)
            .aria_label("Color palette")
            .aria_value(t.name.clone())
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
                let start = px(30. + 62. * (index / columns) as f32);
                let top = -this.scroll.offset().y;
                let height = this.scroll.bounds().size.height;
                let target = top.min(start).max(start + px(52.) - height);
                this.scroll.set_offset(point(px(0.), -target));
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
        let percent = (a.acrylic_opacity * 100.).round() as i32;
        let toggle = |key, label: &'static str, hint, on| {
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
        };
        column()
            .gap(px(24.))
            .flex_none()
            .child(
                column()
                    .gap(px(10.))
                    .child(group_heading("Color palette", t))
                    .child(grid),
            )
            .child(group_panel("Timeline", t)
                .child(toggle(Toggle::Markers, "Chapter markers", "Mark chapter starts on the seek bar.", a.chapter_markers))
                .child(toggle(Toggle::Previews, "Seek previews", "Preview a frame when hovering over the seek bar.", a.seek_previews)))
            .child(group_panel("Control background", t)
                .child(column().p(px(12.)).gap(px(10.))
                    .child(super::editor::support("Show a soft gradient behind playback controls. Choose Windowed only to hide it in fullscreen.", t))
                    .child(row().gap(px(4.)).children([
                        (OverlayMode::Windowed, "Windowed only"),
                        (OverlayMode::Always, "Always"),
                        (OverlayMode::Never, "Never"),
                    ].into_iter().enumerate().map(|(i,(mode, label))| {
                        let selected = a.overlay == mode;
                        button(("gradient", i), format!("Control background · {label}"), t)
                            .min_h(px(36.))
                            .flex_grow(1.).px(px(6.)).gap(px(4.))
                            .aria_selected(selected)
                            .when(selected, |d| d.bg(rgb(t.accent).opacity(0.16))
                                .text_color(rgb(t.accent)).child(icon("check", 14., t.accent)))
                            .child(label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.change_appearance(|a| a.overlay = mode, cx);
                            }))
                    })))))
            .child(
                group_panel("Window and motion", t)
                    .child(
                        row()
                            .min_h(px(54.))
                            .px(px(12.))
                            .gap(px(10.))
                            .child(div().flex_1().child("Acrylic opacity"))
                            .child(
                                div()
                                    .w(relative(0.44))
                                    .child(self.slider.render("Acrylic opacity", percent,(60,100), t, cx)),
                            )
                            .child(
                                div()
                                    .typeset(Type::Percentage)
                                    .w(px(39.))
                                    .text_right()
                                    .child(format!("{percent}%")),
                            ),
                    )
                    .child(toggle(Toggle::Motion, "Reduce motion", "Skip transitions and switch animations.", a.reduce_motion))
                    .child(toggle(Toggle::Transparency, "Reduce transparency", "Use solid surfaces instead of translucent panels.", a.reduce_transparency))
            )
            .child(
                button("reset", "Reset appearance", t)
                    .h(px(36.))
                    .gap(px(8.))
                    .border_1()
                    .border_color(rgb(t.edge))
                    .child(icon("reset", 16., t.text))
                    .child("Reset appearance")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.change_appearance(|a| *a = Appearance::default(), cx)
                    })),
            )
    }
}
