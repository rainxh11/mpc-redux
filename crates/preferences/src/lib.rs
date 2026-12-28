//! Shared preferences and modeless Canopy Settings for GPUI.
use gpui::{App, Context, Task, WindowHandle};
use serde::{Deserialize, Serialize};
use std::{
    cell::OnceCell,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::LazyLock,
    time::Duration,
};

pub mod config;
mod gpuikit;
pub mod hotkeys;
mod interface;
pub use gpuikit::{Input, Slider, switch_row};
pub use interface::{ColorMode, InterfaceStyle, InterfaceThemes};
mod window;
pub use window::{PathPicker, Wheel, open, open_dialog, open_formats, open_page};

/// GPUI's ordinary mouse-up handler only runs on a hovered hitbox. A modal
/// or popover can occlude its own window root, so also listen for the
/// complementary non-hovered case. Exactly one listener handles each release.
pub trait WindowBack: gpui::InteractiveElement + Sized {
    fn on_window_back(
        self,
        listener: impl Fn(&gpui::MouseUpEvent, &mut gpui::Window, &mut App) + 'static,
    ) -> Self {
        let button = gpui::MouseButton::Navigate(gpui::NavigationDirection::Back);
        let listener = std::rc::Rc::new(listener);
        let outside = listener.clone();
        self.on_mouse_up_out(button, move |e, w, cx| outside(e, w, cx))
            .on_mouse_up(button, move |e, w, cx| listener(e, w, cx))
    }
}

impl<T: gpui::InteractiveElement> WindowBack for T {}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Theme {
    #[serde(skip)]
    pub id: String,
    pub name: String,
    pub light: bool,
    #[serde(deserialize_with = "color")]
    pub base: u32,
    #[serde(deserialize_with = "color")]
    pub panel: u32,
    #[serde(deserialize_with = "color")]
    pub raised: u32,
    #[serde(deserialize_with = "color")]
    pub text: u32,
    #[serde(deserialize_with = "color")]
    pub muted: u32,
    #[serde(deserialize_with = "color")]
    pub accent: u32,
    #[serde(deserialize_with = "color")]
    pub on_accent: u32,
    #[serde(deserialize_with = "color")]
    pub edge: u32,
    #[serde(deserialize_with = "color")]
    pub video_accent: u32,
    #[serde(deserialize_with = "color")]
    pub video_ink: u32,
    #[serde(deserialize_with = "color")]
    pub video_text: u32,
    #[serde(deserialize_with = "color")]
    pub scrim: u32,
}

fn color<'de, D: serde::Deserializer<'de>>(de: D) -> Result<u32, D::Error> {
    let s = String::deserialize(de)?;
    s.strip_prefix('#')
        .filter(|v| v.len() == 6 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        .and_then(|v| u32::from_str_radix(v, 16).ok())
        .ok_or_else(|| serde::de::Error::custom("expected #RRGGBB"))
}

pub static THEMES: LazyLock<Vec<Theme>> =
    LazyLock::new(|| read_themes(include_str!("../../../ui-design-system/tokens/themes.json")));
static VARIANTS: LazyLock<Vec<Theme>> = LazyLock::new(|| {
    read_themes(include_str!(
        "../../../ui-design-system/tokens/theme-variants.json"
    ))
});

impl Theme {
    pub fn palette(id: &str, light: bool) -> &'static Self {
        let index = THEMES.iter().position(|t| t.id == id).unwrap_or(0);
        let primary = &THEMES[index];
        if primary.light == light {
            primary
        } else {
            VARIANTS
                .iter()
                .find(|t| t.id == primary.id)
                .expect("missing palette variant")
        }
    }
}

fn read_themes(json: &str) -> Vec<Theme> {
    let tokens: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(json).expect("invalid bundled theme file");
    tokens
        .into_iter()
        .map(|(id, value)| {
            let mut theme: Theme = serde_json::from_value(value).expect("invalid bundled colors");
            theme.id = id;
            theme
        })
        .collect()
}

/// The background behind the controls, independent of auto-hide and tooltips.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OverlayMode {
    #[default]
    Windowed,
    Always,
    Never,
}

impl OverlayMode {
    pub fn visible(self, fullscreen: bool) -> bool {
        match self {
            Self::Windowed => !fullscreen,
            Self::Always => true,
            Self::Never => false,
        }
    }
}

#[test]
fn overlay_preserves_old_profiles_and_respects_both_window_states() {
    let prefs: Appearance = serde_json::from_str(r#"{"palette":"ember"}"#).unwrap();
    assert_eq!(prefs.overlay, OverlayMode::Windowed);
    assert_eq!(prefs.palette, "ember");
    for (mode, windowed, fullscreen) in [
        (OverlayMode::Windowed, true, false),
        (OverlayMode::Always, true, true),
        (OverlayMode::Never, false, false),
    ] {
        let value = serde_json::to_string(&mode).unwrap();
        let restored: OverlayMode = serde_json::from_str(&value).unwrap();
        assert_eq!(restored.visible(false), windowed);
        assert_eq!(restored.visible(true), fullscreen);
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Appearance {
    pub color_mode: ColorMode,
    pub use_interface_overrides: bool,
    pub overlay: OverlayMode,
    pub palette: String,
    pub acrylic_opacity: f32,
    pub chapter_markers: bool,
    pub seek_previews: bool,
    pub reduce_motion: bool,
    pub reduce_transparency: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            color_mode: ColorMode::System,
            use_interface_overrides: false,
            palette: "canopy".into(),
            overlay: OverlayMode::default(),
            acrylic_opacity: 0.78,
            chapter_markers: true,
            seek_previews: true,
            reduce_motion: false,
            reduce_transparency: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Page {
    #[default]
    Appearance,
    Player,
    Filters,
    Network,
    Devices,
    Playback,
    Video,
    Audio,
    Subtitles,
    Chapters,
    Hotkeys,
    Advanced,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub interface: InterfaceStyle,
    pub options: Vec<Setting>,
    pub shortcuts: Vec<Shortcut>,
    pub media_keys: Vec<String>,
    pub chapters: Vec<Chapter>,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    pub id: String,
    pub page: Page,
    pub group: String,
    pub label: String,
    pub description: String,
    pub value: Value,
    pub default: Value,
    pub choices: Vec<String>,
    pub unavailable: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Action { confirm: bool },
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
    Choice(usize),
}

impl Value {
    fn parse(&self, input: &str) -> Result<Self, String> {
        match self {
            Self::Int(_) => input
                .trim()
                .parse()
                .map(Self::Int)
                .map_err(|_| "Enter a whole number.".into()),
            Self::Float(_) => input
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .map(Self::Float)
                .ok_or_else(|| "Enter a finite number.".into()),
            Self::Text(_) => Ok(Self::Text(input.to_owned())),
            _ => Err("Select a value from the control.".into()),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shortcut {
    pub id: String,
    pub label: String,
    pub key: String,
    pub default: String,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Chapter {
    pub start_ms: u64,
    pub title: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackKind {
    Audio,
    Subtitle,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub kind: TrackKind,
    pub id: i32,
    pub label: String,
    pub selected: bool,
    /// The registered external file, if the renderer can identify it.
    /// This can be an internal torrent cache path. Never display it as a track name.
    pub path: Option<PathBuf>,
}

impl Track {
    fn source(&self) -> (TrackKind, i32, &str, Option<&Path>) {
        (self.kind, self.id, &self.label, self.path.as_deref())
    }

    fn audio_folder(&self) -> Option<std::borrow::Cow<'_, str>> {
        if self.kind != TrackKind::Audio {
            return None;
        }
        let parent = self.path.as_deref()?.parent()?;
        (!parent.as_os_str().is_empty()).then(|| parent.to_string_lossy())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    ExportSettings(PathBuf),
    ResetBindings(Vec<String>),
    FilterGroup {
        group: String,
        enabled: bool,
    },
    ResetSubtitleStyle,
    SetSubtitleOpacity(u8),
    Set {
        id: String,
        value: Value,
    },
    Bind {
        id: String,
        key: String,
        clear: Vec<String>,
    },
    Seek(u64),
    SelectTrack {
        kind: TrackKind,
        id: i32,
    },
}

impl Setting {
    fn is_opacity(&self) -> bool {
        self.group == "Subtitle colors" && matches!(self.value, Value::Int(_))
    }
}

impl Snapshot {
    // Resolve dependencies across the fixed native table and catalog, even
    // when only one search result is visible.
    fn disabled_reason(&self, row: &Setting) -> Option<&'static str> {
        let parent = |label: &str| {
            self.options
                .iter()
                .find(|s| s.group == row.group && s.label == label)
                .map(|s| &s.value)
        };
        match (row.group.as_str(), row.label.as_str()) {
            (
                "Window size",
                "Specified window width" | "Specified window height" | "Use current window size",
            ) if parent("Startup window size") != Some(&Value::Choice(2)) => {
                Some("Choose Specified size for Startup window size first.")
            }
            ("Advanced", "Update check interval (days)" | "Install updates automatically on exit")
                if parent("Check for updates automatically") == Some(&Value::Bool(false)) =>
            {
                Some("Turn on automatic update checks first.")
            }
            ("Audio", "Second audio renderer")
                if parent("Dual audio output") != Some(&Value::Bool(true)) =>
            {
                Some("Turn on Dual audio output to choose a second renderer.")
            }
            ("Processing", "Channel layout" | "Decode to stereo")
                if parent("Channel mixer") != Some(&Value::Bool(true)) =>
            {
                Some("Turn on Channel mixer to use this option.")
            }
            ("Processing", "Decode to stereo")
                if parent("Channel layout") != Some(&Value::Choice(1)) =>
            {
                Some("Choose Stereo for Channel layout to decode to stereo.")
            }
            ("Processing", "Gain (dB)")
                if parent("Automatic volume control") == Some(&Value::Bool(true)) =>
            {
                Some("Turn off Automatic volume control to adjust gain manually.")
            }
            ("Processing", "Boost quiet audio" | "Normalization level" | "Release time")
                if parent("Automatic volume control") != Some(&Value::Bool(true)) =>
            {
                Some("Turn on Automatic volume control to use this option.")
            }
            ("Processing", "Audio time shift (ms)")
                if parent("Enable audio time shift") != Some(&Value::Bool(true)) =>
            {
                Some("Enable audio time shift to adjust the delay.")
            }
            ("Rendering", "Horizontal position (%)" | "Vertical position (%)")
                if parent("Override placement") == Some(&Value::Bool(false)) =>
            {
                Some("Turn on Override placement to set the position.")
            }
            ("Rendering", "Allow dropping subpictures")
                if parent("Buffered subpictures") == Some(&Value::Int(0)) =>
            {
                Some("Buffer at least one subpicture to allow dropping.")
            }
            (
                "Subtitles",
                "Reload changed files" | "Use Subresync" | "Disable internal subtitles",
            ) if matches!(parent("Renderer"), Some(Value::Choice(index)) if *index != 1) => {
                Some("Choose the internal subtitle renderer to use this option.")
            }
            _ => None,
        }
    }

    // Linking belongs to the open editor. A native snapshot only carries the
    // four saved channel values and initializes its synthetic link row to off.
    fn retain_opacity_link(&mut self, previous: &Self) {
        if previous
            .options
            .iter()
            .any(|s| s.id == "subtitle.link" && s.value == Value::Bool(true))
            && let Some(link) = self.options.iter_mut().find(|s| s.id == "subtitle.link")
        {
            link.value = Value::Bool(true);
        }
    }

    // MPC-BE links the four alpha sliders for this edit session. Start at
    // their mean before applying subsequent changes to all four colors.
    fn linked_opacity(&self, change: &Change) -> Result<Option<u8>, String> {
        let Change::Set { id, value } = change else {
            return Ok(None);
        };
        if id == "subtitle.link" && value == &Value::Bool(true) {
            let mut sum = 0;
            let mut n = 0;
            for row in self.options.iter().filter(|r| r.is_opacity()) {
                if let Value::Int(amount) = row.value {
                    sum += amount;
                    n += 1;
                }
            }
            if n != 0 {
                return Ok(Some((sum / n) as u8));
            }
        } else if let Value::Int(v) = value
            && self.options.iter().any(|s| s.id == *id && s.is_opacity())
            && self
                .options
                .iter()
                .any(|s| s.id == "subtitle.link" && s.value == Value::Bool(true))
        {
            return Ok(Some(
                u8::try_from(*v).map_err(|_| "Opacity must be between 0 and 255.")?,
            ));
        }
        Ok(None)
    }
    fn choices<'a>(&'a self, row: &'a Setting) -> &'a [String] {
        if row.id.starts_with("media.") {
            &self.media_keys
        } else {
            &row.choices
        }
    }
    fn collision(&self, id: &str, value: &Value) -> Option<&str> {
        let prefix = match value {
            Value::Choice(i) if *i > 0 && id.starts_with("media.") => "media.",
            Value::Text(alias) if !alias.is_empty() && id.starts_with("alias.") => "alias.",
            _ => return None,
        };
        self.options
            .iter()
            .find(|s| {
                s.id != id
                    && s.id.starts_with(prefix)
                    && match (&s.value, value) {
                        (Value::Text(a), Value::Text(b)) => a.eq_ignore_ascii_case(b),
                        _ => s.value == *value,
                    }
            })
            .map(|s| s.label.as_str())
    }
    fn conflicts(&self, id: &str, key: &str) -> Vec<String> {
        self.shortcuts
            .iter()
            .filter(|s| s.id != id && !key.is_empty() && s.key.eq_ignore_ascii_case(key))
            .map(|s| s.id.clone())
            .collect()
    }

    fn shortcut_conflict(&self, id: &str, key: &str) -> Option<&str> {
        if key.is_empty() {
            return None;
        }
        self.shortcuts
            .iter()
            .find(|s| s.id != id && s.key.eq_ignore_ascii_case(key))
            .map(|s| s.label.as_str())
    }

    // Upstream restores only the selected commands. Predict the resulting
    // table, including other owners that are hidden by a search filter.
    fn reset_conflicts(&self, ids: &[String]) -> Vec<String> {
        let mut result = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let selected: std::collections::HashSet<_> = ids.iter().map(String::as_str).collect();
        for command in &self.shortcuts {
            let key = &command.default;
            if !selected.contains(command.id.as_str())
                || key.is_empty()
                || !seen.insert(key.to_ascii_lowercase())
            {
                continue;
            }
            let owners: Vec<_> = self
                .shortcuts
                .iter()
                .filter(|s| {
                    let after = if selected.contains(s.id.as_str()) {
                        &s.default
                    } else {
                        &s.key
                    };
                    key.eq_ignore_ascii_case(after)
                })
                .map(|s| s.label.as_str())
                .collect();
            if owners.len() > 1 {
                result.push(format!("{} · {}", hotkeys::display(key), owners.join(", ")));
            }
        }
        result
    }

    fn accept(&mut self, change: Change) {
        match change {
            Change::Set { id, value } => {
                if let Some(s) = self.options.iter_mut().find(|s| s.id == id) {
                    s.value = value;
                }
            }
            Change::ResetBindings(ids) => {
                for s in &mut self.shortcuts {
                    if ids.contains(&s.id) {
                        s.key.clone_from(&s.default);
                    }
                }
            }
            Change::FilterGroup { group, enabled } => {
                for s in &mut self.options {
                    if s.group == group && matches!(s.value, Value::Bool(_)) {
                        s.value = Value::Bool(enabled);
                    }
                }
            }
            Change::Bind { id, key, clear } => {
                for s in &mut self.shortcuts {
                    if s.id == id {
                        s.key.clone_from(&key);
                    } else if clear.contains(&s.id) {
                        s.key.clear();
                    }
                }
            }
            Change::SelectTrack { kind, id } => {
                for t in &mut self.tracks {
                    if t.kind == kind {
                        t.selected = t.id == id;
                    }
                }
            }
            Change::ResetSubtitleStyle => {
                for s in &mut self.options {
                    if matches!(
                        s.group.as_str(),
                        "Subtitle colors"
                            | "Subtitle font"
                            | "Subtitle outline"
                            | "Subtitle position"
                    ) {
                        s.value = s.default.clone();
                    }
                }
            }
            Change::SetSubtitleOpacity(n) => {
                for s in self.options.iter_mut().filter(|s| s.is_opacity()) {
                    s.value = Value::Int(n.into())
                }
            }
            Change::Seek(_) | Change::ExportSettings(_) => {}
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Preferences {
    appearance: Appearance,
    page: Page,
}

impl Preferences {
    #[cfg(test)]
    fn load(path: &Path) -> Self {
        Self::load_with_timeline(path, true, true)
    }

    fn load_with_timeline(path: &Path, previews: bool, markers: bool) -> Self {
        let saved: serde_json::Value = if path.extension().is_some_and(|e| e == "toml") {
            match config::read_or_import(
                path,
                "preferences",
                &config::legacy_path("appearance.json"),
            ) {
                Ok(Some(value)) => value,
                Ok(None) => serde_json::Value::Null,
                Err(_) => serde_json::Value::Null,
            }
        } else {
            fs::read(path)
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default()
        };
        // A pre-existing MPC-BE profile can supply either field. A partial
        // appearance.json must only override the fields it actually stores.
        let mut prefs = Self::deserialize(&saved).unwrap_or_default();
        let a = &mut prefs.appearance;
        a.seek_previews = saved["appearance"]["seek_previews"]
            .as_bool()
            .unwrap_or(previews);
        a.chapter_markers = saved["appearance"]["chapter_markers"]
            .as_bool()
            .unwrap_or(markers);
        if !THEMES.iter().any(|t| t.id == a.palette) {
            a.palette = "canopy".into();
        }
        a.acrylic_opacity = (a.acrylic_opacity * 100.).round().clamp(60., 100.) / 100.;
        prefs
    }

    fn save(&self, path: &Path) -> io::Result<()> {
        if path.extension().is_some_and(|e| e == "toml") {
            return config::write_after_import(
                path,
                "preferences",
                self,
                &config::legacy_path("appearance.json"),
            );
        }
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer_pretty(&mut file, self)?;
        file.flush()?;
        file.as_file().sync_all()?;
        file.persist(path).map_err(|e| e.error)?;
        Ok(())
    }
}

type Handler = dyn FnMut(Change, &mut App) -> Result<(), String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WinLircStatus {
    Off,
    Disconnected,
    Connecting,
    Connected,
}

struct WinLirc {
    status: Box<dyn Fn() -> WinLircStatus>,
    reconnect: Box<dyn Fn() -> Result<(), String>>,
}

#[derive(Clone, Copy)]
struct DialogAction {
    handles: fn(&str) -> bool,
    open: fn(&str, isize) -> Result<(), String>,
}

pub struct Store {
    path: PathBuf,
    prefs: Preferences,
    themes: OnceCell<InterfaceThemes>,
    system_light: bool,
    interface_preview: Option<InterfaceStyle>,
    snapshot: Snapshot,
    track_revision: u64,
    handler: Box<Handler>,
    dialog_action: Option<DialogAction>,
    winlirc: Option<WinLirc>,
    reload: Option<Box<dyn Fn() -> Snapshot>>,
    subtitle_sample: Option<Box<dyn Fn() -> Option<std::sync::Arc<gpui::RenderImage>>>>,
    logo_preview: Option<fn(&str) -> Option<std::sync::Arc<gpui::RenderImage>>>,
    window: Option<WindowHandle<window::Settings>>,
    opening: bool,
    save_task: Option<Task<()>>,
    dirty: bool,
    save_error: Option<String>,
}

impl Store {
    pub fn new(
        path: PathBuf,
        snapshot: Snapshot,
        handler: impl FnMut(Change, &mut App) -> Result<(), String> + 'static,
    ) -> Self {
        let defaults = Appearance::default();
        Self::from_profile(
            path,
            snapshot,
            defaults.seek_previews,
            defaults.chapter_markers,
            handler,
        )
    }

    pub fn from_profile(
        path: PathBuf,
        snapshot: Snapshot,
        previews: bool,
        markers: bool,
        handler: impl FnMut(Change, &mut App) -> Result<(), String> + 'static,
    ) -> Self {
        let prefs = Preferences::load_with_timeline(&path, previews, markers);
        Self {
            themes: OnceCell::new(),
            system_light: false,
            interface_preview: None,
            prefs,
            path,
            snapshot,
            track_revision: 0,
            handler: Box::new(handler),
            dialog_action: None,
            winlirc: None,
            reload: None,
            subtitle_sample: None,
            logo_preview: None,
            window: None,
            opening: false,
            save_task: None,
            dirty: false,
            save_error: None,
        }
    }

    /// Keep the native provider on the GUI apartment. The settings window
    /// requests a new sample only when its subtitle preferences change.
    pub fn with_subtitle_preview(
        mut self,
        render: impl Fn() -> Option<std::sync::Arc<gpui::RenderImage>> + 'static,
    ) -> Self {
        self.subtitle_sample = Some(Box::new(render));
        self
    }

    pub fn subtitle_preview(&self) -> Option<std::sync::Arc<gpui::RenderImage>> {
        self.subtitle_sample.as_ref()?()
    }

    /// Decode a draft path without changing the player's active logo.
    pub fn with_logo_preview(
        mut self,
        render: fn(&str) -> Option<std::sync::Arc<gpui::RenderImage>>,
    ) -> Self {
        self.logo_preview = Some(render);
        self
    }

    pub fn with_reload(mut self, read: impl Fn() -> Snapshot + 'static) -> Self {
        self.reload = Some(Box::new(read));
        self
    }

    /// Both callbacks run on the UI thread. Read the current client state
    /// without blocking, and start a reconnect using the saved address.
    pub fn with_winlirc(
        mut self,
        status: impl Fn() -> WinLircStatus + 'static,
        reconnect: impl Fn() -> Result<(), String> + 'static,
    ) -> Self {
        self.winlirc = Some(WinLirc {
            status: Box::new(status),
            reconnect: Box::new(reconnect),
        });
        self
    }

    /// Run owner-modal native actions on the UI thread outside GPUI's update.
    /// Both callbacks receive the full setting ID. The second also gets the
    /// Settings window's HWND, valid only during that call.
    pub fn with_dialog_action(
        mut self,
        handles: fn(&str) -> bool,
        open: fn(&str, isize) -> Result<(), String>,
    ) -> Self {
        self.dialog_action = Some(DialogAction { handles, open });
        self
    }

    pub fn is_open(&self, cx: &App) -> bool {
        self.opening || self.window.is_some_and(|handle| handle.read(cx).is_ok())
    }

    /// Attach once to the root window that owns this preferences store.
    pub fn follow_system(store: &gpui::Entity<Self>, window: &mut gpui::Window, cx: &mut App) {
        store.update(cx, |store, cx| {
            store.set_system_appearance(window.appearance(), cx);
            cx.observe_window_appearance(window, |store, window, cx| {
                store.set_system_appearance(window.appearance(), cx);
            })
            .detach();
        });
    }

    fn set_system_appearance(
        &mut self,
        appearance: gpui::WindowAppearance,
        cx: &mut Context<Self>,
    ) {
        let light = ColorMode::System.is_light(appearance);
        if self.system_light != light {
            self.system_light = light;
            if self.appearance().color_mode == ColorMode::System {
                self.themes.take();
                cx.notify();
            }
        }
    }

    pub fn theme(&self) -> &Theme {
        &self.themes().dialog
    }

    pub fn themes(&self) -> &InterfaceThemes {
        self.themes.get_or_init(|| {
            self.interface_preview
                .unwrap_or(self.snapshot.interface)
                .resolve(&self.prefs.appearance, self.system_light)
        })
    }

    fn preview_interface(&mut self, draft: Option<InterfaceStyle>, cx: &mut Context<Self>) {
        let draft = draft.filter(|style| *style != self.snapshot.interface);
        if self.interface_preview != draft {
            self.interface_preview = draft;
            self.themes.take();
            cx.notify();
        }
    }

    pub fn appearance(&self) -> &Appearance {
        &self.prefs.appearance
    }
    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    pub fn replace(&mut self, mut snapshot: Snapshot, cx: &mut Context<Self>) {
        snapshot.retain_opacity_link(&self.snapshot);
        if self.snapshot != snapshot {
            // A stream ordinal may be reused between mouse-down and mouse-up.
            // A keyboard change to the selected track alone keeps the same rows.
            if self
                .snapshot
                .tracks
                .iter()
                .map(Track::source)
                .ne(snapshot.tracks.iter().map(Track::source))
            {
                self.track_revision = self.track_revision.wrapping_add(1);
            }
            if self.snapshot.interface != snapshot.interface {
                self.themes.take();
            }
            self.snapshot = snapshot;
            cx.notify();
        }
    }

    fn apply(&mut self, mut change: Change, cx: &mut Context<Self>) -> Result<(), String> {
        if matches!(&change, Change::Set { id, .. } if id == "subsource.key") {
            // Never copy a credential into the searchable settings snapshot.
            (self.handler)(change, cx)?;
            if let Some(reload) = &self.reload {
                self.replace(reload(), cx);
            }
            return Ok(());
        }
        let mut refresh = false;
        if let Change::Set { id, value } = &mut change {
            if let Some(row) = self.snapshot.options.iter().find(|s| s.id == *id) {
                if let Some(reason) = self.snapshot.disabled_reason(row) {
                    return Err(reason.into());
                }
                // Native path cleanup and subtitle renderer availability can
                // change more than the value submitted by the editor.
                refresh = matches!(
                    (row.group.as_str(), row.label.as_str()),
                    ("Advanced", "FFmpeg executable")
                        | ("Online video", "yt-dlp executable")
                        | ("Video", "Video renderer")
                );
            }
            if let Value::Text(text) = value {
                if id.starts_with("alias.") {
                    *text = text.trim().replace(' ', "_");
                }
                if self
                    .snapshot
                    .options
                    .iter()
                    .any(|s| s.id == *id && s.group == "WinLIRC" && s.label == "Server address")
                    && !text.split_once(':').is_some_and(|(host, port)| {
                        !host.trim().is_empty() && port.parse::<u16>().is_ok_and(|n| n > 0)
                    })
                {
                    return Err("Enter a host and port, for example 127.0.0.1:8765.".into());
                }
            }
        }
        if let Some(opacity) = self.snapshot.linked_opacity(&change)? {
            let linked = Change::SetSubtitleOpacity(opacity);
            (self.handler)(linked.clone(), cx)?;
            self.snapshot.accept(linked);
        } else if !matches!(&change,Change::Set{id,..} if id=="subtitle.link") {
            (self.handler)(change.clone(), cx)?;
        }
        if (refresh
            || matches!(&change,Change::Set{id,..} if id.starts_with("catalog."))
            || matches!(
                &change,
                Change::ResetBindings(_) | Change::FilterGroup { .. }
            ))
            && let Some(reload) = &self.reload
        {
            self.replace(reload(), cx);
            return Ok(());
        } else {
            self.snapshot.accept(change);
        }
        cx.notify();
        Ok(())
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.themes.take();
        self.dirty = true;
        self.save_task = Some(cx.spawn(async move |store, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            let _ = store.update(cx, |s, cx| {
                let _ = s.flush();
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub fn flush(&mut self) -> io::Result<()> {
        if !self.dirty {
            return Ok(());
        }
        let result = self.prefs.save(&self.path);
        self.save_error = result.as_ref().err().map(ToString::to_string);
        self.dirty = result.is_err();
        result
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        let _ = self.flush();
    }
}

#[cfg(test)]
mod appearance;
