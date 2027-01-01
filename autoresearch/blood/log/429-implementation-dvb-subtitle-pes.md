# 429 · Extend the existing DVD menu SPU reconstruction beyond the one-cell packet limitation from 417.

Part of experimental candidate 001. Depends on 417 multi-cell HLI verified on real integrated K. Continue the DVD menu work..

## Exclusive ownership

crates/blood-ui/src/{disc_spu*.rs,disc_nav*.rs,disc_menu*.rs,dvd_controls_tests.rs}, blood/{disc_hli*.blood,disc_menu*.blood,disc_spu*.blood}. No playback or other files.

## Verification

All three action file hashes match the independent snapshot O. Transport 126/126. Snapshot O ran DVD navigation, overlay and SPU plus authored control tests successfully. Of 24 combined cases 23 passed, and the only failure was action 425's separate font round trip.

Bounded predecessor-cell SPU continuation validated, including fragmented media, seek and malformed transitions. This does not cover split PES headers, timed continuation or PTS plus DTS.
