# MPC-BE GUI migration
## Mode
One implementation experiment, plus the unmodified baseline. Use a software factory with independent feature checks and an integrated acceptance run.
## Goal
Windows x64 English GPUI player with a statically linked MPC-BE 1.9.3 backend, native subtitles, original settings and shortcuts except Enter fullscreen, custom vendored GPUiKit controls, original monochrome SVGs, supplied design and rqbit streaming.
## Metric
Maximize the number of passing functional test areas (0 to 8, exact). Reject a candidate scoring 0. A positive score alone cannot establish native or visual parity.
## Eval
pwsh -NoProfile -File scripts/evaluate.ps1
Parse the single integer on stdout. Timeout 3600 seconds.
## Scope
New Rust code, native adapter, build automation, documentation and checks. Keep supplied native source and artwork as references. Prepare the native build outside the original archive.
## Constraints
No replacing native playback, downloaded icon packs, fake progress, ignored or vacuous tests, or weakened checks. Verify linked playback, rendering, shortcuts, settings and streaming independently before claiming parity.
## Integrations
Local Cargo and MSBuild. No publication.
## Concurrency
One evaluation at a time. Up to six workers per user. Astra 6.3 for UI and Terra 6.1 high for non-UI.
## Termination
One candidate after baseline. Iterate with focused checks inside that candidate and commit by feature.
## Bootstrap
Install Rust MSVC and native dependencies described in the supplied Compilation guide. Use Cargo.lock.
