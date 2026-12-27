# Canopy for MPC-BE

Canopy is a Windows x64 GPUI frontend for the supplied MPC-BE 1.9.3 source tree. The build links a Rust static library into the existing player executable. MPC-BE owns DirectShow, the renderer, audio, subtitle timing, track selection and media commands. Windows and installed optional filters still provide their normal system components.

## Launch

Run [Canopy.exe](target/player/Canopy.exe) after building. Use Ctrl+Q for a file, Ctrl+O for a link, or drop a video or torrent onto the player. Ctrl+V opens a copied HTTP link, magnet URI or file path. Command-line media arguments also work.

- Enter toggles fullscreen. Alt+Enter is disabled. Ctrl+Enter retains the original fullscreen command. Space toggles playback. H hides the overlays for baked-in captions unless H is already assigned. Move the pointer to restore them.
- Right-click for the player menu. Alt+S opens the subtitle chooser, Alt+A opens audio tracks, and Ctrl+L opens the Windows subtitle file picker. The chooser also lists sibling files and subtitles in the active torrent.
- O opens Settings. Playback contains the HTTP connection limit and destination. Advanced includes **All MPC-BE options** for the original property sheet, including file registration, external filters, renderer-specific pages and subtitle style controls. Some graph changes take effect the next time media opens.
- The native hotkey table drives command dispatch. GPUI appearance and download options are stored under `%LOCALAPPDATA%\Canopy`. MPC-BE settings still use its profile and portable INI support.

## Streaming

rqbit resolves magnets and local or remote torrent metadata. A single movie starts automatically. Multiple movies open a chooser with sizes. The transfer readout combines the current session rate with the selected movie's verified byte count. Colored intervals represent file-relative byte ranges. They approximate playback time for variable-bitrate media. Torrent data is temporary and shared with peers during the session.

Direct HTTP files are saved under Downloads/Canopy by default. The downloader probes a single byte, validates Content-Range and opens up to eight simultaneous range requests by default. Choose 1–32 connections under Playback. An origin that sends a whole response gets one sequential transfer and an on-screen warning. Seeking beyond available data then waits for the intervening bytes. Some files need metadata near the end before playback can start. Existing files are preserved. Closing or replacing unfinished media cancels the transfer. Adaptive playlists and web pages use the native player.

## Build

Use PowerShell 7, Git, 7-Zip, rustup with the MSVC target, and Visual Studio 2022 Build Tools with MSVC 14.44.35207 and Windows SDK. Place the supplied, unpacked `MPC-BE-1.9.3` beside Cargo.toml. The archive and local samples are excluded from Git. Run from the repository root.

```powershell
./scripts/build.ps1 -Jobs 6
```

Rust 1.100.0 is pinned. The first build prepares pinned upstream submodules, MSYS and matching MFC/ATL packages under .cache/native. The overlay edits that build copy only. The release folder includes font and player licenses. GPUI uses the supplied Geist and JetBrains Mono fonts, custom GPUiKit controls and the monochrome SVG set. Windows extracts the main and file association icons directly from the player. Stable icon IDs are listed in [native/file-icons.txt](native/file-icons.txt). Building does not register file associations.

## Checks

```powershell
cargo test --workspace --locked --lib --tests
cargo check --locked -p canopy --features native
python scripts/verify-icons.py
python scripts/smoke.py
```

The smoke runner needs FFmpeg on PATH for silent test footage. It launches isolated player copies with temporary profiles, checks fullscreen and settings, and compares completed downloads against a local fixture. Add `--sample PATH` to exercise a local file and `--torrent PATH_OR_MAGNET` to exercise a single-video torrent. These optional inputs may use the network. Set `CANOPY_FONT_REPORT` to a writable file path before launching to record the resolved GPUI faces and advances.

The experiment record in [autoresearch](autoresearch/MEMORY.md) separates automated results from Windows checks and remaining parity work.
