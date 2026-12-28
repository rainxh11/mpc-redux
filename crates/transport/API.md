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
icons/lock.svg
icons/unlock.svg
icons/properties.svg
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
    pub media_title: String, // optional muted line below the filename
    pub generation: u64,
    pub visible: bool,
    pub hide_caption: bool, // omit title, buttons, drag region and backdrop
    pub hide_seekbar: bool, // cancels active seek and preview
    pub hide_transport: bool, // omits playback, audio and window buttons
    pub toolbar_size: i32, // native 24..=48 in steps of four, zero uses 24
    pub hide_status: bool, // omit time and transfer labels
    pub zero_hours: bool, // pad the current time on hour-long files
    pub remaining_time: bool, // countdown for known-duration media
    pub show_milliseconds: bool, // show .mmm in the readout and seekbar's accessible value
    pub loaded: bool, // false omits the footer and disables Properties
    pub fullscreen: bool,
    pub flybar_visible: bool, // host resolves fullscreen/compact eligibility and reveal
    pub flybar_pinned: bool, // current lock state
    pub maximized: bool,
    pub playing: bool,
    pub gpu_decoding: bool, // active hardware video decoder, shown beside Subtitles or More at widths >= 640
    pub ended: bool,
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
    pub repeat_a: Option<u64>, // A marker in milliseconds, None clears it
    pub repeat_b: Option<u64>, // B marker in milliseconds, None clears it
    pub live: bool,
    pub seekable: bool,
    pub volume: u8, // 0..=100
    pub muted: bool,
    pub chapters: Vec<(u64, String)>, // milliseconds
    pub can_previous: bool,
    pub can_next: bool,
    pub availability: Vec<(f64, f64)>, // normalized start and end, 0..=1
    pub chapter_markers: bool,
    pub seek_previews: bool, // effective preview state for the current media
    pub hide_tooltip: bool, // hide standalone hover times, retain the timestamp on images
    pub tooltip_below: bool, // position standalone time below the rail where space allows
    pub preview_percent: i32, // relative to player width, zero selects 160 DIP
    pub reduce_motion: bool,
    pub reduce_transparency: bool,
    pub accent: u32, // 0xRRGGBB videoAccent
    pub ink: u32, // videoInk
    pub scrim: u32,
    pub icon_face: Option<u32>, // transport glyph color, 0xRRGGBB
    pub icon_outline: Option<u32>, // optional one-device-pixel outline, 0xRRGGBB
    pub light_title: Option<(u32, u32)>, // caption background and text, both 0xRRGGBB
    pub hide_backdrop: bool, // remove title and transport fills only
    pub shortcuts: Vec<(Action, String)>, // optional overrides, empty string hides shortcut
    pub preview: Option<(u64, std::sync::Arc<gpui::RenderImage>)>, // exact target ms, optional
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    TogglePlay, Previous, Next, Back10, Forward10,
    Seek(u64), SetVolume(u8), VolumeWheel(i8), ToggleMute, Subtitles, ToggleFlybarPin, Properties, Settings,
    Fullscreen, More, Minimize, Maximize, Close,
    TogglePreview, Preview(Option<u64>), ToggleRemainingTime, TimeMenu,
}

impl Overlay {
    pub fn flybar_focused(&self) -> bool;
    pub fn render(&mut self, model: Model, window: &mut gpui::Window, cx: &mut gpui::App,
        dispatch: impl Fn(Action, &mut gpui::Window, &mut gpui::App) + Clone + 'static) -> gpui::AnyElement;
}
```

Handle TogglePlay as replay when ended. Previous/Next select chapter or playlist depending on chapter availability. More must include Previous, Next, Subtitles, Settings and Fullscreen. Preview can be ignored without a separate thumbnail decoder. Never seek to generate previews. Supply the same generation's matching frame only. Use `..Default::default()` for optional fields.

The status clock is a button with accessibility ID `transport-time` and name `Playback time {readout}`. Left-button down, Space, Enter or accessible activation sends `ToggleRemainingTime`. Right-button down or the accessibility context menu action sends `TimeMenu`. The overlay consumes the matching mouse release even outside the clock. The host owns the menu and returns the active `remaining_time` and `show_milliseconds` values. For unknown duration the readout keeps elapsed time and `--:--`, or `LIVE` for a confirmed live source. Hiding the status row removes the button.

Middle-button down on the visible seekbar sends `TogglePreview` immediately. The overlay consumes the matching release, including over the video. The volume rail blocks middle clicks. Middle clicks on video retain the host binding. The host toggles the current media's preview engine when available and returns its effective state in `seek_previews`. Enabling previews requests the current pointer target without another mouse move. Disabling clears an outstanding preview with `Preview(None)`. Compact windows keep their time-only behavior.

Mute, the volume slider and its compact flyout consume wheel input. Each event sends one `VolumeWheel(i8)` with fallback direction `1` for up, `-1` for down or `0` without vertical movement. GPUI on Windows reports Shift+wheel on the horizontal line axis, so the fallback uses that axis when the vertical component is zero. The host resolves native wheel direction and modifiers when available, then applies the current volume step and grid to the latest volume. Clicks and drags continue to send absolute `SetVolume(0..=100)` values.

The host owns A–B repeat commands, looping and reset on media change. Either marker can appear alone. For a known positive duration the seekbar shows each endpoint in `0..=duration_ms` independently of chapter and preview preferences. An accent line connects A to B when A precedes B. Labels separate when crowded and their pointers stay at the timestamps. The markers have no separate hit targets and seeking stays continuous. The footer reserves 24 extra DIP above the rail while markers are visible.

Toolbar size is clamped to 24–48 and rounded down to a multiple of four. Each step adds four logical pixels to playback glyphs and hit targets. Caption buttons stay fixed. At 24, Previous, Next and Subtitles move into More below 640 DIP, followed by Settings and Fullscreen below 480 DIP. Each larger step raises those thresholds by 56 and 48 DIP respectively. Volume uses a flyout below 800 DIP at every size. Use `model.footer_height(width, height)` to reserve space for the visible rows.

The lower toolbar accepts independent face and outline colors. Both default to the original white glyphs without an outline. These overrides include the Subtitles button and leave video subtitles, the Flybar, caption buttons and timeline unchanged. Supply `light_title` as a light background and contrasting dark text pair to color the title, muted metadata and caption buttons. Its fade starts below the 48 DIP title row. The Close glyph turns white on red hover. With `hide_backdrop`, the title and caption buttons use white over video.

Use the normal GPUI bubble phase for film clicks and dispatch Tab / Shift+Tab to `window.focus_next(cx)` / `window.focus_prev(cx)`. Focused buttons handle Space and Enter through GPUI. The keyboard binding for fullscreen is Enter. Do not treat captions or the draggable header as a film click.

## Flybar

The host sets `flybar_visible` only in eligible fullscreen or compact modes. Include the reveal region, keyboard navigation, `overlay.flybar_focused()` and the persisted pin in the visibility decision. Handle `ToggleFlybarPin` in the host and pass the updated state as `flybar_pinned`. The pin alone never creates hit targets. The Flybar has its own focus scope and stays interactive independently of `visible`, `hide_caption`, footer settings and fades. Its focus does not set `busy()`.

For viewport width W in DIP, the panel starts at (W − 288, 4) and measures 276 × 44. The top-right reveal region can extend to the window edges from x = W − 288 through y = 48. All seven targets are 36 × 36, centered at y = 26, independent of toolbar size. The title ends at least 8 DIP before the panel. The two dividers and padding block movie clicks.

| Center x | Command | Stable accessibility ID |
|---|---|---|
| W − 266 | Lock or unlock | `flybar-lock` |
| W − 222 | Settings | `flybar-settings` |
| W − 186 | Properties, disabled without media | `flybar-properties` |
| W − 142 | Enter or exit fullscreen | `flybar-fullscreen` |
| W − 106 | Minimize | `flybar-minimize` |
| W − 70 | Maximize or restore | `flybar-maximize` |
| W − 34 | Close | `flybar-close` |

All seven buttons dispatch client actions. The host handles any fullscreen transition required before maximizing or restoring.

## GPUiKit provenance

The local adaptations use the MIT option of GPUiKit 0.9.0, copyright 2024–2026 Nate Butler. See [LICENSE-GPUIKIT-MIT](LICENSE-GPUIKIT-MIT).

* [src/controls.rs](src/controls.rs) adapts the [icon button](https://github.com/iamnbutler/gpuikit/blob/57551729cde74de87c3c2f4ed5e4cb98e719b099/src/elements/icon_button.rs) render path, disabled behavior, mouse handling and tooltip hookup. The host controls playback state. The adaptation adds the Canopy target sizes, focus styling, shortcut hints, original SVG paths and Windows caption areas.
* [src/rail.rs](src/rail.rs) adapts the [slider](https://github.com/iamnbutler/gpuikit/blob/57551729cde74de87c3c2f4ed5e4cb98e719b099/src/elements/slider.rs) track press, canvas bounds and window drag listeners. It uses integer milliseconds, release-only seeking, live volume, chapter and verified spans and AccessKit actions.

No GPUiKit assets, theme, or runtime dependency are included.
