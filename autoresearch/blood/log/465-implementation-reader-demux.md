# 465 · Port the active local reader and container dispatch for large files and direct packet indexing to Blood, starting with Matroska and MP4.

Candidate 001. 464 recovered the pinned SDK. 461 and 462 independently own rendering and decoding. Verify the high-impact reader and demux behavior without changing the cross-module ABI unilaterally.

## Owned files

blood/{direct.blood,splitters*.blood,demux_mkv*.blood,demux_mp4*.blood,reader_local*.blood}, crates/blood-ui/src/{direct.rs,splitters.rs,demux_mkv*.rs,demux_mp4*.rs,reader_local*.rs}, blood/codecs/direct.h only. Do not alter decode.rs, decoder bridge, rendering, mux or other modules without parent approval. Also blood/splitter.blood and blood/splitter_tests.blood.

## Decision summary

joined09 passed both real reader_local tests including mapping lifetime, cancellation and sparse packet cross-checks. Confirmed HEVC in-band configuration gap using the 2, 4 and 56 track controls in the independent direct-reader probe.

Large file-backed windows use checked 64-bit lengths. True streaming window enumeration and format coverage are incomplete. 470 owns HEVC.
