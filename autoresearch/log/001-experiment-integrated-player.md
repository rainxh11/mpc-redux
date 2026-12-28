# 001 · Integrated Windows player

## Decision

Keep the single candidate. The baseline had no Rust workspace and scored 0. The unchanged evaluation command returned 8. Each of timeline, appearance, hotkeys, settings, subtitles, torrent, playback and icons had at least one passing test. The original scoring contract gives no credit for a failing suite.

## Initial build and validation

Windows x64 build 26300.10251, Rust MSVC 1.100.0, GPUI 0.3.0 at 531fd5df2f7fb9c6f8406f885c5254dfa5755ba9. The native build uses the supplied MPC-BE 1.9.3 tree, VS 2022 MSVC 14.44.35207, and AMD Radeon RX 7900 GRE. The build copy is disposable. GPUI owns the application message loop and overlays the original native video view. The Rust static library is linked into the player.

- The first evaluation stopped on a deadline in the isolated loopback torrent test. File selection was moved before requesting the range to match the production code. The test still checks the exact HTTP bytes, completed file and file progress. Four repeated focused runs passed, followed by the integrated score of 8.
- The final locked workspace test run passed 46 tests across the app, preferences, transport, stream and typography. The native-feature Rust check and Windows Release link passed.
- A generated silent MKV with an embedded text track and an external SRT played, paused, switched tracks and entered and exited fullscreen with Enter. Native video was checked at 3840 × 2160. An earlier clipped fullscreen frame was corrected by allowing room for the native frame outside the viewport. A seek preview showed 00:44 with the playhead at 00:02.
- The user sample probed as HEVC 3840 × 2160 10-bit 4:2:0 BT.2020 PQ. It opened in MPC Video Renderer. HDR passthrough, display mode and luminance were not measured.
- The supplied Sintel torrent opened as a local file, an HTTPS torrent URL and a magnet derived from the same metadata. Seeking to 10:56 worked. Nine subtitle files were listed and the English SRT was selected. The selected movie reached 123.3 MiB while paused. A separate two-video fixture showed entries of 9.7 MiB and 5.0 MiB. The test player removed temporary torrent data at exit.
- Local HTTP origins verified eight simultaneous requests by default, three by configuration, and one request for an origin ignoring Range. The linked app displayed the sequential download warning. Completed file contents matched, and tests verified existing downloads were preserved.
- Windows extracted all 109 supplied file icon groups and the ten-size app icon. Their 773 frame payloads matched the ICO data. No icon DLL was distributed. User file associations were left alone.
- The player resolved Geist weights 400, 500 and 600 and JetBrainsMono Nerd Font Mono Regular. The advance of both 11:11 and 08:08 was 42.000004 DIP. The font licenses are included.
- The native table contains 192 command definitions. GPUI has 214 native setting descriptors and the download and appearance controls. The original Options property sheet was opened and dismissed from Advanced.

## Integrated follow-up

The original checks above describe the first build of the same candidate. Later commits removed the application Options sheet and moved the specialist settings to GPUI. The linked player exposed 1,261 rows with the test profile and devices. The count includes individual choices such as remote assignments. The catalog test checks group membership and selected fields. It does not exercise every control or installed device.

The Windows release at `3c677f7` passed the following focused checks.

- All 67 locked workspace tests passed. The native-feature Rust check and the x64 release link succeeded.
- The smoke script compared all 192 initial keyboard and media assignments with the original command definitions, accounting for Enter fullscreen. It also exercised WinLIRC, the keypad, actual-size zoom, compact mode, two-file playlist navigation and desktop window ordering. Settings and About were checked on a single display, including restoring them over fullscreen playback. The temporary profile left personal settings alone.
- The subtitle comparison checked 26 decoded source and fullscreen images against an unmodified 1.9.3 player. The cases cover embedded SRT, a CP1256 sidecar, custom placement and colors, authored ASS, visibility, switching tracks and changing delay. An initial reference run left fullscreen during the ASS case. The harness now checks window dimensions before every pair. The repeat completed with all images equal.
- With background Subresync disabled, the timing test applied an anchor to one cue, checked the shift of the following cue, reset the timing and checked the original sidecar bytes. Time and frame input both passed. The DX11 editor compiled and previewed a bundled shader. The Capture window was opened without accessing capture devices or starting a recording.
- A 4K HDR sample and the Sintel torrent opened in the linked build. The HTTP test started playback from a URL typed into the GPUI link field and compared completed file bytes for ranged and sequential responses. The setup extraction and UI checks passed and the ZIP matched all five manifest entries. The release checks verified the 735-entry license catalog and 773 icon frames.

## Archive playback and Windows input verification

The same candidate at `753e340` passed 86 workspace tests and the native feature check. The integrated run enumerated 1,263 settings including the archive section. Settings and About stayed above playback while both were open and pinning changed. Device settings stayed open when Capture closed.

The linked player selected the second of two identically named videos in a Deflate ZIP. The GPUI buffer strip tracked a one-second window after forward and backward seeks. An 817,079,368-byte MKV in an old-style multi-volume RAR played with a 1 MiB limit and again with the default settings. Playback advanced after seeking to 90 seconds and back to 3 seconds. The temporary-profile monitor detected no extracted videos and the source directory metadata stayed unchanged.

A private loopback torrent delivered the chosen subtitle only on request. Turning it off restored the original pixels. The native picker, cancellation and a mixed list of one video and a separate subtitle also passed. All 26 source and fullscreen image comparisons matched the reference player. The release included 740 license entries and 773 verified icon frames.

## Window shape verification

Before `86eed2e`, a solid test video showed through all four corners outside the GPUI border. The linked fix applied matching regions to both windows. At 125% display scaling, the backdrop appeared through all four corners while the video stayed visible just inside each curve. All eight resize hit targets passed, along with the idle, resized, maximized, fullscreen and restored window states.

## Player-owned dialogs on Windows x64, 2026-12-27

The linked player at `04084c3` passed 92 locked workspace tests and 32 native-feature tests with overlapping coverage. The desktop smoke test enumerated 1,263 options and checked 192 default bindings. The 4K sample and Sintel opened. The two HTTP transfers matched the source bytes with eight range requests and one sequential request.

The [dialog inventory](../../docs/dialog-audit.md) maps commands to their GPUI implementations. The desktop test entered the command-line reference before playback, triggered a failed-pin report with an unsupported AVI, and checked ownership of the tool windows during pinned playback. It saved a byte-identical attachment, a UTF-16LE MediaInfo report, a media copy, a subtitle, a PNG still, a thumbnail sheet and a playlist. It also cancelled an owned confirmation, opened a nested file through Open folder and verified the new playlist name in the disposable profile after shutdown.

The original player left fullscreen during the first embedded-caption comparison. The repeat passed all 26 source and fullscreen comparisons and both timing-editor scenarios.

## Global Settings search, 2026-12-27

At `2ae3347`, 95 workspace tests and 32 overlapping native-feature tests passed. The same eight-area evaluation returned 8. In the linked x64 player, the mixed-case query `ZeRo HoUr` found the Advanced switch from Appearance. Clicking the label toggled the switch, Escape returned to the original page and the disposable INI contained `ShowZeroHours=1` after exit.

The first Windows preview put 28 mouse mappings above the setting for `small jump`. After ranking direct matches ahead of dropdown choices, Windows UI Automation located the Small jump control at y=274 in the 825 × 850 window, up from y=3465 in the preview. The Volume controls also appeared on the first screen. Searches found HTTP range connections, H.265 video decoding, motion reduction and default subtitle text encoding. The compact GPUI tests also covered live tracks, chapters and a disabled device.

The release smoke test checked 1,263 option descriptors and 192 default bindings, opened the 4K sample and Sintel, and matched both HTTP transfer modes byte for byte. Setup extraction and UI checks passed. The portable ZIP matched all five setup manifest entries. The player contained 740 license entries and 773 verified icon frames.

## Startup sizing and Windows release, 2026-12-27

At `377aed6`, the linked player passed the startup check at 120 DPI. The initial 1600 × 900 client placed the seekbar at y=805. Actual-size zoom and a saved-size restart both placed it at y=445 for 960 × 540. Fit to screen placed it at y=595 for 1226 × 690. The 4K film also opened at the requested size with the controls aligned before any manual resize.

The workspace passed 95 tests, the native-feature run passed 32 overlapping tests and the installer passed 14 tests. The eight-area evaluation remained at 8. Both Windows 0.1.0 packages matched the same five-file manifest. The setup extraction check and UI checks passed. All 16 documentation captures are distinct 1600 × 900 frames across ten themes.

Private local MP4 torrents of 83 MB and 3.08 GB (including a free box) both reached 100 seconds during download. Initial seek attempts on a live magnet sometimes left playback at the old position. On subsequent runs the same build reached 02:30, then 40:38 with advancing playback. A seekbar click reached 1:03:21.7 and the frame changed, but the clock was still stationary six seconds later. Early seek reliability remains open.

## Delayed torrent startup, 2026-12-27

A local seed held back the first MP4 piece for six seconds with the native receive timeout set to two seconds. The 0.1.0 portable executable was still at 16,279 ms after requesting 100,000 ms. The revised handoff uses rqbit to read the first 64 KiB before opening the native graph. Under identical conditions the linked player jumped from 502 ms to 100,000 ms and advanced to 100,502 ms before download completion.

With default timeouts and the tracker delayed 16 seconds, playback began within 20 seconds and the jump advanced to 100,621 ms. In a separate run, the sole connected peer went silent for 16 seconds. That exceeded rqbit’s ten-second peer timeout. Playback recovered after a reconnect at about 106 seconds and advanced to 100,505 ms after the jump.

All 21 stream tests passed, including reselecting and shutting down without a peer. The Windows two-video chooser test also verified on-demand subtitle loading and removal by comparing captured pixels. This covers the initial probe timeout. Availability of later pieces still depends on peers.

The 0.1.1 portable executable, extracted from the release ZIP, jumped from 537 ms to 100,000 ms and advanced to 100,550 ms during the delayed-peer test. Both packages matched all five manifest files and passed SHA-256 verification. The workspace passed 96 tests, the native-feature run passed 32 overlapping tests and the installer passed 14 tests. Setup UI, startup sizing and 773 icon frames passed. The eight-area evaluation remained at 8.

## Keyboard and media commands, 2026-12-27

The stock 1.9.3 player left fullscreen and paused on unassigned Escape. The 0.1.1 executable failed that comparison. After the dispatch changes, both the stock and linked builds passed the same generated-video checks for Escape while playing and paused, Ctrl+Escape reservation, Space, a media toggle, two commands on one button, OEM filtering and explicit VK_PROCESSKEY assignment. The linked player also ignored held Enter. The smoke run matched all 192 default assignments, verified WinLIRC repeats, keypad persistence and the Alt+Enter exception. The analog tuner arrow-key route was inspected in source only.

## Hardware decoder indicator, 2026-12-27

The GPUI transport reads the same DXVAState flag as the native MPC-BE toolbar. On an AMD Radeon RX 7900 GRE with the same renderer and H.264 clip, the GPUI capture had 0 mint chip pixels with hardware decoding disabled and 1,085 with hardware decoding enabled. Switching to FFV1, the supplied 4K HEVC sample, FFV1 again and the original H.264 clip produced 0, 1,085, 0 and 1,085 respectively. CC remained visible at 181 bright pixels throughout. The GPUI layout test checks alignment, spacing, subtitle clicks and the compact breakpoint. All 97 workspace tests and 32 overlapping native-feature tests passed. The eight-area evaluation remained at 8.

## Windows media input, 2026-12-27

The linked player at `c8e8eb0` received a Windows file drop for `試験 #1.TORRENT` and failed to contact the fixture tracker within 12 seconds. The player interpreted the hash as a URL fragment in a local filename. After restricting fragment removal to web links, the same drop opened automatically, jumped from 614 ms to 100,000 ms and advanced to 100,598 ms during the download. GPUI also read a quoted HTTPS link, a magnet URI and two Unicode paths from the Windows clipboard on a separate noninteractive window station.

## Subtitle placement with the transport visible, 2026-12-27

At `ae6be82` the two-line embedded SRT occupied rows 1025–1189 with the controls visible on a 2560 × 1440 display. Hiding them moved the caption to rows 1170–1334, where MPC-BE 1.9.3 rendered it in both cases. The original test hid the controls before comparison. The new check measures the GPUI play glyph to verify both visibility states and compares the native renderer output separately.

Removed the temporary vertical adjustment in the GPUI render path. All 46 RGB frame comparisons matched MPC-BE at source size (960 × 540) or fullscreen (2560 × 1440) on the same renderer. The cases cover two-line embedded SRT, an Arabic CP1256 sidecar with manual placement, styled and rotated ASS, and a generated DVD VobSub bitmap. The bitmap affected source pixels at x=443–515 and y=419–459. Windowed renderer output also stayed identical across overlay changes in all four cases. Native position, reset, font size, delay and track selection commands passed, as did both timing editor scenarios. All 98 workspace tests and 32 overlapping native-feature tests passed. The evaluation returned 8.

## Subtitle input during streaming startup, 2026-12-27

A Windows file drop after the local tracker announcement and before the delayed first piece produced no change in subtitle pixels at `f3bfb5d`. The player only queued captions once the native graph started opening. The new source session tracks metadata, file choice, buffering and native loading separately. A subtitle arriving while an earlier graph is still loaded belongs to the incoming video. The selected video ID filters stale readiness events.

The linked player jumped from 549 ms to 100,000 ms and advanced to 100,577 ms while downloading. The dropped caption changed the paused frame, turning it off removed those pixels, and turning it back on restored the same image. The two-video test confirmed a separate drop left the preceding local video unchanged, rendered on the chosen second movie, and did not carry into a later file after cancellation. The existing on-demand torrent subtitle, file picker, HTTP, playlist, ZIP and split RAR checks passed. The 98 workspace tests and 35 overlapping native-feature tests passed. The evaluation returned 8.

## Visible player preferences, 2026-12-27

The settings catalog updated the original playback window while the GPUI surface kept fixed sizes and a fixed logo. At `0d38612`, `scripts/check-appearance.py` measured identical pixels for the five startup logo profiles. Changing toolbar size from 24 to 48 and playlist font size from 100% to 200% left the Play glyph at 44 pixels wide and the second filename at 28 pixels tall.

The linked player now uses the bitmap selected by MPC-BE and the saved sizing values. At 216 DPI the same test measured 44 and 82 pixels for Play, and 28 and 55 pixels for the filename. Disabling the logo cleared the image. An unavailable file fell back to the built-in logo or a program-folder image when present. A valid external image took precedence over the folder image. The embedded logo matched the supplied PNG byte for byte.

The 102 workspace tests and 35 overlapping native-feature tests passed. The evaluation returned 8. Startup, zoom, restart, auto-fit, icon extraction and hardware-to-software decoder transitions passed, including the local HEVC sample.

## Flybar and compact playback, 2026-12-27

At `e02bdf7`, moving to the compact player's top edge produced zero bright pixels in all six measured control regions. The Show flybar setting still created a topmost MFC popup. The build now disables that creation path. The GPUI toolbar uses the native visibility and lock preferences and shares the existing window and playback actions.

`scripts/check-flybar.py` passed with the linked executable at 216 DPI. It exercised all seven buttons, visibility on hover and after idle, lock persistence across a restart, the disabled setting, compact and fullscreen layout, and restoration of ordinary window controls. Tab reached the lock and Enter pinned it without also toggling fullscreen. The same key bound to Settings took precedence over flybar navigation. H hid pinned controls until pointer movement.

All 105 workspace tests and 35 overlapping native-feature tests passed. The eight-area evaluation returned 8. The stock-player hotkey comparison and all 46 source and fullscreen subtitle frame comparisons passed. The four windowed caption checks and timing editor checks passed too.

## Magnet metadata and direct peers, 2026-12-27

With `934724c` a generated tracker magnet played, but a fresh magnet with only an `x.pe` hint made zero metadata requests to the supplied seed in 12 seconds. The bundled rqbit accepts initial peers separately from its magnet parser. The player now passes decoded socket addresses to that API and keeps the file selection in GPUI.

The linked test requested both metadata blocks via a tracker magnet entered through Open media. It requested no movie data until the second file was chosen, skipped the first file's distinct pieces and advanced from 70 to 820 ms. The direct-peer magnet requested its metadata without the tracker and advanced automatically from 57 to 890 ms. Both checks used fresh info hashes and a local seed. The delayed-peer test jumped from 613 to 100,000 ms and advanced to 100,565 ms during download. Dropped and on-demand subtitle checks also passed. All 107 workspace tests and 35 overlapping native-feature tests passed. The evaluation returned 8.

The Windows clipboard test reads links and Explorer file lists on a separate, noninteractive station. GPUI refuses windowed startup there, so the linked magnet checks exercise the Open media field and command line. They do not establish a full Ctrl+V playback sequence.

### Filename and media title

The previous default displayed only the media title, so episodes with a shared season title looked identical. The default playback header now leads with the filename. GPUI tests at 360, 640 and 1120 logical pixels checked both lines against the window buttons and flybar. The linked player rendered a tagged MKV with a 345 DIP filename above a 69 DIP season title. On black their peak intensities were 255 and 190 respectively. The appearance check passed, along with 111 workspace tests and 37 overlapping native-feature tests. The evaluation returned 8.

### Explorer folder actions

The GPUI Formats page still targeted MPC-BE’s folder verbs while the native registration page used MPC-REDUX. Both now use the same helper. The temporary registry test verified quoted play and enqueue commands, removal, repeated removal and preservation of both an MPC-BE entry and another copy’s command. It also checked the generated association icon lookup, including aliases and fallbacks. Windows extracted all 773 icon frames from the linked build. The playback smoke test passed with 192 command assignments, 1,263 settings, both HTTP modes and the supplied 4K sample. No live Explorer associations or defaults were changed.

### Minimize, restore and playback completion

With the previous build, minimizing through a Windows system command left a running graph playing even with **Pause minimized video** enabled. The tray option did not hide the GPUI window. B restored to 3840 × 2160 fullscreen instead of the original 872 × 546 client. Pausing a five-second fixture in its last half-second also exited fullscreen early.

The visible window now drives MPC-BE’s pause and restore block. The player reads the native end-of-stream flag, uses it for Replay and routes the after-playback close actions back to GPUI. All 11 cases in the comparison ran on both the stock 1.9.3 executable and MPC-REDUX. They cover the default and custom keyboard profiles, paused and running minimize cycles, tray restoration, a late manual pause, completion, rewind, staying fullscreen, file close and close with minimize. B was checked on MPC-REDUX alone to avoid changing Windows animation preferences. A separate non-client caption click verified pause and resume with **Prevent minimize** enabled in a normal window. The secondary-monitor restriction still needs a multi-display check.

All 111 workspace tests and 37 overlapping native-feature tests passed. The evaluation returned 8.

### Startup display

GPUI now takes its initial display from the native player window, which MPC-BE positions before launching the Rust UI. On this Windows desktop the primary screen was 3840 × 2160. The non-primary display was 2560 × 1440 with origin (3840, 156). The appearance test checked the window against the non-primary monitor handle and measured the tagged episode filename above its smaller season title, with respective peak intensities of 255 and 190. Startup logo preferences, playlist scaling and toolbar sizing passed on that screen as well.

### External subtitle selection and track cycling

In the previous build, explicitly selecting an auto-loaded DVD subtitle pair added a duplicate. On the third S press the reference showed the embedded caption while MPC-REDUX still showed the bitmap. The bridge now looks up each loaded file by its live native stream. Torrent selections reuse the completed files, and both choosers recognize every extension listed in MPC-BE’s SubtitleHelpers.h.

With `MPC_TEST_SECONDARY=1`, the test verified the actual monitor of the player and renderer before capturing frames. All 91 image pairs matched stock 1.9.3, including 960 × 540 source frames and 2560 × 1440 fullscreen output. The cases covered embedded SRT, CP1256 SRT, positioned ASS, VobSub, PGS, Matroska and LRC. Both subtitle timing editor cases passed. The local picker and two-video playlist rendered identical text from SRT and LRC. The private torrent test verified that selecting LRC after Off reused the same temporary file and restored identical pixels. The 125% DPI test needed a click inside the filename because the previous coordinate hit the section heading.

All 112 workspace tests and 37 overlapping native-feature tests passed. The evaluation returned 8. The DirectVobSub single-language adjustment was checked against the source. Playback with that third-party filter still needs verification.

### Fullscreen close and app activation

The previous build remained at 2560 × 1440 after the manual Close command with **Exit fullscreen at end** enabled. Opening Settings with **Exit fullscreen on focus loss** enabled instead returned to 882 × 551. MPC-BE 1.9.3 left fullscreen for Close and stayed fullscreen for Settings.

The visible player now handles manual Close and responds to Windows application activation changes. It checks the incoming window’s monitor and the current topmost mode. The player no longer treats focus moving to an owned dialog as switching applications. The Windows test used the secondary display at 125% scaling and a temporary profile. All 14 paired cases passed. They include O for Settings and the Ctrl+C command rebound to F12 with the exit preference both enabled and disabled.

Five additional MPC-REDUX cases used a test thread with an active window and a targeted WM_ACTIVATEAPP message. They verified the focus preference, pinning and playing versus paused behavior. A Rust test covers all four topmost modes and audio-only playback. Physical switching between monitors was not exercised. The workspace run initially timed out in the private loopback torrent subtitle fixture. Four isolated reruns and the subsequent full run passed. All 112 workspace tests and 38 overlapping native-feature tests passed, and the evaluation returned 8.

### Mouse-down playback timing

The previous build deferred a click until button release, the Windows double-click timeout and the next player poll. With immediate release, six presses took a median of 532.59 ms to verify through the native localhost status page. Both the video surface and the play button now call MPC-BE synchronously on the initial press. The button redraws from that command. A recognized drag or fullscreen double-click restores the prior playback state, so a brief change can be heard or seen before gesture recognition.

The final linked player ran on the secondary display at 125% scaling with an isolated profile. All 156 presses changed playback before release. The native state stayed unchanged on release. Across the video, transport and fullscreen, the 60 fps fixture had median handler times of 2.35–3.14 ms and a maximum of 8.56 ms. The 4K HDR sample had medians of 2.34–2.51 ms and a maximum of 7.56 ms. Median times including the localhost query were 6.26–7.57 ms. Drag cancellation, fullscreen double-click, disabled single or double bindings, Space, media buttons, custom bindings and near-end playback passed. The test sends messages to the player without moving the physical pointer.

The optional DXGI test alternated 16 GPUI trials and 16 direct commands to the native window on the same graph. The first desktop marker change after resume took 24.92–64.96 ms through GPUI (median 46.27 ms) and 25.40–78.10 ms through native commands (median 43.34 ms). After pause, the marker changed up to four times through GPUI and five times through native commands within 130 ms. These are desktop observations, including presentation and measurement overhead. A one-frame visible response at 60 fps remains unverified and the measured runs exceeded it. No renderer clocks, subtitle timing or audio buffers were changed. All 112 workspace tests and 38 overlapping native-feature tests passed, and the evaluation returned 8.

### EVR wake-up and presentation measurements

The original brightness marker could report a desktop brightness change as another frame. The new fixture encodes the frame number in six bars with black and white references. It also checks uninterrupted playback and can include a silent AAC track. These are desktop presentation measurements. They exclude the physical mouse and the monitor's response.

On the secondary monitor with 24 fps video and audio, the built-in EVR custom presenter could sleep for nearly 40 ms after a resume command. The overlay adds an auto-reset event to its existing wait. Clock start and restart wake the presentation thread to check the next sample against the normal clock. This preserves the renderer’s timing, subtitle queue and seek logic.

| 24 fps EVR test | Median visible resume before | After | Resumes within one frame before | After |
| --- | ---: | ---: | ---: | ---: |
| 12 trials per build | 39.70 ms | 23.26 ms | 6 | 10 |
| 24 trials per build, reversed order | 33.05 ms | 26.00 ms | 17 | 18 |

Both builds paused within one video frame on all 36 EVR trials at 24 fps. With the wake-up, a further 60 fps check paused within one frame 10 out of 10 times. Only one of ten visible resumes met 16.67 ms. Median resume was 22.99 ms for the player and 24.10 ms for direct native commands. All uninterrupted two-second checks had no missing frame numbers.

The default renderer on this machine is the separately installed MPC Video Renderer 0.11.1.2636. A temporary diagnostic build confirmed that its D3D11 queue limit was three. Setting it to one initially appeared promising, but both longer comparisons failed to improve median resume. At 60 fps, the medians with the original and reduced limits were 19.50 and 28.36 ms, then 22.79 and 23.31 ms in reverse order. The change was discarded. The final build recompiled the original device setup and passed software, H.264 hardware, FFV1 fallback and 4K HEVC checks.

On both renderers the first cue timing anchor, interpolation, reset, undo and original subtitle file checks passed in time and frame modes. All 91 MPC Video Renderer and 95 EVR image pairs matched stock MPC-BE 1.9.3. The first EVR run exposed a mistaken assumption in the test. Both players kept the original timestamp while repainting a paused frame after a delay change. The new test compares those repaints and checks the caption again after playback resumes. It confirms the displayed caption disappears with a ten-second delay and returns after undoing it.

### Playback shortcuts

The previous player still reported paused immediately after a Space key-down. Keyboard, IME and media-button playback commands now run on the input thread without waiting for the overlay poll, unless queued work must run first. The poll updates the overlay without replaying the command.

On the secondary monitor, all 18 direct shortcut transitions passed with a median handler time of 2.44 ms and a maximum of 3.46 ms. Custom assignment order, OEM filtering, IME overrides, minimize, focus and normal end-of-file checks passed. One early near-end test left fullscreen unexpectedly. Three diagnostic repetitions and three final repetitions passed. The final pauses were at 4,649, 4,674 and 4,619 ms of a 4,999 ms file. The initial failure remains unexplained.

All 36 mouse presses on the 4K HDR sample changed playback before release, including fullscreen and the play button. Median handling times were 2.62–3.22 ms and the maximum was 8.02 ms. All 112 workspace and 38 overlapping native-feature tests passed. The native-feature check and formatting passed and the evaluation returned 8.

### Startup sources and clipboard playback

MPC-REDUX used to interpret every command-line switch operand as media. The player now takes MPC-BE's parsed files, audio, subtitles, volume and initial timestamp. It carries the timestamp through asynchronous source selection. The /clipboard switch and the player paste command share the GPUI clipboard reader.

On the secondary monitor the /startpos and /volume test reported 17,526 ms at volume 37 in MPC-BE and 17,475 ms at 37 in MPC-REDUX. Both paused with Space. A local magnet with /start 12000 started at 12,000 ms and advanced to 12,837 ms. Tracker selection, a delayed peer, seeking during download and caption reuse and cancellation passed. A GPUI application on a private Windows window station read empty data, a URL, a magnet and a Unicode Explorer selection. The interactive clipboard was untouched. The physical Ctrl+V shortcut was not exercised end to end.

### First visible frame after resuming EVR

The DXGI probe now checks the numbers of the first two frames after each resume and measures the interval between them. Two early runs stopped on a stationary marker, once with the existing build and once with the first candidate. The probe now logs long gaps between trials and aborts if the marker remains stationary. Those incomplete runs are excluded.

With the external vsync path, the built-in EVR presenter can wake before the next sample is due. Allowing a refresh only at the initial wake had little effect. In a reversed-order comparison at 60 fps the median visible resume was 19.23 ms versus 19.20 ms with the previous build. Both met one frame in 5 of 16 trials.

The revised presenter allows up to one refresh for composition through the remaining wait for the adjacent sample. This applies only at normal speed and excludes frame stepping, starvation, internal vsync and forced paints. The next sample returns to the usual schedule. Audio, subtitle timestamps and drop decisions are unchanged. This does not change the separately installed MPC Video Renderer.

| EVR with silent audio | Pauses within one frame | Resumes within one frame | Median visible resume | Slowest resume | Median first frame duration |
| --- | ---: | ---: | ---: | ---: | ---: |
| 60 fps | 20/20 | 12/20 | 13.90 ms | 24.16 ms | 20.42 ms |
| 60 fps repeat | 20/20 | 18/20 | 9.29 ms | 22.08 ms | 21.70 ms |
| 24 fps | 14/14 | 12/14 | 20.15 ms | 46.80 ms | 43.76 ms |

On the secondary monitor, all 54 pairs started with consecutive frame numbers and all three uninterrupted playback samples had no missing numbers. The first frame can remain visible longer as a result of submitting it earlier. All 324 mouse-down checks across the video, play button and fullscreen changed native state before release. Median handler times were 2.31–2.71 ms and the maximum was 10.92 ms. These figures do not establish a one-frame maximum for desktop presentation.

Both subtitle timing editor tests and 95 EVR image comparisons against the original MPC-BE 1.9.3 passed. All 112 workspace tests and 38 overlapping native-feature tests passed. Formatting, the native-feature check and the eight evaluation areas passed.

### Media forwarded to an existing player

The default single-instance setting forwards command lines to MPC-BE's hidden frame. Before this change the test frame accepted a direct-peer magnet while playing a local video, but the seed received no metadata request in 12 seconds. The updated handler copies the parsed launch arguments on the window thread. GPUI resolves streams and sidecars just as it does at startup. Native local playlist actions notify the player when they replace a stream. The fullscreen switch follows the first selected video and clears on cancellation or replacement.

On the secondary monitor, the same player received a magnet at 12,017 ms, advanced to 12,774 ms, exited fullscreen with Enter and switched to a local video at five seconds. The torrent cache disappeared. A ZIP with a Unicode path started at 15 seconds and a ranged HTTP video started at nine seconds. The downloaded file matched the generated video after ten requests. During the multi-file chooser a forwarded caption remained off the previous graph and appeared on the selected video. Cancelling a pending selection did not attach its subtitle to the next file.

The check sends the same WM_COPYDATA payload as the Windows client directly to its own test process. It does not exercise Explorer registration or discovery of another process. Fresh fullscreen startup, Space, Escape, media buttons, IME, custom bindings and 30 mouse-down transitions also passed. The workspace suite passed 112 tests and the overlapping native-feature suite passed 39. Formatting, native compilation and all eight evaluation areas passed.

### Explorer file handlers

The generated player now advertises its executable and embedded icons through Open with and Windows application capabilities. The settings catalog offers separate switches for torrent, ZIP and RAR files. Removing handlers checks the installed command path before deleting a class.

The isolated registry test registered and removed 142 extensions from 55 native format groups and the three new switches. It preserved the existing default, a competing Open with entry and another installation's command. The resource check verified 773 icon frames in the linked player. No system associations were changed.

On the secondary display the smoke check found 1,343 settings, including the new format controls, and matched 192 default command assignments. Tool windows, pinned dialogs, playlist selection, WinLIRC and both HTTP transfers passed. The workspace suite passed 112 tests and the overlapping native suite passed 39. Formatting, the native-feature check and all eight evaluation areas passed.

### Immediate presentation of the next EVR frame

On the secondary display the previous one-refresh allowance produced a 13.58 ms median and 22.34 ms maximum visible resume at 60 fps. Ten of 16 resumes met the one-frame target. A 16.67 ms allowance passed all 40 pairs at 60 fps and all 14 at 24 fps. At 30 fps one of 14 resumes took 34.16 ms. The new `--require-one-frame` check flagged that individual result.

The linked EVR presenter now allows up to one video frame, capped at 42 ms, for the first adjacent sample on the normal-speed external vsync path. The second frame follows the ordinary schedule. The tradeoff is a longer first frame, up to 82.95 ms in the 24 fps run. The presentation clock, audio and subtitle timestamps are unchanged.

| Video rate with silent audio | Pause within one frame | Visible resume within one frame | Median resume | Maximum resume | Median first frame duration |
| --- | ---: | ---: | ---: | ---: | ---: |
| 24 fps | 16/16 | 16/16 | 6.21 ms | 10.20 ms | 56.02 ms |
| 30 fps | 16/16 | 16/16 | 7.56 ms | 11.64 ms | 49.85 ms |
| 60 fps | 24/24 | 24/24 | 7.04 ms | 10.88 ms | 24.67 ms |

All 56 fullscreen GPUI pairs showed the next two frames in order. The uninterrupted two-second captures had no missing numbers. All 336 separate presses on the video, play button and fullscreen video changed native playback state before release. Their median handler times ranged from 2.27 to 2.60 ms with a maximum of 10.78 ms. The DXGI probe measures desktop presentation from a synthetic mouse-down. Physical input and panel latency are outside the measurement.

The comparison now snapshots each executable once per run. Both timing editor modes and 95 source and displayed image pairs matched the reference behavior on EVR before changing the default. On the separately installed MPC Video Renderer, 13 of 16 pauses and 7 of 16 visible resumes met the 60 fps target. Direct native commands met it on 12 pauses and 2 resumes. The 4K sample passed all 36 mouse-down transitions, which measure graph state only.

New profiles now use EVR Custom Presenter even if MPC Video Renderer is registered. In isolated profiles both the new default and an explicit MPC Video Renderer selection survived closing the player. Each passed H.264 and 4K HEVC hardware decoding, software fallback and restoration checks. Display HDR output was not measured. With no renderer override the rebuilt player passed an additional 16 of 16 pairs at 60 fps. Median visible resume was 11.44 ms and the maximum was 14.64 ms, with both subsequent frames in order. These results are specific to this system and display.

### GPUI tool windows on a second monitor

The startup command path had no owner and always used the primary display. It now passes the saved monitor or a valid `/monitor` selection to GPUI. Help, invalid arguments and `/monitor 1 /?` with a disconnected saved position all opened on the secondary 2560 × 1440 display at 125% scale.

The first dialog run exposed a second DPI adjustment on initial placement. Help opened at 610 × 460 pixels and Settings at 535 × 530. The latter used its compact layout, so the test missed the search box and Escape closed the window. The shared dialog opener now restores the requested client area once at creation. Help measured 1080 × 768, File properties 1025 × 738, Playlist tabs 800 × 535 and Settings 825 × 850. All four passed the centering check. The same row click now toggled Show zero hours in global search, Escape cleared the query, and the change persisted.

The linked player passed the secondary-display dialog, startup and smoke runs. Checks included the native save pickers, attachment and MediaInfo exports, video copy, subtitle, image, thumbnail and playlist output, diagnostic and confirmation windows, pinned and unpinned tool ownership, fullscreen, keyboard bindings and both HTTP transfer modes. The seekbar and play button aligned at initial size, actual size, restored size and 50% fit. Formatting, native-feature compilation, 112 workspace tests, 39 overlapping native-feature tests and all eight evaluation areas passed. Other monitor arrangements remain unverified.

### Playback input, cursor feedback and magnet names

On the secondary display the rebuilt default player passed all 96 mouse-down checks across video, play button and fullscreen. The median handler times were 2.65, 2.51 and 2.78 ms respectively, with a maximum of 5.16 ms. At 60 fps with silent AAC, all 16 fullscreen pauses advanced at most one frame and all 16 resumes showed the next frame within 16.67 ms. Median visible resume was 10.77 ms and the maximum was 13.62 ms. All 16 GPUI pairs resumed in sequence. The direct native comparison showed consecutive frames for 14 of 16 pairs. Continuous playback showed all 120 frame changes in two seconds. GPUI's rendered hit tests reported a pointing hand over play, mute, volume, seek, subtitles, settings and fullscreen. These tests leave the physical pointer in place.

GPUI runs headless on a noninteractive Windows station. A linked launch there previously aborted with status 3221226505 and lost the original panic. It now exits with status 1 through the native cleanup path. The private clipboard test read a magnet with literal spaces in its display name. The Open Media prefill accepts that form and rejects multiline input. With the same name format entered in Open Media on the secondary display, the local tracker supplied both metadata blocks and the player requested 531 video blocks and advanced from 99 to 938 ms. The linked tests also passed direct and forwarded magnets, ZIP and HTTP forwarding, delayed seeking and subtitle selection, drop and cancellation. The clipboard and playback checks remain separate.

One evaluation run timed out in the private multi-file subtitle fixture. It passed 12 consecutive isolated repeats and the final workspace and evaluation runs. No timeout was extended. Formatting, 113 workspace tests, 39 overlapping native-feature tests, native compilation and all eight evaluation areas passed.

### DVD audio and subtitle selection

The original bridge returned no subtitle tracks outside file playback and only queried the audio switcher. With a temporary PAL DVD containing two languages, Windows UI Automation found only Off and the file and settings actions in the subtitle chooser. The bridge now uses the native DVD Navigator for counts, language and stream attributes, current selection, stream changes and subtitle visibility. The GPUI audio and subtitle lists expose the active choice as a selected radio button.

On the secondary display, `scripts/check-dvd.py` compared the linked player (SHA-256 prefix `454903e04ad7`) with stock MPC-BE 1.9.3 (`87c41800afa6`). It built a 100-second disc with repeated subpicture packets so a language switch would receive a fresh cue. The stock player's next-subtitle command produced three distinct 2560 × 1440 frames and restored the first on the fourth command. Clicking English, French, Off and English again in GPUI matched all four decoded RGB buffers. Reopening the audio chooser verified stereo English, mono French and stereo English again. Both audio streams were silent, so this checks navigator selection and metadata only. Physical drives, authored menus and playback restrictions were outside this fixture.

Opening the disc folder directly also passed. S switched to French, W hid it and W restored it. Those three fullscreen frames matched the corresponding stock frames, giving seven matches in total. The regular file picker check passed custom SRT selection, cancellation, visibility changes, mixed file lists and LRC rendering on the secondary display. Formatting, native compilation, 113 workspace tests, 39 overlapping native-feature tests and all eight evaluation areas passed.

### DVD menus and playback clicks

With a locally authored PAL DVD, stock MPC-BE highlighted the lower of two buttons on hover and played the second title on click. The old GPUI surface left the first button highlighted. DVD pointer events now use the native navigator and renderer viewport. The DVD navigation panel checks the disc’s permitted operations when listing and dispatching commands. The build overlay also corrects the stock Up handler, which compared a command ID with a string resource ID.

On the secondary display at 125% scaling, hover and activation reached the lower button both fullscreen and after restoring the window. Alt+R returned to the root menu, Alt+Down and Alt+Up moved the highlight and a temporary F12 binding activated the first title. The GPUI panel also returned to the root menu. Both 2560 × 1440 title snapshots matched MPC-BE pixel for pixel. The stock comparison used pointer selection for Up. Clicking during title playback toggled play and pause before release. Physical discs and prohibited operations were not exercised.

On the rebuilt default player, 96 presses across the video, play button and fullscreen switched playback before release. Median mouse-down times were 2.50, 2.38 and 2.51 ms respectively. With silent AAC at 60 fps, all 16 fullscreen pauses advanced at most one frame. All 16 resumes showed the next frame in 3.63–10.76 ms (median 6.98 ms). Every second frame followed in sequence. The first resumed frame remained visible for a median 27.52 ms while playback realigned to its clock. This measures desktop presentation on this machine and excludes physical input and panel latency.

The DVD track regression check matched all seven fullscreen reference frames and verified both audio selections. Formatting, native compilation, 113 workspace tests, 39 overlapping native-feature tests and all eight evaluation areas passed.

### Windows clipboard and shell drops

The legacy WM_DROPFILES check passed, but two attempts through GPUI’s registered OLE target lost the subtitle dropped over the connecting screen. The overlay blocked hit testing on the player root. A transparent drop target now sits over the overlays, without handling clicks. With a delayed loopback peer, the player opened a Unicode torrent filename, accepted a subtitle before the first piece arrived and sought from 581 to 100,000 ms while the file was incomplete. Playback advanced to 100,503 ms. Hiding and restoring the subtitle changed and restored the same paused frame.

The test-only native overlay sends Ctrl+V to the player thread and exposes an isolated noninteractive clipboard only while the player consumes the paste command. GPUI and the playback graph run on the secondary display. Both pasted HTTP files matched their source bytes with 11 requests for range support and one for sequential download. A direct-peer magnet started automatically and the two-video magnet requested no movie blocks before selection. Both played the selected video. The test uses a shell IDataObject and calls the registered OLE target in the test player. It does not move the desktop pointer or drive Explorer itself.

### Path selection and idle player controls

The player used to apply Minimal and Compact caption settings only after a video opened. The empty player now honors both presets and the pinned Flybar. With a temporary profile, 1, 3, 2 and 3 switched between the Flybar and the normal header with one set of window controls. Alt+Enter left windowed and fullscreen playback unchanged. The default and custom media key checks passed.

On the secondary display, Open media showed owned Windows dialogs for media, external audio and subtitles. Open folder showed a directory picker. Cancelling each returned to the calling window. Browse buttons in Settings opened file or folder dialogs for Downloads, FFmpeg, external audio and external subtitle search paths. Selecting a Unicode download folder preserved the original value until Save. The new folder appeared on reopening Settings. The simulated picker tests also covered manual edits while a picker was outstanding.

### Windows x64 release 0.1.2

The player in both packages has SHA-256 `04db68566c779dcac992a7656d24aff43ad061bba4727a44cf1e521e9f7aab8c`. On the secondary monitor at 125% scaling, its source and fullscreen subtitle images matched the stock player in 101 comparisons with EVR Custom Presenter and 97 with MPC Video Renderer. Both runs exercised the time and frame timing editors and reloading VobSub, PGS and Matroska captions after switching tracks. These results cover the fixtures in `scripts/compare-subtitles.py`.

The default player passed all 96 mouse-down state checks. At 60 fps with silent audio, 16 of 16 fullscreen pauses advanced at most one frame. The first resumed frame appeared in 4.53–10.64 ms, median 7.83 ms. All 16 pairs resumed in sequence. Idle, default and customized key bindings passed, as did the path picker and persistence checks.

Formatting, 118 workspace tests, 41 overlapping native-feature tests, the eight-area evaluation and 14 installer tests passed. The embedded license check verified 740 entries. The installer test build rendered four states on the secondary display, extracted to temporary locations, exercised both shortcut choices and cancelled cleanly. Both installer builds verified the same manifest. The portable and setup payloads, x64 import lists, Windows version resources and checksum files passed the release checks. No clean-machine test was run.

### Mouse assignments and subtitle track selection after 0.1.2

The same temporary profile and 44 mouse assertions passed in stock MPC-BE 1.9.3 and failed 16 times in MPC-REDUX 0.1.2. The released player ran middle and side button commands on press. GPUI also normalizes Shift plus vertical scrolling into horizontal scrolling. The Windows host now preserves the original axis and button flags during GPUI hit testing, and the player dispatches middle and side commands on release. The left button still changes playback on press.

On the secondary display the rebuilt player passed all 44 checks, including Ctrl, Shift, combined modifiers and right-button chords on both axes. An unassigned right-button tilt left the idle player ready to switch view presets with the wheel. With three embedded captions, Shift plus wheel up selected the previous track and S selected the next. All 30 source and fullscreen image pairs matched stock across EVR Custom Presenter and MPC Video Renderer. Reproduce with `scripts/check-hotkeys.py --reference .cache/baseline.exe --case mouse --case idle` and the mouse case in `scripts/compare-subtitles.py`. These tests send Windows messages directly to the test windows.

The default presenter passed 96 synchronous mouse-down checks. All 16 fullscreen pause and resume pairs met the one-frame limit at 60 fps with silent audio. Visible resume took 2.95–15.14 ms (median 10.64 ms), with both resumed frames sequential in every pair. The separate two-second continuous capture missed one frame number. Formatting, 118 workspace tests, 41 overlapping native-feature tests, native compilation and all eight evaluation areas passed.

### Windows taskbar controls after 0.1.2

The Windows taskbar entry belongs to the GPUI window. MPC-BE's original thumbnail toolbar was still attached to the clipped video owner. In the same two-chapter test the stock player paused on a thumbnail notification, but build `8b17349` continued playing. The Rust controller now uses the GPUI handle for all five controls, playback badge and progress. It reuses the player SVGs and a new stop glyph. The native input handler accepts only the currently enabled buttons after Windows accepts the toolbar.

Run `python -B scripts/check-hotkeys.py --reference .cache/baseline.exe --case taskbar --case taskbar-off` with `MPC_TEST_SECONDARY=1`. Both players paused, moved between chapters, entered and left fullscreen, stopped and resumed. With a disabled profile the port ignored stale clicks. The check used Settings search to enable, disable and re-enable the buttons while playing. Playback then responded after a simulated TaskbarButtonCreated message. These checks target the test windows directly. They do not move the pointer over Explorer or validate the appearance of the desktop thumbnail.

The initial implementation called Explorer on the GPUI thread. Two rapid-input runs missed button or wheel commands while the thumbnail controls were active, despite passing all 96 left-button transitions and 16 pause and resume pairs. Disabling the taskbar controls passed five consecutive runs of 44 checks. The revised implementation sends a copy of the playback state through a bounded queue to a dedicated COM worker. It keeps shell calls out of GPUI input handling. The host accepts only commands acknowledged for the current Windows taskbar entry.

With the worker and taskbar controls enabled, five consecutive runs passed all 220 checks. The final linked player passed 96 synchronous mouse-down state checks. All 16 fullscreen pause and resume pairs met the one-frame limit at 60 fps with silent audio on the default presenter. Visible resume took 3.89–13.65 ms (median 9.08 ms), with sequential first and second frames in all pairs. The two-second capture observed 120 changes with no skipped numbers. Formatting, 118 workspace tests, 43 overlapping native-feature tests, native compilation, all eight evaluation areas and 740 license entries passed.

### Fullscreen Escape over a seek preview

One default shortcut check timed out while waiting for Escape to pause and leave fullscreen. It passed twice on repeat. Sending mouse moves over the timeline reproduced the same symptom. The rendered GPUI test demonstrated that cancelling a passive preview consumed Escape. The transport now clears the preview and passes the key to the player. An active drag still consumes Escape, and releasing the button after cancellation does not seek.

The rendered test failed before the change and passed afterward. Stock MPC-BE and the rebuilt player both returned to windowed playback in the paused state on the first Escape in `scripts/check-hotkeys.py --reference .cache/baseline.exe --case hover`. Four more runs passed on the secondary display. All 118 workspace tests, 43 overlapping native-feature tests and eight evaluation areas passed.

### Taskbar video and presentation timing

The secondary display test registered DWM thumbnails for the native frame and the GPUI window. With a generated four-color video the native frame showed every quadrant while the GPUI window showed only the white destination. The player now supplies the presenter's displayed image when Windows requests it. The regression test uses a cyan ASS drawing to distinguish captioned playback from a paused frame with subtitles switched off. It also checks minimize and restore. This exercises DWM directly and leaves Explorer and the desktop pointer alone.

The first 16-pair timing run showed one skipped frame number. A 32-pair run showed one skip and one 29.53 ms resume. The taskbar now defers playback status redraws for 50 ms on pause and resume. The graph command still runs on mouse-down. With the rebuilt player, `scripts/check-click-latency.py --pairs 32 --audio --require-one-frame` passed at 60 fps on the secondary display. All 32 pauses advanced at most one frame. The first visible change after resume took 8.45 ms at the median and 12.39 ms at most. The first two frame increments were sequential in all 32 pairs. The corresponding direct native command had a 9.60 ms median and 13.93 ms maximum. These measurements cover this display and the default EVR Custom Presenter.

### Torrent subtitle names and track selection

The Windows accessibility tree exposed the first downloaded track as `subtitle.lrc` even though its torrent entry was `subtitles/custom.LRC`. Keep cache paths private and carry the entry ID through video choice and graph startup. The bridge now supplies the original names to MPC-BE's subtitle naming function. A second test exposed a misdecoded middle dot between duplicate filenames and their folders. The build now marks native source containing non-ASCII labels as UTF-8.

On the secondary display, the isolated torrent test verified `movie.en.hi.LRC [English] [hearing impaired]` as a unique caption. With the same filename in two folders it also verified the folder suffix, reuse of the same cached file, identical decoded pixels after reselection, drop and command-line forwarding during video choice, and cancellation. The local sidecar comparison covered 116 source and fullscreen images across EVR Custom Presenter and MPC Video Renderer. VobSub, PGS, Matroska and LRC matched the original player. One startup timeout and one controls-visibility timeout required reruns. The frame comparisons preceded the final source encoding change, and the two-folder torrent test passed on the final linked build.

### A–B repeat controls

The stock application and the earlier linked player both looped twice with the bracket shortcuts on the secondary display. The GPUI menu lacked the repeat entry. The port now reads the native seekbar's `CheckABRepeat` values. Both player menus use the original mark, clear and reset commands. Marker positions and the time readout share the seekbar's duration, with separate space for the repeat labels.

The Windows x64 build passed, together with 120 workspace tests, 50 overlapping native-feature tests and all eight evaluation areas. Headless tests cover each marker combination, a zero start, times and shortcuts, compact layout, overlapping marks, chapter and archive indicators, and seeking with the labels visible. Windows stopped enumerating the secondary display before live verification of the new menus. The pending comparison is `python -B scripts/check-hotkeys.py --reference .cache/baseline.exe --case repeat` with `MPC_TEST_SECONDARY=1`.

### Playback controls and stream selection

Both menus now expose the playback commands that MPC-BE enables for the current graph. The bridge queries the original command handlers, preserves unnamed video stream positions, and reads DVD angles and playback rate. The GPUI panel closes when the graph changes.

The x64 player linked successfully. All 120 workspace tests, 56 native-feature tests with overlapping coverage and eight project checks passed. Tests include an unnamed first stream, a second UTF-16 title, hidden singleton choices, availability, speed formatting and both menu layouts. FFprobe confirmed the red and blue video streams in the new fixture. The secondary display remained disconnected, so playback interaction, saved repeat state and decoded stream colors still need a live check with scripts/check-playback-menu.py.

### Live video framing

The existing default frame setting and preset editor left the current video without a frame menu. Both GPUI menus now offer the eight native sizes, six aspect ratios, monitor correction, pan and scan, and renderer-specific rotation and flip controls. The original handlers retain the scaling increments, clamping, reset and subtitle positioning logic. The menu reads the active frame while open. It excludes audio-only sources and the three reserved IDs beyond the native aspect-ratio table.

The x64 player linked and the binary contained the names and path data of all nine new SVGs. The workspace passed 120 tests, the native-feature suite passed 60 with overlapping coverage, and the eight evaluation areas passed. FFprobe verified the 640 × 360 pattern fixture. Live selection, 4:3 persistence and displayed-frame comparisons after zoom and reset remain pending a connected secondary display for scripts/check-video-frame.py.

### Window menu and layout controls

The Window submenu exposes the four topmost modes, five control bar switches, caption cycle and three view presets. During video playback it also offers the four zoom commands. Window zoom uses the GPUI host, including fullscreen exit. The remaining choices use MPC-BE’s command handlers and saved state. The playback and video checks now read the UTF-8 profile that the player writes at shutdown.

The combined x64 build includes the new menu labels and nine SVG paths. The workspace passed 120 tests, the native-feature suite passed 63 with overlapping coverage and all eight evaluation areas passed. The live check in scripts/check-video-frame.py also covers topmost state, 200% physical client dimensions and saved Compact layout. The test modules loaded successfully, but Windows still enumerated only the primary monitor.

### Playback track adjustments and external audio

The original subtitle menu exposed controls that the GPUI chooser lacked. The new controls query the same command handlers for style, reload, forced-only and enabled state, including DVD and DirectVobSub. Timing commands retain the configured native step. The audio panel reads the live switcher delay and offers automatic volume, manual gain and center level. The Windows multiselect picker uses the profile’s audio formats and attaches new tracks through IGraphBuilderAudio. Picker results are discarded if the playlist advances to a different video. The overlay routes Load Audio and the configured shortcut through the same picker.

The x64 build, 120 workspace tests, 69 overlapping native-feature tests and eight evaluation areas passed. All 28 track command IDs were compared with resource.h. The test fixture passed FFprobe checks for video, embedded captions and embedded and external stereo audio. The UI Automation helper reads checkbox toggle state and radio selection separately. With only one monitor connected, the interactive picker, delays, renderer output and persisted settings in scripts/check-track-controls.py still require secondary-display verification. The fixture-only check does not exercise those operations.

### Open disc and drive selection

Both GPUI player menus expose the DVD and Blu-ray folder picker, the active image driver's formats and a refreshable list of playable discs. Drive detection runs in the background. Selection rechecks the drive letter and the player discards stale picker results if the media changes. The generated native frame now delegates DVD and image actions to the GPUI host. Its indexed drive handler no longer shows the native frame.

The x64 link, 120 workspace tests, 73 overlapping native-feature tests and all eight evaluation areas passed. The generated handlers matched the original resource IDs 801 and 1090. The fixture produced VIDEO_TS.IFO and the headless assertions in scripts/check-disc-picker.py passed. Windows detected only the primary monitor. Dialog ownership, cancellation, folder playback and live track selection still need the secondary display. The fixture does not test a physical drive or mount an image.

### Renderer diagnostics and stereo output

The player queries the active presenter for display statistics, tearing and synchronization controls. The new GPUI menus show the presenter's statistics level or toggle and the current stereo output mode. They send the original commands for stereo output, swapping views and timing adjustments. Renderer reset requires confirmation because it also restores subtitle rendering defaults.

The Windows x64 link succeeded. All 120 workspace tests, 78 overlapping native-feature tests and eight evaluation areas passed. The binary contains the new menu labels. The silent 640 × 360 fixture passed FFprobe inspection. Only the primary display was available. The live presenter, persisted stereo choices, control scrolling and comparison with native commands in scripts/check-renderer-menu.py remain unverified.

### MPC-REDUX update checks

The inherited checker still compared the upstream player version with the latest MPC-BE release. The new GPUI About controls use an injected update service that checks stable MPC-REDUX versions in the background. Only an explicit click follows the release link. The automatic path preserves the profile opt-in, startup conditions and interval. It advances the timestamp after successful automatic checks only.

The x64 build, 120 workspace tests, 80 overlapping native-feature tests and the eight evaluation areas passed. The separately enabled network test reached GitHub and returned Current for 0.1.5. The linked executable passed scripts/check-updates.py --binary-only and the 740-entry license catalog check. The build overlay removes UpdateChecker.cpp and the binary no longer contains the upstream update endpoint. Live interaction and profile timestamps in the interactive test are pending a connected secondary display.

### Playlist editing and search

The GPUI playlist now edits the active MPC-BE tab. Commands resolve a stable item ID against the current tab before moving or removing an entry. Explorer tabs have folder-specific ordering and refresh actions. The search field filters names, respects assigned F3 shortcuts and keeps typing out of playback commands. Clearing a playlist requires confirmation.

The x64 link, 120 workspace tests, 85 overlapping native-feature tests, all eight evaluation areas, embedded icons and license checks passed. The new tests cover menu choices, stale IDs, move boundaries, confirmation, search hints and path normalization. The disposable four-file fixture was generated successfully. The live check in scripts/check-playlist-edit.py needs a secondary display and remains pending.

### Playlist keyboard behavior and selection

Comparison with CPlayerPlaylistBar::PreTranslateMessage exposed two differences in 0.1.6. Typing hid nonmatching rows and Enter played the first match. Search now keeps the complete list visible and cycles through matches with Enter or F3. Escape returns to the selected row. Selection follows native IDs across sorting and supports range selection, inversion, removal, label editing, copying and appending. The native input hook gives the list its local keys and preserves ordinary player shortcuts outside it.

The x64 link, 120 workspace tests, 91 overlapping offline native-feature tests and all eight evaluation areas passed. Focused tests cover wraparound, Unicode labels, shift ranges, empty selection, stale IDs and key modifiers. The disposable playlist test now checks the focused selection independently of playback and checks file hashes after editing. Windows reported only its primary display, so live keyboard, clipboard and Explorer behavior remains pending.

### Playlist file deletion review

MPC-BE handles Shift+Delete separately from removing playlist entries and includes the entry's audio and subtitle files. The new GPUI review lists every distinct path and requires an explicit Delete files action. The backend rechecks the tab, selection and file identities when the user confirms and checks each identity again after the graph closes. This action is restricted to ordinary local files on fixed drives. It excludes disc structures, directories, links and network paths.

The x64 build, 120 workspace tests, 96 overlapping offline native tests, the separately enabled live updater check, embedded icons and license checks passed. The offline native tests use temporary files and substitute callbacks for the shell operation. They cover attachments, a changed selection, a file replaced at the same path, a failed playlist edit and a partial shell failure. The interactive script only cancels the review. The display guard confirmed that no secondary monitor was connected. No live disk deletion was attempted.

### Live audio and subtitle choosers

The open choosers previously kept a snapshot until the next time they opened. Each subtitle row also caused a fresh walk of the native stream list. The player now reads names and the active track in one pass, refreshes only the open chooser and checks the current media and track identity before selection. Looking for subtitle files beside the video runs outside the GUI thread. If a splitter fails to report its streams, the chooser discards the incomplete result so later track numbers cannot shift.

The MSVC check compared the collector with MPC-BE’s file selection method using simulated providers. It covered embedded and external ordering, disabled internal subtitles, Haali, capture, VSFilter and splitter failures. A list of 4,000 streams used 4,000 Info calls. The x64 build, 120 workspace tests, 101 overlapping offline native tests, the live update check and all eight evaluation areas passed. The media fixture includes two embedded audio and subtitle pairs plus external WAV and SRT files. Windows reported only the primary display. The updated interactive chooser test and checks with live capture providers remain pending.

### Keyboard navigation in the player menus

Windows GPUI delivers posted keystrokes before native accelerator handling. The menu now consumes its navigation keys during capture. Unmodified arrow, paging, Tab, Enter and Escape keys operate on the visible menu, and Shift+Tab moves backwards. The menu records the actual rendered choices, including the fixed subtitle actions. It skips headings when moving and discards focus if the command or label at that row changes. Enter requires an explicit choice. The playlist and text editors retain their local key handling.

All 106 offline native tests and the native configuration check passed. Five new tests cover key routing, wraparound, submenu transitions, fixed actions, held keys and replacement of focused rows. The audio and caption keyboard script uses an isolated player and verifies the resulting selection and window size. Only the fixture ran because the secondary display was disconnected.

### Jump to destinations

MPC-BE’s Alt+G command previously opened the settings chapter list in the port. The new player menu presents file chapters, Blu-ray playlists, online formats, DVD titles and chapters, and digital channels using the active graph. The bridge retains native offsets across unreadable chapters and checks the source and destination before calling OnNavigateChapters. Selecting the already active playlist or format skips a native fallthrough. Chapter updates use ChapLookup without fetching the names again.

The x64 player linked successfully. All 120 workspace tests, 112 overlapping offline native tests, the live updater check, eight evaluation areas and embedded license and icon checks passed. The MSVC adapter fixture checked dispatch offsets, changes of source and title, changes below millisecond precision, DVD restrictions, sparse channel numbers and live chapter lookup. The Python fixture verified chapters at 0, 30 and 60 seconds. These tests use simulated providers or inspect the media file. Windows still reported only the primary display, so interactive navigation and actual disc and tuner changes remain unverified.

### Linked settings and accelerator tables

The player can now run the existing expanded settings reports before starting GPUI. The check launches an isolated copy with a temporary INI and no media. Its table matched all 192 original keyboard and media assignments with the requested change from Alt+Enter to Enter. An imported profile attempted to reuse both Enter shortcuts, assigned Ctrl+Shift+Numpad Add and a media button to Jump to, and preserved Ctrl+Enter. The player reserved plain Enter, removed conflicting assignments and produced identical binding reports after saving and reopening that profile.

The linked snapshot contained 1,266 settings rows on this machine. The check mapped all 14 fields applied by PPageMisc to the Advanced group, 16 subtitle and rendering fields, 28 style controls and 17 encoding choices including system default. These checks verify loaded descriptors and command assignments. They do not exercise interaction, rendered subtitles or actual hardware key delivery.

### Timeline settings and temporary previews

The GPUI timeline previously overwrote the native smart seek option on startup, ignored the native chapter marker preference and passed middle clicks through to the video shortcut. The player now loads each saved value separately, gives an explicit appearance choice priority and writes both settings back to MPC-BE. Middle-clicking the seekbar calls the original temporary preview toggle. The linked preview path uses MPC-BE's file keyframe and DVD title and timecode selection. GPUI displays the captured image and the DVD preview graph pauses on capture, cancellation or timeout.

The linked player saved and reopened all 15 isolated combinations of native settings, partial appearance files and defaults. The first GPUI test expected middle clicks on the volume rail to reach the video. That rail already absorbs clicks, so the test now checks that behavior separately from video shortcuts. All 30 transport tests passed, including dragging off the seekbar and toggling a stationary preview. The full suite passed 122 workspace tests, 112 overlapping native tests and eight evaluation areas. Only the primary display was connected. Live preview images, DVD timing and physical mouse delivery still need a secondary display check.

### Native interface colors in GPUI

The catalog exposed ten interface switches, numeric controls and color pickers while GPUI read only the palette ID. Both startup and expanded settings now provide the native interface values. Each window uses the same selected palette with separate menu, title and dialog overrides. New profiles default to dark dialogs, while an existing DarkDialogs=0 keeps light dialogs. The brightness and RGB adjustments preserve the bundled colors at the factory settings and use the native channel floor for dark dialogs. Toolbar colors use the existing SVG masks. Isolated alert processes receive a copy of the effective dialog colors.

The x64 executable resolved the expected player, menu, title, dialog and toolbar colors for 16 isolated profiles on first run and restart. In headless GPUI, changing the palette with a light dialog override preserved the selection. Previewing a draft and then pressing Escape or closing Settings restored the previous theme without a write. Saving sent a single change and retained the reloaded profile. The 129 workspace tests, 114 overlapping native tests, live updater and eight evaluation areas passed. The pixel classifier in `scripts/check-appearance.py` passed a synthetic BGR fixture. Only the primary display was connected, so the actual header, icon masks and alert window still require a visual check on the secondary display.

### Native volume steps and player menus

The GPUI rail previously calculated each wheel input from the last rendered volume with a fixed five-point step. The rail, speaker and compact flyout now forward each input to the original toolbar. Windows supplies the physical wheel axis even when Shift changes GPUI’s interpretation. Both player menus expose Volume up, Volume down and Mute with configured key hints. The menu stays open for repeated changes.

Headless GPUI input tests exercised repeated wheel events without an intervening render. The linked Windows player used the original command handlers with steps of 1, 4, 5, 7 and 10, including initially muted profiles, consecutive changes and both endpoints. At step 7, one upward input took 37% to 42% and three downward inputs reached 21%. All 130 workspace tests, 115 overlapping native tests, the live updater check and eight evaluation areas passed. The silent fixture for `scripts/check-volume.py` passed inspection. Only the primary display was connected, so physical wheel routing, menu clicks and changing the step during playback still need the secondary display check.

### Playback clock and subtitle timing

MPC-BE's status bar distinguishes elapsed time, remaining time and millisecond precision. The GPUI readout previously read only the countdown preference and had no controls for changing either mode. Left-click now toggles elapsed and remaining time. Right-click opens the two switches, which also appear under Advanced in Settings. A native subtitle resync session temporarily enables milliseconds. The independent Ctrl+I timer retains its own OSD profile setting.

The x64 player loaded all four clock combinations twice in isolated profiles. The probe opened and closed a native subtitle timing session, toggled each option, restored the original values and verified the saved INI including the opposite OSD setting. Headless GPUI tests covered pressing and releasing over the clock and video, Space and Enter, millisecond boundaries and transfer text in narrow windows. The 134 workspace tests, 115 overlapping native tests, live updater and eight evaluation areas passed. The linked catalog contains 1,269 rows. The silent fixture for `scripts/check-clock.py` passed inspection. Only the primary monitor was connected, so the interactive playback comparison still needs the secondary display.

### Subtitle file identity in the chooser

The native collector now returns the registered source path for each stream in an external subtitle file. GPUI keeps loaded streams with their local file or torrent entry, numbers repeated names and checks the source again before applying a selection. Providers that report an external track without a reliable path, including DirectVobSub, keep their own rows under External tracks.

The native collector fixture covered multiple streams per file. Two private rqbit sessions exercised seeking, paired VobSub files and switching between identically named translations in separate folders. One run timed out during the native build. Seven consecutive reruns passed, and the test now identifies the request on timeout. All 135 workspace tests, 120 overlapping native tests, the live updater and eight evaluation areas passed. The linked player exposed 1,269 settings and 192 default assignments. The fixture for `scripts/check-track-controls.py` passed. Only the primary display was connected, so the interactive checks in that script and `scripts/check-torrent.py` still need a secondary display.

### Subtitle resync selections and VobSub languages

MPC-BE applies timing keys to the selected set and only advances on a single F6. The GPUI editor previously passed one index. It now sends sorted cue indices with a shared revision and one playback timestamp. The native bridge validates the whole selection, applies structural edits from the last row up and runs the original preview and save once. The editor distinguishes a language change inside one VobSub provider from reselecting the current language.

Seven Rust resync tests cover filtered selections, mixed metadata, range navigation, F6 and structural changes. The MSVC fixture compiles the actual editor bridge, timing calculations, provider selection and VobSub stream methods with in-memory substitutes for the window and track. It verified interpolation, original and current anchors, stale revisions, sparse language indices and atomic rejection of an invalid later row. All 135 workspace tests, 126 overlapping native tests, the live updater and eight evaluation areas passed. The silent clip and SRT fixture passed inspection. The interactive F6 and F2 checks in `scripts/check-resync.py` require a secondary display, which was disconnected.

### Named subtitle styles and cue metadata

The original resync bar offered every style in the track, actor and effect names from the full cue list and a direct link to the selected cue’s style. GPUI now combines those choices with free entry. Named styles added during resync keep stable native indices in the open style editor. Restore defaults previews MPC-BE’s own `STSStyle::SetDefault` for the selected name. Font and character set changes refresh the inspector independently of the timing revision.

The two MSVC fixtures exercised the actual style bridge and resync collectors with an in-memory provider. They verified unused styles, stale selections, reset, color-only edits, preservation of ASS transforms, adding a style during a preview and reverting an encoding change after applying a color. The 135 workspace tests, 132 overlapping native tests, live updater and eight evaluation areas passed. FFmpeg decoded the SRT and ASS fixtures with three timed cues each and preserved the three named styles and assignments. Only the primary display was connected. Interactive style navigation, preview and reset in the linked windows still need secondary-display verification.

### Subtitle export and recovery

MPC-BE serializes a subtitle and its style or bitmap companion in sequence. A failed second write could leave the first file replaced. GPUI now stages the native output in the destination folder, checks for both expected files, requests confirmation before replacing a companion and restores the previous companion if publishing the primary fails. Downloads and archive entries supply the suggested video name, stripped of path components.

The MSVC test in `scripts/check-subtitle-export.ps1` links the existing MPC-BE subtitle library. Saving and reopening ASS, SSA and SRT with a 250 ms delay preserved both cues, their text, font, weight and color, with actor and effect in the script formats and layer in ASS. SRT reloaded its external style. Rust file tests use real Windows locks and cover both VobSub extensions, an absent or locked companion, a locked primary, Unicode names and overwrite confirmation. These checks do not exercise the visible picker or decode VobSub images.

### Native subtitle companions during torrent playback

The previous torrent file list discarded text style files and IFO palettes. Without an unpacked SUB it also hid VobSub indexes. The new index groups the files by directory and filename, reports the combined size and publishes a cache directory only after each download matches its declared size. The native VobSub reader now uses the same statically linked UnRAR reader as archive playback. It passes the first SUB member to MPC-BE in memory and keeps the exact index basename, even for names ending in `.part2`.

After a Windows x64 build, `scripts/check-vobsub.ps1` linked the player libraries into a headless test. The native reader rejected a v5 index without an IFO, loaded its palette when present and read the palette from a v7 index without an IFO. The packed case used a fixture made with `rar.exe`. A private loopback seed delivered a v5 index, IFO and RAR to the real reader, which verified the palette and packet timestamp. For two same-name SRT files in separate folders, MPC-BE rendered identical pixels for each cached track and its local reference at 500 ms on a 1280 × 720 surface. The styled, unstyled and reselected tracks had 6,315, zero and 6,315 red pixels respectively.

The 137 workspace tests, 136 overlapping native tests, live updater check and eight evaluation areas passed. The supplied RAR test read the first 55 MB of the video member. The linked settings, icon and license checks passed. At 1,500 ms, the complete VobSub surface matched the uncompressed reference in both cases. The v7 index yielded 402 visible pixels and the v5 torrent with its IFO yielded 348. This uses a synthetic opaque rectangle. The updated GPUI chooser fixture passed a data check. Only the primary display was attached, so interactive playback and selection remain unverified for this change.

### Keyboard capture and command precedence

MPC-BE allows Escape, Delete and Backspace as shortcuts. The new editor had used them only for cancellation and clearing. Dedicated actions now assign these keys while preserving the editing gestures. Conflict notices look beyond the current filter, including when a partial reset would assign the same shortcut twice. The player and linked profile test now use the same native lookup routine.

The Windows message-only test covered rearming, modifier and repeat suppression, focus loss and window destruction. A second manifest collided with GPUI in the workspace build. Using GPUI's windows-manifest test feature passed both the standalone and workspace runs. Headless GPUI tests and the isolated x64 player verified conflicts, reassignment, Space and IME precedence, keypad chords and persistence after restart. The linked check also verified 192 default assignments and 1,269 settings rows. All 142 workspace tests, 136 overlapping native tests, the separate live updater test and all eight evaluation areas passed. Only the primary monitor was connected, so visible keyboard capture on the secondary display remains unverified.

### Double-click on the idle player

The empty GPUI surface sent only the left-click action. It now queries the double-click binding for a second press. Open file, Open link and Settings consume the background press, and the loaded video still toggles immediately on mouse-down. The two Rust tests passed with default, alternate and unassigned actions, both recent-file preferences and the loading guard. The new check-hotkeys.py --case idle-double compares the two players on a secondary monitor. Only the primary display was present, so this desktop check remains pending.

### Subtitle search paths in the chooser

The chooser used to list only files beside the video, even when the native profile included other folders. It now snapshots the search paths on the player thread, posts the existing local results first and runs the original StringToExistDirPaths and Subtitle::GetSubFileNames on a worker. Loaded tracks replace their source rows and retain the source folder. The extra scan does not change native autoload or watch settings.

The linked x64 check found Unicode absolute folders, wildcard folders and an arbitrary caption under Subs\Show. It excluded another episode's caption and a directory named like a subtitle, collapsed overlapping paths and the IDX/SUB pair, and picked up a new file after restart. It also verified an empty profile path list and rejection of a remote URL. The 142 workspace tests, 140 overlapping native tests, live updater check, eight evaluation areas, icon inventory and linked license catalog passed. The picker test now adds two same-name captions after the graph opens and checks the rendered cue and selection. This desktop test still needs a secondary display.

### Capture the current player dimensions

The original Window size page had a button for copying the current size. Settings now enables the width, height and capture action together in Specified size mode. The action reads the normal outer GPUI window in physical pixels. It leaves both values intact on failure. A hidden Win32 window fixture exercised resizes, the two accepted boundary sizes, out-of-range sizes and unavailable, minimized, maximized and fullscreen windows. The headless GPUI test verified mode-dependent controls and refresh of both values. The linked player retained 300 × 200, 1280 × 720 and 3840 × 2160 after restart.

### Fullscreen display rules and transition timing

The original fullscreen commands pass different resolution flags. GPUI had combined them and never notified the frame-rate matcher on entry. The visible window now selects the monitor and publishes fullscreen transitions to the existing MPC-BE rate, delay and default-mode code. The startup display name alone was insufficient after moving the window. Temporary changes now record the first mode of each changed device, and restoration checks the device identity. Windows display changes trigger a fullscreen refit. The delay control previously accepted up to 9,999 milliseconds while MPC-BE interpreted the number as seconds and accepted only 0 through 9 on restart.

The MSVC fixture compiles the overlaid native matcher, SetDispMode, transition code and alignment entry point with fake display calls. It passed media-rate and filter-pin detection, interlaced and double-rate inputs, rule boundaries, repeated updates, minimization, two monitor identities, unplugged and renamed outputs, delay timing, failed changes and temporary restoration. The 143 workspace tests, 140 overlapping native tests, live update test and eight evaluation areas passed. The linked build verified all 1,270 settings rows and round-tripped the delay and specified dimensions. No hardware display change was attempted. Live playback and timing on the secondary monitor still need a connected display.

### Clipboard playback, Go to position and digital channels

The shortcut audit compared MPC-BE's clipboard, Go to position and device handlers to GPUI command routing. A local paste with a regular queue now appends through the native playlist and leaves the current graph intact. The first selection in an empty player still starts playback. Streaming links, archives and sidecars keep their dedicated open paths. The queue and DVD domain are available with taskbar buttons off. Go to position uses the native mode check and accepts only the start of a zero-length range.

A successful digital device open now routes the original navigation request to GPUI Channels. The window checks the active device and visibility preference again on creation, coalesces successive show requests and honors a later manual cancellation.

All 145 workspace tests, 145 overlapping native tests, the live updater test and eight evaluation areas passed. Regression cases cover clipboard order and routing, zero-length time and frame entry, playback modes and delayed window requests. The private clipboard test in `scripts/check-input.ps1 -Case files` checks playlist rows and continued playback on a secondary monitor. Only the primary monitor was connected, so visible clipboard playback and physical tuner operation remain unverified.

### Keep the live subtitle provider intact during bitmap export

Saving a VobSub after rendering reproduced heap corruption in the native test. CVobSubFile::Copy copied the decoded image's owning pointers into the temporary export provider and compacted file offsets in the source cue list. A second fixture with an unused sector failed at the original second cue's offset of 4,096 bytes. The build overlay now copies display settings and palettes without the decoder cache and compacts only copies of the cue records. The Settings switch for forced subtitles updates the internal renderer flag and invalidates output immediately, without waiting for the position poller.

`./scripts/check-vobsub.ps1` passed. The sparse cue kept its original offset. Rendered pixels matched before and after export, in the reopened export and after reloading the source. The SRT test hid an ordinary cue, retained a forced cue and restored the original pixels on disabling forced-only, all without the playback timer. Packed and plain VobSub matched for both local and private torrent files. The styled and ordinary text comparisons passed as well. These checks exercise native subtitle providers and do not simulate a physical display.

### Imported character accelerators and native key messages

An imported character accelerator for lowercase a and the virtual key for Numpad 1 both use 0x61. The old resolver treated both as key-down commands. The player now distinguishes virtual keys from character accelerators in native dispatch, menu labels and shortcut conflict checks. It uses Windows-translated text, honors Alt and consumes a handled key's generated character and release by scan code. Explicit virtual-key assignments still take priority over the IME Space alias.

`./scripts/check-player-keys.ps1` verified 6,144 combinations against TranslateAcceleratorW on a message-only window and checked independent extended keys, repeats, key release and focus loss. The linked player retained separate lowercase, uppercase, Alt, Unicode and keypad commands across a profile restart. All 192 default keyboard and media assignments, 1,270 settings rows, 148 workspace tests, 146 overlapping native tests, live updater check and eight evaluation areas passed. Physical layout switching and interactive focus behavior still require a secondary monitor.

### Live audio processing and distinct renderer selection

Compared the GPUI settings bridge against MPC-BE’s Sound Processing apply handler. Gain, levels, output formats, filters and decoder downmix were missing from the live update. The bridge now sends the original sequence to the active decoder and switcher. The second renderer excludes the first, and the filter selector separates compand from its arguments.

The MSVC comparison in `scripts/check-audio-processing.ps1` passed against calls extracted from the original handler. The linked player retained custom arguments, gain, unavailable devices and distinct outputs across profile loads. Its catalog exposed 1,271 rows and all 192 default bindings. The GPUI dependency and search tests passed. The call comparison uses recording test doubles and does not measure speaker output.

### Compact audio playback in the GPUI window

The original hide-video setting only resized the backend window. The visible GPUI player now keeps controls available in a compact window, expands for menus and diagnostics, then restores its regular height. Copying the current size rejects the temporary geometry.

The hidden HWND test in `scripts/check-compact-audio.ps1` verified 216 and 420 DIP heights, width changes, work-area clamping, restoration and startup size using simulated 96 and 144 DPI. The 150 workspace tests, 148 native-feature tests, live updater check, eight evaluation areas, icons and licenses passed. Only the primary display was connected, so interactive second-monitor verification remains open.

### Notification area menu and playback state

MPC-BE handles a tray right-click separately from restoring the main window. The previous overlay restored the minimized player before displaying its menu, potentially resuming the video. The GPUI popup now shares the player menu, checks native Play, Pause and Stop availability, and only restores the player for commands that require it. Left-click uses Windows activation without injecting Alt.

A headless GPUI test exercised scrolling, Escape, Enter and pointer selection, and checked that the popup closes before dispatch. `scripts/check-tray.ps1` exercised the production positioning helpers with simulated Win32 calls, including DPI, negative coordinates, foreground denial and a disconnected secondary display. Workspace and native-feature tests passed, along with the linked settings, shortcut, icon, license and update checks. The live tray test needs a second monitor.

### Exporting native settings from GPUI

The export action used the legacy frame’s dialog, and the registry writer constructed a stream even when opening the destination failed. The GPUI Settings window now owns the picker, asks before replacing an existing file at a corrected path, and displays success or failure. The native writer retains MPC-BE’s INI or registry representation. Rust stages exports in the chosen folder, syncs the written file and only then replaces the target.

A linked player exported its isolated INI and reopened the edited shortcuts, gain and compand arguments. A mismatched registry destination retained its original bytes. `scripts/check-profile-export.ps1` exercised the registry writer on a temporary volatile tree, including Unicode and escaped strings, multiple sections, binary data, numbers and a failed open. Headless tests covered Save As cancellation, overwrite confirmation, locked targets and provider failure. The combined build passed 152 workspace and 154 native-feature tests, all eight evaluation areas, the live update test and the linked catalog, icon, license and update checks. Interactive Save As ownership still needs a secondary display.

### External subtitle selection and discovery

The unrestricted picker previously offered unrelated files, and selecting multiple files replaced the first DirectVobSub selection with each subsequent one. Ctrl+L now uses a player-owned Windows picker with the native subtitle formats and four additional sidecar extensions. The internal renderer receives files in selection order. DirectVobSub receives the first file from each batch, including batches queued before the video opens. The chooser follows native command availability and checks for folder changes off the player thread. Configured paths and network locations can be rescanned manually.

The MSVC track fixture covered embedded streams, capture, DirectVobSub origin ambiguity, separate Matroska file sources and exceptions at the C boundary. The VobSub fixture matched packed and plain pixels and verified export, reload and forced switching. A private torrent loaded IDX, IFO and RAR companions and matched local SRT pixels. Track styles and resync passed. The Rust tests covered stale selections, directory changes, extension order and queued files. The combined build passed 152 workspace tests, 159 native-feature tests, the separate live updater test, all eight evaluation areas and the linked settings, icon, license and update checks.

Windows reported only the primary display. The updated secondary-display checks for picker ownership, filtering, multi-select, cancellation and visible captions remain unrun.

### Settings dialog ownership and audio renderer properties

The DVD, web root and yt-dlp pickers, the DirectShow filter picker and renderer properties used the clipped playback frame. Some other property pages used whichever window was active. The catalog now distinguishes owner-dependent actions from ordinary setters. GPUI rechecks the originating row and confirmation, releases its update borrow and passes the initiating Settings or Active filters window. The native bridge keeps the dialog callback, COM filter and title alive while Windows pumps messages. Cancelled or failed selections leave the setting unchanged.

The built-in Audio renderer properties action previously only reported that no third-party page existed. It now navigates to the MPC Audio Renderer section. The control is disabled for DirectSound system default and null outputs. The video properties action also follows the renderer types supported by MPC-BE.

Three headless GPUI tests covered browse icons, ordinary actions, duplicate clicks, confirmation, stale rows, failure reporting, refresh and renderer navigation. The hidden-window MSVC fixture checked actual catalog dispatch with simulated shell and COM providers, including owner validation, cancellation, provider failure, catalog replacement during selection and filter lifetime. The combined build passed 155 workspace tests, 159 native-feature tests, the separate live updater check, all eight evaluation areas and the linked settings, icon, license and updater checks. The linked report verified seven default dialog actions and rejected missing owners. The desktop only exposed the primary display, so the new secondary-display picker checks and third-party window behavior still need live verification.

### External audio identity and digital capture selection

The GPUI chooser used to query each stream separately and apply the file-only selector even to digital capture. Return complete audio snapshots from the bridge, preserve native stream ordinals and check the selector result. Carry the local source filename from the connected switcher pin through a private COM interface. This distinguishes equal filenames and keeps embedded metadata independent of the containing folder. Reject stale track selections after the source changes.

The production AudioSwitcher passed a headless DirectShow graph with two generated PCM WAVs in separate folders, including a Unicode folder. Both selection directions matched the legacy IAMStreamSelect flags and labels. The native fixture compared file, capture and DVD behavior with OnNavigateAudio. Audio processing, subtitle collection, 6,144 accelerator comparisons, 157 workspace tests, 164 native tests, the separate live updater check and all eight evaluation areas passed. The rebuilt player reported 1,271 settings, 192 default bindings, 773 icon frames and 740 license entries. The duplicate-file UI fixture was generated. Its interactive run still requires a secondary display.

### Rejected audio and subtitle changes during playback

The old DirectVobSub capture path made hidden captions visible before the splitter accepted a change. The file path used a void setter and reported success regardless of the result. Preserve the splitter index, flattened provider ordinal and language when enumerating tracks. Check the actual provider after MPC-BE updates subtitles, and check DirectVobSub selection before showing captions. The chooser now stays open on failure, reads the actual selection again and presents the error inline. Settings announces the rejection and allows another choice.

A running DirectShow test with two synthetic splitters and the production audio switcher reproduced a second problem. The old library returned S_OK after E_ACCESSDENIED, switched inputs and left the graph paused after a subsequent invalid ordinal. The rebuilt library returned E_ACCESSDENIED, kept the original input selected, resumed after both failures and accepted a retry. The separate WAV graph also passed. The subtitle fixture compared DirectVobSub routing with the original file selector and covered hidden captions, failed and ignored language changes, disappearing providers, DVD, capture and exceptions. It reproduced the visibility failure before the change.

The x64 build, 158 workspace tests, 166 native-feature tests, live update check, eight evaluation areas, linked settings and 6,144 accelerator comparisons passed. The VobSub rendering, subtitle style, resync and ASS, SSA and SRT round trips passed. The new empty subtitle and retry scenario in check-track-controls.py has generated fixtures only. No secondary display was present.

### External audio file loading during graph changes

The old loader counted a rejected switch as a success, attached two files to a replacement playlist item and chose the wrong stream when a splitter reused a pin. The bridge now checks the graph and playlist before and after rendering and activation. It resolves the final stream of each file by source, then verifies the active flag and path after the switch. GPUI distinguishes files already attached, failures to load and failures to activate. It discards stale results.

The MSVC fixture reproduced all three failures before the fix. It also caught a reused ordinal during activation and passed after the readback change. The production Matroska source and audio switcher selected the second stream of a generated two-track MKA. Two same-name WAVs, a rejected splitter switch and a retry passed in DirectShow. The secondary-display script now includes duplicate MKA selection and native keyboard navigation. Only its fixture generation ran here. The current x64 build passed linked settings, icons, licenses and update checks. There were 158 workspace and 169 native-feature test passes. One additional evaluation timed out on the private torrent caption test. That test passed eight consecutive isolated runs, and all eight evaluation areas passed on rerun.

### Torrent subtitles at video completion

Requesting VobSub just as the selected video finished reproduced the 20-second timeout on a private loopback torrent. rqbit reported one previously seen peer, no live, connecting, queued, idle or failed peers, and 131,072 selected bytes still missing. The player now gives normal reconnection a second before requeuing idle seeds. If every known address disappeared it restarts discovery once with the current file selection. Changing selection or closing playback joins the check before proceeding.

The new completion case passed eight consecutive runs after recovery was added. After making cancellation cooperative, all 13 torrent tests passed together. Both the playback and completion cases passed the linked native checks for packed VobSub, palette loading and matching local and cached SRT pixels with and without styling. Both exercised byte seeks and video reselection. The fixture uses an explicit seed with trackers, DHT and local discovery disabled.

### WinLIRC command delivery and connection status

The original MPC-BE Hotkeys page showed connection state and retried disconnected servers once per second. GPUI now does this while the WinLIRC controls are visible. Manual reconnect is available by mouse or keyboard. A simulated asynchronous refusal exposed a case where immediate retries masked the failure with Connecting. Automatic retries now preserve the sampled status until the next poll.

The old overlay already handled disable and re-enable. It failed nine of eleven isolated client checks, including immediate socket errors and split or combined TCP records. The updated client buffers a line across reads, rejects NUL and oversized records, clears partial lines at disconnect and leaves alias, repeat and command lookup to MPC-BE. All eleven groups passed. Five consecutive linked loopback tests exercised 20 real connections across ten hidden player sessions, checking command order, explicit reconnect, alias normalization, repeat intervals and profile persistence.

The 162 workspace tests, 169 native-feature tests, live updater check, 6,144 accelerator comparisons and all eight evaluation areas passed. The UI tests used GPUI's simulated clock and window. The socket test used the actual native client and queue but did not execute playback actions. Only the primary monitor was present.

### Concurrent archive reads and damaged member recovery

A paused decoder fixture reproduced two problems. A cached range waited for an unrelated seek, and cancelling a seek left its target active. Only cache misses now take the decoder lock. A dropped request withdraws its demand before another takes ownership. The archive index worker checks cancellation between entries, and shutting down the player no longer waits on its blocking filesystem call.

Both damaged ZIP tests originally timed out trying to play the next member. Playback now waits for the initial decoded header, and a failed member releases its buffer and endpoint without losing the listing. Multi-video errors offer Archive videos. A separate request retires a member rejected by the native graph. The 15 archive tests and nine opening tests passed. A sequential read of the supplied 817,079,368-byte split RAR matched four HTTP ranges including the first volume boundary at 49,999,891, the tail and a backward seek with a 1 MiB cache. No member was extracted. The desktop ZIP fixture verified a broken CRC and two intact videos without launching the player. The UI Automation check needs a secondary monitor. One full workspace run also exposed an intermittent torrent subtitle handoff timeout, tracked separately.

### Delayed disconnect on a torrent selection change

A concurrent workspace run stalled after the movie completed with one seed previously seen, no remaining peers and 131,072 subtitle bytes still missing. Isolated traces recovered the absent peer at the first check. The original timeout did not record that first snapshot. A deterministic delayed-disconnect test demonstrated that the former policy stopped watching if the seed was still live or reconnecting at that instant.

The worker now checks lightweight live counters while files are incomplete, respecting active connections and native backoff. It requeues idle peers at most once and confirms an empty peer table twice before restarting discovery at most once. Cancellation still joins the task before another selection. Eight paired loopback runs passed during compilation. Both subtitle timing cases also passed native VobSub and styled and unstyled SRT pixel comparisons. The full run passed 169 workspace tests, 171 native-feature tests, the separate live update check and eight evaluation areas.

### Recovering direct HTTP downloads

Three loopback regressions failed before the change. A 503 on one range terminated the whole download, a conflicting strong ETag was accepted and saved, and a completed chunked response served every seek as a full 200 response.

Range workers now retry temporary failures in their existing connection slot and publish only complete blocks. Nine HTTP tests passed, including overwriting a truncated response, exact request counts for unaffected blocks, bounded retries, hiding signed query parameters on errors, rejecting conflicting ETags and encoded data, and seeking after a chunked transfer to an extensionless URL. The existing fallback and three- and eight-connection tests passed too.

### Standalone administrator Formats window

MPC-BE started a restricted Formats page before creating a playback frame. The earlier overlay instead queued the entire Player page in a second instance and saved the full profile on exit. The new GPUI route creates only the Formats editor. The calling player polls the process handle without blocking playback, temporarily disables the corresponding controls and refreshes them on completion.

The linked report checked all 181 standalone controls in a temporary INI. Opening the page without editing preserved its bytes. Toggling associated icons changed only that key across restart, preserving custom extensions and unknown profile entries. The MSVC handoff fixture tested changed-key merging and completion using simulated registry and INI profiles. The dialog fixture rejected unrelated commands in the standalone catalog. The two new headless GPUI tests covered the compact window, search, confirmation, editing, keyboard focus and the saved preferences. The workspace passed 177 tests, the native-feature suite passed 171, and the live updater test and all eight evaluation areas passed. Real elevation, Explorer changes and physical monitor placement remain untested.

### Subtitle switch verification and multi-file attachments

The original selector fixture reproduced success reports when the active splitter pin stayed unchanged, DirectVobSub ignored a visibility change or a failed reconnect remapped the selected pin. The bridge now reads back the selected subtitle group and visibility. It attempts to restore the prior splitter pin, renderer selection and DirectVobSub state on failure. This relies on synchronous selection flags, as used by MPC-BE's MPEG splitter.

Multi-file attachments retain their playlist target. The player defers the playlist write until the provider is attached, checks graph ownership across the native load and stops queued batches if the target changes. Four Rust tests covered partial results, original torrent names and stale items. The native selector and attachment fixtures passed under C++17 with simulated providers. The linked VobSub check matched pixels from plain and packed files. Both private torrent scenarios matched the local SRT pixels with and without a style file. The suites passed 177 workspace and 175 native-feature tests, plus the live updater check and eight evaluation areas. Third-party providers and visible desktop switching still need interactive verification.

### Recent files and Favorites shortcuts

Command 1006 previously opened the same management window as 1018, and 936 used the same action as 937. The player now has two GPUI menus that play a selected item directly. Separate native snapshots let the library stay open while a menu is used. The bridge compares the selected list with its source before playing a row or clearing history. The Recent files formatter is taken from MPC-BE before Win32 mnemonic escaping. Local loopback addresses stay hidden.

The isolated linked check seeded six visible history entries plus a loopback stream and requested a five-item menu. It verified both states of URL title and path shortening, DVD and Blu-ray labels, ordering, positions, and the full history count. Four new headless tests cover command routing, keyboard return, confirmation, and row selection. All 177 workspace tests and 179 native-feature tests passed along with the separate live updater check, 6,144 Windows accelerator comparisons and eight evaluation areas. The secondary-display test in scripts/check-quick-library.py remains pending because Windows reported only a primary display.

### Palette-specific Light, Dark and System modes

The older resolver fell back to Porcelain whenever a dark palette was selected and MPC-BE's Dark dialogs switch was off. Appearance now stores a separate mode, defaults old and new profiles to System and listens for GPUI window appearance changes. Selecting a mode clears the optional MPC-BE theme overrides. The native profile is preserved. Each palette has two variants and keeps its original video accent.

Headless GPUI checks inspected painted colors in the Light and Dark cards and in both halves of the System card for all ten palettes. Tests covered compact layout, key and mouse selection, persistence, contrast and simulated system changes. The linked Windows checks passed 18 appearance profiles across restarts, including a disabled imported theme, light Ember and dark Porcelain. The workspace passed 180 tests and the native-feature suite passed 179 with one unrelated live updater test excluded. Only the primary display was available. A visible Windows theme transition and visual comparison on the secondary display remain unverified.

## Remaining checks

Full command-by-command and subtitle-by-subtitle equivalence has not been established. Hardware capture, HDR display output and third-party filter dialogs require separate validation. Controls can cover low captions until the overlay hides. H hides the controls immediately when unassigned. Interactive Explorer drag gestures, machine-wide registration and Explorer selection, mixed-script fallback and the full multi-monitor DPI matrix require separate acceptance. Transfer intervals use verified byte offsets and approximate timestamps on variable-bitrate content.

## Reproduction

See [the repository guide](../../docs/guide.md) and the executable checks in [scripts](../../scripts). Only the player screenshots are included. Video files and torrent metadata are excluded.


## Resumed streaming and archive acceptance on 2026-12-28

The user resumed the existing candidate with parallel Terra 6.1 high workers. The focused stream suite passed 42 tests. A new HTTP test verifies cancellation closes a pending playback response, deletes the partial download and closes the private listener. It also verifies loopback binding and rejects a wrong endpoint token. Existing local-origin checks cover range and sequential responses, default and configured parallelism, complete byte equality, retries and changed ETags.

With `MPC_TEST_RAR` set to the user-supplied multipart South Park archive, all 15 archive tests passed. Reads matched a sequential reference at the beginning, across the first volume boundary, near the end and after a backward seek. ZIP fixtures cover multiple videos, damaged members, cancellation and replay.

A separate opt-in allocation test measured 536,870,912 bytes of cache pages at the default 512 MiB cap. Resizing to 2 MiB and 4 MiB preserved the bounds, and cancellation freed the cache pages. This measures cache pages rather than total process memory. The test intentionally remains opt-in because it allocates 512 MiB.

### Decision summary

Keep the added cancellation and allocation checks as acceptance coverage. No production streaming behavior changed. These headless results do not establish visible buffer ranges, settings interaction, public swarm behavior, physical paste/drop, standalone or damaged RAR recovery, or every subtitle provider. Continue the serialized player checks on the connected secondary monitor.


## Secondary-display UI acceptance on 2026-12-28

Windows exposed the non-primary DISPLAY1 at (-3840, -156, 0, 2004), with 3840 by 2160 pixels. Every visible run used `MPC_TEST_SECONDARY=1` and disposable profiles. The corner driver now resolves that display before creating either player or backdrop and asserts placement throughout resizing, maximization and fullscreen.

The published v0.1.21 executable passed all ten palettes in Light, Dark and System. The driver compares rendered settings and preview colors with the supplied theme tokens, verifies selected state and persisted choices, and verifies a restart. Windows stayed in its existing Dark app mode, so this does not establish response to a live Windows mode change. The driver normalizes UI Automation coordinates across the PowerShell and Python DPI contexts. Captures are retained locally under `.cache/resume-color-mode-captures`.

Path acceptance passed real selections and cancellation for FFmpeg, external audio and subtitle search paths, the Unicode download folder, DVD path, web root and yt-dlp executable, including persistence after a clean restart. Draft cancellation and invalid relative download paths leave saved values intact. Native pickers have the Settings owner and disable/re-enable it around the operation. The driver activates the test window's input queue before posted clicks, matching real click activation without moving the pointer or sending desktop keys. External filter cancellation leaves the filter list intact.

The linked dialog run exercised startup help and errors, MediaInfo, resource export, shader chains, subtitle tools, library, capture/tuner surfaces without hardware, saving video/subtitles/images/thumbnails/playlists, playlist creation, owned confirmations and global settings search. Rounded transparent corners, resize hit regions and fullscreen edges passed. Filename plus muted title, logo fallbacks and control/text sizing passed. The GPU badge followed H.264 and the supplied HEVC sample through hardware decode, software fallback and restoration. Those checks do not establish HDR passthrough or real capture/tuner operation.

### Decision summary

Keep the secondary-placement guard and expanded color/picker acceptance drivers. No player appearance or playback implementation was changed for these checks. Remaining acceptance includes live system-theme changes, installed third-party property pages, elevated file associations in a disposable account, actual capture/tuner devices and clean Windows installation.


## Checked subtitle shortcuts on 2026-12-28

S and Shift+S now use the same native track map as the chooser, with checked splitter/renderer readback and best-effort rollback. Fixtures cover refusal, exceptions, missing or replacement providers, hidden captions, absent splitter selection and operation without the internal presenter. Manual placement is retained between embedded tracks. A separate review found different no-active-stream starting ordinals in the built-in and DirectVobSub paths; the corrected implementation now matches the extracted upstream algorithms in both directions.

The MSVC native mapping and attachment fixtures passed. The rebuilt player passed a focused secondary-display check with two embedded and two explicitly loaded sidecars, forward/reverse commands 954/955 and wraparound, posted S, Off invariance, restore and reopening without duplicate tracks. This does not claim physical Shift+S input was exercised.

Stock MPC-BE 1.9.3 and MPC-REDUX passed 116 byte-for-byte source/fullscreen image comparisons on the 3840 × 2160 secondary monitor with EVR Custom Presenter. The cases include embedded SRT, CP1256 mixed-script sidecars, authored ASS, VobSub bitmap, PGS, Matroska subtitles and timed lyrics, with visibility, placement, scaling, timing, reload and switching. Local comparison evidence is in `.cache/resume-subtitle-comparison.log` and its image directory. Actual third-party DirectVobSub behavior and every supported renderer remain outside this run.

### Decision summary

Keep the checked shortcut implementation and native-oracle comparisons. Record the focused real-player pass separately from the broad track-controls driver, which exposed pre-existing UI Automation assumptions and is still being repaired. The tests do not establish universal subtitle parity or unavailable provider/hardware behavior.

## Final dialog and input integration on 2026-12-28

The faulting thread previously reached the native crash MessageBox. The overlay now preserves the original dump and stack writers but passes their bounded result through a prestarted same-executable helper. Only read-only mapping and synchronization handles are inherited. The independent GPUI alert uses the current palette and display, remains above pinned windows, and preserves Yes/No behavior. Only an explicit Yes opens the Redux issue page and the verified dump folder; no report is uploaded. A two-minute deadline stops the owned helper before returning No. Normal exit closes an idle helper and releases the executable. Review corrected unnecessary inheritance on the parent's original handles and prevented late answers after timeout. Ten tests linked to the actual native source and four source/protocol checks passed.

Windows accessibility labels now expose text through the value property expected by AccessKit's Label role. This makes alert bodies, group headings and track status text readable through UI Automation. Menu navigation receives unmodified navigation keys before native playback accelerators while a GPUI menu is active; modified bindings, subtitle cycling, media keys and playback controls retain their existing routes. The implementation does not alter play/pause timing.

The isolated input host passed actual OLE torrent/subtitle drops and paste callbacks on monitor two. A caption dropped before the first torrent piece appeared after a seek to 100 seconds. Pasted local files retained playback and insertion order. HTTP range playback used 11 requests and saved exact bytes; sequential fallback used one request and exact bytes. Direct-peer and tracker magnets obtained metadata and played. No desktop clipboard or user's profile was changed, and the staged normal player hash was unchanged. The generated native tree was then rebuilt normally to exclude test dispatch.

The user explicitly ended further play/pause optimization. Earlier exploratory latency instrumentation was removed and no playback implementation was changed. Only an end-of-integration regression remains authorized.

The final synthetic crash check exposed topmost ordering being reset during GPUI creation/activation. Applying owner and z-order again after opening fixed both real message forms on monitor two. The crash feature is committed as 13020c1. The final native suite passed 179 tests and the evaluator returned 8.

The expanded track driver also exposed invalid test assumptions: non-radio controls were counted as tracks, a search-path label differed from a basename, a scroll-row click could land on the fixed footer, and the test could outlast its media. Corrections preserve selection/count/order assertions and now pause with native state readback. Isolated paused and playing keyboard checks passed, but longer-run keyboard selection has remained intermittent. UI Automation did not expose a focused descendant, and extra diagnostic queries changed event timing. Do not describe this as a proven production fix or complete keyboard parity. Keep the failing evidence and bounded driver for further diagnosis.

## Concurrent work and final source export

Independent SubSource work changed the shared manifests while the final dialog fix was being built. The root build was stopped rather than including those changes or replacing their lockfile. A temporary Git index captured this release's source and the original pinned dependency graph with only the root version changed to 0.1.22. The source tree is b629dd33fdfa29461eb65a25d9ed2f1c6873d671, exported under `.cache/release0122-src`. A later test-driver cleanup change only makes failure shutdown graceful and preserves assertions. Build and acceptance use this export; concurrent source remains untouched.

## Final acceptance before 0.1.22 publication

The startup pinning failure showed that both the native frame and GPUI player were non-topmost despite OnTop=1. The bridge now reapplies the existing native mode after establishing the owner chain, retaining its conditional playback behavior. The shared helper also reconciles child z-order after GPUI creation. The final dialog suite passed all tools and actual exported artifacts with pinned startup, owned children and native pickers on monitor two. Posted test clicks now activate their own input queue as physical clicks do; failure cleanup closes the test player gracefully.

The frozen source tree is 715ea116ca032b3e328aea523e39a416164424c7. The final export passed the workspace suite, 179 native-feature tests, 6,144 accelerator comparisons, icons, embedded licenses, update actions, both synthetic crash message forms and the full dialog/export suite. The play/pause regression verified 64 transitions each for video, play button and fullscreen. Maximum mouse-down handler times were 7.28, 12.65 and 11.89 ms. Probe timings include localhost observation overhead. No playback implementation changed and no further optimization was performed.

The broad background track-navigation driver still fails intermittently. This is retained as an unresolved acceptance limit, alongside the unavailable clean-Windows and hardware/provider matrix. It is not hidden by the eight-area unit-test score.

## Published 0.1.22

Release commit e1ac61f is tagged v0.1.22. All five uploaded assets passed GitHub size/digest checks and independent public-download hashes. The downloaded portable and setup payloads, Windows imports and checksum lists passed preflight. The live GitHub updater test passed. The final Scoop manifest uses the public ZIP hash and passed all seven bucket tests. Existing releases and concurrent SubSource work remain intact.

The fresh isolated Scoop download fetched the public 0.1.22 ZIP, passed Scoop hash verification and independently matched 308000f92b21bacf67cd9fb795037cdc8c1dee77727cdf2156a6a829a0a77cc7. No installation, association or user profile was changed. Publication acceptance is complete. The broader goal remains open for the documented keyboard and environment/provider checks.

## Instrumented menu diagnosis and portable profile check on 2026-12-28

A separate frozen-0.1.22 trace player was built under `.cache/menu-trace-player`, with independent Cargo and native outputs. The shared release cache and staged public player were not overwritten by this build. The private native app build passed with zero warnings/errors; copied backend link inputs were hash checked. Numeric menu events are buffered until clean exit; instrumentation is test-only and must not ship. The temporary source overlay was restored after compilation.

The published portable ZIP was verified against SHA-256 before foreground comparisons. One foreground run failed Audio End/Down/Enter while the owned player remained foreground. Another aborted before injecting input because foreground had moved to a different process. Neither is accepted as a passing retry or proof of the cause. The posted driver changes focus and keyboard state per key, so its behavior must be distinguished from actual foreground input. All visible checks use only the secondary display; play/pause code is unchanged.

The new `check-formats-real-ini.ps1` fixture passed against extracted production Formats handoff and upstream INI read/write methods. A dirty player cache retained an unrelated value while merging changed extension/icon/context settings from a temporary editor profile, then flushed and reopened correctly. Constructor/application objects are test seams. This covers portable INI merging, not registry storage, elevated associations or a live editor.

The private trace player passed four short posted-route runs, a stable-attachment comparison, the full-driver sequence order including command 956 immediately before End/Down/Down, and the complete external-track/control workflow. Numeric captures showed the intended focus transitions in these passing cases. An earlier complete attempt stopped before subtitles when UIA coordinates became nonfinite; the driver now records Win32 and UIA root bounds separately. Foreground attempts often stopped before input because Windows did not activate the owned UI. These are not navigation passes or proof of a production defect.

The regular published 0.1.23 player subsequently passed the full track-controls workflow and the stable-attachment/full-order diagnostic on monitor two. Its SHA-256, 1536f3c5fc2656b999bf7fe6bef04577b0651b25cdeb29b9c5c0774ae661a119, matched the portable ZIP payload. The unchanged play/pause path passed 64 transitions each for video, play button and fullscreen plus rapid/custom bindings. Mouse-down maxima were 3.08, 3.15 and 3.15 ms. Localhost observations include probe overhead; no presentation-frame guarantee is inferred.

Review tightened test-process ownership and held-modifier guards, checks detach results, and hashes the executable copy actually launched. No production input or playback implementation changed. Passing workflows do not establish why the historical intermittent selection failed. Preserve that open acceptance item and use queue-level capture if it recurs.

The queue-enabled private build linked with zero warnings/errors. Its original-order posted probe passed all eight sequences and cleanly installed/removed the own-thread hook. The trace recorded 30 queue key-downs and 30 matching GPUI captures, with no unexpected focus resets. Key-up counts are lower because Enter/Escape dismiss the menu before release. The private native source and frozen Rust export were both restored; the regular published executable hash remained unchanged. Test-only source/binary provenance remains distinct from the published player.

The opt-in UIA-overlap probe also passed eight original-order sequences. All eight read-only snapshot-operation spans overlapped their key-sequence spans, and all 30 queued navigation key-downs had GPUI captures. Hook install/remove both succeeded. This does not establish precise RPC timing or explain the historical failure; it rejects this bounded overlap condition as a sufficient trigger. No additional passing repeats are treated as a production fix.

## Real registry profile and export acceptance on 2026-12-28

The real-registry Formats fixture passed extracted production handoff and upstream CProfile methods against a uniquely created volatile registry key. It verified cancellation, independent concurrent writes, changed-key merging, flush/reopen and deletion of its key. The constructor and application objects are test seams. No actual MPC profile, association, elevation or running player is covered by this fixture. It complements the real-INI fixture rather than replacing live Formats acceptance.

A zero-delay navigation burst passed the original-order chooser sequence, including the subtitle pre-toggle, with queue/capture trace retained under .cache/menu-trace-queue-burst. This rejects that tested burst as a sufficient trigger; it does not establish a historical fix. A focused source audit found no demonstrated native/MFC/COM path that dispatches active-player menu keydowns outside GPUI's translator. Synchronous native/COM calls alone are not evidence of a nested keyboard pump; no speculative fallback was added.

## Export, routing and fresh-runner acceptance

Commit `90ca6a2` exercises the actual Save subtitles path and reopens its output. ASS styles, all four colors and alpha values, event fields, text and exact cue times survive the lossless ASS round trip. UTF-8, UTF-16LE, UTF-16BE and a deliberately CP1252 source are covered. SRT checks cover text and timing, not preservation of ASS styling. Paused native images at 2.000 and 5.500 seconds match original versus reopened captions, and differ from captions Off at both times. The tested renderer is MPCVR; this is not every provider or renderer. Evidence: `.cache/subtitle-roundtrip-strengthened.log`.

Commit `35a0000` verifies the published player's active Core Audio process session moves from the USB speakers to the LG output and back. Playback remains running and app-muted, and reopening Settings retains the original endpoint. Read-only helpers inspect active sessions without changing Windows default devices or system volume. The silent fixture proves routing, not audible fidelity. Evidence: `.cache/audio-endpoint-acceptance.log`.

Fresh Windows Server 2025 run [52338951074](https://github.com/rainxh11/mpc-redux/actions/runs/52338951074) passed workflow `991d29f`. Five public assets matched checksums, portable/setup PE versions were exact, setup `--verify` passed, and the backend report satisfied the settings and binding assertions with 1,271 settings rows and 192 default bindings. The downloaded report artifact digest was independently checked before parsing. Local reports are in `.cache/published-server-52338951074-reports`. This is headless package/backend acceptance, not a clean Windows 11 GUI or installer lifecycle test.

## Foreground input fixture correction

The private queue trace established that the foreground injector omitted the extended-key flag on Home and arrow scan codes. Before correction, Enter reached the queue and GPUI capture but navigation did not; after correction the expected navigation keys reached both and the first selection passed. The test driver now explicitly marks navigation-cluster scan codes as extended and retains foreground, ownership, held-input and pointer guards. It activates only its owned title bar on the secondary display, then aborts if focus leaves.

Commit `15af27d` passed all eight foreground navigation cases, including the original subtitle pre-toggle and End/Down/Down order, against the unchanged regular 0.1.23 executable. A separate three-track S/Shift+S check established both directions and Off invariance. Evidence: `.cache/menu-foreground-eight.log` and `.cache/subtitle-foreground-shortcuts.log`. This identifies a test injector defect; it does not establish the cause of the earlier background-posted selection failure. Physical hardware, IME composition and other keyboard layouts remain distinct acceptance.

### Decision summary

Keep the focused acceptance fixtures and preserve the earlier failing background evidence. No production input, appearance or playback code changed. The regular binary still matches the published payload. The user authorized more parallel workers; seven Terra 6.1 high tracks now cover the remaining audits and test work, with visible tests serialized on monitor two. Additional passing retries will not be used to claim a production fix. No further play/pause optimization is authorized.

## Additional boundaries and remaining checks

The seven-track batch completed. Commit `44a1c44` adds 864 comparisons against Windows TranslateAcceleratorW for the upstream first-Space IME alias, explicit Process Key precedence and media/keypad/modifier cases. These are headless matching checks, not IME composition or physical-device acceptance. Commit `b592e87` adds four executed archive failure checks for checksum corruption, truncated ZIP metadata, unsupported compression and missing first RAR volume. Its eight-test report includes a conditional supplied-RAR reader case that returned early because MPC_TEST_RAR was unset. No production code changed.

The requirements audit found no concrete missing implementation in its assigned appearance, assets, dialog, settings and picker scope. No compatible external subtitle providers were registered in the checked user/machine views. The clean-Windows inventory found no verified disposable desktop and did not boot or alter personal guests. The audit and reproducible desktop checklist are committed as `503cc7e`; their limits remain explicit.

The missing-later-volume follow-up passed against the supplied multipart RAR (`be72e4f`). The bounded first-volume copy yielded exactly 49,999,891 of 817,079,368 member bytes before UnRAR error 15 with its continuation absent. The test verifies the stored member spans that boundary and never copies or modifies the source continuation volumes. Its 60-second receive timeout covers decompression, not listing or copying.

The actual Explorer follow-up remained unverified. The private player and its newly identified Explorer window were placed wholly on monitor two, but the worker stopped before input because Explorer was not foreground. Parent probes attempted guarded activation: no blank HTCAPTION point was available, a selected-tab coordinate failed UIA hit validation, and the final attempt timed out waiting for idle input. No drag injection occurred. The selected-tab focus branch therefore was not exercised. The unverified prototype was preserved under `.cache/diagnostics/check-explorer-drop-unverified.py` rather than shipped. Relevant logs are `.cache/explorer-physical-drop-attempt5.log`, `-caption.log`, `-tab.log` and `-focus.log`. These establish guard aborts, not player failures or gesture passes. A stable idle slot and verified foreground ownership are required before another actual gesture check. Both follow-ups remain within experiment 001 and do not authorize playback optimization.

## Final requirement reviews and background diagnostic correction

Three independent Terra 6.1 high reviews checked native/settings routes, streaming/archive behavior and delivery artifacts against the original requirements. Their source and artifact findings are in `docs/final-native-requirements-audit.md`, `docs/final-stream-requirements-audit.md` and `docs/final-delivery-requirements-audit.md`. No concrete additional implementation omission was established. The reviews explicitly retain the environment, provider, physical-input and hardware acceptance limits.

Parent verification checked current crates.io metadata: stable GPUI and service-builder were both 0.3.0, matching the manifest pins. The existing license generator/checker passed against the regular executable with 560 external Cargo packages, 745 catalog entries, 705 distinct texts and five native lib64 inputs. The exact embedded catalog matched; earlier 740/701 counts describe a different snapshot. Evidence: `.cache/final0123-licenses.log`.

A final diagnostic review found the older full track driver still omitted extended-key flags for navigation keys when the mapping API returned legacy scan codes. Its packet construction now agrees with the corrected input comparator. Its bounded audio keyboard case passed, followed by the full regular-0.1.23 workflow on monitor two: external and multi-stream audio, duplicate paths, chooser refresh, sibling reload, subtitle commands and Off invariance, keyboard S, delays, radio states and saved settings. Logs are `.cache/track-background-e0-corrected.log` and `.cache/track-full-e0-corrected.log`.

### Decision summary

Keep the diagnostic packet correction and the final requirement reviews. No production input or playback code changed, and selection assertions were retained. The corrected full workflow passing does not establish the historical background failure's cause. Do not create another experiment, resume play/pause optimization, or keep repeating passing checks as a production fix. Remaining validation needs the documented external environment, provider, hardware and stable-input prerequisites.
