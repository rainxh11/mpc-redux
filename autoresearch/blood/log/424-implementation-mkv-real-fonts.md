# 424 · Repair actual Matroska attachment admission.

Part of experimental candidate 001. Depends on 412 previous hand-built fixtures pass but real positive fixtures fail. 420 owns writer validation..

## Exclusive ownership

crates/blood-ui/src/{demux_mkv*.rs,direct.rs,embedded_fonts*.rs}, blood/{demux_mkv*.blood,embedded_fonts*.blood}. No mux files or remux.rs, decoder, engine or pipeline edits.

## Verification

Nine indexed containers showed rejection lives in the font validator. No product code changed. The existing glyph-count, layout and composite limits reject supplied Geist.ttf. Continue with 425.

Diagnostic evidence recorded.
