# Windows dialog inventory

MPC-REDUX uses GPUI for player-owned windows. The original source archive remains unchanged. The build works on a copy under `.cache/native` and links the Rust frontend into the native executable. The presence of a C++ class in the supplied archive tells us little about its reachability in the player.

## Command routes

The backend and frontend share a UI thread. `native/host.cpp` queues commands. `src/player.rs` routes them to GPUI. `scripts/overlay.ps1` rewrites the native handlers as well, including commands delivered directly to the MFC frame. The build checks for residual modal calls in the main frame, application entry point, playlist, subtitle timing bar and shader editor. Remaining modal file dialogs in those files are Windows pickers.

| Entry | GPUI surface | Backend behavior |
| --- | --- | --- |
| Open media and folder, 800 and 1016 | `open_media.rs` | Separate audio and subtitle files, recent paths, append mode and recursive folder enumeration. Managed streams resolve before companion tracks are submitted. Browse and Ctrl+O open a Windows picker owned by the GPUI dialog. |
| File properties, 814 | `properties.rs` | Existing collectors supply graph details, clip tags and resources without showing their MFC pages. MediaInfo runs on a worker for local files. It skips URLs and UNC shares. An inactive playlist item opens its own file report. |
| History and favorites, 936–938, 1006 and 1018 | `library.rs` | Preserves native sessions, playback positions and DVD state. Quick Add, 975, retains its direct behavior. |
| Select shaders and Shader editor, 1039 and 826 | `shader_selector.rs` and `shaders.rs` | Ordered DX9 and DX11 chains, preview, apply and rollback. Source editing includes new and delete actions. |
| Subtitle styles and timing, 1172 and 823 | `track_styles.rs` and `resync.rs` | Named track styles, live preview, timing and the editable subtitle copy use the existing engine. Global defaults reside in Settings. |
| Active filters, 951 and native subitems | `active_filters.rs` | Active graph instances, settings and pins. The native bridge maps selected pins to their owning filter and releases held graph references on close. |
| Pan and scan, 4100–4199 | `pan_scan.rs` | The command immediately following the configured presets opens the manager. Normal preset calculations remain in MPC. |
| Playback errors | `graph_reports.rs` | Snapshots all three failed-pin reporting paths before the graph is released. |
| Capture, channel navigation and scanning, 825, 1009 and 974 | `capture.rs`, `navigation.rs` and `tuner.rs` | Uses the native devices, BDA graph thread, scan results and saved channels. |
| Save a copy, image, thumbnails and subtitles, 805, 806, 808 and 810 | `save_copy.rs`, `thumbnails.rs` and `save_subtitle.rs` | GPUI owns options, progress and cancellation. Native image capture, muxing and subtitle writers remain in use. |
| Playlist, 824 | `panels.rs`, `playlist_tabs.rs` and `save_playlist.rs` | Uses the backing playlist objects, Explorer navigation and four existing playlist writers. |
| After playback, 1003 | `panels.rs` | One-time actions and persistent choices use the native command and check-state logic. |
| Command-line reference, 941, /help and invalid arguments | `command_help.rs` | Help also works at startup, before the playback frame exists. |
| Confirmations, retry and warnings | `alerts.rs` | A separate invocation of the same executable receives a read-only question through an inherited Windows handle. The caller waits for the selected Win32 reply without recursively entering GPUI. |
| Settings, About and Go to position | `crates/preferences`, `about.rs`, `jump.rs` and `panels.rs` | Options, licenses, keyboard bindings, time and frame input use GPUI. |
| Flybar | `crates/transport`, `player.rs` and `panels.rs` | The original topmost popup and timer are disabled. GPUI reads the native profile and opens the same Settings and File properties windows as the corresponding keyboard commands. |

## Browsing for media

The media and external audio pickers use the active MPC format profile. The media picker also shows torrents, ZIP and RAR archives, and subtitle files so a video and its captions can be selected together. The subtitle picker starts with supported caption formats. All three allow multiple files and offer an All files option.

Browse starts in the directory of the field's first absolute file path. Empty audio and subtitle fields use the media file's directory when available. Disabling Keep history asks Windows to omit selections from Recent Items for all three fields and the folder picker.

## Settings and filter dialogs

The native catalog marks the actions that need an owner window. Settings validates the selected row, waits until GPUI has finished handling the click, then passes its own window handle to the Windows picker or provider. This also applies to inline folder buttons and the confirmed web interface deployment. The native dispatcher rejects missing, disabled, destroyed and cross-thread owners. Failed or cancelled file choices leave the old value in place.

The built-in MPC Audio Renderer opens a GPUI section under Audio. Third-party filter and renderer property pages use the invoking Settings or Active filters window. The bridge holds the filter and title while the provider runs its message loop. `scripts/check-settings-dialogs.ps1` exercises this lifetime and catalog replacement using test providers. Testing a specific installed provider still requires that provider and a desktop session.

## Window placement

Player-owned tools open on the display of the window that launched them. Startup help has no player window. It uses the saved window position when it still intersects a connected display, then the one-based `/monitor` selection if supplied. GPUI falls back to its primary display if neither is available.

On Windows with different display scaling factors, the initial DPI change can resize a dialog a second time. The shared `mpc_preferences::open_dialog` helper checks the client dimensions once after creation and restores the requested size and placement on that monitor. Reactivating an existing dialog preserves later resizing.

## Scope of the checks

`scripts/check-dialogs.py` runs a disposable player profile and generates synthetic media. It checks window identity, ownership, topmost behavior, early startup, failure diagnostics and actual saved artifacts. Set `$env:MPC_TEST_SECONDARY = "1"` to verify secondary placement, requested dimensions and centering, including help with a disconnected saved position. Set `MPC_DIALOG_CAPTURES` to an existing directory to save PNG captures with FFmpeg. `scripts/smoke.py` also exercises input, playback and the settings catalog. Run interactive checks serially so focus stays with the test window.

Windows owns file and directory pickers, Default Apps and elevation prompts. Installed third-party filters, renderers, codecs and hardware drivers can supply their own COM or device pages. Old MPC bar objects still provide graph and playlist services. They must remain hidden, including when a profile previously saved a floating position. A successful desktop run on one machine cannot establish every installed provider, broadcast channel, capture device, or hardware failure path.

## Crash reports

The existing native dump and stack writers remain in use. Their result is shown by a prestarted, independent GPUI helper rather than the old MPC dialog. It receives a bounded UTF-16 message through a read-only inherited mapping and uses the last player display and palette. Ownership and topmost ordering are applied again after GPUI creates and activates the window, so an always-on-top player cannot cover it.

Yes opens the Redux issue page and the verified dump folder; no report is uploaded. No preserves the native exception-search behavior. If the helper is unavailable or does not answer within two minutes, the handler stops that helper and returns No. Normal shutdown closes the idle helper. `scripts/test-crash-ipc.ps1` tests the actual native IPC code without launching GPUI. `scripts/check-crash-dialog.py` exercises both message forms on the secondary display using the production protocol, without crashing the player, generating a dump or opening a browser.
