use super::*;
use std::sync::Arc;

impl Setting {
    pub(super) fn logo_picker(&self) -> bool {
        self.id == "catalog.general.logopath" && matches!(self.value, Value::Text(_))
    }
}

#[derive(Default)]
pub(super) struct Draft {
    pub(super) path: String,
    image: Option<Arc<RenderImage>>,
    failed: bool,
    // Leaving the editor or changing the path drops the pending response.
    picker: Option<Task<()>>,
}

impl Settings {
    pub(super) fn clear_logo(&mut self, window: &mut Window) {
        if let Some(image) = self.logo.take().and_then(|draft| draft.image) {
            let _ = window.drop_image(image);
        }
    }

    pub(super) fn preview_logo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_logo(window);
        self.error = None;
        let mut draft = Draft {
            path: self.value.read(cx).content.clone(),
            ..Default::default()
        };
        if !draft.path.is_empty()
            && let Some(render) = self.store.read(cx).logo_preview
        {
            draft.image = render(&draft.path);
            draft.failed = draft.image.is_none();
        }
        self.logo = Some(draft);
        cx.notify();
    }

    fn browse_logo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose image".into()),
        });
        let draft = self.logo.get_or_insert_with(|| Draft {
            path: self.value.read(cx).content.clone(),
            ..Default::default()
        });
        draft.picker = Some(cx.spawn_in(window, async move |weak, cx| {
            let selected = match picker.await {
                Ok(Ok(Some(paths))) => {
                    let Some(path) = paths.into_iter().next() else {
                        return;
                    };
                    path.into_os_string()
                        .into_string()
                        .map_err(|_| "The selected path contains invalid text.")
                }
                Ok(Ok(None)) => return,
                _ => Err("Could not open the image picker."),
            };
            let _ = cx.update(|window, cx| {
                weak.update(cx, |this, cx| {
                    match selected {
                        Ok(path) => {
                            this.value.update(cx, |v, cx| v.reset(path, cx));
                            this.preview_logo(window, cx);
                            window.focus(&this.value.read(cx).focus.clone(), cx);
                        }
                        Err(message) => this.error = Some(message.into()),
                    }
                    cx.notify();
                })
            });
        }));
    }

    pub(super) fn logo_controls(&self, t: &Theme, cx: &Context<Self>) -> Div {
        let preview = self.store.read(cx).logo_preview.is_some();
        let empty = self.value.read(cx).content.is_empty();
        let actions = row()
            .gap(px(10.))
            .child(
                button("browse-logo", "Choose logo image", t)
                    .flex_1()
                    .h(px(36.))
                    .gap(px(8.))
                    .bg(rgb(t.raised))
                    .child(icon("folder", 16., t.text))
                    .child("Choose image…")
                    .on_click(cx.listener(|this, _, w, cx| this.browse_logo(w, cx))),
            )
            .when(preview && !empty, |d| {
                d.child(
                    button("preview-logo", "Preview logo", t)
                        .flex_1()
                        .h(px(36.))
                        .border_1()
                        .border_color(rgb(t.edge))
                        .child("Preview")
                        .on_click(cx.listener(|this, _, w, cx| this.preview_logo(w, cx))),
                )
            });
        column().gap(px(12.)).child(actions).when(preview, |d| {
            let frame = row()
                .justify_center()
                .h(px(144.))
                .rounded(px(8.))
                .p(px(12.))
                .bg(rgb(t.base))
                .border_1()
                .border_color(divider(t));
            if let Some(image) = self.logo.as_ref().and_then(|draft| draft.image.clone()) {
                d.child(
                    frame
                        .id("logo-image")
                        .debug_selector(|| "Logo preview".into())
                        .role(Role::Image)
                        .aria_label("External logo preview")
                        .child(img(image).size_full().object_fit(ObjectFit::Contain)),
                )
            } else {
                let failed = self.logo.as_ref().is_some_and(|draft| draft.failed);
                let hint = if failed {
                    "Could not preview this image."
                } else if empty {
                    "Choose an image or enter its path."
                } else {
                    "Select Preview to check this image."
                };
                d.child(
                    frame
                        .id("logo-status")
                        .gap(px(8.))
                        .when(failed, |d| {
                            d.role(Role::Alert)
                                .aria_label(hint)
                                .child(icon("warning", 16., t.muted))
                        })
                        .child(editor::support(hint, t)),
                )
            }
        })
    }
}
