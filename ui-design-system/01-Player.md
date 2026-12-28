# Player anatomy

Use device-independent pixels (DIP). Round hairlines to physical pixels after DPI scaling. The video surface owns the entire client area. Preserve aspect ratio with centered black bars as needed. Never stretch to fit the mockup. Controls float over the image and never resize it.

## Window and alignment

- Open at 1120 × 630 or fit to 85% of the work area, minimum 360 × 216. Restored radius 12, subtle 1 physical pixel inner white edge at 14%. Maximized and fullscreen use square corners and no edge.
- The top 48 is a transparent drag region with a fade from 72% dark tint to clear by y=88. Draw file title at x=24 centered vertically. Ellipsize the middle of long filenames, retain extension and expose the full name on hover. Three 46 × 48 caption targets sit flush with the top and right edges. Close hover uses #B42336 and white. Exclude buttons from dragging. Preserve resize edges, system menu, double-click maximize, Windows snap and keyboard closing. Fullscreen hides caption controls.
- Bottom overlay fades from clear 184 above the bottom to the scrim at 116. Inset 24. Readout baseline about 96 above the bottom. Timeline center 76 above the bottom. Transport centers 36 above the bottom. Separate row hit boxes. Keep subtitles above the overlay with 12 clearance while visible if subtitle position is controllable. For baked-in subtitles, provide a shortcut to hide controls immediately.
- Left group has mute and a 104 × 3 volume track, wheel over it changes 5%. Middle group anchors to the viewport center independently of the side widths. Previous chapter, back 10 s, play/pause, forward 10 s, next chapter. Right group has subtitles, settings and fullscreen. Use 20 icons, 28 primary, 36 targets, 8 gaps and a 44 primary target. At chapter boundaries disable unavailable jumps. With no chapters use previous/next playlist item and update labels accordingly.
- At widths 640–799 inset 16, collapse volume to a flyout. At 480–639 hide previous/next, move captions to More, use 4 gaps. Below 480 keep mute, play, ±10 and More only. More always exposes displaced actions. Under 320 height reduce footer to 84, track at 54, time at 74, transport at 22, use time-only preview. Below 260 hide title on scrub. No wrap.

## Timeline and thumbnails

Given track bounds L and R, duration D in integer milliseconds and pointer x, clamp u = (x − L)/(R − L) to [0,1]. Target = round(u × D). Place thumb at L + (R − L) × position/D. Never divide by a missing or zero duration. Disable seeking for nonseekable content and show LIVE or --:-- as appropriate.

1. Paint a white 38% rail 3 high with fully rounded ends. Use videoAccent for elapsed portion. On hover grow to 5 and enlarge thumb from 12 to 16. Hit area is 28 high. Keep tick and thumb centers fixed.
2. Sort chapters by start, ignore invalid/out-of-range values and omit starts at 0 and D. Draw 2 × 12 white ticks with a dark one-pixel halo at actual timestamps. Merge ticks within 5 DIP visually while preserving all entries in the chapter list. Thumb draws last. No snapping on ordinary scrubs. Chapter list selection seeks to exact start.
3. After 110 ms of hover, show one 160 × 90 aspect-fit frame in a 12-radius dark container, 1.5 accent outline. Bottom-center time chip uses videoAccent and videoInk, 8 horizontal and 3 vertical padding. Point a 10 × 6 caret at x. Anchor bottom 16 above track, clamp horizontally to 12 inside window and offset the caret toward the true target. Flip to time-only if space is insufficient. Show chapter name above image when within 5 DIP of a marker, truncate to one line. Never turn hover into a seek.
4. During drag capture pointer, show target in chip immediately, move thumb locally and retain actual elapsed time until commit. Release sends one seek. Escape or capture loss restores original state. Ignore pre-seek progress until acknowledgement or 1.5 s timeout, then resync. A click follows the same path.
5. Without a thumbnail provider show time and available title. Never seek the primary playback graph to generate previews. When previews are disabled keep the time tooltip. Markers and previews work independently.

Example from the artwork: 13:17 / 34:28 is 797 / 2068 = 38.54%. Hover at 20:41 is 60.01%. For a 1000 DIP rail these land at 385.4 and 600.1 DIP. The preview must not displace the current playhead.

## Input and lifecycle

Space toggles playback, arrows seek ±10 s or change volume ±5%, M mutes, F toggles fullscreen, Ctrl+O opens a file, Ctrl+, opens Settings. Escape dismisses the topmost layer first. Suppress player shortcuts during text entry or key capture. A single video click toggles playback after the system double-click interval. Double-click toggles fullscreen without pausing. Use one command owner to prevent duplicate backend events.

While playing, hide both overlays after 2200 ms of inactivity. Reveal on pointer motion over 3 DIP or keyboard navigation. Pin while paused, dragging, focused on controls, displaying a menu or showing an error. Hidden controls must not intercept clicks. Empty state shows Open file and drop target on base. Delay buffering indicator 300 ms. At end show Replay. On failure expose a short reason, Retry, Open another and expandable technical detail.
