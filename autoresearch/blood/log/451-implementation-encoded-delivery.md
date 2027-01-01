# 451 · Port the state machine for encoded audio and paired PCM delivery.

Candidate 001. Keep every supported paired byte sequence, with zero duplicated or dropped samples.

## Exclusive files

crates/blood-ui/src/bitstream*.rs, blood/{bitstream*.blood,encoded_delivery*.blood}.

## Decision summary

Snapshot merge03 passed all 816 tests in software and hardware-enabled runs with REDUX_TEST_TMP absent, including E-AC3 queue byte and paired PCM preservation on retry.

Batch preview, commit and reset now run in Blood. Action 459 owns encoded-sink queue, timing, configuration and fallback.
