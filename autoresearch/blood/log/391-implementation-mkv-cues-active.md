# 391 · Validate Matroska cues against indexed blocks and exercise seeking with preroll.

Part of experimental candidate 001. Depends on 372 interrupted before implementation.

## Exclusive ownership

Blood and Rust demux_mkv modules and matching tests.

## Verification

The parser has no cue representation in the seek contract. The first worker provided fallback tests. The cue-driven path still requires changes in the shared index and caller. Follow-up 394 now owns the index, seek policy and adapter. The combined test failed on a fixture shift overflow at line 219.
