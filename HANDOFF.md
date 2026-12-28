# MPC-REDUX handoff

Resumed by the user on 2026-12-28. Continue the existing goal and experiment 001. Do not create another goal or experiment. [PROGRESS.md](PROGRESS.md) separates executed acceptance from remaining work.

## Current state

- Published Windows x64 version is [v0.1.22](https://github.com/rainxh11/mpc-redux/releases/tag/v0.1.22), release commit `e1ac61f`. The portable ZIP, setup EXE, both SHA-256 sidecars and combined checksum list were downloaded publicly and matched. Portable/setup payload and import checks passed. Both builds are unsigned.
- Resumed feature commits are `e3b82b1` for HTTP cancellation and archive allocation checks, `733d420` for theme/picker/secondary-monitor acceptance, and `04e19a2` for native subtitle cycling and rendering comparisons. The former four-file subtitle work is committed.
- GUI integration is committed. The remaining working-tree changes belong to the separate SubSource feature; preserve them. Inspect `git status -sb` and `git diff` before integrating. Development binaries can differ from the published packages. Generated test executables and logs live under `.cache` and must not ship.
- The connected non-primary display is DISPLAY1, physical bounds `(-3840, -156, 0, 2004)`, 3840 × 2160. Re-detect it before testing. All visible tests must use the second monitor. Set `$env:MPC_TEST_SECONDARY='1'`; never fall back to the primary.
- The user explicitly stopped further play/pause optimization. Leave its implementation unchanged. Only run a final regression after remaining changes are integrated.

## Integration completed and next steps

Crash reporting is committed as `13020c1`. Startup pinning, post-creation owned-window ordering, menu routing and accessible labels are committed as `adf9378`. The final dialog/export suite, both synthetic crash cases, 6,144 accelerator cases and play/pause regression passed on monitor two. Play/pause implementation was unchanged. Windowed video, play-button and fullscreen checks each verified 64 transitions; the largest mouse-down handler time was 12.65 ms. Localhost probe latency includes observation overhead and does not prove display-frame latency.

Version 0.1.22 is published and its five public downloads passed hash and package verification. The live updater check passed. The in-repository Scoop manifest matches the published ZIP and its seven bucket tests passed. A fresh isolated Scoop download also passed and matched the published ZIP hash. Publication acceptance is complete; remaining work is listed below.

The main remaining software acceptance is the intermittent background track-navigation failure. Bounded paused/playing audio checks passed, but the last full run focused Off instead of Caption Alpha after End/Down/Down. The cause is not established. Keep exact assertions and failing evidence. Start with `check-track-controls.py --keyboard-only` or add `--keyboard-playing` for the bounded diagnostic, then compare real foreground input on the second display. A later passing retry does not establish a fix. Do not resume play/pause optimization.

Concurrent SubSource work modifies the root manifests and other files. Preserve it. This release uses the frozen source tree recorded in `.cache/release0122-tree.txt`, exported under `.cache/release0122-src`, with the original pinned dependency graph. Tested blobs are staged separately for shared files. Never overwrite another thread's working tree or include its unfinished feature in this release.
## Acceptance limits

This machine has no verified clean Windows VM, capture/tuner/optical hardware or complete installed-provider matrix. The secondary display reports active HDR but RGB 8 bits per channel; decode and badge checks do not prove HDR passthrough or luminance fidelity. Stock-versus-Redux subtitle comparisons cover the tested native renderer and samples, not every external subtitle provider. Physical Explorer drag/drop, physical Shift+S and elevated file associations in a disposable Windows account need separate checks. Public Sintel swarm behavior is distinct from passing isolated peer fixtures.

## Working agreements

Preserve `MPC-BE-1.9.3` and supplied artwork. Apply native changes through `scripts/overlay.ps1` and helpers, never by hand in `.cache/native`. Keep the static backend, English UI, service-builder DI, supplied design system, FontPlan, original monochrome SVGs and themed vendored controls. Use up to six concurrent workers, Astra 6.3 for UI and Terra 6.1 high for other work. Visible checks are serial.

The [TOML feasibility study](docs/config-toml.md) is complete; a full settings-store migration was not requested. The user deferred Scoop Extras until adoption improves. Do not open an issue, exception request or PR there.
