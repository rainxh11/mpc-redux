# 475 · Core regression in the integrated 472 seek changes: decode::encoded::tests::coded_audio_remains_paired_with_decoded_pcm_across_seek fails at encoded.rs:112 after a 600ms seek.

Candidate 001. 472 and 473 completed. 474 released decode.c to you and is working separately on video. Seek integration must work in both the full decode area and independent PCM checks. If a small extra hook is needed in decode.rs request through me immediately.

## Owned files

blood/codecs/{decode.c,audio_unpack.h,direct.h,mpa_priming.h}, blood/{compressed_seek*.blood,bitstream*.blood}, crates/blood-ui/src/{encoded.rs,bitstream*.rs,audio_reader_tests.rs}. No decode.rs, pipeline, playback, engine, renderer or transport changes without a specific approval. No weakening or rewriting existing tests. Temporary exclusive ownership of crates/blood-ui/src/pipeline.rs for the PCM slice call only, after release by 474, until confirmed integration. Returned pipeline.rs after completing the one-line change.

## Decision summary

On candidate24, independent checks passed 39/39 coded packet seeks covering AC-3, E-AC3 and DTS plus 768/768 PCM comparisons. The 21 focused checks, all 877 software tests, 99 hardware decode tests and 1,021 native tests passed. All 1,254 static symbols matched the archive and the linked PDB. The confirmed opt-in release passed 14 remux checks, CLI, physical pause, resume and DVD interaction, and both 24-patch comparisons. It is now staged.

The staged binary predates the extra reset-without-seek guard. On the guarded source, 39/39 packet checks and 768/768 PCM comparisons passed again followed by 60 linked routing, renderer, stills and subtitle cases. 32/44.1 kHz use PCM fallback. DTS has seven seek positions with PCM differences. See archive/475-encoded-pairing.md.
