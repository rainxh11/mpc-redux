//! Single-line input. UTF conversions, movement and selection adapted from
//! GPUiKit 0.9.0 src/input/state.rs (see mod.rs and LICENSE-MIT).
//! GPUI's native EntityInputHandler handles text entry including IME input.
use gpui::{prelude::*, *};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// Single-line editable text. Set content with `reset` to update the selection.
pub struct Input {
    pub focus: FocusHandle,
    pub content: String,
    anchor: usize,
    caret: usize,
    marked: Option<Range<usize>>,
    layout: Option<(ShapedLine, Point<Pixels>)>,
    selecting: bool,
    placeholder: SharedString,
    colors: Option<(u32, u32, u32)>,
    pub(crate) masked: bool,
}

impl Input {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true),
            content: String::new(),
            anchor: 0,
            caret: 0,
            marked: None,
            layout: None,
            selecting: false,
            placeholder: SharedString::default(),
            colors: None,
            masked: false,
        }
    }

    pub fn set_theme(&mut self, theme: &crate::Theme, cx: &mut Context<Self>) {
        let colors = Some((theme.text, theme.muted, theme.accent));
        if self.colors != colors {
            self.colors = colors;
            cx.notify();
        }
    }

    pub fn set_placeholder(&mut self, label: impl Into<SharedString>, cx: &mut Context<Self>) {
        let label = label.into();
        if self.placeholder != label {
            self.placeholder = label;
            cx.notify();
        }
    }

    pub fn reset(&mut self, content: String, cx: &mut Context<Self>) {
        self.anchor = 0;
        self.caret = content.len();
        self.content = content;
        self.marked = None;
        self.selecting = false;
        self.layout = None;
        cx.notify();
    }

    fn selected(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;
        for character in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += character.len_utf16();
            utf8_offset += character.len_utf8();
        }
        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        self.content[..offset].encode_utf16().count()
    }

    fn range_to_utf16(&self, range: Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range: Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range.start)..self.offset_from_utf16(range.end.max(range.start))
    }

    fn previous_boundary(&self) -> usize {
        self.content[..self.caret]
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .next_back()
            .unwrap_or(0)
    }

    fn next_boundary(&self) -> usize {
        self.content[self.caret..]
            .graphemes(true)
            .next()
            .map_or(self.caret, |g| self.caret + g.len())
    }

    pub(crate) fn display_text(&self) -> String {
        if self.masked {
            "*".repeat(self.content.chars().count())
        } else {
            self.content.clone()
        }
    }

    fn display_index(&self, index: usize) -> usize {
        if self.masked {
            self.content[..index].chars().count()
        } else {
            index
        }
    }

    fn index_at(&self, position: Point<Pixels>) -> usize {
        self.layout
            .as_ref()
            .filter(|(line, _)| {
                if self.masked {
                    line.text == self.display_text()
                } else {
                    line.text == self.content
                }
            })
            .map_or(self.caret, |(line, origin)| {
                let offset = line.closest_index_for_x(position.x - origin.x);
                if self.masked {
                    self.content
                        .char_indices()
                        .nth(offset)
                        .map_or(self.content.len(), |(i, _)| i)
                } else {
                    offset
                }
            })
    }

    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = &e.keystroke.modifiers;
        let ctrl = m.control || m.platform;
        let range = self.selected();
        let key = e.keystroke.key.as_str();
        match key {
            "a" if ctrl => {
                self.anchor = 0;
                self.caret = self.content.len();
            }
            "v" if ctrl => {
                if let Some(s) = cx.read_from_clipboard().and_then(|i| i.text()) {
                    self.replace_text_in_range(None, &s, window, cx);
                }
            }
            "c" | "x" if ctrl => {
                if !self.masked && !range.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        self.content[range].to_owned(),
                    ));
                    if key == "x" {
                        self.replace_text_in_range(None, "", window, cx);
                    }
                }
            }
            "left" | "right" | "home" | "end" => {
                self.caret = match key {
                    "home" => 0,
                    "end" => self.content.len(),
                    "left" if !m.shift && !range.is_empty() => range.start,
                    "right" if !m.shift && !range.is_empty() => range.end,
                    "left" => self.previous_boundary(),
                    _ => self.next_boundary(),
                };
                if !m.shift {
                    self.anchor = self.caret;
                }
            }
            "backspace" | "delete" => {
                if range.is_empty() {
                    self.anchor = if key == "backspace" {
                        self.previous_boundary()
                    } else {
                        self.next_boundary()
                    };
                }
                self.replace_text_in_range(None, "", window, cx);
            }
            _ => return,
        }
        window.notify_text_selection_changed(&self.focus);
        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }
}

impl EntityInputHandler for Input {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let r = self.range_from_utf16(r);
        *actual = Some(self.range_to_utf16(r.clone()));
        if self.masked {
            Some("*".repeat(self.content[r].encode_utf16().count()))
        } else {
            Some(self.content[r].to_owned())
        }
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(self.selected()),
            reversed: self.caret < self.anchor,
        })
    }

    fn set_selected_text_range(
        &mut self,
        r: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let r = self.range_from_utf16(r);
        self.anchor = r.start;
        self.caret = r.end;
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.clone().map(|r| self.range_to_utf16(r))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let r = r
            .map(|r| self.range_from_utf16(r))
            .or(self.marked.take())
            .unwrap_or_else(|| self.selected());
        let text = text.replace(['\r', '\n', '\t'], " ");
        self.caret = r.start + text.len();
        self.anchor = self.caret;
        self.content.replace_range(r, &text);
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace_text_in_range(r, text, window, cx);
        let start = self.caret - text.len();
        if !text.is_empty() {
            self.marked = Some(start..self.caret);
        }
        if let Some(selected) = selected {
            let base = self.offset_to_utf16(start);
            let len = text.encode_utf16().count();
            self.set_selected_text_range(
                base + selected.start.min(len)..base + selected.end.min(len),
                window,
                cx,
            );
        }
    }

    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (line, origin) = self.layout.as_ref()?;
        if line.text != self.content {
            return None;
        }
        let r = self.range_from_utf16(r);
        Some(Bounds::from_corners(
            point(origin.x + line.x_for_index(r.start), bounds.top()),
            point(origin.x + line.x_for_index(r.end), bounds.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.offset_to_utf16(self.index_at(p)))
    }
}

impl Render for Input {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        div()
            .id("text")
            .size_full()
            .overflow_hidden()
            .cursor_text()
            .track_focus(&self.focus)
            .role(Role::TextInput)
            .aria_value(self.display_text())
            .aria_placeholder(self.placeholder.clone())
            .when(!self.placeholder.is_empty(), |d| {
                d.aria_label(self.placeholder.clone())
            })
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.selecting = true;
                    if e.click_count > 1 {
                        this.anchor = 0;
                        this.caret = this.content.len();
                    } else {
                        this.caret = this.index_at(e.position);
                        if !e.modifiers.shift {
                            this.anchor = this.caret;
                        }
                    }
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                if !e.dragging() {
                    this.selecting = false;
                }
                if this.selecting {
                    this.caret = this.index_at(e.position);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.selecting = false),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        let input = entity.read(cx);
                        let focused = input.focus.is_focused(window);
                        let style = window.text_style();
                        let (text, muted, accent) = input
                            .colors
                            .map(|(text, muted, accent)| {
                                (
                                    Hsla::from(rgb(text)),
                                    Hsla::from(rgb(muted)),
                                    Hsla::from(rgb(accent)),
                                )
                            })
                            .unwrap_or((style.color, style.color.opacity(0.75), style.color));
                        let placeholder = input.content.is_empty();
                        let display = if placeholder {
                            input.placeholder.clone()
                        } else {
                            input.display_text().into()
                        };
                        let run = TextRun {
                            len: display.len(),
                            font: style.font(),
                            color: if placeholder { muted } else { text },
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        let line = window.text_system().shape_line(
                            display,
                            style.font_size.to_pixels(window.rem_size()),
                            &[run],
                            None,
                        );
                        let x = line.x_for_index(input.display_index(input.caret));
                        let scroll = (x + px(2.) - bounds.size.width).max(px(0.));
                        let origin = point(bounds.left() - scroll, bounds.top());
                        let r = input.selected();
                        if focused {
                            window.handle_input(
                                &input.focus,
                                ElementInputHandler::new(bounds, entity.clone()),
                                cx,
                            );
                            let left = origin.x + line.x_for_index(input.display_index(r.start));
                            let right = origin.x + line.x_for_index(input.display_index(r.end));
                            let selection = Bounds::from_corners(
                                point(left.min(right), bounds.top()),
                                point(right.max(left) + px(1.), bounds.bottom()),
                            );
                            window.paint_quad(fill(
                                selection,
                                accent.opacity(if r.is_empty() { 1. } else { 0.25 }),
                            ));
                        }
                        let _ = line.paint(
                            origin,
                            bounds.size.height,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                        entity.update(cx, |this, _| this.layout = Some((line, origin)));
                    },
                )
                .size_full(),
            )
    }
}
