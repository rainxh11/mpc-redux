# Implementation sequence

## 1 · Establish the baseline

Find startup, the asset loader, text system, shared theme, player controls, preferences, thumbnail bubble and any HTML preview. Record screenshots and layout dimensions at 100% and 150% DPI. Search for hard-coded font families, text sizes, global line heights and timestamp formatters. Preserve explicit subtitle preferences and backend-rendered captions. The subtitle settings labels use Geist. The preview text follows the selected subtitle face.

## 2 · Load the faces once

Bundle both TTFs under their existing relative paths using the project's asset pipeline or Rust include_bytes!. Register the bytes with the application's text system before creating the first window or measuring text. Check the pinned GPUI code for the concrete registration signature, weight mapping and fallback support. Keep the bytes available for the lifetime required by that API. Avoid doing file I/O in render or per-window registration.

Resolve Geist upright at 400, 500 and 600. Compare the resolved face and requested weight in a debug build. If variable weights are ignored, use the button and heading specimen to diagnose the issue and obtain matching static upstream weights before release. Avoid synthetic bold. For numeric text try the full family JetBrainsMono Nerd Font Mono, then the internal short name JetBrainsMono NFM. Use only 400 for this bundled static face, including speed and percentage.

On font registration failure, log the affected family once, keep the player operational and use the OS sans or monospace fallback. Delegate missing glyph runs to the platform shaper. Check Arabic joining, emoji, mixed-direction paths and CJK. Do not force the Latin face across unsupported scripts. Keep existing SVG controls independent of Nerd Font private-use glyphs.

## 3 · Define shared text styles

Read tokens/typography.json. Represent its roles with a Rust enum or the project's generated token mechanism. Resolve family, weight, size and line height together. Use logical pixels and apply the platform scale once. Keep letter spacing zero. Do not use a hard-coded character count to truncate labels. Use shaped text metrics and align by baseline.

| Role | Face | Size / line in DIP | Weight |
|---|---|---:|---:|
| Settings page heading | Geist | 22 / 28 | 600 |
| Player and settings window titles | Geist | 16 / 22 | 500 |
| Group heading | Geist | 15 / 20 | 600 |
| Navigation and buttons | Geist | 14 / 20 | 500 |
| Setting labels and palette names | Geist | 14 / 20 | 400 |
| Help text | Geist | 13 / 18 | 400 |
| Tooltips | Geist | 12 / 16 | 500 |
| Elapsed / total | JetBrainsMono NFM | 14 / 20 | 400 |
| Hover time, chapter time, speed and percentage | JetBrainsMono NFM | 13 / 18 | 400 |

Keep navigation weight stable on selection. Use the existing mint indicator and background. Allow help text to wrap. Reserve the selected tile's checkmark slot even when unselected. Switch to a single column if the longest palette name plus swatches, check and padding cannot fit. Center the hover chip from its measured line box with 8 DIP horizontal and 3 DIP vertical padding. Keep it inside the video area.

## 4 · Stabilize time layout

Use one pure formatter for readout, chapters and preview. Input is integer milliseconds. Clamp negative values to zero, floor to seconds and clamp elapsed to known duration. Compute hours by division by 3600, minutes by division by 60 modulo 60 and seconds modulo 60. If duration reaches one hour, use at least two hour digits on both sides from the first frame. Expand beyond 99 hours. Unknown duration shows elapsed / --:--. Use LIVE for a confirmed live source.

Shape the entire pair as one left-to-right run, including spaces around the slash. Isolate this run from RTL surrounding text. Disable discretionary ligatures. Reserve the maximum width at media load using zero-filled fields sized to the duration. Recalculate when duration, scale, locale, text scale or font resolution changes. Update the visible time only when the displayed second changes. Keep timeline motion independent of text updates. Use a separate value for hover so playback time remains stable.

## 5 · Integrate and ship

Apply shared roles in player and settings together. Update the old preview.html body and clock declarations if maintained. Keep paths relative to that file. Preserve user theme settings and all ten palettes. Run acceptance.md against a packaged build on a clean Windows profile. Roll back by restoring the earlier family mapping and assets if platform text rendering regresses.
