# 469 · Continue the audio rendering and output port after action 466.

Candidate 001. 466 deployed PCM state machine. 468 handling precise decoder seeks. Preserve stereo input and the encoded path, no new routine handoff until real code and focused checks are done.

## Owned files

blood/{audio_output*.blood,pcm_renderer*.blood,endpoints*.blood,audio_clock*.blood}, crates/blood-ui/src/{audio_output*.rs,endpoints*.rs,pcm_renderer*.rs}. No playback or engine files without permission.

## Decision summary

joined09 confirmed the 6 synthetic PCM cases and the silent real endpoint checks on Windows in software and hardware-enabled builds, each group part of the 847 successful tests. A separate live negative-control experiment in a disposable snapshot exercised the real shared WASAPI fallback. Four opens, two event and two polling, negotiated stereo 32-bit float at 48 kHz. Each drained 480 frames of digital silence from a 4,800-frame buffer and reset with zero padding.

The negative control requested 8 kHz A-law for the first attempt only. There is no evidence that this endpoint rejects a normal PCM16 request. Other sample rates and exclusive or encoded receivers remain open. See archive/467-output-probes/README.md.
