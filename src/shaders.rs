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
    Delete,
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
    mpc_preferences::open_dialog(cx, options, move |w, cx| {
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
    Delete,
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

const PAGE: usize = 5;

struct Completion {
    start: usize,
    entries: Vec<(&'static str, &'static str)>,
    active: usize,
}

impl Completion {
    fn at(doc: &Document, manual: bool) -> Option<Self> {
        if !doc.selection().is_empty() {
            return None;
        }
        let prefix = doc.text[..doc.caret]
            .rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .next()?;
        if prefix.is_empty() && !manual {
            return None;
        }
        let entries: Vec<_> = HLSL
            .iter()
            .copied()
            .filter(|(signature, _)| {
                signature
                    .get(..prefix.len())
                    .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
            })
            .collect();
        (!entries.is_empty()).then_some(Self {
            start: doc.caret - prefix.len(),
            entries,
            active: 0,
        })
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
    completion: Option<Completion>,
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
        cx.observe_window_activation(window, |this, w, cx| {
            this.completion = None;
            if w.is_window_active() && this.pending.is_none() {
                let library = files(this.dx);
                if let Some(i) = this.selected {
                    let name = &this.files[i].name;
                    if let Some(index) = library
                        .iter()
                        .position(|f| f.name.eq_ignore_ascii_case(name))
                    {
                        this.selected = Some(index);
                    } else {
                        // Keep the open document if its file was moved in Explorer.
                        let name = name.clone();
                        this.selected = None;
                        this.name.update(cx, |input, cx| input.reset(name, cx));
                        this.report(
                            "This file was moved or deleted. Save to recreate it.".into(),
                            cx,
                        );
                    }
                }
                this.files = library;
            }
            cx.notify();
        })
        .detach();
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
            completion: None,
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
        self.completion = None;
        if self.dirty() || matches!(next, Next::Delete) {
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
            Next::Delete => {
                let Some(i) = self.selected.filter(|&i| self.files[i].local) else {
                    return;
                };
                let name = &self.files[i].name;
                if let Err(msg) = shader(ShaderOp::Delete, self.dx, name, "") {
                    self.report(msg, cx);
                    return;
                }
                let library = files(self.dx);
                // A deleted override exposes the original bundled shader again.
                let next = library
                    .iter()
                    .position(|f| f.name.eq_ignore_ascii_case(name))
                    .or_else(|| library.len().checked_sub(1).map(|last| i.min(last)));
                profile = Some((self.dx, library));
                next
            }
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
        if let Some(i) = row {
            self.list.scroll_to_item(i);
        }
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

    fn open_folder(&mut self, cx: &mut Context<Self>) {
        self.completion = None;
        let Ok((_, path)) = shader(ShaderOp::Folder, self.dx, "", "") else {
            return self.report("Cannot locate the shader folder.".into(), cx);
        };
        if path.is_empty() {
            return self.report("Cannot locate the shader folder.".into(), cx);
        }
        if let Err(error) = std::fs::create_dir_all(&path) {
            return self.report(format!("Cannot create the shader folder. {error}"), cx);
        }
        cx.open_with_system(std::path::Path::new(&path));
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        self.completion = None;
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
        self.completion = None;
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

    fn accept(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.completion.take()
            && let Some(&(signature, _)) = menu.entries.get(index)
        {
            let call = signature.split_inclusive('(').next().unwrap_or(signature);
            w.focus(&self.focus, cx);
            self.edit(menu.start..self.doc.caret, call, w, cx);
        }
    }

    fn complete_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(menu) = &mut self.completion else {
            return false;
        };
        let active = menu.active;
        match key {
            "up" | "pageup" => {
                menu.active = active.saturating_sub(if key == "up" { 1 } else { PAGE })
            }
            "down" | "pagedown" => {
                menu.active =
                    (active + if key == "down" { 1 } else { PAGE }).min(menu.entries.len() - 1)
            }
            "enter" | "tab" => self.accept(active, w, cx),
            "escape" => self.completion = None,
            _ => return false,
        }
        true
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
        self.completion = None;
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
        } else if self.focus.is_focused(w) && !ctrl && !mods.alt && self.complete_key(key, w, cx) {
            // Keep Enter, Tab and Escape inside the completion list.
        } else if key == "escape" || toggle {
            if !e.is_held {
                self.request(Next::Close, w, cx);
            }
        } else if ctrl && key == "space" && self.focus.is_focused(w) {
            self.completion = Completion::at(&self.doc, true);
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
                    self.completion = None;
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
                    self.completion = None;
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
    fn suggestions(&self, t: &Theme, w: &Window, cx: &Context<Self>) -> Option<Div> {
        let menu = self.completion.as_ref()?;
        if !self.focus.is_focused(w) || self.pending.is_some() {
            return None;
        }
        let (line, col) = self.doc.position(menu.start);
        let pos = self.scroll.bounds().origin
            + self.scroll.offset()
            + point(px(GUTTER + self.cell * col as f32), px(ROW * line as f32));
        let viewport = w.viewport_size();
        let width = px(360.).min(viewport.width - px(16.));
        let count = menu.entries.len().min(PAGE);
        let first = menu
            .active
            .saturating_sub(PAGE / 2)
            .min(menu.entries.len() - count);
        let height = px(118. + count as f32 * 28.);
        let left = pos
            .x
            .clamp(px(8.), (viewport.width - width - px(8.)).max(px(8.)));
        let below = pos.y + px(ROW + 3.);
        let above = pos.y - height - px(3.);
        let top = if below + height < viewport.height || above < px(8.) {
            below.min(viewport.height - height).max(px(8.))
        } else {
            above
        };
        Some(
            div()
                .absolute()
                .occlude()
                .left(left)
                .top(top)
                .w(width)
                .flex()
                .flex_col()
                .bg(rgb(t.panel))
                .border_1()
                .border_color(rgb(t.edge))
                .p(px(6.))
                .rounded(px(9.))
                .shadow_md()
                .children(menu.entries.iter().enumerate().skip(first).take(count).map(
                    |(i, &(signature, _))| {
                        div()
                            .id(("hlsl-suggestion", i))
                            .cursor_pointer()
                            .role(Role::Button)
                            .aria_label(signature)
                            .aria_selected(i == menu.active)
                            .flex()
                            .items_center()
                            .h(px(28.))
                            .px(px(8.))
                            .rounded(px(5.))
                            .typeset(Type::ChapterTime)
                            .when(i == menu.active, |s| {
                                s.bg(rgb(t.accent).opacity(0.16)).text_color(rgb(t.accent))
                            })
                            .when(i != menu.active, |s| s.hover(|s| s.bg(rgb(t.raised))))
                            .child(signature)
                            .on_click(cx.listener(move |this, _, w, cx| this.accept(i, w, cx)))
                    },
                ))
                .child(
                    div()
                        .pt(px(6.))
                        .px(px(8.))
                        .typeset(Type::Help)
                        .text_color(rgb(t.muted))
                        .child(menu.entries[menu.active].1),
                ),
        )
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
            .on_scroll(cx.listener(|this, _, _, cx| {
                if this.completion.take().is_some() {
                    cx.notify();
                }
            }))
            .track_scroll(&self.scroll)
            .role(Role::TextInput)
            .aria_label("HLSL source")
            .aria_value(doc.text.clone())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, w, cx| {
                    this.completion = None;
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
        self.completion = None;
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
        if text.len() == 1 && text.as_bytes()[0].is_ascii_alphanumeric() {
            self.completion = Completion::at(&self.doc, false);
        }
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

fn tool(label: &'static str, image: &'static str, t: &Theme) -> Stateful<Div> {
    div()
        .id(label)
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .rounded(px(7.))
        .flex()
        .items_center()
        .justify_center()
        .size(px(30.))
        .bg(rgb(t.raised))
        .hover(|s| s.bg(rgb(t.text).opacity(0.15)))
        .child(icon(image, t.text, 16.))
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
                    )
                    .child(
                        tool("Open shader folder", "folder", t)
                            .on_click(cx.listener(|this, _, _, cx| this.open_folder(cx))),
                    )
                    .when(self.selected.is_some_and(|i| self.files[i].local), |r| {
                        r.child(tool("Delete shader file", "trash", t).on_click(
                            cx.listener(|this, _, w, cx| this.request(Next::Delete, w, cx)),
                        ))
                    }),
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
            .children(self.suggestions(t, w, cx))
            .when_some(self.pending, |root, next| {
                let delete = matches!(next, Next::Delete);
                let question = if delete {
                    format!("Delete {}.hlsl?", self.label(cx))
                } else {
                    "Discard unsaved shader changes?".to_owned()
                };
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
                                .w(px(392.))
                                .p(px(20.))
                                .flex()
                                .flex_col()
                                .gap(px(18.))
                                .rounded(px(12.))
                                .child(
                                    div()
                                        .typeset(Type::GroupHeading)
                                        .child(question),
                                )
                                .when(delete, |d| {
                                    d.child(div().typeset(Type::Help).text_color(rgb(t.muted))
                                        .child("This permanently removes the local file and discards unsaved edits. Bundled originals stay available."))
                                })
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
                                        .child(button(if delete { "Delete" } else { "Discard" }, t).on_click(cx.listener(
                                            move |this, _, w, cx| this.switch(next, w, cx),
                                        ))),
                                ),
                        ),
                )
            })
    }
}

// Signatures and help from MPC-BE 1.9.3 ShaderEditorDlg.cpp (s_HLSLFuncs).
#[rustfmt::skip]
const HLSL: &[(&str, &str)] = &[
    ("abs(x)", "Absolute value (per component)."),
    ("acos(x)", "Returns the arccosine of each component of x. Each component should be in the range [-1, 1]."),
    ("all(x)", "Test if all components of x are nonzero."),
    ("any(x)", "Test is any component of x is nonzero."),
    ("asin(x)", "Returns the arcsine of each component of x. Each component should be in the range [-pi/2, pi/2]."),
    ("atan(x)", "Returns the arctangent of x. The return values are in the range [-pi/2, pi/2]."),
    ("atan2(y, x)", "Returns the arctangent of y/x. The signs of y and x are used to determine the quadrant of the return values in the range [-pi, pi]. atan2 is well-defined for every point other than the origin, even if x equals 0 and y does not equal 0."),
    ("ceil(x)", "Returns the smallest integer which is greater than or equal to x."),
    ("clamp(x, min, max)", "Clamps x to the range [min, max]."),
    ("clip(x)", "Discards the current pixel, if any component of x is less than zero. This can be used to simulate clip planes, if each component of x represents the distance from a plane."),
    ("cos(x)", "Returns the cosine of x."),
    ("cosh(x)", "Returns the hyperbolic cosine of x."),
    ("cross(a, b)", "Returns the cross product of two 3D vectors a and b."),
    ("D3DCOLORtoUBYTE4(x)", "Swizzles and scales components of the 4D vector x to compensate for the lack of UBYTE4 support in some hardware."),
    ("ddx(x)", "Returns the partial derivative of x with respect to the screen-space x-coordinate."),
    ("ddy(x)", "Returns the partial derivative of x with respect to the screen-space y-coordinate."),
    ("degrees(x)", "Converts x from radians to degrees."),
    ("determinant(m)", "Returns the determinant of the square matrix m."),
    ("distance(a, b)", "Returns the distance between two points a and b."),
    ("dot(a, b)", "Returns the dot product of two vectors a and b."),
    ("exp(x)", "Returns the base-e exponent ex."),
    ("exp2(value a)", "Base 2 Exp (per component)."),
    ("faceforward(n, i, ng)", "Returns -n * sign(dot(i, ng))."),
    ("floor(x)", "Returns the greatest integer which is less than or equal to x."),
    ("fmod(a, b)", "Returns the floating point remainder f of a / b such that a = i * b + f, where i is an integer, f has the same sign as x, and the absolute value of f is less than the absolute value of b."),
    ("frac(x)", "Returns the fractional part f of x, such that f is a value greater than or equal to 0, and less than 1."),
    ("frc(value a)", "Fractional part (per component)."),
    ("frexp(x, out exp)", "Returns the mantissa and exponent of x. frexp returns the mantissa, and the exponent is stored in the output parameter exp. If x is 0, the function returns 0 for both the mantissa and the exponent."),
    ("fwidth(x)", "Returns abs(ddx(x))+abs(ddy(x))."),
    ("isfinite(x)", "Returns true if x is finite, false otherwise."),
    ("isinf(x)", "Returns true if x is +INF or -INF, false otherwise."),
    ("isnan(x)", "Returns true if x is NAN or QNAN, false otherwise."),
    ("ldexp(x, exp)", "Returns x * 2exp."),
    ("len(value a)", "Vector length."),
    ("length(v)", "Returns the length of the vector v."),
    ("lerp(a, b, s)", "Returns a + s(b - a). This linearly interpolates between a and b, such that the return value is a when s is 0, and b when s is 1."),
    ("lit(ndotl, ndoth, m)", "Returns a lighting vector (ambient, diffuse, specular, 1): ambient = 1; diffuse = (ndotl < 0) ? 0 : ndotl; specular = (ndotl < 0) || (ndoth < 0) ? 0 : (ndoth * m);"),
    ("log(x)", "Returns the base-e logarithm of x. If x is negative, the function returns indefinite. If x is 0, the function returns +INF."),
    ("log10(x)", "Returns the base-10 logarithm of x. If x is negative, the function returns indefinite. If x is 0, the function returns +INF."),
    ("log2(x)", "Returns the base-2 logarithm of x. If x is negative, the function returns indefinite. If x is 0, the function returns +INF."),
    ("max(a, b)", "Selects the greater of a and b."),
    ("min(a, b)", "Selects the lesser of a and b."),
    ("modf(x, out ip)", "Splits the value x into fractional and integer parts, each of which has the same sign and x. The signed fractional portion of x is returned. The integer portion is stored in the output parameter ip."),
    ("mul(a, b)", "Performs matrix multiplication between a and b. If a is a vector, it treated as a row vector. If b is a vector, it is treated as a column vector. The inner dimension acolumns and brows must be equal. The result has the dimension arows x bcolumns."),
    ("noise(x)", "Not yet implemented."),
    ("normalize(v)", "Returns the normalized vector v / length(v). If the length of v is 0, the result is indefinite."),
    ("pow(x, y)", "Returns x^y."),
    ("radians(x)", "Converts x from degrees to radians."),
    ("reflect(i, n)", "Returns the reflection vector v, given the entering ray direction i, and the surface normal n. Such that v = i - 2 * dot(i, n) * n"),
    ("refract(i, n, eta)", "Returns the refraction vector v, given the entering ray direction i, the surface normal n, and the relative index of refraction eta. If the angle between i and n is too great for a given eta, refract returns (0,0,0)."),
    ("round(x)", "Rounds x to the nearest integer."),
    ("rsqrt(x)", "Returns 1 / sqrt(x)."),
    ("saturate(x)", "Clamps x to the range [0, 1]."),
    ("sign(x)", "Computes the sign of x. Returns -1 if x is less than 0, 0 if x equals 0, and 1 if x is greater than zero."),
    ("sin(x)", "Returns the sine of x."),
    ("sincos(x, out s, out c)", "Returns the sine and cosine of x. sin(x) is stored in the output parameter s. cos(x) is stored in the output parameter c."),
    ("sinh(x)", "Returns the hyperbolic sine of x."),
    ("smoothstep(min, max, x)", "Returns 0 if x < min. Returns 1 if x > max. Returns a smooth Hermite interpolation between 0 and 1, if x is in the range [min, max]."),
    ("sqrt(value a)", "Square root (per component)."),
    ("step(a, x)", "Returns (x >= a) ? 1 : 0."),
    ("tan(x)", "Returns the tangent of x."),
    ("tanh(x)", "Returns the hyperbolic tangent of x."),
    ("tex1D(s, t)", "1D texture lookup. s is a sampler or a sampler1D object. t is a scalar."),
    ("tex1D(s, t, ddx, ddy)", "1D texture lookup, with derivatives. s is a sampler or sampler1D object. t, ddx, and ddy are scalars."),
    ("tex1Dbias(s, t)", "1D biased texture lookup. s is a sampler or sampler1D object. t is a 4D vector. The mip level is biased by t.w before the lookup takes place."),
    ("tex1Dgrad(s, t, ddx, ddy)", "1D texture lookup with a gradient."),
    ("tex1Dlod(s, t)", "1D texture lookup with LOD."),
    ("tex1Dproj(s, t)", "1D projective texture lookup. s is a sampler or sampler1D object. t is a 4D vector. t is divided by its last component before the lookup takes place."),
    ("tex2D(s, t)", "2D texture lookup. s is a sampler or a sampler2D object. t is a 2D texture coordinate."),
    ("tex2D(s, t, ddx, ddy)", "2D texture lookup, with derivatives. s is a sampler or sampler2D object. t, ddx, and ddy are 2D vectors."),
    ("tex2Dbias(s, t)", "2D biased texture lookup. s is a sampler or sampler2D object. t is a 4D vector. The mip level is biased by t.w before the lookup takes place."),
    ("tex2Dgrad(s, t, ddx, ddy)", "2D texture lookup with a gradient."),
    ("tex2Dlod(s, t)", "2D texture lookup with LOD."),
    ("tex2Dproj(s, t)", "2D projective texture lookup. s is a sampler or sampler2D object. t is a 4D vector. t is divided by its last component before the lookup takes place."),
    ("tex3D(s, t)", "3D volume texture lookup. s is a sampler or a sampler3D object. t is a 3D texture coordinate."),
    ("tex3D(s, t, ddx, ddy)", "3D volume texture lookup, with derivatives. s is a sampler or sampler3D object. t, ddx, and ddy are 3D vectors."),
    ("tex3Dbias(s, t)", "3D biased texture lookup. s is a sampler or sampler3D object. t is a 4D vector. The mip level is biased by t.w before the lookup takes place."),
    ("tex3Dgrad(s, t, ddx, ddy)", "3D texture lookup with a gradient."),
    ("tex3Dlod(s, t)", "3D texture lookup with LOD."),
    ("tex3Dproj(s, t)", "3D projective volume texture lookup. s is a sampler or sampler3D object. t is a 4D vector. t is divided by its last component before the lookup takes place."),
    ("texCUBE(s, t)", "3D cube texture lookup. s is a sampler or a samplerCUBE object. t is a 3D texture coordinate."),
    ("texCUBE(s, t, ddx, ddy)", "3D cube texture lookup, with derivatives. s is a sampler or samplerCUBE object. t, ddx, and ddy are 3D vectors."),
    ("texCUBEbias(s, t)", "3D biased cube texture lookup. s is a sampler or samplerCUBE object. t is a 4-dimensional vector. The mip level is biased by t.w before the lookup takes place."),
    ("texCUBEgrad(s, t, ddx, ddy)", "Cube texture lookup with a gradient."),
    ("texCUBElod(s, t)", "Cube texture lookup with LOD."),
    ("texCUBEproj(s, t)", "3D projective cube texture lookup. s is a sampler or samplerCUBE object. t is a 4D vector. t is divided by its last component before the lookup takes place."),
    ("transpose(m)", "Returns the transpose of the matrix m. If the source is dimension mrows x mcolumns, the result is dimension mcolumns x mrows."),
    ("trunc(x)", "Truncates floating-point value(s) to integer value(s)"),
    ("abort()", "Terminates the current draw or dispatch call being executed."),
    ("asfloat(x)", "Convert the input type to a float."),
    ("asint(x)", "Convert the input type to an integer."),
    ("asuint(x)", "Convert the input type to an unsigned integer."),
];
