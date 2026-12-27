use super::*;
use std::sync::Arc;

// Match the accepted settings, including updates from the player. A track
// change, palette animation or keystroke should not re-render the native cue.
fn inputs(data: &Snapshot) -> impl Iterator<Item = (&str, &Value)> {
    data.options
        .iter()
        .filter(|s| {
            s.page == Page::Subtitles
                && matches!(
                    groups::topic(s),
                    "Subtitle style" | "Rendering" | "Subtitles"
                )
        })
        .map(|s| (s.id.as_str(), &s.value))
}

pub(super) struct Sample {
    inputs: Vec<(String, Value)>,
    image: Option<Arc<RenderImage>>,
}

impl Sample {
    pub(super) fn stale(&self, data: &Snapshot) -> bool {
        inputs(data).ne(self.inputs.iter().map(|(id, value)| (id.as_str(), value)))
    }
}

impl Settings {
    pub(super) fn clear_sample(&mut self, window: &mut Window) {
        if let Some(image) = self.subtitle_sample.take().and_then(|sample| sample.image) {
            let _ = window.drop_image(image);
        }
    }

    pub(super) fn reset_style(&self, t: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        button("reset-subtitle-style", "Reset subtitle style", t)
            .min_h(px(36.))
            .px(px(10.))
            .flex_none()
            .gap(px(8.))
            .border_1()
            .border_color(rgb(t.edge))
            .child(icon("reset", 16., t.text))
            .on_click(cx.listener(|this, _, w, cx| this.send(Change::ResetSubtitleStyle, w, cx)))
    }

    pub(super) fn style_preview(
        &mut self,
        t: &Theme,
        available: Size<Pixels>,
        show_reset: bool,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let store = self.store.read(cx);
        let data = store.snapshot();
        // Cache failed requests too, until the style changes or is reset.
        let sample = self.subtitle_sample.get_or_insert_with(|| Sample {
            inputs: inputs(data)
                .map(|(id, value)| (id.to_owned(), value.clone()))
                .collect(),
            image: store.subtitle_preview(),
        });
        let image = sample.image.clone()?;
        let font = data.options.iter().find_map(|s| match &s.value {
            Value::Text(name) if s.group == "Subtitle font" && s.label == "Font family" => {
                Some(name)
            }
            _ => None,
        });
        // Fit the whole 800 × 450 frame so placement and margins stay visible.
        // In short windows put the controls beside it to save vertical space.
        let short = available.height < px(510.);
        let inner = available.width - px(26.);
        let width = if short {
            (inner - px(144.)).min(px(240.))
        } else {
            inner.min(px(352.))
        };
        let frame = div()
            .id("subtitle-preview")
            .debug_selector(|| "Subtitle preview".into())
            .role(Role::Image)
            .aria_label("Subtitle style preview")
            .flex_none()
            .w(width)
            .h(width * (9. / 16.))
            .child(img(image).size_full().object_fit(ObjectFit::Contain));
        let controls = if short {
            column().flex_1().min_w_0().items_start()
        } else {
            row()
        }
        .gap(px(8.))
        .child(
            column()
                .when(short, |d| d.w_full())
                .when(!short, |d| d.flex_1().min_w_0())
                .child(group_heading("Subtitle style", t))
                .when_some(font, |d, name| d.child(editor::support(name, t).truncate())),
        )
        .when(show_reset, |d| {
            d.child(self.reset_style(t, cx).child("Reset style"))
        });
        let panel = group_panel("", t).p(px(12.)).gap(px(10.));
        Some(if short {
            panel.flex_row().items_center().child(controls).child(frame)
        } else {
            panel
                .child(controls)
                .child(row().justify_center().child(frame))
        })
    }
}
