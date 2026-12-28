# Clean Windows desktop acceptance

Status: **not yet performed**. The published-package headless check on a fresh
Windows Server runner does not establish Windows 11 GUI or installer acceptance.

## Prerequisite

Provide an explicitly authorized, disposable Windows 11 x64 desktop VM or
Sandbox with an interactive session, internet access to the published release,
and a usable GPUI/D3D11 display. Identify its OS build, graphics adapter and
whether rendering is hardware or software. Do not use an existing personal VM
or change its state for this test. A guest snapshot or equivalent reset should
be available. The existing test requirement is to use the **second monitor**:
verify the test windows are on the intended non-primary display before sending
input; stop if that cannot be established. Do not redirect tests to the primary.

No clean Windows desktop has been identified on the current host. Hyper-V
inventory was previously denied and enabling Windows Sandbox requires
elevation. Virtualization tools and an unrelated registered guest do not
establish that a suitable clean test machine exists.

## Record and verify downloads

1. Record the test date, Windows edition and build, graphics adapter, display
   configuration, test account type and chosen release version. Record any
   preinstalled runtimes or filters so the environment is not described as a
   stock installation if they are present.
2. Download the portable ZIP, setup EXE, their `.sha256` files and
   `SHA256SUMS.txt` from the same [published release](https://github.com/rainxh11/mpc-redux/releases).
   Check the filenames and SHA-256 values against both checksum sources. Record
   the values and any matching Scoop bucket pin. The packages are unsigned.
3. In an isolated working folder, run setup with `--verify` and record its exit
   code. It checks the embedded payload in a temporary folder; this is not an
   installation or GUI test.

## Portable GUI and profile

1. Extract the complete ZIP to a new folder. Launch `MPC-REDUX.exe` normally.
   Verify the GPUI player and its controls render and respond on the second
   monitor. Record startup errors and whether the process remains responsive.
2. Open a local, supplied test video. Verify it advances and audio can be muted;
   check a subtitle track and basic seek. Exercise Enter for fullscreen and
   confirm Alt+Enter does not toggle fullscreen. Record only observed results;
   avoid any play/pause optimization work.
3. Change one reversible preference, close normally, reopen and verify it
   persisted. Record whether the profile is stored in an adjacent INI or the
   disposable account's profile. Preserve it for the removal check.

## Setup and removal

1. Launch the published setup normally on the second monitor. Select a new
   empty directory under the disposable account. Disable the optional desktop
   shortcut unless it is itself being checked. Install, then launch the
   installed player and repeat the basic window and local playback checks.
2. Change a distinct preference, close and relaunch; verify it remains. Record
   the profile path before removal and save a copy separately if the profile is
   inside the installation folder. If a shortcut was
   selected, verify that it points to the installed executable.
3. The current setup has **no automatic upgrade or uninstaller**. Close the
   player, remove only the test installation folder and test shortcut, and
   check whether the original profile remains at its recorded path. Report a
   separately saved copy as a backup, not automatic retention. Do not remove
   personal files. Record removal as manual; do not claim an uninstall or
   automatic update was tested.

Capture pass/fail, observed errors, package hashes and screenshots with no
personal information for each step. Keep GUI, playback, profile and manual
removal results separate. File associations, physical hardware, HDR fidelity,
and other unavailable devices require their own explicitly scoped acceptance;
do not modify system associations as part of this checklist.
