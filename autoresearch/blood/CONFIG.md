# MPC-REDUX experimental Blood backend

## Mode
One implementation experiment with a pre-port baseline. Use a software factory
with independent components, focused hill climbing and one integrated evaluation.
This run is separate from the completed GPUI migration.

## Goal
Port MPC-BE backend behavior to Blood on Windows x64. Keep the current build as
the default. Statically link the experimental backend to a Rust UI crate. Keep
all assembly intact. Run any visible acceptance only on a non-primary monitor.

## Metric
Maximize the exact number of passing functional areas out of ten. A passing
area requires executed tests. A score is a regression indicator, never proof of
feature parity. Account for unsupported paths separately.

## Eval
Run `pwsh -NoProfile -File scripts/evaluate-blood.ps1`. Read the single integer
on stdout. Timeout 14400 seconds.

## Scope
Blood source, Rust UI and adapters, build selection, test fixtures, documentation.
Use the source archive and current backend as reference. Preserve existing
samples, assembly, unrelated edits, current build behavior and release assets.

## Constraints
No proxy to the old player, fake playback, hard-coded test outcomes, skipped
failure cases, or counting unsupported features as working. A Blood DLL import
does not pass static linking. Keep GUI outside Blood. Preserve upstream assembly.
Visible tests fail closed when a second monitor is unavailable.

## Integrations
Local only. Blood, Rust MSVC, Windows SDK, LLVM and codec libraries. No upload,
release or publication.

## Concurrency
One evaluation. Up to six workers per user. Main owns integration and UI testing.

## Termination
One candidate after baseline. Iterate with focused checks within this candidate.
Track any remaining scope honestly and leave the existing goal active until met.

## Bootstrap
Install the Windows Blood toolchain and use the repository Rust toolchain.
