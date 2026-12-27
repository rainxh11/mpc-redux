# Palette reference

Values are sRGB. Ratios compare text with panel, muted with raised, and onAccent with accent using relative luminance.

| Palette | base | panel | raised | text | muted | accent | onAccent | edge | Ratios |
|---|---|---|---|---|---|---|---|---|---|
| Canopy | #0B1710 | #14271B | #21392A | #F5FCF7 | #C1D7C9 | #91F5BD | #082415 | #64997A | 15.08 / 8.22 / 12.56 |
| Slate | #121416 | #212428 | #30353A | #FAFBFC | #CFD3DA | #EEF1F5 | #17191C | #858B92 | 15.04 / 8.24 / 15.55 |
| Fjord | #0D172B | #182B49 | #294161 | #F4F7FF | #C2D2EF | #C3B3FF | #211945 | #829DC8 | 13.23 / 6.80 / 8.69 |
| Ember | #20130F | #352017 | #4C3022 | #FFF7F0 | #E9CDB9 | #FFB476 | #381B05 | #B38767 | 14.46 / 7.93 / 9.07 |
| Porcelain | #E9F1FA | #F8FBFF | #E3ECF7 | #0E1B2D | #43556D | #0754D1 | #FFFFFF | #6C809A | 16.68 / 6.38 / 6.57 |
| Orbit | #0B0E11 | #171B20 | #272E35 | #F5F8FB | #C4CDD5 | #D6FF32 | #151B02 | #758393 | 16.23 / 8.53 / 15.31 |
| Iris | #20172D | #302340 | #48335C | #FBF6FF | #E0CCF3 | #D69CFF | #2B0C43 | #A788BD | 13.70 / 7.41 / 8.14 |
| Signal | #101215 | #1D2126 | #2D323A | #F8F9FA | #CDD2DA | #FF7779 | #310609 | #88919F | 15.35 / 8.49 / 7.04 |
| Mist | #F7ECF0 | #FFF9FB | #F4E4EB | #291820 | #694959 | #963E5B | #FFFFFF | #95717F | 16.21 / 6.35 / 6.69 |
| Tide | #06191E | #0B2B33 | #123E49 | #EFFEFF | #B7DBE1 | #50EBF3 | #02272B | #629BA7 | 14.42 / 7.86 / 10.94 |

## Role mapping

Use base for the window backing and panel for the settings body. Raised is the opaque field fill. Text and muted are primary and supporting copy. Edge provides control boundaries. Decorative dividers use text at 14%. Accent highlights focus, active navigation, selected tiles and toggles. Use onAccent for glyphs on solid accent. Selection background mixes 16% accent into panel. Swatches show base, edge and accent in that order.

Porcelain and Mist use light settings surfaces. Iris uses a dark violet panel for visual continuity with the player. All themes retain a dark video scrim with white videoText. Use the lighter videoAccent overrides in the JSON for light themes. Use videoInk for the thumbnail label on videoAccent. Keep red error indicators distinct from Signal selection with a warning icon and message.

The table measures opaque pairs only. For translucent surfaces sample the final composited backing at the label bounds during visual tests. Aim for 4.5:1 for normal text and 3:1 for meaningful control outlines. Increase local scrim strength or add an opaque backing when contrast fails. Never dim the whole film to fix one label.
