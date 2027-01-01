# 451 encoded-delivery

Source: current checkout snapshot, private draft under `.temp/action-451/source`. Reference: MPC-BE 1.9.3 `MpaDecFilter.cpp` ProcessBitstream and E-AC3 aggregation / DeliverBitstream; renderer and existing IEC61937 implementation. E-AC3 supports independent frames with six-block groups, with retained paired PCM on fallback.

Implemented: `blood/encoded_delivery.blood` owns preview/commit/reset of E-AC3 batch count, samples and first timestamp, using existing `iec61937_batch_action`. Rust retains encoded and PCM buffers, previews before packing and commits afterward, flushes on mismatch. New synthetic sink test verifies aggregated bytes, retry and retained duration, and EOS PCM flush. Existing tests cover discontinuities, fallback, format switches and 44.1-kHz timing.

Checks: targeted Blood native test 1 passed, Blood check and lint passed. Private statically linked `cargo test --locked -j 1 -p mpc-blood-ui --features backend --lib -- bitstream:: --include-ignored --test-threads=1`: 22 passed. No actual device or UI used. Integration opened; assigned files copied after comparison and SHA256 matched private draft.

Limits: this is a partial action, not all encoded delivery. EncodedSink still owns queue/partial duration/remainder, format transition, pump/fault and fallback bookkeeping in Rust. The paired-batch state migration does not prove full MPC-BE parity or real hardware acceptance. AC-3, E-AC3 and DTS support remains constrained by preexisting parser/packer. Coordinator should schedule remaining state migration.

Repairs: first Blood native test rejected a namespace reference; changed to the existing package-level helper and passed. Initial Cargo run failed because private copy omitted upstream shader fixtures; copied required fixture directories and reran successfully. No test weakening.

Cleanup: disposable action-451 scratch and DB retained because cleanup validation found a reparse point at `D:\.blood\mpc-redux-jan01\action-451\private\k2\backing`; no recursive deletion was performed. No unmerged files detected.
