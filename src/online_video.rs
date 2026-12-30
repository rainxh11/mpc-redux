use super::*;
use mpc_typography::{Type, Typeset};
use std::ffi::c_void;

#[derive(Default)]
pub(super) struct Video {
    pub title: String,
    author: String,
    pub description: SharedString,
    pub expanded: bool,
    pub quality: String,
    formats: u32,
}

type Field = unsafe extern "C" fn(*mut c_void, i32, *const u16, *const u16);
unsafe extern "C" {
    fn mpc_online_video(ctx: *mut c_void, visit: Field) -> u32;
}

unsafe extern "C" fn field(ctx: *mut c_void, key: i32, _: *const u16, text: *const u16) {
    // The graph owns the UTF-16 strings only for this synchronous callback.
    let video = unsafe { &mut *ctx.cast::<Video>() };
    let value = unsafe { crate::backend::label(text) };
    match key {
        0 => video.title = value,
        1 => video.author = value,
        2 => video.description = value.replace("\r\n", "\n").trim().to_owned().into(),
        3 => video.quality = value,
        _ => {}
    }
}

impl Video {
    pub fn read() -> Self {
        let mut video = Self::default();
        // SAFETY: the player thread visits the loaded graph and never retains ctx.
        video.formats = unsafe { mpc_online_video(std::ptr::from_mut(&mut video).cast(), field) };
        video
    }

    pub fn byline(&self) -> String {
        if self.author.is_empty() {
            String::new()
        } else {
            format!("Author: {}", self.author)
        }
    }

    pub fn is_quality(&self, target: &JumpTarget) -> bool {
        target.kind == JumpKind::Online && target.id < self.formats
    }
}

impl Player {
    fn toggle_description(&mut self, cx: &mut Context<Self>) {
        self.web_video.expanded = !self.web_video.expanded;
        self.wake();
        cx.notify();
    }

    pub(super) fn description_view(
        &self,
        available: Pixels,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let video = &self.web_video;
        let label = if video.expanded {
            "Hide description"
        } else {
            "Show description"
        };
        let toggle = cx.weak_entity();
        let mut view = div()
            .absolute()
            .top(px(48.))
            .left(px(16.))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(6.))
            .text_color(rgb(0xf6f8ff))
            .child(
                div()
                    .id("description-toggle")
                    .occlude()
                    .cursor_pointer()
                    .role(Role::Button)
                    .aria_label(label)
                    .tab_index(0)
                    .typeset(Type::Help)
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .bg(rgba(0x12161cbb))
                    .hover(|s| s.bg(rgba(0x313944f0)))
                    .focus_visible(|s| s.bg(rgb(0x28567b)))
                    .on_click(cx.listener(|p, _, _, cx| p.toggle_description(cx)))
                    .on_a11y_action(
                        AccessibleAction::Click,
                        move |_, _, cx| {
                            let _ = toggle.update(cx, |p, cx| p.toggle_description(cx));
                        },
                    )
                    .child(label),
            );
        if video.expanded {
            let (ranges, offsets): (Vec<_>, Vec<_>) =
                crate::timecode::description_links(&video.description, self.state.duration)
                    .into_iter()
                    .unzip();
            let text = StyledText::new(video.description.clone()).with_highlights(
                ranges.iter().cloned().map(|range| {
                    (
                        range,
                        HighlightStyle {
                            color: Some(rgb(0x68bcff).into()),
                            ..Default::default()
                        },
                    )
                }),
            );
            let weak = cx.weak_entity();
            let id = self.state.playlist_id;
            let text = InteractiveText::new("description-text", text).on_click(
                ranges,
                move |index, w, cx| {
                    let _ = weak.update(cx, |p, cx| {
                        if p.state.playlist_id == id && p.state.load == 2 && p.web_video.expanded {
                            p.web_video.expanded = false;
                            p.dispatch(Command::Ui(Action::Seek(offsets[index])), w, cx);
                        }
                    });
                },
            );
            view = view.child(
                div()
                    .occlude()
                    .rounded(px(10.))
                    .bg(rgba(0x13171ef5))
                    .border_1()
                    .border_color(rgba(0xffffff26))
                    .shadow_lg()
                    .on_scroll(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .id(("video-description", id as usize))
                            .overflow_y_scroll()
                            .w((w.viewport_size().width - px(36.)).min(px(550.)))
                            .max_h(available.min(px(420.)))
                            .p(px(14.))
                            .typeset(Type::Label)
                            .line_height(px(21.))
                            .child(text),
                    ),
            );
        }
        view
    }
}
