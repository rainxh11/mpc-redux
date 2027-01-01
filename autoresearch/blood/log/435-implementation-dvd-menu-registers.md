# 435 · Support bounded register assignments and conditional branches in DVD menus.

Part of experimental candidate 001. Depends on 332 supports pre/post link groups and rejects conditional VM, 429 now integrated into the same navigation API..

## Exclusive ownership

blood/{disc_menu*.blood,disc_hli.blood,disc_vm*.blood}, crates/blood-ui/src/{disc_menu*.rs,disc_nav*.rs,disc_vm*.rs,disc_dvd.rs,dvd_controls_tests.rs}. Only those files. Request any further ownership before touching other files. Also crates/blood-ui/src/{engine.rs,engine_tests.rs,pipeline.rs} exclusively for transactional source replacement for disc menu commands. Playlist remains owned by 437. Also crates/blood-ui/src/playback.rs for asynchronous menu preparation and swap upon successful open.

## Verification

Worker reports 12 linked navigation cases, 2 authored player fixtures, 5 Blood tests, check and lint passing on the shared tree. Tests used software decoding after a D3D11 failure.

The player stages changes and preserves the previous session when menu transitions fail or are superseded. Register-dependent title jumps and Resume are unsupported. See .cache/blood-dvd-menu-registers/interface.md.
