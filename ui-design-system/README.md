# Canopy · MPC-BE frontend design system 1.0

![Player and Appearance](reference/Canopy.png)

Extract the folder and open **preview.html** offline. Select a theme and move the sample scrubber. This is a font and color specimen. The PNG shows the overall composition. The specification governs dimensions, timing and real data when the illustration differs.

| File | Use |
|---|---|
| 01-Player.md | Window anatomy, timeline math, previews and input |
| 02-Palettes.md | Color values and measured contrast |
| 03-Components.md | Type, surfaces, settings, controls and motion |
| 04-Integration.md | Proposed GPUI architecture, backend contract and test plan |
| tokens/themes.json | Ordered, lowercase theme IDs with resolved sRGB colors |
| tokens/metrics.json | Logical dimensions and durations |
| tokens/defaults.toml | First launch preferences |
| fonts/ | Runtime font and license |

**Design decision** — adopt Canopy's layout across all ten palettes. Slate contributes edge-to-edge video, Fjord contributes markers and Tide contributes hover previews. A palette change never changes control positions. Colors are authored interpretations of the ten concepts. Do not derive a new palette from each frame.

The product target is Windows desktop with a Rust GPUI shell and existing MPC-BE playback. These files specify the UI and provide design assets. They do not contain a working media engine or a tested binding to one.
