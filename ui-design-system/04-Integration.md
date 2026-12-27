# GPUI implementation and acceptance

These are proposed boundaries, independent of a particular GPUI revision. Pin the project revision before choosing platform calls. Confirm how the existing MPC-BE backend exposes its renderer, command thread and settings. No native blur, thumbnail API or video texture sharing is assumed.

## 1 · Prove composition first

Start with a test pattern, real video, one translucent button and a resize loop. If frames are available as shareable GPU textures, compose video below the GPUI overlay with explicit lifetime and GPU synchronization. Avoid synchronous readback. If the engine owns a native child window, test occlusion immediately. A child surface can obscure parent drawing. Evaluate a synchronized owned overlay window with matching client bounds if necessary. Test focus, DPI, minimization, clipping, z-order and click routing before building the rest. Retain the backend's aspect, HDR and color management. Do not tint video pixels outside overlay bounds.

Treat desktop backdrop blur on the Settings window and in-video blur as separate paths. A desktop backdrop alone cannot supply the desired movie sample. For accessible frames, downsample only the footer plus kernel padding to quarter resolution, blur in two passes, mask to the gradient, then draw the sharp controls. If composition costs exceed budget or frames are unavailable, use a tinted gradient. Skip blur work entirely when hidden. Keep the same layout in every path.

## 2 · State ownership

- ThemeStore reads tokens once, validates every role, resolves preferences and broadcasts one immutable theme snapshot to both windows. Keep animation state per view. Do not recreate the video renderer during palette changes.
- PlayerRoot layers VideoHost, SubtitleLayer when applicable, HeaderOverlay, Controls, SeekPreview and transient menus in paint order. Only interactive regions consume pointer events. SettingsRoot shares ThemeStore and dispatches typed preference changes.
- PlaybackBridge owns the adapter to existing commands. Submit Play, Pause, SeekMs, SetVolume, SelectTrack and Open with a media generation ID. Route requests on the backend's required thread. Publish immutable snapshots containing duration, position, rate, playing state, seekability, chapters, tracks, supported options and errors. Coalesce progress events and dispatch UI changes on the UI thread.
- Smooth playhead position from the last timestamp and monotonic delta × rate only during confirmed playback. Clamp to duration, reset on discontinuity, freeze during stalls. Invalidate the readout only when the displayed second changes. Do not drive decoding from view redraws.
- PreviewService uses a separate decoder or backend thumbnail source when available. Latest request wins. Coalesce pointer updates to 15 requests/s, one active job and one pending target. Cache by media generation, second and dimensions, LRU maximum 16 MiB decoded. Label the requested time, never reuse a frame from a different file. Discard stale responses after leave, file switch or shutdown. Keep previews in memory. Fall back to time-only for unavailable, expensive or nonseekable sources.

## 3 · Verification before shipping

| Scenario | Pass condition |
|---|---|
| First run, restart and invalid palette | Canopy initially, each of ten IDs persists, bad ID falls back safely |
| Dark, white and fast-cut footage | Text remains legible and controls never flash as colors change |
| 100%, 125%, 150%, 200% DPI | Hairlines align, no clipped caption buttons or hit region drift when moving monitors |
| 360, 480, 640, 800 and 1120 DIP widths | No overlap, hidden actions reachable, fullscreen restores prior bounds |
| 59:59, 1 hour, 100 hours, unknown duration | Stable readout, no truncation or division by zero |
| Dense and missing chapters | Ticks match timestamps, cluster list accessible, ordinary seek remains continuous |
| Scrub, cancel, release, rapid file change | Zero backend seeks on hover or cancel, one on commit, no stale preview |
| Reduced motion and transparency | Instant transitions and opaque controls, keyboard focus obvious |
| Keyboard-only and screen reader | Named commands, logical focus, accessible time and selected theme, Escape returns focus |
| 4K playback and theme switch | Compare dropped frames against backend alone, measure p95 overlay GPU time with a target below 2 ms at 60 Hz, degrade blur before decoding suffers |

Record Windows build, GPU, renderer, display mode and GPUI revision for every composition test. These are acceptance targets, not performance measurements.
