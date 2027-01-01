# 437 · Complete only DPL end to end, using your verified .cache/blood-playlist-xml/pkg/playlist_legacy_dpl.blood draft.

Part of experimental candidate 001. Depends on 433,436 DPL scratch work and 426 dispatch..

## Exclusive ownership

crates/blood-ui/src/{playlist.rs,playlist_import*.rs,playlist_tests.rs,playlist_legacy*.rs}, blood/{playlist.blood,playlist_import*.blood,playlist_legacy_dpl*.blood,playlist_parse*.blood,playlist_tests.blood}. No other files.

## Verification

Five Q playlist import checks passed including the DPL planner, nested duplicates and live append/enumeration via the player interface. Full software rerun confirmed the result.

DPL entry handling now uses a linked parser and preserves order and playlist state.
