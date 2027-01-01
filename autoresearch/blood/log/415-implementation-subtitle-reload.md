# 415 · Port missing external subtitle explicit reload behavior and defensible BOM-less UTF-16 recognition into Blood with real ABI integration.

Part of experimental candidate 001. Depends on 402 and 404 export/encoding complete..

## Exclusive ownership

crates/blood-ui/src/{subtitles.rs,subtitle_encoding*.rs,subtitle_reload*.rs,subtitle_export_tests.rs,subtitle_bitmap_tests.rs,vobsub.rs}, blood/{subtitle_encoding*.blood,subtitle_reload*.blood}. No other modules. Command 1173 dispatch in crates/blood-ui/src/commands.rs and blood/commands.blood. Exclusive tracks.rs now released by 413 for can_reload.

## Verification

Both real command tests for external text and paired VobSub reload passed with selection retention and failed-source preservation on linked 5E43A8D29511. Full suite 740/740 in .cache/blood-full-j.log.

Legacy statistical detection and embedded-only reloading are open.
