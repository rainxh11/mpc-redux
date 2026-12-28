# MPC-REDUX progress

2026-12-28. The user resumed the existing goal with parallel Terra 6.1 high agents. Current published version is [0.1.22](https://github.com/rainxh11/mpc-redux/releases/tag/v0.1.22). Start with [HANDOFF.md](HANDOFF.md) for integration order and current source work.

## Executed acceptance

All resumed visible checks used non-primary DISPLAY1 at `(-3840, -156, 0, 2004)`. Tests generated disposable profiles and ran serially. Logs below are local ignored evidence under `.cache`, not shipped artifacts.

| Area | Result and practical limit |
| --- | --- |
| Native integration | Regular Windows x64 build linked. All 179 native-feature Rust tests passed. Integrated evaluator returned 8/8. Counts do not establish complete behavioral parity. |
| Settings | Linked checks covered 1,271 rows, 192 default bindings, 14 original Advanced fields and 19 linked rows, 16 subtitle/rendering fields, 28 style controls and 17 encodings. Real picker selection/cancellation, draft discard, invalid paths and restart persistence passed for FFmpeg, search paths, Unicode downloads, DVD path, web root and yt-dlp. External-filter cancellation preserved the list. |
| Appearance | All ten palettes in Light, Dark and System passed rendered settings/preview colors, selection and restart persistence. System matched existing Windows Dark app mode. No live OS mode switch was performed. |
| Window behavior | Transparent corners, resize hit regions, maximized/fullscreen bounds, initial controls, filename plus muted media title and pointer checks passed. Settings, About and child tools stayed above the pinned player. |
| Subtitle cycling | Committed as `04e19a2`. Native fixtures compare mixed-stream ordering against extracted upstream algorithms and cover refusal, exceptions, provider replacement and rollback. Focused real-player checks passed two embedded/two OS-picked sidecars, 954/955 both directions, wraparound, posted S, Off and reopening without duplicates. Physical Shift+S was not exercised. |
| Subtitle rendering | Stock MPC-BE and Redux passed 116 byte-for-byte image comparisons with EVR Custom Presenter on monitor two, source/fullscreen sizes. Cases include embedded SRT, CP1256 mixed scripts, authored ASS, VobSub, PGS, Matroska and timed lyrics with visibility, placement, scaling, timing, reload and switching. See `.cache/resume-subtitle-comparison.log`. External providers and every renderer are not covered. |
| Input and smoke | Stock/Redux hotkey subset passed default/custom assignments, repeats, mouse, idle double-click and A/B loops. Full smoke passed remote/media/keypad/profile behavior, zoom, compact mode, 1,349 report rows, submenu state, capture/shader screens, playlist selection/native skip, owned dialogs and HTTP playback. See `.cache/resume-hotkeys.log` and `.cache/resume-smoke.log`. |
| Paste and drop | Actual input callback driver passed OLE torrent/subtitle drops, delayed-peer seek, pasted local file ordering, ranged HTTP with 11 requests/exact bytes, sequential HTTP with one request/exact bytes, direct-peer and tracker magnets. Staged player was unchanged. Tests invoke genuine callbacks in an isolated host; physical Explorer gestures remain separate. See `.cache/resume-input.log`. |
| Dialogs | Startup help/errors, MediaInfo, resources, shader chains, subtitle tools, library, saving video/subtitles/images/thumbnails/playlists, playlist creation, confirmations and global search passed. Source audit found built-in filter pages routed to GPUI. The reported MPC Audio Renderer navigation gap was already handled by the GPUI dispatcher and its existing test. |
| Torrent playback | Local peer fixtures passed direct/tracker metadata, delayed-peer seeking, captions during transfer, styled/unstyled SRT, queued source changes and cancellation without leaking the private endpoint. See `.cache/resume-torrent.log`. Public swarm availability is not established. |
| HTTP | Parallel/sequential playback passed exact saved-byte comparisons. The 42-test stream suite covers retries, ETag changes, ranges and cancellation. Added checks close pending readers, delete partial data and close the loopback listener. Committed as `e3b82b1`. |
| Archives | Fifteen tests passed with supplied multipart RAR. Actual ZIP/RAR playback advanced and sought both directions without extracted media; ZIP buffer strip followed seeks. An opt-in test measured 536,870,912 cache bytes at the 512 MiB cap, verified 2/4 MiB resizing and freed pages on cancellation. This bounds cache pages, not total process memory. |
| GPU, HDR and DVD | GPU indication followed hardware decode, software fallback and restoration with EVR CP/MPCVR, including supplied 4K HEVC Main10 BT.2020/PQ media. A generated DVD menu matched stock navigation/activation. Windows reports secondary HDR with RGB 8 bits per channel. These do not prove HDR fidelity or physical optical/capture/tuner behavior. |
| Assets and architecture | Checks passed 773 icon frames, 740 license entries, 701 license texts, five native license inputs, English-only PE resources, embedded fonts and updater endpoint. Dependency review confirmed GPUI stable 0.3.0. Imports and payload inspection do not replace clean-machine acceptance. |
| Release 0.1.22 | Public portable/setup and all checksum files were downloaded again and matched. Five-file payload and import checks passed, installer tests passed 14 cases, bucket tests seven, and a fresh Scoop download verified the public ZIP. The live updater passed. Separate uncommitted SubSource work is excluded. |

## Final integration and open acceptance

- [x] Independent GPUI crash report committed as `13020c1`. Ten actual native IPC tests, four protocol checks and both real synthetic GPUI dialog cases passed, including monitor placement and topmost state. No player was crashed during visible acceptance.
- [ ] Menu routing and accessible labels are implemented and native fixtures passed. The full background track driver still fails intermittently: the latest End/Down/Down sequence focused Off instead of Caption Alpha. Isolated paused/playing audio checks passed, but the cause is unestablished. Preserve failing evidence; do not claim full keyboard parity.
- [x] Final regular source-export build passed. The saved native pin mode is reapplied after GPUI ownership is established; all owned-dialog/export checks passed, including startup pinning. Committed as `adf9378`. Concurrent SubSource changes remain excluded.
- [x] Final play/pause regression passed without implementation changes. Video, play button and fullscreen each verified 64 transitions; mouse-down maxima were 7.28, 12.65 and 11.89 ms. Localhost probes include observation overhead and do not establish display-frame latency. Rapid/custom assignments passed. No further optimization is authorized.
- [x] Feature commits and release `e1ac61f`, tagged v0.1.22. Portable/setup and all checksum files are published; five public downloads matched and passed package preflight. The live updater passed. The final Scoop manifest matches the public ZIP, seven bucket tests passed, and a fresh isolated Scoop download succeeded with the expected hash. Existing releases remain intact.

## Remaining acceptance across the full goal

Original requirement IDs remain below. Focused passes close their tested cases; unchecked cases must not be described as full parity.

1. **Subtitle shortcut integration.** Completed and committed as `04e19a2`. Finish the broader track driver above.
2. **Subtitle fidelity.** Native sample matrix passed. Still verify actual DirectVobSub/other providers, additional renderers, physical Shift+S, export round trips and unusual failures. Controls can cover low captions until hidden.
3. **Input parity.** Native fixture compared 6,144 accelerator cases and focused real-player checks passed. Full physical IME/keyboard/remote matrix and Explorer gestures remain. Enter is fullscreen; Alt+Enter must not become fullscreen.
4. **Settings/profiles.** Catalog, search, picker and persistence passed. Elevated Formats, associations, Explorer selection and registry/portable merge need a disposable account. Do not alter the user's associations for acceptance.
5. **Dialogs/tools.** Linked suite passed. Finish crash-helper acceptance. Installed COM/device pages and unavailable hardware need separate validation.
6. **Visual/window acceptance.** Palette/mode, corners, controls, filename/title and pinned dialogs passed. Live Windows mode changes and complete mixed-DPI/display matrix remain unperformed.
7. **Playback/hardware.** Only final play/pause regression is authorized. HDR passthrough/color fidelity, refresh-rate restoration, actual audio-device switching, capture/tuner and physical DVD remain separate acceptance.
8. **Torrents/magnets.** Local seed/download/recovery and actual input callbacks passed. Public Sintel swarm and physical Explorer gestures remain distinct checks.
9. **HTTP.** Stream suite and linked playback passed, including cancellation/private endpoints. Retain changed-content, retry and sequential-warning regression coverage.
10. **Archives.** Real multipart RAR, ZIP playback, seek strip and measured cache bounds passed. Unusual codecs/damaged real-world volumes and every combination are not universally established.
11. **Distribution.** Architecture/assets passed inspection. No verified clean Windows VM is available; Hyper-V inventory was denied and Sandbox availability needs elevation. Clean portable launch, install/update/uninstall and profile retention remain unperformed there.
12. **Publication.** Version 0.1.22 is published with the recorded acceptance limits and verified public hashes. The in-repository Scoop manifest and fresh isolated download both match the public ZIP. Publication acceptance is complete.

The [TOML study](docs/config-toml.md) is complete; storage migration was not requested. Official Scoop Extras submission and any adoption exception request remain deferred by the user.
