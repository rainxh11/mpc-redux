# 413 · Prove and complete cross-segment Blu-ray frame and keyframe stepping on actual playable synthetic BDMV playlists, and port outstanding segment selection or title timebase calculations out of Rust into Blood.

Part of experimental candidate 001. Depends on 396 DVD tests passed. Engine files are assigned to 409. Use existing test module registration..

## Exclusive ownership

crates/blood-ui/src/{disc.rs,disc_blu*.rs,frame_step.rs,disc_step_tests.rs,disc_step_blu*.rs}, blood/{frame_step*.blood,disc_step*.blood,disc_clock.blood,bluray_timeline*.blood}. Do not edit engine.rs, playback.rs, pipeline.rs, native or codec files. Coordinate needed dependencies.

## Verification

Both generated trimmed-segment Blu-ray tests and DVD regressions passed in .cache/blood-linked-i2.log on 86950FA15A16. Full native suite 903/903.

Includes forward and reverse stepping, state validity and PID mismatch. Physical media untested.
