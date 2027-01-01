# 427 · Wire the existing Blood scheduler into the experimental Rust tuner UI after the 419 handoff.

Part of experimental candidate 001. Depends on 419 released devices and scheduler policy. See .cache/blood-tuner-runtime-blood/interface.md for hooks..

## Exclusive ownership

crates/blood-ui/src/{devices.rs,tuner_schedule*.rs}, blood/{tuner_runtime*.blood,tuner_schedule*.blood}, src/{tuner.rs,tuner_schedule*.rs} only. Existing UI stays Rust and Blood owns non-UI policy.

## Verification

Snapshot P headless tuner control test passed 1/1 and linked set passed 47/47, including schedule ABI migration, cancellation and stale input rejection. Earlier snapshots N and O also passed scheduler behavior. 438 changes the schedule store separately.

Verified local schedule controls and scheduler API. BDA recording remains unavailable. No tuner was activated and the GUI was not opened.
