# 472 · Fix the now-integrated strict E-AC3 500 ms seek failure first, and extend exact compressed audio seeking without regressions.

Candidate 001. 471 released decode.c and 461 has turned it over, preserve renderer_lazy_video and new ALAC hooks. Consult the coordinator before any more file changes. Do not rely on the FFmpeg rewind as a reference when it drops packets.

## Owned files

blood/codecs/{decode.c,audio_unpack.h,mpa_priming.h,direct.h}, blood/{compressed_seek*.blood,sample_seek*.blood,mpa_priming*.blood,ac3_seek*.blood,mp3_seek*.blood,opus_seek*.blood,vorbis_seek*.blood,aac_seek*.blood,pcm_seek*.blood}, crates/blood-ui/src/{audio_reader_tests.rs,compressed_seek*.rs}. Do not edit renderer/decode.rs or HEVC test file.

## Decision summary

The coordinator confirmed all 768 seek positions across 32 inputs at the actual graph-trim boundary, all with correct lengths and no observed sample error, plus 22 of 22 decoded plane controls. The confirm21 binary passed 16 additional checks including gapless MP3 fresh and warmed opens, non-silent AC-3/E-AC3 seeks, short streams, sparse and transport controls. Two 1 ms decoder-only MP3 cases returned the existing 48 frames of required preroll. The presentation path removed these exactly.

The player-level result applies to this generated matrix. Earlier packets are replayed to reconstruct compressed state and time scales with seek position. Verify long seeks on broader recordings and format variants. The all-codec aggregate also reports unrelated video and reader failures. See archive/472-compressed-seek.md and archive/467-output-probes.
