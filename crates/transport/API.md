# mpc-transport

Register these original monochrome paths in the parent AssetSource.

```text
icons/play.svg
icons/pause.svg
icons/replay.svg
icons/previous.svg
icons/next.svg
icons/back-10.svg
icons/forward-10.svg
icons/volume.svg
icons/mute.svg
icons/subtitles.svg
icons/settings.svg
icons/fullscreen.svg
icons/exit-fullscreen.svg
icons/more.svg
icons/minimize.svg
icons/maximize.svg
icons/restore.svg
icons/close.svg
```

Keep one `Overlay::default()` per player. Mount the returned element inside a relative full-window root above film, below menus. Call render even while hidden. Root owns show/hide timeout, keyboard shortcuts, command handling, menus, window state, frame rim and video clicks. Overlay owns header drag area, local hover/drag, volume flyout and seek hold. On Escape or window deactivation call `overlay.cancel() -> bool` and refresh if consumed. Pin while `overlay.busy() -> bool`. Call `overlay.acknowledge_seek()` on confirmed seek completion if available. Increment generation on media changes.

```rust
#[derive(Clone, Default)]
pub struct Model {
    pub title: String,
    pub generation: u64,
    pub visible: bool,
    pub hide_caption: bool, // omit title, buttons, drag region and backdrop
    pub hide_seekbar: bool, // cancels active seek and preview
    pub hide_transport: bool, // omits playback, audio and window buttons
    pub hide_status: bool, // omit time and transfer labels
    pub zero_hours: bool, // pad the current time on hour-long files
    pub remaining_time: bool, // countdown for known-duration media
    pub loaded: bool, // false renders header only
    pub fullscreen: bool,
    pub maximized: bool,
    pub playing: bool,
    pub gpu_decoding: bool, // active hardware video decoder, shown beside Subtitles at widths >= 640
    pub ended: bool,
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
    pub live: bool,
    pub seekable: bool,
    pub volume: u8, // 0..=100
    pub muted: bool,
    pub chapters: Vec<(u64, String)>, // milliseconds
    pub can_previous: bool,
    pub can_next: bool,
    pub availability: Vec<(f64, f64)>, // normalized start and end, 0..=1
    pub chapter_markers: bool,
    pub seek_previews: bool,
    pub reduce_motion: bool,
    pub reduce_transparency: bool,
    pub accent: u32, // 0xRRGGBB videoAccent
    pub ink: u32, // videoInk
    pub scrim: u32,
    pub hide_backdrop: bool, // remove title and transport fills only
    pub shortcuts: Vec<(Action, String)>, // optional overrides, empty string hides shortcut
    pub preview: Option<(u64, std::sync::Arc<gpui::RenderImage>)>, // exact target ms, optional
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    TogglePlay, Previous, Next, Back10, Forward10,
    Seek(u64), SetVolume(u8), ToggleMute, Subtitles, Settings,
    Fullscreen, More, Minimize, Maximize, Close,
    Preview(Option<u64>),
}

impl Overlay {
    pub fn render(&mut self, model: Model, window: &mut gpui::Window, cx: &mut gpui::App,
        dispatch: impl Fn(Action, &mut gpui::Window, &mut gpui::App) + Clone + 'static) -> gpui::AnyElement;
}
```

Handle TogglePlay as replay when ended. Previous/Next select chapter or playlist depending on chapter availability. More must include Previous, Next and Subtitles below 640, plus Settings and Fullscreen below 480. Preview can be ignored without a separate thumbnail decoder. Never seek to generate previews. Supply the same generation's matching frame only. Use `..Default::default()` for optional fields.

Use the normal GPUI bubble phase for film clicks and dispatch Tab / Shift+Tab to `window.focus_next(cx)` / `window.focus_prev(cx)`. Focused buttons handle Space and Enter through GPUI. The keyboard binding for fullscreen is Enter. Do not treat captions or the draggable header as a film click.

## GPUiKit provenance

The local adaptations use the MIT option of GPUiKit 0.9.0, copyright 2024–2026 Nate Butler. See [LICENSE-GPUIKIT-MIT](LICENSE-GPUIKIT-MIT).

* [src/controls.rs](src/controls.rs) adapts the [icon button](https://github.com/iamnbutler/gpuikit/blob/57551729cde74de87c3c2f4ed5e4cb98e719b099/src/elements/icon_button.rs) render path, disabled behavior, mouse handling and tooltip hookup. The host controls playback state. The adaptation adds the Canopy target sizes, focus styling, shortcut hints, original SVG paths and Windows caption areas.
* [src/rail.rs](src/rail.rs) adapts the [slider](https://github.com/iamnbutler/gpuikit/blob/57551729cde74de87c3c2f4ed5e4cb98e719b099/src/elements/slider.rs) track press, canvas bounds and window drag listeners. It uses integer milliseconds, release-only seeking, live volume, chapter and verified spans and AccessKit actions.

No GPUiKit assets, theme, or runtime dependency are included.
