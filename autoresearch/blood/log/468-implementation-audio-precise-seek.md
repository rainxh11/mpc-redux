# 468 · Resolve the new direct audio exact-seek failures on the actual local playback path.

Candidate 001. 465 at 8kHz, 462 decoder bridge, 466 audio output worker. Preserve current raw-plane ABI and all original assembly. Target a verified checkpoint by 05:39 UTC to reserve the usage slot.

## Owned files

blood/{sample_seek*.blood,pcm_seek*.blood,pcm_decode*.blood,demux_pcm*.blood,demux_lossless*.blood,demux_tta*.blood,decoder_audio_seek*.blood}, blood/codecs/{decode.c,audio_unpack.h,direct.h}, crates/blood-ui/src/{audio_reader_tests.rs,resampled_seek_tests.rs,pcm_seek*.rs,demux_pcm*.rs,demux_lossless*.rs}. No engine, renderer, mixer, endpoint, live decode.rs or other changes without permission. Released decode.c to 461 after integrating the first audio seek checkpoint.

## Decision summary

Reproduced exact continuous PCM for 32 files. Exact seek improved from 7/32 to 20/32 on clockprobe4. Full outputs now pass across PCM, FLAC, TTA and WavPack tested rates. Rewind and fractional seeks remain under test for ALAC, MP3, AC3, Vorbis, Opus and 96 kHz AAC.

Do not count preroll at the decoder boundary as audible playback without checking presentation trimming. The integrated cases still require a final combined suite.
