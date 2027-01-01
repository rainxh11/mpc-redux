# 409 · Port the active playback queue and request policy out of Rust into Blood.

Part of experimental candidate 001. Depends on 401 and 396 complete. Follow existing transport policies and retain hardware fallback, DVD, ICY and seek semantics..

## Exclusive ownership

crates/blood-ui/src/{engine.rs,playback.rs,pipeline.rs,engine_queue*.rs,playback_queue*.rs,play_clock.rs} and blood/{graph*.blood,play_clock*.blood,playback_queue*.blood}. Do not edit other files including tracks, disc or pipeline submodules.

## Verification

Queue policy, stale decoder events, engine clock and player seek/rate checks passed in .cache/blood-linked-i.log and .cache/blood-linked-i2.log on 86950FA15A16. All 903 native Blood tests passed on source I.

Behavior keeps encoded recovery and the existing pre-poll video threshold.
