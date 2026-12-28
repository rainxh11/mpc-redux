use super::*;
use std::path::{Path, PathBuf};

pub(super) const EXPORT: &str = "catalog.general.export";

impl Snapshot {
    fn export_extension(&self) -> &'static str {
        if self
            .options
            .iter()
            .any(|s| s.id == "catalog.general.profile_toml")
        {
            return "toml";
        }
        if self
            .options
            .iter()
            .any(|s| s.id == "catalog.general.profile_registry" && s.unavailable.is_some())
        {
            "reg"
        } else {
            "ini"
        }
    }
}

fn export_target(path: &Path, extension: &str) -> PathBuf {
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case(extension))
    {
        path.to_owned()
    } else {
        path.with_extension(extension)
    }
}

impl Settings {
    pub(super) fn choose_export(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        self.last_export = None;
        let extension = self.store.read(cx).snapshot().export_extension();
        let name = format!("MPC-REDUX-settings.{extension}");
        // GPUI captures the active HWND here, before we yield the Settings click.
        let picker = cx.prompt_for_new_path(Path::new(""), Some(&name));
        cx.notify();
        cx.spawn_in(w, async move |weak, cx| {
            let selection = match picker.await {
                Ok(Ok(None)) => return,
                Ok(Ok(Some(path))) => {
                    // Save As only confirms replacement of the exact path typed.
                    // Checking a corrected path can involve a network share.
                    cx.background_executor()
                        .spawn(async move {
                            let target = export_target(&path, extension);
                            let confirm = target != path
                                && target.try_exists().map_err(|error| {
                                    format!("Could not check the export destination. {error}")
                                })?;
                            Ok((target, confirm))
                        })
                        .await
                }
                _ => Err("Could not open the settings export dialog.".to_owned()),
            };
            let _ = cx.update(|w, cx| {
                weak.update(cx, |this, cx| {
                    if this.mode != Mode::Browse {
                        return;
                    }
                    match selection {
                        Ok((path, false)) => this.export_to(path, w, cx),
                        Ok((path, true)) => {
                            this.mode = Mode::ReplaceExport(path);
                            this.detail_scroll = ScrollHandle::new();
                            w.focus(&this.focus, cx);
                        }
                        Err(error) => this.error = Some(error),
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }

    pub(super) fn export_to(&mut self, path: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        let data = self.store.read(cx).snapshot();
        if export_target(&path, data.export_extension()) != path
            || !data
                .options
                .iter()
                .any(|s| s.id == EXPORT && s.unavailable.is_none())
        {
            self.cancel(w, cx);
            self.error = Some("The settings location changed. Choose a new export file.".into());
            return;
        }
        if data.export_extension() == "toml"
            && let Err(error) = self.store.update(cx, |store, _| store.flush())
        {
            self.error = Some(format!("Could not save settings before export. {error}"));
            return;
        }
        let message = format!("Settings exported to {}", path.display());
        self.send(Change::ExportSettings(path), w, cx);
        if self.error.is_none() {
            self.last_export = Some(message);
        }
    }
}

/// The editor owns the draft. Choosing a path never saves the setting.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PathPicker {
    File,
    Folder,
    SearchFolders,
}

impl PathPicker {
    pub fn button<V: 'static>(
        self,
        label: impl Into<SharedString>,
        field: &Entity<Input>,
        t: &Theme,
        cx: &Context<V>,
        still_editing: impl Fn(&V) -> bool + Clone + 'static,
        set_error: fn(&mut V, Option<String>),
    ) -> Stateful<Div> {
        let field = field.clone();
        button(("browse-path", field.entity_id()), label, t)
            .flex_none()
            .size(px(34.))
            .bg(rgb(t.raised))
            .child(icon("folder", 17., t.text))
            .on_click(cx.listener(move |_, _, w, cx| {
                let field = field.clone();
                let still_editing = still_editing.clone();
                let draft = field.read(cx).content.clone();
                let result = self.prompt(draft.clone(), cx);
                cx.spawn_in(w, async move |weak, cx| {
                    let result = result.await;
                    let _ = cx.update(|w, cx| {
                        weak.update(cx, |this, cx| {
                            if !still_editing(this) || field.read(cx).content != draft {
                                return;
                            }
                            match result {
                                Ok(Some(path)) => {
                                    field.update(cx, |input, cx| input.reset(path, cx));
                                    set_error(this, None);
                                }
                                Ok(None) => {}
                                Err(message) => set_error(this, Some(message)),
                            }
                            w.focus(&field.read(cx).focus.clone(), cx);
                            cx.notify();
                        })
                    });
                })
                .detach();
            }))
    }

    fn prompt(
        self,
        current: String,
        cx: &mut App,
    ) -> impl Future<Output = Result<Option<String>, String>> + use<> {
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: self == Self::File,
            directories: self != Self::File,
            multiple: self == Self::SearchFolders,
            prompt: Some(
                match self {
                    Self::File => "Choose file",
                    Self::Folder => "Choose folder",
                    Self::SearchFolders => "Add folders",
                }
                .into(),
            ),
        });
        async move {
            match picker.await {
                Ok(Ok(Some(paths))) if !paths.is_empty() => self.selected(current, paths).map(Some),
                Ok(Ok(_)) => Ok(None),
                _ => Err("Could not open the path picker.".into()),
            }
        }
    }

    fn selected(self, mut draft: String, paths: Vec<PathBuf>) -> Result<String, String> {
        for path in paths {
            let path = path
                .into_os_string()
                .into_string()
                .map_err(|_| "The selected path contains invalid text.")?;
            if self != Self::SearchFolders {
                return Ok(path);
            }
            // MPC separates search folders with semicolons. Preserve relative
            // entries and wildcards exactly as the user entered them.
            if path.contains(';') {
                return Err("Search folder names cannot contain semicolons.".into());
            }
            if draft
                .split(';')
                .any(|p| p.trim().eq_ignore_ascii_case(&path))
            {
                continue;
            }
            if !draft.is_empty() && !draft.ends_with(';') {
                draft.push(';');
            }
            draft.push_str(&path);
        }
        Ok(draft)
    }
}

impl Setting {
    // Native option IDs are numeric array indices and can change across builds.
    pub(super) fn path_picker(&self, data: &Snapshot) -> Option<PathPicker> {
        if !matches!(self.value, Value::Text(_)) || self.browse_action(data).is_some() {
            return None;
        }
        match (self.group.as_str(), self.label.as_str()) {
            _ if matches!(self.id.as_str(), "http.folder" | "torrent.folder") => Some(PathPicker::Folder),
            ("Advanced", "FFmpeg executable") | ("Online video", "yt-dlp executable") => {
                Some(PathPicker::File)
            }
            ("DVD", "DVD path") | ("Web server", "Web root") => Some(PathPicker::Folder),
            ("Audio", "External audio search paths")
            | ("Subtitles", "External subtitle search paths") => Some(PathPicker::SearchFolders),
            _ => None,
        }
    }

    pub(super) fn browse_action<'a>(&self, data: &'a Snapshot) -> Option<&'a Setting> {
        let id = self.browse_id()?;
        data.options
            .iter()
            .find(|s| s.id == id && matches!(s.value, Value::Action { confirm: false }))
    }

    pub(super) fn browse_id(&self) -> Option<&'static str> {
        match (self.group.as_str(), self.label.as_str()) {
            ("DVD", "DVD path") => Some("catalog.network.dvd.browse"),
            ("Online video", "yt-dlp executable") => Some("catalog.network.online.browse"),
            ("Web server", "Web root") => Some("catalog.network.web.browse"),
            _ => None,
        }
    }
}
