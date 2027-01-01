# 450 · Move MicroDVD and SAMI parsing and cue construction out of the Rust adapter.

Candidate 001. 402. Preserve cue text and timing for all compared fixtures.

## Exclusive files

crates/blood-ui/src/{subtitles.rs,subtitle_cue*.rs,subtitle_sami*.rs,subtitle_microdvd*.rs}, blood/{subtitles.blood,subtitle_cue*.blood,subtitle_sami*.blood,subtitle_microdvd*.blood}.

## Decision summary

Snapshot merge03 passed all 816 tests in software and hardware-enabled runs with REDUX_TEST_TMP absent, including cue boundaries and UTF-16 dispatch.

SAMI classes and emphasis moved. MicroDVD and SAMI fonts, colors and base style reset remain.
