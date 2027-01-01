# Experimental Blood port

Candidate 001 is still open. The migration log records assignments and their evidence. An individual module test does not establish player parity.

## 2026-12-30, first integration pass

- Built the original MPC-REDUX 0.1.31 executable from the current checkout with the default build command. Workspace tests passed 226 cases, with three ignored by their existing test definitions.
- Captured the first combined Blood source snapshot in the local verification cache. All 872 native tests ran and passed, check passed and lint reported zero findings. LLVM found all 1,005 declared backend symbols in the static archive.
- Reproduced a Windows fixture runner error caused by joining two FFmpeg installation paths. With a single pinned FFmpeg pair the combined run passed 667 of 670. The remaining problems were a WavPack seek mismatch, an unconfigured scratch directory and a wide integer shift in a Matroska fixture.
- After corrections, 687 of 687 software tests passed. The binary hash begins with 2346ED2D78E1. Tests include ignored-by-default fixtures, the real playback queue and generated media. The area filters cover all 687 listed cases. Later edits require a fresh combined run.
- Independently checked timed ICY titles during pause and reopen, cross-cell DVD highlights and rejection of an invalid predecessor cell, FLIC seek recovery and WavPack output. Exact output matters for the audio tests. DVD continuation tests derive packets from an authored fixture.

## 2026-12-30, linked playback and capture

- The hardware-enabled run of the same 687-test binary passed every test. H.264 hardware and delayed-frame handover checks passed. Some other streams required software decoding. The monitor guard found no active secondary display, so visible checks have not run on this build.
- A second Blood snapshot passed 880 native tests with clean check and lint. Its COFF archive defines all 1,016 functions declared by its generated header.
- On linked binary 6433155DF9E5, Matroska key-block validation and cue fallback, the indexed MP4 AAC seek matrix and cross-cell DVD stepping passed. Three of 20 focused tests failed. The local copy control used the raw CD extension and two HTTP fixtures observed early socket closure.
- On linked binary 58B8E23FD169 the corrected control uses a synthetic WAV. All 20 targeted tests passed, including decoder reads and seeks over loopback, UDP capture, capture edits and recording locks, WavPack, IMA4 and FLAC. The HTTP and subtitle encoding tests then passed 60 times across ten consecutive runs. Tests use isolated profiles.
- The live source tree changed during three links. The release guard withheld staging. A separate build uses a frozen source set so that workers can continue without invalidating the player.

- On the same binary 58B8E23FD169, all 711 tests passed in software and all 711 passed again in hardware-enabled mode. H.264 hardware and software recovery tests passed. Both runs included the ignored-by-default tests. A separate area filter audit found seven omitted HTTP cases, tracked in 407.

## 2026-12-30, player builds and source identity

- Snapshot B staged an experimental 0.1.31 player with seven FFmpeg DLLs and no Blood or legacy backend DLL imports. The headless CLI checks covered copy, cleanup after failure and MKV, DSM and WAV output. Snapshot B also passed all 108 settings checks.
- Binary CF0C023A0FD8 passed all 718 linked tests twice, once with hardware decoding disabled and once with it enabled. These runs included the long AAC cancellation fixtures, VobSub pair exports, display selection and restoration without a physical mode switch, and the capture-file checks. The test selection audit covered every listed case and rejected four malformed or incomplete lists.
- The shared checkout advanced to 0.1.32. The default build succeeded and 228 workspace tests passed, with three ignored. A copied Cargo target and a reused Blood database could each reference an older checkout. Snapshot E reported the previous workspace, so its counts are excluded. Action 416 covers the build path and cache guard.
- The isolated 0.1.32 snapshot I passed 903 native tests with clean check and lint. The archive defines all 1,066 declarations. Linked binary 86950FA15A16 lists 732 tests across 68 filters. Focused checks passed for queue transitions, HTTP range validation, tuner channel profiles, trimmed Blu-ray and DVD stepping and synthetic display selection. The software decode area passed 236 of 238. Two regressions in Matroska tag preservation and DSM remux admission are assigned to action 412.

## 2026-12-30, corrected 0.1.32 snapshot

- Snapshot I reproduced the same two remux regressions in the full hardware-enabled run. After narrowing the metadata guards, snapshot J passed 242 software decode checks and 80 accelerated decode checks. The original round-trip expectations remain in place.
- Snapshot J passed 904 native Blood tests with no skipped cases, clean check and lint, and all 1,068 declared exports in the static library. The source manifest still matched all 1,212 files after the builds. The independent two-workspace test rejected a compiler store associated with the wrong root.
- Linked binary 5E43A8D29511 passed 740 of 740 in each mode, including ignored-by-default fixtures. All 68 filter patterns together cover the listed tests. The other software area runs passed 122 transport, 108 playlist, 67 subtitle, 26 audio, 63 video and 111 settings checks. Area names can overlap.
- The staged 0.1.32 executable A804CF1E9A3D is marked experimental. Its import check, original input integrity, file copy, MKV, DSM and WAVE remux checks and failure cleanup passed. Some streams used software fallback with hardware acceleration enabled. The secondary display was still unavailable, so these results exclude visible acceptance.

## 2026-12-30, authored discs and remux

- Snapshot K passed 918 native tests, clean check and lint, all 1,100 archive declarations, 245 software decode tests and 80 accelerated checks. A further 147 linked tests exercised new A/B marks, DVD menu state, playlist storage, program changes and other controls. Eight disc boundary tests passed on all five repeats. They use authored fixtures and cover broken continuity as well as successful crossings.
- The staged J remuxer copied ordinary H.264/PCM, FFV1/PCM and H.264/AAC Matroska files with identical decoded streams, but its H.264 DSM output failed to reopen for Matroska remux. Action 420 fixed conversion of Annex B packets and parameter sets. The staged L executable 782E6F582088 passed the same DSM round trip with matching video and audio. All 1,113 archive symbols were present in the release build and its PDB. The 1,227 source file hashes matched after staging.
- On L, 923 native Blood tests passed with clean check and lint. The standard decode runner initially failed one of 249 cases because a new test required two extra environment variables. Supplying the generated fixture let the complete 762-case software run pass. A fresh run with self-generation is required before marking the test dependency resolved.
- The independent audio remux probe preserved all 26 inputs. All 22 WAV, RF64, AU and AIFF samples produced matching decoded audio, rates, layouts and channel counts. Four CAF inputs had no direct packet index and failed without output. CAF is outside the native AudioSplitter list checked here.
- A second probe covered two Matroska creation modes and three font MIME types. All four font-free controls passed. The 12 font-bearing routes failed because the rendering validator excludes composite and variable fonts. Action 425 splits copy validation from rendering. A font copied as a byte resource must still pass the stricter rendering checks before display.

## 2026-12-30, self-contained remux fixtures

- Snapshot M contains 1,232 hashed input files. The ordinary software decode run passed 250 of 251 tests with no extra fixture paths. Generated H.264 with PCM passed the DSM and Matroska round trip. The new real-font test stopped on the restriction against unmapped Matroska tags when producing DSM. Action 425 owns that conversion.
- The linked binary beginning F53A0D23D975 lists 767 tests. The area check accounted for all 767 and rejected a missing, duplicate, malformed and unassigned test. All 38 selected container and copy validation tests passed with the correct Cargo manifest directory. The separate nested-playlist fixture exposed a difference in Windows path separators, reported to action 426.
- The live build withheld staging after three source changes during compilation. The existing default player and the verified isolated Blood release remain available. An executable from that interrupted build is ineligible for acceptance.

## 2026-12-30, static linkage and media comparisons

- Snapshot N ran 933 native Blood tests with no failures, refusals or lint findings. All 1,148 declarations matched archive symbols. The audio, playlist, video and settings areas passed 26, 113, 65 and 119 tests respectively. Those areas overlap. In a separate run the linked player code passed 82 disc, broadcast and streaming checks. Snapshot O passed 126 transport tests including a later revision of fragmented DVD menu subtitles.
- A second default build exhausted the MSVC linker heap while both releases were compiling. The default build passed independently with one job and a 64-bit tool host. The workspace passed 228 tests with three existing ignored tests. The staged default player reports 0.1.32.
- Snapshot P compiled with 942 of 942 Blood tests passing and no lint findings. All 1,165 export names matched both the archive and release PDB. The staged executable reports MPC-REDUX Blood (experimental) 0.1.32. All 1,248 input hashes matched after the build. The standard CLI suite, 14 staged copy/remux cases, 12 real font conversions and four matching controls passed.
- The extended matrix checked 24 generated conversions. All 12 Matroska outputs preserved the checked tags and packet fingerprints. Nine DSM conversions restored packet hashes, presentation times, durations and flags, but changed an unspecified video language to English. The DSM route refused three cases without output (comment metadata, artist metadata and B frames). The older isolated release silently lost comment and artist tags. Source files remained intact.
- Snapshot P passed 252 of 253 software decode cases. The remaining test caught acceptance of a Tags element containing only padding. The fix must retain this rejection test. Both the correction and language handling need verification on a later snapshot.

## Local evidence

| Check | Log or artifact |
| --- | --- |
| Native workspace and release | .cache/blood-eval/legacy/workspace.log and native.log |
| Static archive | .cache/blood-resume/verify-a/verify.log and out/redux_blood.lib |
| Initial combined failures | .cache/blood-baseline-corrected.log |
| Combined 711-case runs | .cache/blood-full-c.log and .cache/blood-full-c-hw.log |
| Software tests | .cache/blood-first-687.log |
| Hardware-enabled tests | .cache/blood-first-687-hw.log |
| Focused checks | .cache/blood-active-links-1.log and .cache/blood-disc-rerun.log |
| Second archive | .cache/blood-resume/verify-b/verify.log and abi.log |
| Linked playback | .cache/blood-integrate-1.log, .cache/blood-linked-b.log and .cache/blood-linked-c.log |
| Loopback and encoding repeats | .cache/blood-http-soak-c-1.log through .cache/blood-http-soak-c-10.log |
| Release snapshot | .cache/blood-resume/player-b.sha256 and .cache/blood-resume/player-b.log |
| Release CLI and imports | .cache/blood-resume/cli-b.log and cli-b.log.imports |
| Combined 718-case runs | .cache/blood-full-f.log and .cache/blood-full-f-hw.log |
| 0.1.32 compiler, symbols and area tests | .cache/blood-resume/player-i/.cache/blood-eval/ |
| 0.1.32 linked checks | .cache/blood-linked-i.log and .cache/blood-linked-i2.log |
| Corrected 0.1.32 source and component logs | .cache/blood-resume/player-j.sha256 and player-j/.cache/blood-eval/ |
| Corrected 0.1.32 full runs | .cache/blood-full-j.log and .cache/blood-full-j-hw.log |
| Source identity and headless player | .cache/blood-resume/identity-live.log and cli-j.log |
| Disc checks | .cache/blood-linked-k.log and .cache/blood-disc-soak-k-1.log through -5.log |
| Filter, tuner and library checks | .cache/blood-linked-l.log and .cache/blood-full-l.log |
| Staged remux comparisons | .cache/blood-resume/player-j-matrix-kko1zygj/matrix.json and player-l-matrix-0536s59p/matrix.json |
| PCM and font fixtures | .cache/blood-resume/player-j-wave-sisf17og/wave-matrix.json and player-j-fonts-i28_ku_9/ |
| Playlist, filters, scheduling and disc navigation | .cache/blood-linked-n.log, .cache/blood-nav-n.log and .cache/blood-joins-o.log |
| Default recovery | .cache/blood-resume/native-parallel/ and default-serial-legacy.log |
| Experimental link and decode | .cache/blood-resume/player-p.sha256 and player-p/.cache/blood-eval/ |
| Packet and metadata comparisons | .cache/blood-resume/player-l-metadata-ijrdd284/report.json and player-p-metadata-n8vkxa66/report.json |
| Staged remux and fonts | .cache/blood-resume/remux-p.log and player-p-fonts-4mjs2mdb/ |

## Open verification

- Check byte-preserving font and tag handling, full schedule integration, audio offset state, subtitle packet continuation and shader decisions on a combined build.
- Visible player tests require a connected secondary display. The previous monitor check found none.
- Track feature gaps and unsupported cases separately from passing regression tests. Hardware acceleration depends on the codec, format and device.

## 2026-12-30, stop requested

The user asked to finish the six assigned actions and stop. No further
work was assigned. Candidate 001 remains experimental and incomplete.

- The default build produced MPC-REDUX 0.1.32. Its compatibility run passed
  228 tests with three existing ignores.
- Snapshot Q passed all 54 selected checks for input, playlists, scheduled
  recording identity, embedded fonts and remux. The rerun of the full
  software suite after disk recovery passed 788 of 789. The remaining DVD
  LPCM reference mismatch belongs to action 443. Evidence is in
  .cache/blood-linked-q.log and .cache/blood-retry-q.log.
- Snapshot R changed while copying mux_dsm.rs. Its test build also stopped
  on a concurrent tuner test import. It cannot establish combined parity.
  The diagnostic is in .cache/blood-resume/player-r-software-list.log.
- The Blood cache migration verified 49,161 files and 10,289,169,037 bytes
  before removing the duplicate. Local evidence is under
  .cache/blood-resume/cache-migration. The old location is a directory
  junction. Scratch files now use the checkout's .temp folder.
- No visible player test was run on the primary display. A secondary
  display was unavailable. No full acceptance result is claimed.

### Final stop at 08:52 UTC

All six workers returned completed results and stopped. The goal was
paused at the user's request. No further actions or usage checks are queued.
The worker reports are in log entries 435, 439 and 443 through 446.

The workers reported passing focused checks for DVD menu transitions,
selected-service capture, DVD LPCM continuation and seeking, remux language
tags, WPL/XSPF import and the recording coordinator. The repaired DVD
fixture passed in the worker's targeted run. These reports await a fresh
combined run. Live scheduled recording remains disabled, physical capture
was untested, and DVD menu support covers a subset of the virtual machine.

The root release build detected source changes across three compilation
attempts and declined to stage new output. The existing experimental
player stayed at 0.1.30. The log is .cache/blood-resume/root-r.log.

## 2027-01-01, combined 0.1.33 build

The checkout resumed at 262d0e8d with the earlier experimental source present. The old compiled player, local evidence cache and FFmpeg installation were absent. The retained source is still candidate 001.

- The initial snapshot contains 1,262 inputs. Only two Python test utilities changed before staging. All build inputs matched. The first staging attempt compiled successfully but could not copy the cached FFmpeg DLLs. Restoring ordinary files with the pinned bytes let the normal build stage MPC-REDUX Blood (experimental) 0.1.33. Executable SHA-256 is 06FCE6461D337B9721828932CD233A7CD1DD21089ACFECB2E7C162BBE03BC931.
- All 956 native Blood tests executed with zero skips and refusals. Check and lint passed. All 1,180 declared exports matched the static archive and the release PDB. The executable imports FFmpeg libraries and no Blood or MPC-BE DLL.
- The copy and remux CLI tests passed alongside all 14 format comparisons. In an additional 18 direct and DSM round trips, explicit undefined, omitted and named languages retained their original presence and values on both tracks. Packet hashes, flags, timing and stream properties matched. The six omission cases are part of those 18 comparisons.
- The 68 area filters account for all 811 linked cases. Software passed 810. DVD LPCM now matches its sample reference. The two-program capture fixture required REDUX_TEST_TMP and passed when supplied. Action 447 owns removing that setup dependency. An initial hardware-enabled attempt encountered WinError 1450 when starting the FFmpeg tools. These results are kept separate from subsequent retries.
- No secondary monitor was available. Assembly and upstream sources matched HEAD. The recorded file inventory spans 138 tracked assembly and include files.

Local logs, hashes, reports and source manifests are under .cache/blood-jan01. The first release predates implementation actions 447 through 451 and 453.

## Independent checks on merge03

The initial 811-case suite passed in software and with hardware decoding requested after the runner supplied a scratch override. The H.264 test checks that the decoder really uses hardware for all 60 frames in the accelerated run. MPEG-2 fixtures can fall back to software.

The next snapshot with the tuner default passed 813 of 814 cases when the harness mistakenly provided an empty override. With the override removed completely, the two-program test passed. A further snapshot combined filter state, E-AC3 batching, MicroDVD and SAMI cue work, indexed seek policy and DVD path settings. All 816 tests passed both in software and hardware-enabled configurations, with no ignored or filtered tests and no scratch override. The list and binary hashes are recorded in .cache/blood-jan01/merge03-*. The coverage tool accounts for all 816 tests. Four invalid lists were independently rejected for missing, malformed, duplicated or unassigned cases.

The default workspace passed 231 tests with three existing ignores. A RAR executable from the first PATH entry would not launch. The passing run used the installed console tool under Program Files with the same test and source.

The cache helper in action 455 needs a correction. It passed the synthetic checks and all 217 cold and warm extracted files, then disagreed on all 21 original driver-managed sparse files. Normal reads matched every expected SHA-256. The comparison is in .cache/blood-jan01/455-real-hashes.json. These files have a metadata tag and no link target.

## 2027-01-01, paused after action 460

All six current assignments finished. The user requested no new agents and a stop. The goal was paused at 03:14 UTC and the unfinished native rebuild was stopped before staging. No work or usage checks are scheduled. The shared checkout contains later focused changes than both the staged executable and the last combined suite. The workspace temporary directory is empty and private compiler databases were removed.

See the [handoff and estimated progress](HANDOFF-2027-01-01.md) for the scope of the completed checks, remaining work, SDK cache issue and archived draft. The full port remains incomplete.

## First checks after action 460

Snapshot base04 incorporated the six prior worker handoffs. It had 1,280 identical source inputs. Its linked binary identified by 6440653FE8BEA7BC9507F5C3EF608BE3E8CDB14ABFE5F2BF7FCAFBB39829C74C passed 825 tests with hardware disabled and the same 825 with hardware requested. None were ignored or filtered. The 68 area selectors covered the actual test list. This snapshot predates the raw-plane and renderer changes.

The existing 0.1.33 Blood release passed the original unmodified visible smoke test on a 2560 by 1440 non-primary display. The final isolated run checked red and blue pixels, motion, pause, resume, DVD menu highlight, click and playback. Earlier attempts encountered an obscured window and then a missing DVD fixture in the temporary input copy. The fixture was included for the passing run. The earlier executable is not a test of new renderer changes.

## 2027-01-01, high-priority media work

The user prioritized decoding, presentation, audio output, readers and demux. The active limit is three agents including the half-hour reader. The dedicated MPC Video Renderer reference is tag 0.11.1 at commit 6be828bfc415aa72286862e6e262eb652abd9a53. The original .ax and assembly remain unmodified.

Action 463 repaired logical SDK reads and the checkout identity regression. The real 21 tagged files matched the pinned reference, but the operating system still could not execute the cached programs. Action 464 now verifies executable readiness. The coordinator confirmed two consecutive resolutions used the same working recovery and verified 217 pinned files and both CLI tools on each pass.

Snapshot decoder05 passed 112 selected tests each with software and D3D11VA requested, including active raw frame and audio tests. Release06 has 1,283 matched source inputs, no original backend dynamic import, and 1,228 matching Blood exports in the header, static archive and final PDB. The isolated 0.1.33 player hash is B571178B7EF9C0665964EA5304DA1EC0C711F2493627013685613EC8F746FF11. It passed the lossless copy checks, 14 remux cases and secondary-display motion, pause, resume and DVD menu selection. These builds predate the new HDR renderer.

An independent D3D11 WARP check compiled the original metadata-aware MPCVR PQ and HLG pixel shaders with 125 nit SDR white and 1,000 nit content peak. The 24 sampled test patches came from verified lossless YUV420p10 HEVC fixtures. The original staged Blood player was within three RGB levels on 6 of 24 PQ and 2 of 24 HLG patches. Keep this control distinct from the renderer worker's own offscreen checks. Evidence is under .cache/blood-jan01b.

## 2027-01-01, renderer and playback integration

The native workspace passed 231 tests with three existing ignores. The clean native build finished. Each of 503 selected native build inputs matched the checkout. MPC-REDUX 0.1.33 was copied to target/player and all five staged files were verified. Its executable SHA-256 is E664580668FBDAE6B0C47BEF87834F6C969BBEE4D08B2FFB6FA21179D8256125.

An independent test checked the four first frames and a rewind of the original 3840 by 2160 HEVC sample. Both software planar 10-bit and hardware P010 matched all decoded bytes, timestamps, co-siting and MaxCLL 1051. This stream went through the fallback Matroska reader. Six synthetic controls isolate the missing HEVC parameter sets. Details and repeatable tests are recorded in action 467.

Release render07 matched all 24 physical PQ patches but produced exit code 0x87A on close. A debugger identified DXGI teardown from the thread-local cache at loader shutdown. Release render08 (F781392E55AED5D981B2B6846D9B80EC7FD2657B8C5408631F310D138A75F657) released the devices before teardown. Both physical 24-patch comparisons passed within one RGB level per channel, closed normally and the debugger no longer saw the exception. All 1,238 static exports, the CLI tests and the 14 remux controls passed. The silent 24 fps 1080p motion control still stalled on HDR. The identical compressed stream retagged as SDR played at its intended rate. Decoder output measured 109 ms per PQ picture and 175 ms per HLG picture versus 11 ms for the SDR HEVC control. The worker is eliminating duplicate CPU conversion before presentation.

The merged snapshot joined09 passed 847 cases with software and again with hardware enabled. This includes silent Windows endpoint checks and 64-bit sparse file comparisons. A real fallback format switch and exclusive receiver output are still open. The new probes have uncovered important additional issues beyond the enumerated suite. No result is claimed for the full integrated experiment.

## Joined renderer, reader and PCM results

Both joined09 configurations passed 847 linked cases with no skipped tests or fixture overrides. All 1,002 native Blood tests ran and passed. Check and lint were clean and all 1,240 expected exports were present in the static archive. These checks include sparse MP4/MKV boundaries, real silent PCM and WASAPI events, queue replay prevention and generated HEVC rendering. They predate the 468 phase-aligned seeking changes and the pending fast HDR path.

All 32 continuous stereo outputs matched the FFmpeg reference exactly on the active reader. With action 468, the strict seek-suffix probe improved from seven to 20 passing files. The 12 unmatched cases include ALAC, MP3, AC-3, Vorbis, Opus and 96 kHz AAC. The 22 video plane comparisons still matched through the actual media opener. Physical SDR playback advanced at 24 frames per second. The HEVC control with SDR metadata also advanced correctly. A fix for HDR frame starvation needs release confirmation before replacing the normal staged player.

The physical secondary display remains the preferred test target. The user has now permitted either display, and the tests are silent. No VM tests are pending.

## 2027-01-01, playback throughput and reader coverage

The original 1080p HDR path decoded frames in order but its extra CPU color conversion took about 109 ms per PQ and 175 ms per HLG frame in the diagnostic. The presentation clock discarded late pictures. The lazy renderer route moved the actual supported conversion off that duplicate path without dropping capture or fallback pixels.

The opt-in stage now contains the verified render10 binary, SHA-256 EE3FB35237C4BDA76CC835493B260511E83091A6CD0EEE303E9ED1CCFA88A22E. The native player remains separate. The 1,292 source inputs matched at release. All 1,007 native Blood tests passed with no skips or refusals and 1,245 declarations matched the archive and release PDB. Linked tests passed 854 of 854 under both software and hardware settings. The original silent motion, pause, resume and DVD menu smoke test passed on the secondary monitor. Both PQ and HLG charts matched 24 of 24 reference patches within one RGB level after the window settled. Immediate sampling during startup gave differing first and second readings. The five-second 1080p controlled runs observed 120 SDR, 122 PQ and 121 HLG picture indices. A 1440p PQ run observed 118. The 2160p PQ control still stayed at frame zero and the 2160p SDR control stalled after 10 distinct readings. This is not 4K playback acceptance.

The validation11 diagnostic subsequently verified all six generated full and in-band HEVC files through the direct reader, with 2, 4 and 56 tracks. The real 4K sample used the Blood reader in software and D3D11, with exact output compared over the first four frames and after rewind. All 32 continuous PCM files matched, as did 24 full seek matrices. Action 472 is investigating compressed seek fidelity, including an exact 500 ms E-AC3 failure in a new fixture that is retained. A separate strict 44-case file set passed 29 direct-reader comparisons, with 12 library fallbacks plus three first-PTS differences. Source updates after render10 need their own release verification.

## 2027-01-01, exact E-AC3 replay and the WASAPI mix path

The three previously failing 500 ms cases all passed in seekafter13 after action 472. Both software and hardware modes passed all seven HEVC Matroska tests in isolation, with all 56 tracks and 1,447 video packets on the original 4K sample. The non-silent multitrack regression passed separately. The first 1,297-file release snapshot after these fixes is render16. The complete software run passed 864 of 864. Native Blood ran 1,016 cases without failures or skips and reported no lint findings. All 1,248 declared symbols are present in the archive and linked PDB. The 14 remux cases, the release CLI and the physical secondary-monitor motion, pause, resume and DVD interaction checks passed. The hardware configuration still needs its final suite result.

In a private diagnostic we substituted an unsupported 8 kHz A-law request solely to exercise the real fallback. The default shared WASAPI device negotiated 48 kHz stereo float32, drained 480 frames of digital silence and reset twice in each mode. No audio settings were changed. The ordinary first request in the product is unmodified.

The new 180-second seek test verifies exact pictures, audio and timestamps at nine targets and interrupts active replay. The admitted HEVC and AVC streams passed. The 179.5-second seek took roughly 80 ms here. Four Main Profile encodings used the fallback reader and failed the direct-route check. See archive/467-output-probes for the two independent probes, including their failed controls. These diagnostics are outside the ten-area evaluation.

## 2027-01-01, verified experimental stage and MPEG-TS controls

Render16 also passed the full hardware configuration, 864 of 864 with no skipped cases. All 70 staged files were verified, including the experimental executable at target/player-blood/MPC-REDUX-Blood.exe with SHA-256 D2380B3445594025E8F3E0D24C3860072EC0B08650A08C803BAD237408D3422B. The default native stage remains unchanged. Both the isolated release and the root stage passed on-screen video, pause, resume, menu highlight, activation and title playback. Each of the PQ and HLG panel runs matched all 24 patches within one RGB level. A new 2160p HLG control with all 312 source markers independently decoded still showed a single frame over five seconds on the actual display. After three failed motion repairs the dedicated worker released the affected files for escalation. The separate prototypes have not been published.

After the stage, three previously rejected AVC transport controls moved to the active reader. The coordinator reproduced all six TS tests including the damaged-packet rejection. Initial frames, PCM, timestamps and rewind matched for the three new cases. The strict container comparison improved from 29/44 to 32/44. A separate random-seek check exercised 44 software routes plus 28 hardware routes. Exact decoded pictures and timestamps were observed on 71 of the 72 runs, including all 28 hardware cases. Only 58 passed the combined requirements including the native reader. One MPEG-4 AVI control has no FFprobe timestamp on its final picture and the reference sequence is not monotonic. That case remains unresolved.

## Integrated result and the 4K physical trials

Candidate 001 scored 8/10 on the unmodified evaluator. The exact area counts and failure evidence are in log/001-experiment-player.md. The single integrated score is final for that snapshot. After a fresh private compiler database, both static archives had the same 1,249 exported names, all six link sentinels and a matching executable symbol set. The other failed area is being addressed by action 475. An additional 39-target packet check reproduced 20 failed matches on the original code. The PCM and encoded outputs are separate contracts.

A frozen release with the first private 4K overlap patch passed the 24-patch HLG and PQ checks within one RGB level, but did not pass the sustained 4K motion gate reliably. The first hardware-requested run saw a single PQ frame and 96 HLG codes during five seconds. A repeat saw 111 PQ and 113 HLG codes. The 4K BT.709 control stalled both times. Software 4K PQ and HLG also stalled. At 1080p and 1440p the probes observed 122 and 121 different PQ picture indices in five seconds. No version of that preliminary patch is staged.

## Repaired audio release, 1 January 2027

The 0.1.33 experimental stage now uses candidate24, SHA-256 D902BCCBA5F0FEB9DC7147AA19B198D198005B5F8C63DC75C34E7E175CB72A75. All 877 software tests, 99 hardware decode cases, 1,021 native tests and 1,254 linked exports checked out. The CLI and all 14 remux controls, video motion, pause, resume, DVD interaction and both color charts passed. The native default is unchanged.

The 48 kHz encoded path passed the original failed case and 39/39 coded packet seeks. All 768 graph-trimmed PCM comparisons matched. The source later added a duplicate-frame guard and plain subtitle attributes. The guarded source repeated the 39 and 768 checks and passed 60 linked cases. These later edits have not been staged. The 4K patches are retained with measurements in archive/474-renderer-checkpoints. They have not been merged. The original 8/10 score is unchanged.
Main port stopped on 1 January 2027 at 07:15 UTC with 49% of weekly usage remaining. Only the dedicated renderer worker was left active under the user exception. No further checks are pending. See [the handoff](HANDOFF-2027-01-01-0715.md).

## Renderer closeout at 07:31 UTC

All delegated work has ended. The main port remains stopped at the 49% weekly checkpoint. No more usage checks are pending. The [renderer report](archive/461-renderer.md) records partial parity.

The worker's logs show 37 of 37 subtitle, compositor and still-image checks passed on the final private group. It also reported 5 of 5 shared Blood compositor tests passed, with clean check and lint. Custom outline and shadow values are integrated into the source. Explicit values equal to the saved legacy defaults still cannot be distinguished from defaults. These edits did not replace either staged executable.

The [borrowed-plane experiment](archive/461-borrowed-planes-unmerged.patch) is archived and unmerged. It preserved full-resolution pixels, including the forced CPU fallback. In the headless 4K trace, the position stayed at 1,417 ms between the 1.926 s and 2.927 s observations. The run reported 46 frames rendered and 48 dropped by 3.928 s. The 36-frame test floor passed, but sustained 24 fps did not. The next design needs a Windows GPU presentation path that preserves overlay order, capture, input, resizing and device lifetime. Vblank timing and external subtitle-provider behavior are also incomplete.

The local archive at .cache/blood-jan01b/461-renderer-evidence.zip contains the private source snapshots, controls and all 35 worker logs. Its 4,256 entries were verified byte for byte before cleanup. The SHA-256 is 716b4723c73c789ed2ec5b355e725c491f8f454ad7065299a122753359519cf9. Original scratch paths in the reports are historical.
