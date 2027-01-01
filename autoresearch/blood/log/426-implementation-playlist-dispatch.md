# 426 · Shift the remaining playlist import and nested expansion decisions in collect_inner from Rust to Blood.

Part of experimental candidate 001. Depends on 411 existing profile tests independently passed..

## Exclusive ownership

crates/blood-ui/src/{playlist.rs,playlist_import*.rs,playlist_tests.rs}, blood/{playlist.blood,playlist_import*.blood,playlist_parse*.blood,playlist_tests.blood}. No persistence, reader, icy, library, frontend or other edits.

## Verification

Frozen snapshot N, 1,243 input files. The F55E7FB6C5DB linked suite passed 91/91 focused checks including both dispatch and nested Unicode, metadata, duplicate and state cases, fixed from M. scripts/test-blood.ps1 -Area playlist passed 113/113.

Dispatch and bounds verified. Original local DPL, WPL and XSPF behavior is separate work in 433.
