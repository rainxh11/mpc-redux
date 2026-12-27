# Acceptance checklist

## Formatter fixtures

| Elapsed ms | Duration ms | Expected |
|---:|---:|---|
| 797999 | 2068000 | 13:17 / 34:28 |
| 3599999 | 3599999 | 59:59 / 59:59 |
| 1000 | 3600000 | 00:00:01 / 01:00:00 |
| 360000000 | 360000000 | 100:00:00 / 100:00:00 |
| 7000 | 5000 | 00:05 / 00:05 |
| 0 | unknown | 00:00 / --:-- |

- [ ] At 13:17 hover 20:41. The elapsed label and playhead stay fixed. Compare 11:11 and 08:08 advances at identical scale. Difference must be below 0.1 DIP.
- [ ] Confirm the packaged app loads both fonts offline on a machine without either face installed. Check all three Geist weights, mono Regular, license inclusion and one simulated registration failure.
- [ ] At 100%, 125%, 150% and 200% DPI, move across monitors and resize to widths 360, 640 and 1120 DIP. No baseline jumps, clipped descenders or collisions with controls.
- [ ] Check Appearance, Porcelain, Chapter markers and the selected tile checkmark at default and enlarged text. Verify long titles retain the file extension.
- [ ] Test Café à Alger · رحلة إلى الجزائر · 東京.mkv. Confirm Arabic joining, LTR time order and missing-glyph fallback. Confirm custom subtitle styling is untouched.
- [ ] Switch through all ten palettes, including light Mist and Porcelain. Verify readable text on bright and dark frames and unchanged text geometry across theme changes.
- [ ] Inspect frame traces during playback and rapid scrubbing. No repeated font registration or per-frame file reads. Confirm playback, seek and keyboard behavior are unchanged.

Record OS build, GPUI commit, scale, font names and screenshots. The HTML specimen is a visual reference. Native acceptance requires the target Windows build.
