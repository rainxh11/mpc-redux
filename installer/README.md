# MPC-REDUX Setup

On Windows x64, build the player first with the toolchain in the [build guide](../docs/guide.md#build). Run these commands in PowerShell 7 from the repository root.

```powershell
./scripts/build.ps1 -Jobs 4
./installer/Build-Setup.ps1 -Jobs 4
```

The build writes `target/setup/MPC-REDUX-<version>-setup.exe`. This unsigned, self-contained installer runs as the current user. The same directory contains an SHA-256 sidecar and a release manifest for verification. Setup needs neither of these files at runtime.

Run `python scripts/portable.py` from the repository root with Python 3.11 or later to prepare both downloads under `target/releases/v<version>/`. The script checks the player and setup versions against each other, verifies both packages, and adds SHA-256 sidecars, a combined checksum list and a release description based on `docs/releases/v<version>.md`.

The installer uses its own Cargo workspace and lockfile. It uses the player’s generated Windows icon, supplied PNG logo, project SVG controls, Canopy palette from `ui-design-system/tokens/themes.json` and both embedded FontPlan faces. Its single-window interface is adapted from the ElDjawda installer. GPUI Kit provides the window and renderer. Setup and the player share the vendored [GPUiKit input](../crates/preferences/src/gpuikit/input.rs). The button, switch and progress controls in [gpuikit.rs](src/gpuikit.rs) are customized GPUiKit 0.9.0 excerpts under its [MIT license](../crates/preferences/src/gpuikit/LICENSE-MIT).

## Installation

Use the default `%LOCALAPPDATA%\Programs\MPC-REDUX`, type a full destination or browse for a parent folder. Setup creates missing directories and requires a new or empty destination. Both the desktop shortcut and launch options default to on. An existing shortcut is preserved and setup shows a warning if it cannot create the new link.

Setup verifies the embedded archive, extracts to a private staging folder on the destination volume, checks each file’s size and SHA-256 digest, then renames the completed folder into place. Cancel or close during extraction to discard staging. Setup does not upgrade existing folders or register the application, change file associations, or add an uninstaller. To remove a copy, close the player and remove its installation folder and shortcut. Keep any personal files you have put there.

The player can also update after it exits. From About, check for updates and choose **Update on exit** when a release is available. Scoop installations run `scoop update` and then `scoop update mpc-redux`; other installations download the release's portable ZIP and verify its SHA-256 sidecar before replacing the packaged files. The helper preserves other files and attempts to restore the original files if replacement fails. The checksum and ZIP come from the same GitHub release, so this checks integrity but is not an independent publisher signature. The player does not restart automatically. If an update fails, see `%TEMP%\MPC-REDUX-update-error.log`; it identifies the recovery folder when one exists.

## Package and checks

The player executable embeds MPC Video Renderer x64 and its registration-free COM manifest. When no working registered renderer is available, the player installs a private copy under `%LOCALAPPDATA%\MPC-REDUX\Filters`. You can remove this folder after closing all copies of MPC-REDUX.

The only payload files are `MPC-REDUX.exe`, `MPC-BE-LICENSE.txt`, both font families’ `OFL.txt` and `fonts/JetBrainsMono/Nerd-Fonts-LICENSE.txt`. The packer checks the source and tests extraction of the zstd-compressed tar. The build then runs the compiled setup’s `--verify` mode against the expected manifest. This extracts into a disposable temporary folder and checks hashes without launching the player or creating a shortcut.

```powershell
cargo test --manifest-path installer/Cargo.toml --locked --release
./installer/Build-Setup.ps1 -Fixture -CheckUI
```

The fixture command needs the icon produced by the player build. It uses an inert placeholder for the player and keeps all output under `installer/target/test-package`. The separate UI test build renders four GPUI frames, exercises the installation worker with a temporary desktop folder, checks both shortcut states and cancels an installation. It never launches the player. Omit `-Fixture` to perform the same checks using the linked player. The test build stays out of `target/setup`.
