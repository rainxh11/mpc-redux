//! GPUI shader editor. Only the native bridge touches the renderer and its cache.
use super::{Backend, Input, Store, Theme, panels::icon};
use gpui::{prelude::*, *};
use mpc_typography::{Type, Typeset};
use std::{collections::BTreeMap, ffi::c_void, ops::Range, path::PathBuf, rc::Rc};

#[derive(rust_embed::RustEmbed)]
#[folder = "MPC-BE-1.9.3/distrib/Shaders/"]
struct Dx9;
#[derive(rust_embed::RustEmbed)]
#[folder = "MPC-BE-1.9.3/distrib/Shaders11/"]
struct Dx11;

#[repr(i32)]
enum ShaderOp {
    Folder,
    Read,
    Preview,
    Replace,
    Create,
    Restore,
    Template,
}

unsafe extern "C" {
    fn mpc_shader_mode() -> i32;
    fn mpc_shader(
        op: i32,
        dx: i32,
        name: *const u16,
        source: *const u16,
        ctx: *mut c_void,
        receive: unsafe extern "C" fn(*mut c_void, *const u16, usize),
    ) -> i32;
}

fn shader(op: ShaderOp, dx: i32, name: &str, source: &str) -> Result<(bool, String), String> {
    unsafe extern "C" fn receive(ctx: *mut c_void, value: *const u16, len: usize) {
        // The native call lends its CString to this callback only.
        unsafe {
            *ctx.cast::<String>() =
                String::from_utf16_lossy(std::slice::from_raw_parts(value, len));
        }
    }
    if source.contains('\0') {
        return Err("Shader source contains a null character.".into());
    }
    let mut output = String::new();
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let code: Vec<u16> = source.encode_utf16().chain([0]).collect();
    let status = unsafe {
        mpc_shader(
            op as i32,
            dx,
            name.as_ptr(),
            code.as_ptr(),
            (&raw mut output).cast(),
            receive,
        )
    };
    if status < 0 {
        Err(output)
    } else {
        Ok((status == 1, output.replace('\r', "")))
    }
}

#[derive(Clone)]
pub(super) struct File {
    pub(super) name: String,
    pub(super) local: bool,
}

pub(super) fn files(dx: i32) -> Vec<File> {
    let mut list = BTreeMap::new();
    let mut add = |path: &str, local| {
        if let Some((name, extension)) = path.rsplit_once('.')
            && extension.eq_ignore_ascii_case("hlsl")
            && !name.is_empty()
        {
            list.insert(
                name.to_lowercase(),
                File {
                    name: name.to_owned(),
                    local,
                },
            );
        }
    };
    // Bare portable installs may have no shader files yet. User copies always win.
    let builtins: Vec<_> = if dx == 11 {
        Dx11::iter().collect()
    } else {
        Dx9::iter().collect()
    };
    for item in builtins {
        add(&item, false);
    }
    if let Ok((_, folder)) = shader(ShaderOp::Folder, dx, "", "")
        && !folder.is_empty()
        && let Ok(dir) = std::fs::read_dir(PathBuf::from(folder))
    {
        for item in dir.flatten() {
            if item.file_type().is_ok_and(|t| t.is_file()) {
                add(&item.file_name().to_string_lossy(), true);
            }
        }
    }
    list.into_values().collect()
}

pub(super) fn load(file: &File, dx: i32) -> Result<String, String> {
    if file.local {
        return shader(ShaderOp::Read, dx, &file.name, "").map(|(_, text)| text);
    }
    let path = format!("{}.hlsl", file.name);
    let data = if dx == 11 {
        Dx11::get(&path)
    } else {
        Dx9::get(&path)
    }
    .ok_or("Shader missing.")?;
    // MPC-BE's stock sources are Windows single-byte text, with the profile
    // directive stored separately from the code in the native editor.
    let text: String = data
        .data
        .iter()
        .copied()
        .filter(|&b| b != b'\r')
        .map(char::from)
        .collect();
    Ok(if text.starts_with("// $MinimumShaderProfile:") {
        text.split_once('\n').map_or("", |(_, s)| s).to_owned()
    } else {
        text
    })
}

pub(super) fn restore_chains() {
    let _ = shader(ShaderOp::Restore, 0, "", "");
}

pub(super) fn toggle(store: Entity<Store>, engine: Rc<Backend>, player: &Window, cx: &mut App) {
    if let Some(handle) = cx.windows().iter().find_map(|w| w.downcast::<Editor>())
        && handle
            .update(cx, |editor, w, cx| editor.request(Next::Close, w, cx))
            .is_ok()
    {
        return;
    }
    let owner = Store::dialog_owner(player).capture(cx);
    let mut initial = size(px(980.), px(670.));
    if let Some(display) = owner
        .display_id
        .and_then(|id| cx.find_display(id))
        .or_else(|| cx.primary_display())
    {
        let available = display.visible_bounds().size;
        initial.width = initial.width.min((available.width - px(32.)).max(px(660.)));
        initial.height = initial
            .height
            .min((available.height - px(32.)).max(px(420.)));
    }
    let options = WindowOptions {
        display_id: owner.display_id,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            owner.display_id,
            initial,
            cx,
        ))),
        window_min_size: Some(size(px(660.), px(420.))),
        titlebar: Some(TitlebarOptions {
            title: Some("Shader editor".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    cx.open_window(options, move |w, cx| {
        owner.attach(w, cx);
        cx.new(|cx| Editor::new(store, engine, w, cx))
    })
    .detach_and_log_err(cx);
}

#[derive(Clone, Copy)]
enum Next {
    Select(usize),
    Profile(i32),
    New,
    Close,
}

#[derive(Default, Clone)]
struct Document {
    text: String,
    caret: usize,
    anchor: usize,
}

const ROW: f32 = 19.;
const GUTTER: f32 = 54.;

impl Document {
    fn selection(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }
    fn utf16(&self, byte: usize) -> usize {
        self.text[..byte].encode_utf16().count()
    }
    fn bytes(&self, range: Range<usize>) -> Range<usize> {
        let convert = |offset| {
            let mut units = 0;
            for (index, c) in self.text.char_indices() {
                units += c.len_utf16();
                if units > offset {
                    return index;
                }
            }
            self.text.len()
        };
        convert(range.start)..convert(range.end.max(range.start))
    }
    fn columns(s: &str) -> usize {
        s.chars().map(|c| if c == '\t' { 4 } else { 1 }).sum()
    }
    fn position(&self, index: usize) -> (usize, usize) {
        let prefix = &self.text[..index];
        (
            prefix.bytes().filter(|&b| b == b'\n').count(),
            Self::columns(prefix.rsplit('\n').next().unwrap_or("")),
        )
    }
    fn index(&self, row: usize, col: usize) -> usize {
        let mut start = 0;
        for (i, line) in self.text.split('\n').enumerate() {
            if i == row {
                let mut x = 0;
                for (byte, c) in line.char_indices() {
                    let width = if c == '\t' { 4 } else { 1 };
                    if col < x + (width + 1) / 2 {
                        return start + byte;
                    }
                    x += width;
                }
                return start + line.len();
            }
            start += line.len() + 1;
        }
        self.text.len()
    }
}

struct Editor {
    store: Entity<Store>,
    focus: FocusHandle,
    name: Entity<Input>,
    dx: i32,
    files: Vec<File>,
    selected: Option<usize>,
    doc: Document,
    original: String,
    undo: Vec<Document>,
    redo: Vec<Document>,
    marked: Option<Range<usize>>,
    dragging: bool,
    cell: f32,
    scroll: ScrollHandle,
    list: ScrollHandle,
    console: ScrollHandle,
    output: String,
    active: bool,
    pending: Option<Next>,
}

impl Editor {
    fn new(
        store: Entity<Store>,
        engine: Rc<Backend>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        let name = cx.new(Input::new);
        let theme = store.read(cx).theme().clone();
        name.update(cx, |input, cx| {
            input.set_theme(&theme, cx);
            input.set_placeholder("New shader name", cx);
        });
        cx.observe(&store, |this, store, cx| {
            let theme = store.read(cx).theme().clone();
            this.name
                .update(cx, |input, cx| input.set_theme(&theme, cx));
            cx.notify();
        })
        .detach();
        cx.on_release(|this, _| this.restore()).detach();
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |w, cx| {
            weak.update(cx, |this, cx| {
                if this.dirty() {
                    this.request(Next::Close, w, cx);
                    false
                } else {
                    true
                }
            })
            .unwrap_or(true)
        });
        let dx = unsafe { mpc_shader_mode() };
        let mut this = Self {
            store,
            focus,
            name,
            dx,
            files: files(dx),
            selected: None,
            doc: Document::default(),
            original: String::new(),
            undo: vec![],
            redo: vec![],
            marked: None,
            dragging: false,
            cell: Type::ChapterTime.width(window, "0").max(1.),
            scroll: ScrollHandle::new(),
            list: ScrollHandle::new(),
            console: ScrollHandle::new(),
            output: String::new(),
            active: false,
            pending: None,
        };
        this.switch(Next::Select(0), window, cx);
        if engine.state().load != 2 && this.selected.is_some() {
            this.report(
                "Ctrl+Enter compiles. Open a video to see the preview. Ctrl+S saves the source."
                    .into(),
                cx,
            );
        }
        this
    }
    fn dirty(&self) -> bool {
        self.doc.text != self.original
    }

    fn restore(&mut self) {
        if self.active {
            restore_chains();
            self.active = false;
        }
    }

    fn request(&mut self, next: Next, w: &mut Window, cx: &mut Context<Self>) {
        if self.dirty() {
            self.pending = Some(next);
            w.activate_window();
            cx.notify();
        } else {
            self.switch(next, w, cx);
        }
    }

    fn switch(&mut self, next: Next, w: &mut Window, cx: &mut Context<Self>) {
        self.restore();
        self.pending = None;
        let mut profile = None;
        let row = match next {
            Next::Close => {
                w.remove_window();
                return;
            }
            Next::New => None,
            Next::Select(i) => self.files.get(i).map(|_| i),
            Next::Profile(dx) => {
                let library = files(dx);
                let first = (!library.is_empty()).then_some(0);
                profile = Some((dx, library));
                first
            }
        };
        let (dx, library) = profile
            .as_ref()
            .map_or((self.dx, &self.files), |(dx, files)| (*dx, files));
        let result = if let Some(i) = row {
            load(&library[i], dx)
        } else {
            shader(ShaderOp::Template, dx, "", "").map(|(_, text)| text)
        };
        let text = match result {
            Ok(text) => text,
            Err(msg) => {
                self.report(msg, cx);
                return;
            }
        };
        if let Some((dx, files)) = profile {
            self.dx = dx;
            self.files = files;
            self.list.set_offset(Point::default());
        }
        self.selected = row;
        self.name
            .update(cx, |name, cx| name.reset(String::new(), cx));
        if row.is_none() {
            w.focus(&self.name.read(cx).focus.clone(), cx);
        } else {
            w.focus(&self.focus, cx);
        }
        self.original = text.clone();
        self.doc = Document {
            text,
            ..Default::default()
        };
        self.undo.clear();
        self.redo.clear();
        self.marked = None;
        self.scroll.set_offset(Point::default());
        w.notify_text_input_changed(&self.focus);
        self.report(
            "Ctrl+Enter compiles and previews. Ctrl+S saves the source.".into(),
            cx,
        );
    }

    fn report(&mut self, text: String, cx: &mut Context<Self>) {
        self.output = text;
        self.console.set_offset(Point::default());
        cx.notify();
    }

    fn label(&self, cx: &App) -> String {
        self.selected
            .map(|i| self.files[i].name.clone())
            .unwrap_or_else(|| self.name.read(cx).content.trim().to_string())
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let name = self.label(cx);
        if name.is_empty()
            || name.ends_with('.')
            || name
                .chars()
                .any(|c| c.is_control() || r#"\/:*?"<>|"#.contains(c))
        {
            self.report("Enter a valid shader name without a path.".into(), cx);
            return;
        }
        let existing = self.selected.is_some_and(|i| self.files[i].local);
        if self.selected.is_none()
            && self
                .files
                .iter()
                .any(|file| file.name.to_lowercase() == name.to_lowercase())
        {
            self.report("This shader name is already in use.".into(), cx);
            return;
        }
        let op = if existing {
            ShaderOp::Replace
        } else {
            ShaderOp::Create
        };
        match shader(op, self.dx, &name, &self.doc.text) {
            Ok(_) => {
                self.active = false;
                self.original = self.doc.text.clone();
                self.files = files(self.dx);
                self.selected = self.files.iter().position(|file| file.name == name);
                if let Some(row) = self.selected {
                    self.list.scroll_to_item(row);
                }
                self.report(format!("Saved {name}.hlsl"), cx);
            }
            Err(error) => self.report(error, cx),
        }
    }

    fn preview(&mut self, cx: &mut Context<Self>) {
        let mut label = self.label(cx);
        if label.is_empty() {
            label = "Preview".into();
        }
        self.restore();
        match shader(ShaderOp::Preview, self.dx, &label, &self.doc.text) {
            Ok((active, message)) => {
                self.active = active;
                self.report(message, cx);
            }
            Err(error) => self.report(error, cx),
        }
    }

    fn index_at(&self, position: Point<Pixels>) -> usize {
        let p = position - self.scroll.bounds().origin - self.scroll.offset();
        self.doc.index(
            (f32::from(p.y) / ROW).floor() as usize,
            ((f32::from(p.x) - GUTTER) / self.cell).round() as usize,
        )
    }

    fn reveal(&self, w: &mut Window, cx: &mut Context<Self>) {
        let (row, column) = self.doc.position(self.doc.caret);
        let point = point(px(GUTTER + column as f32 * self.cell), px(row as f32 * ROW));
        let bounds = self.scroll.bounds().size;
        let mut offset = self.scroll.offset();
        if bounds.width > px(GUTTER + 8.) && bounds.height > px(ROW) {
            offset.x = offset
                .x
                .clamp(px(GUTTER) - point.x, bounds.width - point.x - px(6.));
            offset.y = offset.y.clamp(-point.y, bounds.height - point.y - px(ROW));
            self.scroll.set_offset(offset);
        }
        w.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn edit(&mut self, range: Range<usize>, value: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.undo.push(self.doc.clone());
        if self.undo.len() > 128 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.doc.text.replace_range(range.clone(), value);
        self.doc.caret = range.start + value.len();
        self.doc.anchor = self.doc.caret;
        self.changed(w, cx);
    }

    fn changed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.restore();
        self.marked = None;
        self.output.clear();
        w.notify_text_input_changed(&self.focus);
        self.reveal(w, cx);
    }
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.key.as_str();
        let mods = e.keystroke.modifiers;
        let ctrl = mods.control || mods.platform;
        let toggle = self
            .store
            .read(cx)
            .snapshot()
            .shortcuts
            .iter()
            .find(|s| s.id == "826")
            .map_or(ctrl && key == "9", |s| {
                !s.key.is_empty() && s.key == e.keystroke.unparse(OperatingSystem::Windows)
            });
        if self.pending.is_some() {
            if key == "escape" {
                self.pending = None;
                w.focus(&self.focus, cx);
            }
        } else if key == "escape" || toggle {
            if !e.is_held {
                self.request(Next::Close, w, cx);
            }
        } else if ctrl && key == "s" {
            if !e.is_held {
                self.save(cx);
            }
        } else if ctrl && key == "enter" {
            if !e.is_held {
                self.preview(cx);
            }
        } else if ctrl && key == "n" {
            if !e.is_held {
                self.request(Next::New, w, cx);
            }
        } else if !self.focus.is_focused(w) {
            if key == "enter" || key == "tab" {
                w.focus(&self.focus, cx);
            } else {
                return;
            }
        } else {
            let selection = self.doc.selection();
            let caret = self.doc.caret;
            let text = &self.doc.text;
            let prev = text[..caret]
                .char_indices()
                .next_back()
                .map_or(0, |(i, _)| i);
            let next = caret + text[caret..].chars().next().map_or(0, char::len_utf8);
            match key {
                "a" if ctrl => {
                    self.doc.anchor = 0;
                    self.doc.caret = text.len();
                }
                "c" | "x" if ctrl => {
                    if !selection.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(
                            text[selection.clone()].to_owned(),
                        ));
                        if key == "x" {
                            self.edit(selection, "", w, cx);
                        }
                    }
                }
                "v" if ctrl => {
                    if let Some(s) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        self.replace_text_in_range(None, &s, w, cx);
                    }
                }
                "z" | "y" if ctrl => {
                    let (from, to) = if key == "y" || mods.shift {
                        (&mut self.redo, &mut self.undo)
                    } else {
                        (&mut self.undo, &mut self.redo)
                    };
                    if let Some(doc) = from.pop() {
                        to.push(std::mem::replace(&mut self.doc, doc));
                        self.changed(w, cx);
                    }
                }
                "backspace" | "delete" => {
                    let range = if !selection.is_empty() {
                        selection
                    } else if key == "backspace" {
                        prev..caret
                    } else {
                        caret..next
                    };
                    if !range.is_empty() {
                        self.edit(range, "", w, cx);
                    }
                }
                "tab" | "enter" => {
                    self.edit(selection, if key == "tab" { "\t" } else { "\n" }, w, cx)
                }
                "home" | "end" | "left" | "right" | "up" | "down" | "pageup" | "pagedown" => {
                    let (row, col) = self.doc.position(caret);
                    let page = (f32::from(self.scroll.bounds().size.height) / ROW).max(1.) as usize;
                    self.doc.caret = match key {
                        "home" if ctrl => 0,
                        "end" if ctrl => text.len(),
                        "home" => self.doc.index(row, 0),
                        "end" => self.doc.index(row, usize::MAX),
                        "left" if !mods.shift && !selection.is_empty() => selection.start,
                        "right" if !mods.shift && !selection.is_empty() => selection.end,
                        "left" => prev,
                        "right" => next,
                        "up" | "pageup" => self
                            .doc
                            .index(row.saturating_sub(if key == "up" { 1 } else { page }), col),
                        _ => self
                            .doc
                            .index(row + if key == "down" { 1 } else { page }, col),
                    };
                    if !mods.shift {
                        self.doc.anchor = self.doc.caret;
                    }
                }
                _ => return,
            }
            self.reveal(w, cx);
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }
    fn source(&self, t: &Theme, w: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let focused = self.focus.is_focused(w) && self.pending.is_none();
        let entity = cx.entity();
        let scroll = self.scroll.clone();
        let doc = self.doc.clone();
        let cell = self.cell;
        let columns = doc
            .text
            .split('\n')
            .map(Document::columns)
            .max()
            .unwrap_or(0);
        let rows = doc.text.split('\n').count();
        let t = t.clone();
        div()
            .id("shader-source")
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(rgb(t.base))
            .border_1()
            .border_color(rgb(if focused { t.accent } else { t.edge }))
            .rounded(px(8.))
            .cursor_text()
            .overflow_scroll()
            .track_scroll(&self.scroll)
            .role(Role::TextInput)
            .aria_label("HLSL source")
            .aria_value(doc.text.clone())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, w, cx| {
                    w.focus(&this.focus, cx);
                    let index = this.index_at(e.position);
                    if e.click_count >= 2 {
                        let (row, _) = this.doc.position(index);
                        this.doc.anchor = this.doc.index(row, 0);
                        this.doc.caret = this.doc.index(row, usize::MAX);
                    } else {
                        this.doc.caret = index;
                        if !e.modifiers.shift {
                            this.doc.anchor = index;
                        }
                    }
                    this.dragging = true;
                    this.reveal(w, cx);
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, w, cx| {
                if !e.dragging() {
                    this.dragging = false;
                }
                if this.dragging {
                    this.doc.caret = this.index_at(e.position);
                    this.reveal(w, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging = false),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, cx| {
                        let view = scroll.bounds();
                        if focused {
                            let focus = entity.read(cx).focus.clone();
                            w.handle_input(
                                &focus,
                                ElementInputHandler::new(view, entity.clone()),
                                cx,
                            );
                        }
                        let selected = doc.selection();
                        let mut start = 0;
                        for (i, line) in doc.text.split('\n').enumerate() {
                            let top = bounds.top() + px(i as f32 * ROW);
                            let end = start + line.len();
                            if top > view.bottom() {
                                break;
                            }
                            if top + px(ROW) >= view.top() {
                                let x = bounds.left() + px(GUTTER);
                                if focused && selected.start <= end && selected.end >= start {
                                    let left = Document::columns(
                                        &line[..selected.start.saturating_sub(start)],
                                    );
                                    let right =
                                        Document::columns(&line[..selected.end.min(end) - start]);
                                    w.paint_quad(fill(
                                        Bounds::new(
                                            point(x + px(left as f32 * cell), top),
                                            size(
                                                px(((right - left) as f32 * cell).max(1.5)),
                                                px(ROW),
                                            ),
                                        ),
                                        rgb(t.accent).opacity(if selected.is_empty() {
                                            1.
                                        } else {
                                            0.27
                                        }),
                                    ));
                                }
                                for (text, origin, color) in [
                                    (format!("{:>4}", i + 1), bounds.left() + px(8.), t.muted),
                                    (line.replace('\t', "    "), x, t.text),
                                ] {
                                    let run = TextRun {
                                        len: text.len(),
                                        font: Type::ChapterTime.font(),
                                        color: rgb(color).into(),
                                        background_color: None,
                                        underline: None,
                                        strikethrough: None,
                                    };
                                    let shaped = w.text_system().shape_line(
                                        text.into(),
                                        px(13.),
                                        &[run],
                                        None,
                                    );
                                    let _ = shaped.paint(
                                        point(origin, top),
                                        px(ROW),
                                        TextAlign::Left,
                                        None,
                                        w,
                                        cx,
                                    );
                                }
                            }
                            start = end + 1;
                        }
                    },
                )
                .w(px(GUTTER + columns as f32 * cell + 16.))
                .h(px((rows + 1) as f32 * ROW)),
            )
    }
}
// GPUI supplies UTF-16 offsets from the Windows text services. Document
// positions use UTF-8 byte boundaries, including during IME composition.
impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let r = self.doc.bytes(range);
        *actual = Some(self.doc.utf16(r.start)..self.doc.utf16(r.end));
        Some(self.doc.text[r].to_owned())
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.doc.utf16(self.doc.text.len()))
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let r = self.doc.selection();
        Some(UTF16Selection {
            range: self.doc.utf16(r.start)..self.doc.utf16(r.end),
            reversed: self.doc.caret < self.doc.anchor,
        })
    }
    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let r = self.doc.bytes(range);
        self.doc.anchor = r.start;
        self.doc.caret = r.end;
        self.reveal(w, cx);
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked
            .as_ref()
            .map(|r| self.doc.utf16(r.start)..self.doc.utf16(r.end))
    }
    fn unmark_text(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        w.notify_text_input_changed(&self.focus);
        cx.notify();
    }
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let r = range
            .map(|r| self.doc.bytes(r))
            .or(self.marked.take())
            .unwrap_or_else(|| self.doc.selection());
        self.edit(r, &text.replace("\r\n", "\n").replace('\r', "\n"), w, cx);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let r = range
            .map(|r| self.doc.bytes(r))
            .or(self.marked.take())
            .unwrap_or_else(|| self.doc.selection());
        let start = r.start;
        self.edit(r, text, w, cx);
        if !text.is_empty() {
            self.marked = Some(start..self.doc.caret);
        }
        if let Some(selection) = selected {
            let base = self.doc.utf16(start);
            let len = text.encode_utf16().count();
            self.set_selected_text_range(
                base + selection.start.min(len)..base + selection.end.min(len),
                w,
                cx,
            );
        }
    }
    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let byte = self.doc.bytes(r).start;
        let (row, col) = self.doc.position(byte);
        Some(Bounds::new(
            self.scroll.bounds().origin
                + self.scroll.offset()
                + point(px(GUTTER + self.cell * col as f32), px(ROW * row as f32)),
            size(px(self.cell), px(ROW)),
        ))
    }
    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.doc.utf16(self.index_at(p)))
    }
}

fn button(label: &'static str, t: &Theme) -> Stateful<Div> {
    div()
        .id(label)
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .rounded(px(8.))
        .flex()
        .items_center()
        .justify_center()
        .h(px(34.))
        .px(px(12.))
        .typeset(Type::Button)
        .bg(rgb(t.raised))
        .hover(|s| s.bg(rgb(t.text).opacity(0.15)))
        .child(label)
}

impl Render for Editor {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.store.read(cx).theme();
        let row = || div().flex().items_center().gap(px(8.));
        let label = if self.dx == 11 { "ps_4_0" } else { "ps_3_0" };
        let header = row()
            .px(px(12.))
            .h(px(52.))
            .flex_none()
            .border_b_1()
            .border_color(rgb(t.edge))
            .child(icon("shaders", t.accent, 20.))
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .window_control_area(WindowControlArea::Drag)
                    .typeset(Type::WindowTitle)
                    .child("Shader editor"),
            )
            .child(
                button("New", t)
                    .on_click(cx.listener(|this, _, w, cx| this.request(Next::New, w, cx))),
            )
            .child(button("Save", t).on_click(cx.listener(|this, _, _, cx| this.save(cx))))
            .when(self.active, |r| {
                r.child(
                    button("Stop preview", t).on_click(cx.listener(|this, _, _, cx| {
                        this.restore();
                        this.report("Preview stopped.".into(), cx);
                    })),
                )
            })
            .child(
                button("Compile & preview", t)
                    .bg(rgb(t.accent))
                    .text_color(rgb(t.on_accent))
                    .hover(|s| s.bg(rgb(t.accent).opacity(0.88)))
                    .on_click(cx.listener(|this, _, _, cx| this.preview(cx))),
            )
            .child(
                div()
                    .id("close-editor")
                    .cursor_pointer()
                    .role(Role::Button)
                    .aria_label("Close shader editor")
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(34.))
                    .rounded(px(7.))
                    .hover(|s| s.bg(rgb(0xb42336)))
                    .child(icon("close", t.text, 16.))
                    .on_click(cx.listener(|this, _, w, cx| this.request(Next::Close, w, cx))),
            );
        let library = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(relative(0.26))
            .min_w(px(180.))
            .max_w(px(260.))
            .bg(rgb(t.base))
            .border_r_1()
            .border_color(rgb(t.edge))
            .p(px(10.))
            .gap(px(10.))
            .child(
                row().children([(9, "DX9"), (11, "DX11")].into_iter().map(|(dx, name)| {
                    button(name, t)
                        .flex_1()
                        .aria_selected(self.dx == dx)
                        .when(self.dx == dx, |b| {
                            b.bg(rgb(t.accent).opacity(0.16)).text_color(rgb(t.accent))
                        })
                        .on_click(cx.listener(move |this, _, w, cx| {
                            if this.dx != dx {
                                this.request(Next::Profile(dx), w, cx)
                            }
                        }))
                })),
            )
            .child(
                div()
                    .id("shader-list")
                    .overflow_y_scroll()
                    .track_scroll(&self.list)
                    .flex_1()
                    .min_h_0()
                    .children(self.files.iter().enumerate().map(|(i, file)| {
                        let selected = self.selected == Some(i);
                        div()
                            .id(("shader", i))
                            .flex()
                            .items_center()
                            .h(px(36.))
                            .rounded(px(7.))
                            .px(px(9.))
                            .role(Role::Button)
                            .aria_label(file.name.clone())
                            .aria_selected(selected)
                            .cursor_pointer()
                            .when(selected, |s| {
                                s.bg(rgb(t.accent).opacity(0.16)).text_color(rgb(t.accent))
                            })
                            .when(!selected, |s| s.hover(|s| s.bg(rgb(t.raised))))
                            .child(div().truncate().child(file.name.clone()))
                            .on_click(cx.listener(move |this, _, w, cx| {
                                if this.selected != Some(i) {
                                    this.request(Next::Select(i), w, cx)
                                }
                            }))
                    })),
            );
        let heading = if let Some(i) = self.selected {
            div()
                .flex_1()
                .truncate()
                .typeset(Type::GroupHeading)
                .child(format!("{}.hlsl", self.files[i].name))
        } else {
            div()
                .flex_1()
                .min_w_0()
                .bg(rgb(t.raised))
                .rounded(px(7.))
                .px(px(8.))
                .py(px(6.))
                .child(div().h(px(20.)).child(self.name.clone()))
        };
        let body = div()
            .flex()
            .flex_col()
            .min_w_0()
            .flex_1()
            .p(px(12.))
            .gap(px(10.))
            .child(
                row()
                    .h(px(32.))
                    .child(heading)
                    .when(self.dirty(), |r| {
                        r.child(
                            div()
                                .typeset(Type::Help)
                                .text_color(rgb(t.accent))
                                .child("Unsaved"),
                        )
                    })
                    .child(
                        div()
                            .typeset(Type::ChapterTime)
                            .text_color(rgb(t.muted))
                            .child(label),
                    ),
            )
            .child(self.source(t, w, cx))
            .child(div().typeset(Type::GroupHeading).child("Compiler output"))
            .child(
                div()
                    .id("shader-output")
                    .track_scroll(&self.console)
                    .overflow_y_scroll()
                    .bg(rgb(t.base))
                    .rounded(px(8.))
                    .p(px(10.))
                    .h(relative(0.22))
                    .min_h(px(64.))
                    .typeset(Type::ChapterTime)
                    .child(self.output.clone()),
            );
        div()
            .id("shader-editor")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .typeset(Type::Label)
            .text_color(rgb(t.text))
            .bg(rgb(t.panel))
            .child(header)
            .child(div().flex().flex_1().min_h_0().child(library).child(body))
            .when_some(self.pending, |root, next| {
                root.child(
                    div()
                        .absolute()
                        .inset_0()
                        .occlude()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(rgba(0x00000088))
                        .child(
                            div()
                                .bg(rgb(t.panel))
                                .p(px(20.))
                                .flex()
                                .flex_col()
                                .gap(px(18.))
                                .rounded(px(12.))
                                .child(
                                    div()
                                        .typeset(Type::GroupHeading)
                                        .child("Discard unsaved shader changes?"),
                                )
                                .child(
                                    row()
                                        .justify_end()
                                        .child(button("Keep editing", t).on_click(cx.listener(
                                            |this, _, w, cx| {
                                                this.pending = None;
                                                w.focus(&this.focus, cx);
                                                cx.notify();
                                            },
                                        )))
                                        .child(button("Discard", t).on_click(cx.listener(
                                            move |this, _, w, cx| this.switch(next, w, cx),
                                        ))),
                                ),
                        ),
                )
            })
    }
}
