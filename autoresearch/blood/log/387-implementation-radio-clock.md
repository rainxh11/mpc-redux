# 387 · Deliver buffered ICY metadata on the playback clock and handle DVB time fallback.

Part of experimental candidate 001. Depends on 363 and decoder timeline.

## Exclusive ownership

Blood icy. Rust pipeline, engine, playback, icy, decode, engine_tests, radio_playback_tests.

## Verification

Passed independently in .cache/blood-active-links-1.log and .cache/blood-disc-rerun.log. The loopback title test reached the actual player and covered pause and reopen.

Clock-based metadata uses accepted PCM samples. Encoded audio timing and physical DVB tuning remain open. The preview source-open hook is connected.
