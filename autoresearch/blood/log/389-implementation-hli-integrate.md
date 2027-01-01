# 389 · Replay dependent DVD highlights within and across validated cell boundaries.

Part of experimental candidate 001. Depends on 362 and the disc SPU changes.

## Exclusive ownership

Blood disc_hli and disc_menu. Rust disc_nav, disc_menu, disc_spu and dvd_controls_tests.

## Verification

The independent disc rerun passed 19 tests including all 16 DVD menu, SPU, navigation and engine cases.

The two linked engine tests used authored local fixtures with modified continuation packets. One preceding cell can be replayed.
