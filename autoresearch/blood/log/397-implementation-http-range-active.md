# 397 · Connect the existing Blood range validator to an actual seekable HTTP media source and the decoder.

Part of experimental candidate 001. Depends on 364 and 387.

## Exclusive ownership

crates/blood-ui/src/{lib.rs,reader.rs,reader_http*.rs,decode.rs}, blood/reader_http*.blood, crates/blood-ui/Cargo.toml and Cargo.lock ONLY if needed to use existing locked direct dependencies. No other manifests or directories. After 390, direct.rs is assigned here for HTTP routing and the MP4-only decoder call.

## Verification

The real HTTP reader and decoder tests passed again on DFBEA76D708C in .cache/blood-linked-d.log after the fixture changed to nonzero input. The earlier validator run passed 10 of 10 repetitions. HTTPS, unknown sources and configured proxies retain FFmpeg fallback.
