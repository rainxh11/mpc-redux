# 466 · Port the active PCM audio renderer and output decision logic from the Rust WASAPI and waveOut layer into Blood.

Candidate 001. 462 and 459 completed. Distinguish live shared WASAPI and exclusive encoded behavior. Preserve the non-replay of unacknowledged writes and PCM16 API until a verified format extension is ready.

## Owned files

blood/{audio_output*.blood,pcm_renderer*.blood,endpoints*.blood,audio_clock*.blood}, crates/blood-ui/src/{audio_output*.rs,endpoints*.rs,pcm_renderer*.rs}. Do not edit playback.rs, engine.rs, decoder files, video or other workers' source.

## Decision summary

joined09 independently passed all three new state and queue traces and the existing real silent waveOut, shared WASAPI event and polling tests.

The uncertain-release path removes the unacknowledged frames so it cannot replay them. Device-API loss is simulated. Full timing equivalence remains open.
