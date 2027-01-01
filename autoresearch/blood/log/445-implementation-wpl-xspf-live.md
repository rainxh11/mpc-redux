# 445 · Integrate WPL and XSPF playlist imports into the live player.

Part of experimental candidate 001. Depends on DPL dispatch 437, private WPL and XSPF drafts 440..

## Exclusive ownership

crates/blood-ui/src/{playlist.rs,playlist_import*.rs,playlist_tests.rs,playlist_legacy*.rs}, blood/{playlist.blood,playlist_import*.blood,playlist_legacy_xml*.blood,playlist_legacy_wpl*.blood,playlist_legacy_xspf*.blood,playlist_parse*.blood,playlist_tests.blood}. Other files require prior assignment.

## Verification

The worker reported 3 DPL checks, a linked WPL/XSPF player check, 2 Blood tests, check and lint passing. The final Cargo retry followed the tuner import fix. The coordinator did not repeat these checks after the stop request.

Bounded imports support local references, nested lists, Unicode, file URLs and duplicates. DTDs and CDATA are rejected. Handoff is in .cache/blood-wpl-xspf-live/interface.md.
