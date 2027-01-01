# 462 · Port remaining video and audio decoder policy and sample processing to Blood.

Candidate 001. 448. Compare real decoded frames, exact audio and seeking.

## Owned files

blood/codecs/{decode.c,color_planes.h,audio_unpack.h,mpa_priming.h,recovery.h}, blood/{decode,color_convert,decode_output*,decode_frame*,decoder_*,color_planes*,audio_unpack*,pcm_decode*,sample_seek*,recovery*}.blood, crates/blood-ui/src/{decode,color_convert,decode_output*,decode_frame*,audio_reader_tests}.rs. Also crates/blood-ui/src/decode_planes*.rs, blood/codecs/decoder_planes.h and blood/decode_planes*.blood.

## Decision summary

Snapshot planecheck1 exercised 22 exact decoded-frame cases across 8 to 16-bit planar 4:2:0, 4:2:2 and 4:4:4, plus H.264 and 10-bit HEVC in software and on D3D11. Every byte matched the reference across two passes and a rewind. Retained-frame lifetime and mastering display and light metadata also passed.

Opt-in raw video, chroma siting, Dolby Vision presence, size and timing policy and PCM seek trimming integrated. Real Dolby Vision streams, a decision to defer BGRA, and full decoder parity are still open. The additional coordinator-only probe was not counted in the suite total.
