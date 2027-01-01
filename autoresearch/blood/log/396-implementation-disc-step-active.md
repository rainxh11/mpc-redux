# 396 · Finish cross-segment frame and confirmed keyframe stepping in the active playback engine.

Part of experimental candidate 001. Depends on 377, 387, 389.

## Exclusive ownership

crates/blood-ui/src/{disc.rs,frame_step.rs,tracks.rs,engine.rs,playback.rs,dvd_controls_tests.rs,disc_step_tests.rs} and blood/{frame_step*.blood,disc_step*.blood,disc_clock.blood}.

## Verification

All five cross-segment and ordinary step cases passed on binary 6433155DF9E5 in .cache/blood-linked-b.log, including both directions across authored DVD cells and a changed stream. Blu-ray remains to be tested.
