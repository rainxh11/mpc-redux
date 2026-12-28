# MPC-REDUX handoff

Resumed by the user on 2026-12-28. Continue the existing goal and experiment 001. Do not create another goal or experiment. [PROGRESS.md](PROGRESS.md) separates executed acceptance from remaining work.

## Current state

- Published Windows x64 version is [v0.1.23](https://github.com/rainxh11/mpc-redux/releases/tag/v0.1.23), release commit `b210d3c`, Scoop commit `3dab827`. The separate SubSource thread completed its release, installer, public-download and Scoop checks. The broader acceptance recorded here used the frozen 0.1.22 snapshot unless stated otherwise; its verified release remains available. Both versions are unsigned.
- Resumed feature commits are `e3b82b1` for HTTP cancellation and archive allocation checks, `733d420` for theme/picker/secondary-monitor acceptance, and `04e19a2` for native subtitle cycling and rendering comparisons. The former four-file subtitle work is committed.
- GUI integration and SubSource are committed. Current diagnostic changes belong to this acceptance work. Inspect `git status -sb` and `git diff` before integrating. Development binaries can differ from the published packages. Generated test executables and logs live under `.cache` and must not ship.
- The connected non-primary display is DISPLAY1, physical bounds `(-3840, -156, 0, 2004)`, 3840 × 2160. Re-detect it before testing. All visible tests must use the second monitor. Set `$env:MPC_TEST_SECONDARY='1'`; never fall back to the primary.
- The user explicitly stopped further play/pause optimization. Leave its implementation unchanged. Only run a final regression after remaining changes are integrated.

## Integration completed and next steps

Crash reporting is committed as `13020c1`. Startup pinning, post-creation owned-window ordering, menu routing and accessible labels are committed as `adf9378`. The final dialog/export suite, both synthetic crash cases, 6,144 accelerator cases and play/pause regression passed on monitor two. Play/pause implementation was unchanged. Windowed video, play-button and fullscreen checks each verified 64 transitions; the largest mouse-down handler time was 12.65 ms. Localhost probe latency includes observation overhead and does not prove display-frame latency.

Version 0.1.22 is published and its five public downloads passed hash and package verification. The live updater check passed. The in-repository Scoop manifest matches the published ZIP and its seven bucket tests passed. A fresh isolated Scoop download also passed and matched the published ZIP hash. Publication acceptance is complete; remaining work is listed below.

The main remaining software acceptance is the intermittent background track-navigation failure. An earlier full run focused Off instead of Caption Alpha after End/Down/Down. The private 0.1.22 trace and regular published 0.1.23 player subsequently passed the full workflow, including that sequence, external files, delays and settings. This does not establish the earlier failure's cause or a production fix. Keep exact assertions and failing evidence. Use `check-menu-input.py` for foreground/per-key-posted/stable-attachment comparisons and `check-track-controls.py --player PATH` for the full workflow. A real foreground test aborts if Windows refuses activation, focus leaves its owned UI, or a physical modifier is held. Never inject into another application or count that abort as a player failure. Do not resume play/pause optimization.

Concurrent SubSource work modified the root manifests and other files during the 0.1.22 release. That release used the frozen source tree recorded in `.cache/release0122-tree.txt`, exported under `.cache/release0122-src`, with the original pinned dependency graph. Never overwrite another thread's working tree or include an unfinished feature in a release.

SubSource subsequently completed and shipped as 0.1.23. Keep the frozen 0.1.22 export for reproducing the original keyboard failure. Its target/native-cache junctions point at shared build outputs: do not build through them while another thread is active. The test-only `tests/build-menu-trace.ps1` uses independent Cargo/native outputs under `.cache/menu-trace-player` and restores its source overlay. That build passed. Never ship its instrumented executable.

Portable Formats profile merging is now covered by `scripts/check-formats-real-ini.ps1`, committed as `c3f1138`. It passed with real upstream INI read/write methods and the production handoff, preserving unrelated dirty cached settings across flush/reopen. Registry, elevation and associations remain outside this fixture.

The regular 0.1.23 executable's SHA-256 is `1536f3c5fc2656b999bf7fe6bef04577b0651b25cdeb29b9c5c0774ae661a119`, matching its portable ZIP payload. Its full track-controls run passed (`.cache/menu-regular0123-full.log`), followed by an unchanged-implementation play/pause regression (`.cache/resume0123-pause-regression.log`): 64 transitions per video/button/fullscreen path and custom/rapid assignments. Handler maximum was 3.15 ms; localhost probes do not prove presentation-frame latency.

For the next captured keyboard failure, the private trace also supports an own-thread Windows queue hook. `tests/build-menu-trace.ps1 -ExportRoot .cache/release0122-src -QueueTrace` builds it from a fresh private output directory; the script refuses to overwrite an existing output. The current private output already exists. Run it with an explicit `--player .cache/menu-trace-player/target/player/MPC-REDUX.exe`, `MPC_TEST_SECONDARY=1` and an absolute `MPC_MENU_TRACE_FILE`. Use `--sequence-order full` to include the original pre-toggle state. Events 8/9 are queue key-down/up, 1 is GPUI capture, 2/3 are focus before/after handling, 4/5/6 are resets and 10 is hook install/remove status. Compare a failing sequence's queued and captured keys before proposing a production change. The hook never consumes keys and is absent from regular packages. Copy hashes establish cache integrity, not exact published-backend provenance. Interrupted overlays without a complete manifest require manual backup inspection; never reset the shared source or cache to recover them.

The queue hook compiled and passed 30 matching queue/capture key-downs, with successful install/removal. The optional `--uia-stress` snapshot-overlap condition passed all eight sequences and another 30 matching pairs (`.cache/menu-trace-queue-uia.log`/`.txt`). Snapshot-operation spans overlapped key-sequence spans; this does not establish exact RPC timing or the historical cause. Stop treating additional passing retries as a fix. Both source overlays are restored, and the regular executable still matches its published payload.
## Acceptance limits

This machine has no verified clean Windows VM, capture/tuner/optical hardware or complete installed-provider matrix. The secondary display reports active HDR but RGB 8 bits per channel; decode and badge checks do not prove HDR passthrough or luminance fidelity. Stock-versus-Redux subtitle comparisons cover the tested native renderer and samples, not every external subtitle provider. Physical Explorer drag/drop, physical Shift+S and elevated file associations in a disposable Windows account need separate checks. Public Sintel swarm behavior is distinct from passing isolated peer fixtures.

## Working agreements

Preserve `MPC-BE-1.9.3` and supplied artwork. Apply native changes through `scripts/overlay.ps1` and helpers, never by hand in `.cache/native`. Keep the static backend, English UI, service-builder DI, supplied design system, FontPlan, original monochrome SVGs and themed vendored controls. Use up to six concurrent workers, Astra 6.3 for UI and Terra 6.1 high for other work. Visible checks are serial.

The [TOML feasibility study](docs/config-toml.md) is complete; a full settings-store migration was not requested. The user deferred Scoop Extras until adoption improves. Do not open an issue, exception request or PR there.
