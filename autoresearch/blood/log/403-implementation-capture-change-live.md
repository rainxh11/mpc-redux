# 403 · Replace the unsupported mpc_capture_change path with working capture option changes via the existing Rust UI ABI and Blood policy.

Part of experimental candidate 001. Depends on 396 complete. Existing capture jobs and device policy, native capture ABI..

## Exclusive ownership

crates/blood-ui/src/{devices.rs,devices/*.rs,capture_controls*.rs}, blood/{devices*.blood,capture_controls*.blood} and only blood-backend-specific paths in src/capture.rs if necessary, preserving the native build.

## Verification

Both headless capture-control tests and existing recording regressions passed in .cache/blood-full-c.log with synthetic files. No physical capture device or GUI used.

The Blood policy now gates changing source, destination and container, and prevents changes during recording. Device format negotiation and preview are outside this check.
