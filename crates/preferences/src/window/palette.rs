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

    pub(crate) fn set_opacity(&mut self, percent: u8, cx: &mut Context<Self>) {
        self.change_appearance(|a| a.acrylic_opacity = percent as f32 / 100., cx);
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
        let percent = (a.acrylic_opacity * 100.).round() as u8;
        let toggles = [
            (Toggle::Markers, "Chapter markers", a.chapter_markers),
            (Toggle::Previews, "Seek previews", a.seek_previews),
            (Toggle::Motion, "Reduce motion", a.reduce_motion),
            (
                Toggle::Transparency,
                "Reduce transparency",
                a.reduce_transparency,
            ),
        ];
        column()
            .gap(px(24.))
            .flex_none()
            .child(
                column()
                    .gap(px(10.))
                    .child(div().typeset(Type::GroupHeading).child("Color palette"))
                    .child(grid),
            )
            .child(
                column()
                    .border_t_1()
                    .border_color(divider(t))
                    .child(
                        row()
                            .min_h(px(58.))
                            .gap(px(10.))
                            .border_b_1()
                            .border_color(divider(t))
                            .child(div().flex_1().child("Acrylic opacity"))
                            .child(
                                div()
                                    .w(relative(0.44))
                                    .child(self.slider.render(percent, t, cx)),
                            )
                            .child(
                                div()
                                    .typeset(Type::Percentage)
                                    .w(px(39.))
                                    .text_right()
                                    .child(format!("{percent}%")),
                            ),
                    )
                    .children(
                        toggles
                            .into_iter()
                            .enumerate()
                            .map(|(i, (toggle, label, on))| {
                                row()
                                    .min_h(px(44.))
                                    .justify_between()
                                    .border_b_1()
                                    .border_color(divider(t))
                                    .child(label)
                                    .child(
                                        gpuikit::switch(
                                            ("appearance", i),
                                            label.into(),
                                            on,
                                            false,
                                            a.reduce_motion || cx.reduce_motion(),
                                            t,
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                this.change_appearance(
                                                    |a| {
                                                        let target = match toggle {
                                                            Toggle::Markers => {
                                                                &mut a.chapter_markers
                                                            }
                                                            Toggle::Previews => {
                                                                &mut a.seek_previews
                                                            }
                                                            Toggle::Motion => &mut a.reduce_motion,
                                                            Toggle::Transparency => {
                                                                &mut a.reduce_transparency
                                                            }
                                                        };
                                                        *target = !*target;
                                                    },
                                                    cx,
                                                );
                                            }),
                                        ),
                                    )
                            }),
                    ),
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
