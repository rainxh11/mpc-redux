# 443 · Fix DVD LPCM frame grouping, packed sample continuations and seek recovery.

Part of experimental candidate 001. Depends on 432 and 442. Independent Q decode failure in native_dvd_lpcm_matches_full_reference_and_rewind..

## Exclusive ownership

blood/{audio_unpack*.blood,audio_blocks*.blood,demux_ps*.blood,pcm_dvd*.blood,dvd_lpcm*.blood}, blood/codecs/audio_unpack.h, crates/blood-ui/src/{audio_reader_tests.rs,audio_unpack*.rs,demux_ps*.rs}. No edits to direct.rs, engine, playback, other decoder bridges or disc navigation without confirmation. Also blood/pcm_decode_dvd.blood and blood/pcm_decode_dvd_tests.blood.

## Verification

Worker reports 13 native Blood and 13 linked tests passed after correction, including the previously failing DVD decoder fixture, rewind and nonzero seeks. Snapshot Q predates the repair. No subsequent complete combined rerun.

Odd-length 16-bit frames and continuation of packed 20/24-bit data are handled. The 20-bit case used synthetic packets. See .cache/blood-dvd-lpcm-blocks/interface.md.
