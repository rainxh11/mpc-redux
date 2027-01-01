# Experimental backend

## Best
Candidate 001 scored 8/10 on 1 January 2027, up from 0/10 for baseline 000 at 66e74de. See [the evaluation record](log/001-experiment-player.md).

## Status
Main work stopped at 49% weekly remaining on 1 January 2027 at 07:15 UTC. The dedicated renderer assignment ended at 07:31 UTC. All workers have stopped and 4K performance is still open. See [the handoff](HANDOFF-2027-01-01-0715.md). Preserve all assembly, including third-party optimized routines.

## Queue
1. Link Blood COFF code into the Rust UI. Reject a build with any Blood DLL import.
2. Replace the graph with independent decode and playback. Reject silent or blank
   synthetic output for a non-silent moving fixture.
3. Exercise all ten areas and the non-primary display. Reject a default build
   regression or an experimental launch on the primary display during testing.

## Recent
The Windows 0.0.25 compiler rejects direct staticlib. The cdylib code generation
path emits Windows objects. Verify an archive made from those objects.

## Concurrency update

On 2026-12-29 the user explicitly increased the ceiling to 12 concurrent workers
and requested 12 additional agents. Dispatch the new workers in batches as
earlier workers finish. This supersedes the initial six-worker limit. All other
constraints, the single candidate, metric and the evaluator are unchanged.

At 01:31 UTC the user raised the active worker limit to 30. Keep a single
candidate and use the additional capacity for independent backend components.

## Resumption on 2026-12-30

The active ceiling is six subagents including the usage reader. Terra 6.1 High
owns implementation with exclusive file assignments, and Terra 6.1 Low reads
weekly usage at most once every 30 minutes. Reserve a slot for that reading.
Stop at 50 percent remaining. The local check schedule lives in the ignored
cache. After three unsuccessful repairs on a problem hand it to Sol 6.1 High.
After three more hand the decision to the main thread.

Candidate 001 remains open. The checkout advanced from 0.1.31 to 0.1.32 during
the port. Prior handoffs
found on disk are marked reported. This records receipt only. Integrated
validation requires a fresh run against the combined source.

## Dependency order

1. Verify baseline workspace and software decode. Reject on any failed test.
2. Integrate ICY and DVB timing, FLIC seek reconstruction, DVD HLI replay,
   WavPack routing, Matroska cues and preview controls in 387 through 392.
   Require zero failures in their linked regression tests.
3. After playback and preview ownership is released, integrate output settings
   and cross-segment frame stepping. Check timed metadata, seek reset and
   device reopen behavior before the next codec changes.
4. Connect validated HTTP range sources, check interruption and entity changes
   on loopback, and exercise the resulting reader through the actual decoder.
   Reject on any stale byte or unexpected extra network request.
5. Check software and D3D11VA paths, verify static linkage and test both
   staged players. Keep all visible checks confined to the secondary display.

## Integration notes for the current checkout

- Use a distinct compiler database for each source tree. A database tied to an
  older checkout can return a valid archive for the wrong code. Action 416
  rejects that condition and tests two distinct sets of exports. Keep the
  pinned FFmpeg DLLs and both matching CLI tools on the test path.
- Keep filter counts separate from whole-suite results. The same case can
  appear in several functional areas. Run the coverage check against the
  actual test executable and include ignored-by-default media fixtures.
- Actions 417 through 420 cover DVD highlight replay, title-clock A/B loops,
  DVB scheduling and Matroska packet policy. After 418 releases playback
  and pipeline, pass the typed station fallback through scheduled events.
  Keep the normal ICY header limits intact.
- Prioritize moving active non-UI logic out of Rust. Remaining candidates
  include library changes, processing filter settings, metadata and shader
  state, configured versus effective audio delay and playlist recursion.
  Keep file and device operations in their platform adapters where needed.

## Temporary files and cache relocation

- From 30 December 2026, put temporary files in the checkout's ignored
  `.temp` directory. Use a private action directory for TEMP, TMP, TMPDIR,
  isolated Cargo targets, generated fixtures and test profiles. Remove
  disposable files when finished, after verifying paths and checking for
  junctions. Keep source drafts and the migration evidence.
- On this host the original local Blood folder is a junction to D:\.blood.
  Set BLOOD_CACHE_DIR to D:\.blood\cache in the build process. The compiler
  rejects the junction path for some object-cache operations. Setting an
  empty cache also hides the offline FLAC package receipt.
- Blood rejects a database inside the checkout. Give each source root a
  distinct private BLOOD_DB under D:\.blood and remove it after the last
  compiler process exits. Preserve the shared cache. Leave system-wide
  environment variables unchanged.

## Resumed on 2027-01-01

The thread goal was reactivated. Keep the same candidate and six-agent ceiling, including the half-hour usage reader. The working checkout now builds 0.1.33. The historical local .cache folder was removed between runs. Preserve working source and durable worker handoffs in autoresearch/blood/archive. New integration evidence goes under .cache/blood-jan01.

The cache junction remains in place. The locked official FLAC dependency was fetched with blood pkg fetch. Use separate D:\.blood\mpc-redux-jan01 databases per source tree. Disposable builds and generated media belong in .temp. The pinned SDK is generated by scripts/blood-codecs.ps1. Some files on D: were automatically converted to sparse reparse files after extraction. Hash reads succeeded but loading the SDK executables failed with WinError 1450. Rewriting the same verified cached bytes into ordinary files restored execution. Do not alter the system-wide filesystem settings.

Next checks for this candidate require zero mismatches in seek, playlist, subtitle, remux, filter and audio behavior. Preserve runner coverage of every linked test. Confirm that the scheduled tuner reader cannot silently publish the wrong service and recover an interrupted commit without overwriting anything. Keep live scheduling gated until these checks succeed. No visible testing without a secondary display.

## 2027-01-01, paused after action 460

All six current assignments finished. The user requested no new agents and a stop. The goal was paused at 03:14 UTC and the unfinished native rebuild was stopped before staging. No work or usage checks are scheduled. The shared checkout contains later focused changes than both the staged executable and the last combined suite. The workspace temporary directory is empty and private compiler databases were removed.

See the [handoff and estimated progress](HANDOFF-2027-01-01.md) for the scope of the completed checks, remaining work, SDK cache issue and archived draft. The full port remains incomplete.

## Resumed on 2027-01-01 at 04:10 UTC

Use the existing experimental candidate. The user reduced the ceiling to three active agents including any quota reader. Prioritize video and audio decoding, rendering, output, file reading and demux. The user asked that the dedicated MPC Video Renderer worker continue through completion. Preserve all assembly and the native build. Do not publish.

Check the weekly remaining amount no more often than every 30 minutes through Terra 6.1 Low. Stop below 50 percent and preserve a handoff. The user requested a T3 schedule. In this persistent session no recurring automation was created. Keep the checks in the active session. The first new reading was 88 percent remaining at 04:11:17 UTC.

The user requested removal of the temporary QEMU guest after making a physical secondary display available. QEMU, its copied OS and overlays were removed. Never launch a visible player on the primary display. Reconfirm the non-primary display for each launch. Work scratch stays under .temp and separate Blood databases under D:\.blood\mpc-redux-jan01b. Active evidence lives under .cache/blood-jan01b.

## January 1 second session, compressed audio and display verification

Keep seek output and playback output separate. On the fully integrated audio revision the 32 files times 24 seek positions all produced the expected PCM after graph trimming. The two MP3 decoder-only 1 ms cases intentionally keep 48 frames from before the request. The existing tests require that preroll. A near-start coalescing step prevents a rounded first timestamp from causing a one-frame presentation offset. Preserve exact samples and lengths and use the serial interruption checks for long compressed replay. On this host 179.5 s of E-AC3 replay took about 80 ms in the 180-second controls. Cost grows with duration.

Use the motion marker probe after making color changes. Matching 24 of 24 HLG and PQ patches is compatible with showing only frame zero at 4K. The original blank or stalled stream cannot be accepted on the strength of pixel accuracy. The independently verified readback probes and guard conditions are preserved in archive/467-output-probes. Use the current handoff to distinguish integrated source, staged binaries and private work.
