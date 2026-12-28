# mpc-preferences

`Store::theme()` returns the current dialog palette. Use `Store::themes()` for the player, menus, caption and transport colors. Populate `Snapshot::interface` in both the compact and expanded settings reads. Native colors arrive as RGB after conversion from Windows COLORREF. A draft affects the resolved colors while the editor is open. Only Save calls the settings handler.

Use `mpc_preferences` in Rust. Keep one `Entity<Store>` in the player and observe it via `cx.observe(&store, |_, _, cx| cx.notify()).detach()`. Create it in the GPUI app with `let store = cx.new(|_| Store::new(path, snapshot, handler))`. Pass an appearance JSON file path and an owned snapshot. The handler runs on the UI thread and returns an error message to veto a change. Use a weak player handle or queue a message. Defer any calls back into Store until the handler returns. After successful changes the store updates its copy. Update the snapshot when media or external settings change via `store.update(cx, |s, cx| s.replace(snapshot, cx))`. Call `store.update(cx, |s, _| s.flush())` at shutdown.

```rust
pub fn open(store: Entity<Store>, cx: &mut App) -> anyhow::Result<()>
pub fn open_page(store: Entity<Store>, page: Page, cx: &mut App) -> anyhow::Result<()>
pub async fn open_formats(store: Entity<Store>, display_id: Option<gpui::DisplayId>, cx: &mut gpui::AsyncApp) -> anyhow::Result<()>
impl Store {
    pub fn new(path: PathBuf, snapshot: Snapshot, handler: impl FnMut(Change, &mut App) -> Result<(), String> + 'static) -> Self
    pub fn with_reload(self, read: impl Fn() -> Snapshot + 'static) -> Self
    pub fn with_winlirc(self, status: impl Fn() -> WinLircStatus + 'static, reconnect: impl Fn() -> Result<(), String> + 'static) -> Self
    pub fn with_logo_preview(self, render: fn(&str) -> Option<std::sync::Arc<gpui::RenderImage>>) -> Self
    pub fn theme(&self) -> &Theme
    pub fn themes(&self) -> &InterfaceThemes
    pub fn appearance(&self) -> &Appearance
    pub fn snapshot(&self) -> &Snapshot
    pub fn replace(&mut self, snapshot: Snapshot, cx: &mut Context<Self>)
    pub fn flush(&mut self) -> std::io::Result<()>
}
pub struct Theme {
    pub id: String, pub name: String, pub light: bool,
    // All colors are 0xRRGGBB for gpui::rgb.
    pub base: u32, pub panel: u32, pub raised: u32, pub text: u32, pub muted: u32,
    pub accent: u32, pub on_accent: u32, pub edge: u32, pub video_accent: u32,
    pub video_ink: u32, pub video_text: u32, pub scrim: u32,
}
pub enum OverlayMode { Windowed, Always, Never }
pub enum WinLircStatus { Off, Disconnected, Connecting, Connected }
pub enum ColorMode { Light, Dark, System }
pub struct Appearance {
    pub color_mode: ColorMode, // defaults to System
    pub use_interface_overrides: bool, // opt in to legacy per-surface switches
    pub overlay: OverlayMode, // controls background, defaults to windowed only
    pub palette: String, pub acrylic_opacity: f32, // 0.60 to 1.00
    pub chapter_markers: bool, pub seek_previews: bool,
    pub reduce_motion: bool, pub reduce_transparency: bool,
}
pub enum Page { Appearance, Player, Playback, Video, Audio, Subtitles, Chapters, Hotkeys, Filters, Network, Devices, Advanced }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub interface: InterfaceStyle,
    pub options: Vec<Setting>, pub shortcuts: Vec<Shortcut>, pub media_keys: Vec<String>,
    pub chapters: Vec<Chapter>, pub tracks: Vec<Track>,
}
pub struct InterfaceThemes {
    pub player: Theme, pub menu: Theme, pub dialog: Theme,
    pub light_title: Option<(u32, u32)>,
    pub icon_face: Option<u32>, pub icon_outline: Option<u32>,
}
pub struct Setting {
    pub id: String, pub page: Page, pub group: String, pub label: String,
    pub description: String, pub value: Value, pub default: Value,
    pub choices: Vec<String>, // Value::Choice is a zero-based index
    pub unavailable: Option<String>, // Some(reason) disables editing
}
pub enum Value { Bool(bool), Int(i64), Float(f64), Text(String), Choice(usize), Action { confirm: bool } }
pub struct Shortcut { pub id: String, pub label: String, pub key: String, pub default: String }
pub struct Chapter { pub start_ms: u64, pub title: String }
pub enum TrackKind { Audio, Subtitle }
pub struct Track { pub kind: TrackKind, pub id: i32, pub label: String, pub selected: bool, pub path: Option<std::path::PathBuf> }
pub enum Change {
    ResetBindings(Vec<String>),
    FilterGroup { group: String, enabled: bool },
    ResetSubtitleStyle,
    SetSubtitleOpacity(u8),
    Set { id: String, value: Value },
    Bind { id: String, key: String, clear: Vec<String> },
    Seek(u64), // milliseconds
    SelectTrack { kind: TrackKind, id: i32 },
}
```

The player passes a reload callback to refresh dependent controls after dynamic edits. Native group paths use a spaced chevron (for example, `Mouse › Wheel up`) to nest repeated controls beneath a single section. The GPUI window owns all top-level settings navigation.

Use `open_formats` once at standalone startup with a store containing the Player page's Formats groups. Ctrl+F searches only those groups. This window leaves the saved page unchanged. The caller handles application shutdown on close.

The optional WinLIRC callbacks run on the UI thread. Return `Off` when the client is disabled. The visible, unfiltered WinLIRC tab polls the client independently of the settings snapshot once per second and retries silently while disconnected. The Reconnect button also works when connected and displays any returned error in Settings.

The external logo editor calls the preview provider for nonempty paths on entry, file selection and explicit preview. The provider should return a thumbnail or `None` without changing player settings. Save sends the draft through `Change::Set` for native validation.

All data types are Clone + Debug + PartialEq. Page and TrackKind are Copy + Eq. IDs must be unique in each collection (track IDs per kind). Shortcut keys use GPUI keystroke strings such as `ctrl-o`, `space`, `alt-shift-f2`, or empty for unbound. Bind applies the new key and clears conflicting command IDs in the same operation. Parent validates numeric ranges, persists runtime changes and supplies a subtitle off track if supported. Appearance writes are internal.

The parent AssetSource should supply monochrome SVGs in `icons/{name}.svg` for `settings`, `close`, `appearance`, `play`, `video`, `volume`, `subtitles`, `chapters`, `keyboard`, `advanced`, `check`, `search`, `chevron-down`, `folder`, `reset` and `warning`. Register the supplied JetBrainsMono Nerd Font Mono before layout.

## Single-line text input

The player can reuse the GPUiKit text control for URL and magnet entry. The host supplies the surrounding frame and handles Enter and Escape. Use `reset` when changing text programmatically to keep selection and IME state in sync.

```rust
let field = cx.new(mpc_preferences::Input::new);
field.update(cx, |v, cx| {
    v.set_theme(&theme, cx);
    v.set_placeholder("Paste a magnet or URL", cx);
});
window.focus(&field.read(cx).focus.clone(), cx);
let url = field.read(cx).content.clone();
field.update(cx, |v, cx| v.reset(String::new(), cx));
// In render, use the saved entity and update its theme when the palette changes.
div().h(px(34.)).px(px(10.)).flex().items_center().bg(rgb(theme.raised))
    .rounded(px(6.)).child(div().flex_1().min_w_0().h(px(20.)).child(field.clone()))
```
