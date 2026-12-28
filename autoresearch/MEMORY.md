## Best

Candidate 001 reached 8/8, up from 0 at baseline 000.

## Status

User resumed acceptance on 2026-12-28 using parallel Terra 6.1 high workers and subsequently authorized as many workers as useful. Seven independent acceptance tracks were dispatched; visible checks remain serial. The connected secondary monitor is DISPLAY1 at (-3840, -156, 0, 2004), guarded by MPC_TEST_SECONDARY=1. Current published version is v0.1.23. One implementation experiment remains in use. The score measures test groups. Windows smoke results and remaining parity checks are recorded in [the integration report](log/001-experiment-integrated-player.md).

## Additional requirements

The user authorized the Sintel torrent and supplied a 4K HDR sample. The player also gained transfer statistics, direct paste, configurable HTTP downloads with range support and a sequential warning. A requested UI worker applied FontPlan 1.1. The supplied logo and file-type artwork are embedded in the Windows executable.

## Recent

The local single-peer fixture originally delayed selecting its file until after disconnecting its HTTP reader. The test timed out in the first integrated run. Selecting before opening the reader matches the production path, and four focused repeats passed. The timeout and full-file comparison remain enforced. The fixed evaluator then returned 8.

## Queue

No further candidate authorized. Additional acceptance work includes full renderer and keyboard comparison, display HDR verification and validation across monitors.

The user explicitly stopped further play/pause optimization on 2026-12-28. Leave the playback path unchanged. Run a regression check only after integrating the remaining work.

Crash helper review, subtitle acceptance diagnostics and callback integration continue within candidate 001. Stream, archives, all 30 color modes, real picker persistence, 116 stock subtitle images, GPU fallback and input callbacks passed focused checks. Missing hardware and a clean Windows VM remain acceptance limits, not failed software tests. Do not claim universal parity from these results.

Public 0.1.22 downloads, package preflight, updater and fresh isolated Scoop download passed. SubSource subsequently committed and shipped as 0.1.23 in its separate thread. Its regular executable matched the portable payload by SHA-256 and passed the full track-controls workflow plus a stable-attachment/full-order diagnostic on monitor two. Unchanged play/pause passed 64 transitions per video/button/fullscreen path; maximum mouse-down handler time was 3.15 ms. Do not resume optimization or infer display-frame latency from localhost probes.

Portable Formats INI merging passed extracted production handoff/upstream read-write methods, committed as c3f1138. The complementary volatile-registry fixture `48f7ebd` verifies real registry merging and cleanup; live editor/elevation/associations remain outside both fixtures. Native subtitle exports/reopen passed all ASS fields, timing/text, encoding and nonvacuous native image comparisons at two times (90ca6a2). The live muted audio fixture verified actual active process sessions USB-to-LG-to-USB and settings retention (35a0000), not audible fidelity.

Fresh Windows Server 2025 public-package acceptance passed run 52338951074, reporting 1,271 settings and 192 bindings, exact assets/versions and setup --verify. Reports are .cache/published-server-52338951074-reports. No clean Windows 11 GUI/install lifecycle was exercised. The checked VSFilter/XySubFilter/AssFilterMod registry entries are absent; actual external-provider acceptance requires a compatible 64-bit provider.

The private frozen-v22 numeric trace build is isolated under .cache/menu-trace-player; both export/native overlays were restored. Queue observation and UIA overlap probes passed. A captured foreground failure established missing E0 flags in the injector, corrected in `15af27d`; all eight actual foreground navigation cases then passed, plus separate three-track S/Shift+S and Off invariance. Another 864 headless additional IME/media/keypad comparisons passed in `44a1c44`. The earlier background selection failure remains unexplained; the injector correction is not a production fix. Guards abort if focus leaves. Preserve failing evidence and use queue capture for recurrence, not speculative production changes. Hardware/provider and clean-Windows limits remain explicit.

Archive failure boundaries passed in b592e87 and supplied missing-later-volume acceptance passed in be72e4f at the exact first-volume boundary. Actual Explorer gestures remain unverified: new windows fit monitor two, but foreground, activation-point and idle-input guards aborted before drag injection. Keep logs and the unverified prototype in .cache/diagnostics; do not ship it or relax guards. This follow-up needs a stable idle slot and verified foreground ownership. No player source or play/pause behavior changed.

Three final independent reviews found no concrete additional implementation gap in native/settings, streaming/archive and delivery scopes. The current embedded catalog check passed 560 Cargo packages, 745 entries, 705 texts and five native link inputs. Stable GPUI and service-builder remained 0.3.0. The older full track driver also retained missing E0 flags; after correcting its test packets, bounded audio and full regular-v23 background workflows passed on monitor two. This is a diagnostic correction, not a proven historical production fix. The remaining prerequisites are recorded in HANDOFF/PROGRESS; no further speculative implementation or passing retries are justified by these results.
