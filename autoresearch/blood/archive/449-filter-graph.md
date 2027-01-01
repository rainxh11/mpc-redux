# 449 - filter-graph

Source: current checkout copied to `.temp/action-449/source`; comparison reference `MPC-BE-1.9.3/src/apps/mplayerc/FGManager.cpp`, plus the active Blood/FFmpeg adapter in `crates/blood-ui/src/filters.rs`.

Integrated: `blood/filters.blood`, `crates/blood-ui/src/filters.rs`, `crates/blood-ui/src/filter_controls_tests.rs`. Snapshot policy in Blood now validates the 10 graph identity fields, output codec, and (for session writes) audio delay, audio shift and subtitle delay, while the adapter gathers actual live state. Output transitions invalidate reads and writes; stale session state rejects mutation. Checked that root/private file hashes match after integration.

Checks in private copy: `blood test filters.blood --engine native` 12/12, `blood check filters.blood` and `blood lint filters.blood` pass; linked `cargo test --locked -j 1 -p mpc-blood-ui --features backend --lib -- filters::control_tests --include-ignored --test-threads=1` 3/3 passes, including differential identity/flag cases and live output/settings/session tests. Initial copy omitted included reference shaders, repaired by copying the required reference directories; initial test filter matched zero tests, corrected to `filters::control_tests` and reran. No UI or hardware invoked.

Limits: This is a partial action, not the requested full port. Existing Blood already plans nodes and controls, but substantial stream selection, graph construction, settings plumbing and other policy remains in Rust. No combined integration suite or DirectShow behavioral parity claimed. The private scratch and compiler DB are retained; no deletion was attempted because cleanup safety checks were not completed.
