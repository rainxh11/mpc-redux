# Components and motion

## Type

| Use | Family | Size / line | Weight |
|---|---|---|---|
| Page heading | Segoe UI Variable | 22 / 28 | 600 |
| Window title | Segoe UI Variable | 16 / 22 | 500 |
| Body and controls | Segoe UI Variable | 14 / 20 | 400 |
| Section label | Segoe UI Variable | 14 / 20 | 600 |
| Supporting text | Segoe UI Variable | 13 / 18 | 400 |
| Elapsed / total | JetBrainsMono Nerd Font Mono | 14 / 20 | 400 |
| Preview and chapter times | JetBrainsMono Nerd Font Mono | 13 / 18 | 400 |

Use Segoe UI then system sans as UI fallback. Register the bundled Regular TTF before first layout. Family aliases include JetBrainsMono NFM. Fall back to Consolas then system monospace. Zero tracking, no ligatures, no synthetic bold, LTR isolation for time strings in RTL screens. Prefer a single consistent outline SVG icon family with 24 viewBox and 1.75 strokes. Reserve filled symbols for playback.

Floor media seconds. Use MM:SS / MM:SS below one hour and HH:MM:SS / HH:MM:SS once total duration reaches one hour, even at 00:00:01. Hours may exceed 99. Reserve measured width for both sides and three separator characters at load. Test repeated switches between 11:11 and 08:08. Use real playback time, independent of speed.

Font source: [Nerd Fonts downloads](https://www.nerdfonts.com/font-downloads) · [exact Regular face](https://github.com/ryanoasis/nerd-fonts/blob/master/patched-fonts/JetBrainsMono/Ligatures/JetBrainsMonoNerdFontMono-Regular.ttf). Keep fonts/OFL.txt with the font. See [Nerd Fonts licensing](https://github.com/ryanoasis/nerd-fonts/blob/master/LICENSE) for project and glyph notices.

## Appearance and preferences

Open a single modeless Settings window, 660 × 680 initially, minimum 420 × 420. Restore last page, default Appearance. Header 48 with close button. Sidebar 168 with 12 padding, rows 40 high, icon 18, label gap 10. Content padding 24, section gap 24, row minimum 44. Scroll content independently. At width below 580 replace sidebar with labeled page selector. When content width is below 328 stack tiles. Permit row growth under text scaling.

- Appearance contains a single radio group in JSON order, two columns, five rows. Tiles 52 high with 10 gaps, 8 radius, three 18-diameter overlapping swatches, name and trailing check. Mark selection with 2 DIP accent outline and check. Arrow keys move selection by row or column, Home and End jump to limits. Tab leaves group. Click or Space selects. Hover alone never commits.
- Apply changes immediately to every window. Persist stable ID after 300 ms idle using atomic file replacement. Flush on clean shutdown. On write failure keep session choice and present Retry. Unknown IDs resolve to Canopy. Reset appearance restores Canopy, 78% opacity and both timeline options on.
- Acrylic opacity slider 60–100%, step 1%, page 5%, numeric label. Chapter markers, Seek previews, Reduce motion and Reduce transparency switches follow. Mirror marker and preview preferences on Chapters if needed using the same state.
- Playback holds resume, seek step and startup behavior. Video exposes renderer capabilities and aspect ratio. Audio holds track and output choice. Subtitles contains track, delay and a live style preview. Chapters lists timed jumps and search. Hotkeys contains filter, rebinding and conflict resolution. Advanced displays diagnostics and resets. Show only supported functions or provide a concise unavailable reason. Confirm graph rebuilds separately and restore old values on failure.

## Material and states

Settings blends backdrop blur (24 DIP target radius), panel tint at user opacity, 1.2% static monochrome noise and a 14% white inner rim. Sidebar uses base tint. Window shadow offset 0,12 blur 36 black 28%. Use a separate dark video overlay with a soft gradient toward transparent. Restrict frame blur to the footer when sampling is available. No blur on text, captions or the rest of the movie. Reduced transparency uses solid panel and dark footer. High contrast follows OS colors and retains selection icons.

Buttons use transparent idle, 9% text hover fill, 15% pressed. Focus-visible draws a 2 DIP accent ring with 2 DIP gap, add contrasting outer keyline on moving video. Disabled glyphs 45%, preserve readable explanations. Toggle 40 × 22 with 16 knob, 3 inset, accent on and outlined off. Fields 34 high with 10 horizontal padding. Tooltips appear after 450 ms and include shortcut. Announce button names, checked states and slider values via the accessibility layer. Avoid announcing every playback tick.

| Transition | Duration | Behavior |
|---|---:|---|
| Hover / press | 90 / 60 ms | Fill changes only |
| Reveal / hide | 140 / 180 ms | Fade, translate footer 4 DIP and header −4 DIP |
| Preview | 100 ms | Fade in after dwell, follow x immediately |
| Settings page | 150 ms | Fade and rise 4 DIP |
| Theme | 200 ms | Crossfade surface layers, switch foreground at midpoint if contrast allows |
| Toggle | 120 ms | Slide knob 18 DIP |

Enter with cubic-bezier(.2,0,0,1), exit with (.4,0,1,1). Interrupt from current presentation value. Switch light/dark instantly if blending would lose contrast. Under reduced motion remove travel and use instant theme changes with at most 60 ms fades. Respect OS reduction even if the app switch is off. Never animate the decoded frame or delay seeking for animation.
