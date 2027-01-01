# 471 · Extend exact demux and decoder seeking to ALAC and high sample-rate MP4/AAC.

Candidate 001. 465,468 and coordinator matrix. The live SDK and raw renderer are independent. Keep focused, target an integrated checkpoint by 06:09 UTC so the usage reader can run.

## Owned files

blood/{demux_mp4*.blood,demux_fmp4*.blood,aac_seek*.blood,alac_seek*.blood,sample_seek*.blood,pcm_seek*.blood}, blood/codecs/{audio_unpack.h,direct.h}, crates/blood-ui/src/{audio_reader_tests.rs,demux_mp4*.rs,demux_fmp4*.rs,mp4_seek_tests.rs,mp4_cancel_tests.rs}. No MKV source, decode.c, decode.rs, engine, pipeline or renderer changes unless separately assigned. Narrow exclusive decode.c ALAC seek and AAC counter integration between 461 and 472.

## Decision summary

Independent validation11 reproduced all four new direct seek cases, including 96 kHz AAC and ALAC at 44.1, 48 and 96 kHz. All 32 linear outputs matched and 24 now pass repeated exact seek and rewind.

MP3, AC3, Vorbis and Opus differences are still tracked separately. See archive/471-mp4-audio-seek.md.
