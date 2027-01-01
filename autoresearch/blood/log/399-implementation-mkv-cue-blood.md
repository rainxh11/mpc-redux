# 399 · Port the Matroska cue parser, validation and matching non-UI implementation you added in demux_mkv_cues.rs into Blood.

Part of experimental candidate 001. Depends on 394.

## Exclusive ownership

blood/demux_mkv*.blood, blood/splitter.blood and its tests, crates/blood-ui/src/demux_mkv*.rs, splitter_api.rs and splitters.rs. Do not edit C files or any other files.

## Verification

Five Matroska cases passed on binary 6433155DF9E5, including key positions, active subtitle fallback and valid generated cues, plus 880 native tests including Blood cue policies. Separate HTTP and copy failures under repair.
