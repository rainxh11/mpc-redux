# 420 · Move the remaining active Matroska packet_info and packet admission/metadata decisions in the remux path from Rust into Blood.

Part of experimental candidate 001. Depends on 412 all 242 software and 80 accelerated area checks passed. This is the continuation of active Blood migration within the same experiment..

## Exclusive ownership

crates/blood-ui/src/{mux_mkv*.rs,mux_dsm*.rs,remux.rs,remux_tests.rs}, blood/{mux_mkv*.blood,mux_dsm*.blood,remux*.blood}. No demux, decode, ABI, frontend or other modules. Also crates/blood-ui/src/demux_dsm*.rs and blood/demux_dsm*.blood for DSM H.264 conversion. Released mux_dsm.rs to 425. Released demux_dsm.rs to 425. Released mux_mkv.rs to 425. Retains remux_tests.rs for self-generating fixture.

## Verification

Snapshot M without fixture overrides passed generated_dsm_h264_reopens_and_decodes_identically including H.264/PCM DSM reverse, plus h264_aac_mkv_and_reject_wave and h264_pcm_dsm_round_trip. M decode software passed 250/251 with only action 425 failing. Frozen linked-check F53A0D23D975 27/27. Snapshot L staged CLI produced equal decoded audio/video in both directions.

Verified H.264 DSM to Matroska packet conversion, generated test and guarded destination behavior. Font copy remains assigned separately to 425.
