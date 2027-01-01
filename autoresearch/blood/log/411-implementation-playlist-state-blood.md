# 411 · Complete the remaining Rust playlist state policy port into Blood.

Part of experimental candidate 001. Depends on 400 finished. Preserve active UDP handling and avoid changing existing playlist behavior..

## Exclusive ownership

crates/blood-ui/src/{playlist.rs,playlist_persistence*.rs,playlist_tests.rs}, blood/{playlist_persist*.blood,playlist_state*.blood}. No other files.

## Verification

Full 740-case linked run on 5E43A8D29511 passed including legacy profile bytes for metadata, ordered attachments and Unicode duplicate tab names in .cache/blood-full-j.log.

Active profile tests ran in an isolated config tree.
