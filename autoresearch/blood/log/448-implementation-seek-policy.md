# 448 · Move decoder seek, restart and trim policy into Blood. Preserve exact output.

Candidate 001. 443. Require zero mismatched seek samples.

## Exclusive files

blood/codecs/decode.c, blood/{decode.blood,seek_policy*.blood}, crates/blood-ui/src/{decode_seek_policy_tests.rs,decode_index_tests.rs}.

## Decision summary

Snapshot merge03 passed all 816 tests in software and hardware-enabled runs with REDUX_TEST_TMP absent, including repeated and failed seeks across the indexed and demux routes.

Blood now selects codec modes, trim, bounds, route, restart and reset policy. FFmpeg buffer and API access remains in the adapter.
