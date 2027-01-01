# 394 · Integrate validated Matroska cues in the shared seek and packet contracts.

Part of experimental candidate 001. Depends on 391, shared packet ownership now granted.

## Exclusive ownership

blood/demux_mkv*.blood, blood/splitter.blood, blood/splitter_tests.blood if applicable, blood/codecs/packets.h, crates/blood-ui/src/{splitter_api.rs,splitters.rs,demux_mkv*.rs}.

## Verification

Verified four integrated Matroska round-trip cases in .cache/blood-integrate-1.log and five including key-block matching on linked binary 6433155DF9E5. Parser implementation now lives in Blood via 399.

The first implementation used Rust for cue matching. Action 399 moves the parser to Blood.
