# 398 · Fix active indexed MP4 AAC seeks across fresh and warmed decoders, real gapless priming and resampler phase.

Part of experimental candidate 001. Depends on 388 and MP4 gapless handoff.

## Exclusive ownership

blood/codecs/{decode.c,audio_unpack.h,direct.h}, blood/{sample_seek.blood,aac_seek*.blood,demux_mp4*.blood}, crates/blood-ui/src/{demux_mp4.rs,mp4_seek_tests.rs}. Do not edit packets.h or splitter*, direct.rs, decode.rs, the FLIC or WavPack tests. Includes the MP4 entry point in blood/decode.blood.

## Verification

MP4 AAC seek matrix passed on frozen linked players 6433155DF9E5 and 58B8E23FD169. Exact FLAC, WavPack and IMA4 cases also passed on the latter. Limited to validated mono and stereo clocks. Long replay cancellation needs a separate check.
