# 412 · Verify and complete actual Matroska and DSM remux behavior for embedded fonts, metadata, tracks and chapters through Decoder::remux_input and the experimental CLI code.

Part of experimental candidate 001. Depends on 399 and 397 completed. Preserve independent selection, HTTP and MP4 integrations and subtitle export..

## Exclusive ownership

crates/blood-ui/src/{direct.rs,remux.rs,remux_tests.rs,mux_mkv*.rs,mux_dsm*.rs,demux_dsm*.rs,demux_mkv*.rs,embedded_fonts.rs}, blood/{mux_mkv*.blood,mux_dsm*.blood,demux_dsm*.blood,demux_mkv*.blood,remux*.blood}. No codec adapters or other modules.

## Verification

Snapshot I failed MKV tag and H.264 PCM DSM round trips. Corrected J passed the actual decode area, 242/242 software and 80/80 accelerated. Logs in .cache/blood-resume/player-j/.cache/blood-eval/decode.

Supported MKV and DSM attachments are preserved, with some metadata out of scope.
