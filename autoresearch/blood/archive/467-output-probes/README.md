# Independent decoder and display checks

These are coordinator checks for candidate 001. They do not modify the shipping player or the frozen runner. Do not count extra harness functions toward the number of product tests.

## Raw frame matrix

1. Use a private copy of the sources in the checkout's .temp directory. Set REDUX_FFMPEG, REDUX_TEST_FFMPEG, REDUX_TEST_FFPROBE and PATH to the pinned SDK. Use a distinct BLOOD_DB outside the checkout, and private TEMP, TMP, TMPDIR and MPC_REDUX_CONFIG_DIR under the checkout's .temp directory.
2. Copy generate-planes.py to a private empty directory and execute it with python -B. Set REDUX_VERIFY_RAW to that absolute directory. It generates 22 combinations and checks the FFV1 control bytes independently.
3. Append planes.rs to crates/blood-ui/src/decode.rs in the disposable source copy only. Set REDUX_D3D11VA to 1, refresh REDUX_BLOOD_INPUTS using that copy's scripts/blood-digest.ps1, and invoke cargo test --locked -p mpc-blood-ui --features backend --lib -- independent_matrix::raw_matrix_peer --test-threads=1 --nocapture. The matrix requires a GPU supporting both H.264 and HEVC Main 10. The January 1 run passed all 22 combinations twice, including hardware downloads and rewind.

## Display comparison

Use the original Aleksoid1978/VideoRenderer tag 0.11.1 at commit 6be828bfc415aa72286862e6e262eb652abd9a53. Place the read-only checkout at .temp/<run>/VideoRenderer-0.11.1, and copy probe.py and reference.cpp into the sibling quality directory. Build reference.exe inside quality using cl /nologo /O2 /EHsc /std:c++17 /MT /Fe:reference.exe reference.cpp d3d11.lib d3dcompiler.lib. The reference runs the original shader unchanged on a D3D11 WARP device. It passes the shader the BT.709 conversion stage expected by its correction matrix. The test uses flat patches and does not characterize chroma edges, GPU latency or physical HDR output.

Run from the project root and create .cache/blood-jan01b for results. Run python -B .temp/<run>/quality/probe.py generate --mode pq and repeat for hlg. This verifies the generated ten-bit samples and metadata before computing expected output. Only after confirming a secondary monitor, set MPC_TEST_SECONDARY=1 and run the same script with present --mode pq --exe <absolute-player-path> --name <unique-run-name>, then repeat for hlg. Only owned window pixels are sampled. A passing comparison requires all 24 patches to be within three RGB levels per channel and stable across two captures. The initial staged player matched 6 PQ and 2 HLG patches.

Remove only the verified test scratch after preserving the results.

## Additional controls

All scripts run inside a disposable workspace-local directory, on generated inputs unless explicitly using the supplied 4K sample. The extra Rust files are appended to a disposable copy of crates/blood-ui/src/decode.rs for QA only. Do not append them to shipping source. Use one compilation of each differently named module. Run test names in the relevant independent_ module serially with --nocapture and the pinned SDK. The coordinator used release-built Blood and the normal Cargo test profile for these.

- media-planes.rs runs the same mandatory comparison as planes.rs via the player media opener, and records whether the Blood reader handled each source. Use only one of these two modules per run.
- generate-audio.py creates 32 exact stereo reference cases beside itself. Set REDUX_VERIFY_AUDIO to the absolute directory. The audio-seek.rs comparison expects all samples and durations to match the continuous decoder at seeks to 1000, 1, 777 and 0 ms. It is intentionally strict. Results separate the linear output from seek preroll. The initial result was 7 of 32 full matches. After action 468, 20 of 32 matched. Linear playback passed on all files before and after that change.
- generate-matroska.py creates six HEVC cases plus per-file FFprobe packet information. The original hvcC and the version carrying parameter sets in band have identical payload hashes, frame bytes and PTS. FFprobe's first and third video DTS differ in treatment of an initial unknown value. Each variant keeps its own DTS oracle. Set REDUX_MKV_MATRIX to that directory for matroska-direct.rs. Run matroska-remux.py with absolute arguments for the player, fixture directory, report directory and a new run label.
- uhd.rs uses REDUX_UHD_INPUT and REDUX_UHD_REFERENCE. The former is the absolute read-only local 3840 by 2160 Main 10 sample. Extract its first four frames with the pinned FFmpeg to yuv420p10le.ref and p010le.ref respectively with -an -sn -dn -frames:v 4 -pix_fmt FORMAT -f rawvideo in the reference directory. The case checks byte identity after rewinding, device use, PQ metadata, chroma location, timestamp order and presence of audio. It records fallback explicitly.
- motion.py uses the same monitor check and player path rules as probe.py. Place it in the quality folder. Generate each input with generate LABEL 1080 sdr, pq or hlg. Run display LABEL 1080 MODE --exe PATH with a new label. The code for every frame of the generated stream is checked before use. A screen probe reads only the player's owned sample points and verifies unique frames and media clock progression over five seconds. Set MOTION_REFERENCE_DIR to the same absolute folder for frame-clocks.rs. The hevc709 control uses the same PQ input retagged with ffmpeg -c:v copy -bsf:v hevc_metadata=colour_primaries=1:transfer_characteristics=1:matrix_coefficients=1 -color_primaries bt709 -colorspace bt709 -color_trc bt709, preserving the compressed picture data.

## Container selection matrix

Generate the 44 two-stream samples with generate-containers.py in an empty checkout-local scratch folder. The files use testsrc2 plus deterministic low-level synthetic noise; no physical playback is necessary. The fixture builder checks all 36 source images via pinned FFmpeg and writes files.txt and metadata.json. Use CONTAINER_CONTROLS to point the Rust test at that folder. The independent_containers module in containers.rs expects 44 direct-reader matches. It compares frame bytes, decoded audio, initial audio timestamp, video presentation timestamps and track/chapter count against the same file opened through the reference decoder, for both the initial and rewind passes. A fallback reader cannot pass even if decoded bytes match. Initial result is 29/44.

The audio-presentation.rs probe reuses the audio fixtures with the real Blood graph trim applied before comparison. This controls for pre-target decoded samples that playback would discard. It also records the residual relative delay and error at the strongest nearby alignment. Its result is separate from the strict decoder boundary test.

## Live WASAPI mix fallback

Use a disposable copy of the source under the checkout's .temp folder. Prepare the pinned SDK, an independent CARGO_TARGET_DIR in .temp and a private BLOOD_DB outside the checkout. Invoke test-mix-fallback.ps1 with -Snapshot and -Workspace set to the absolute copy and project paths. The initial shared-mode request in this copy uses valid telephony A-law in place of ordinary PCM16. The probe fails if that first request succeeds. The normal fallback must then negotiate and use the physical output device's actual mix format. The rest of that path is unmodified. Only digital silence is submitted.

In mixlive14, all four fresh stream opens succeeded on the default endpoint. Both event and polling runs drained and reset twice at 48 kHz stereo float32. Each buffer started with 480 queued frames and finished with zero. The test checked zero-valued output and both guard bytes of an unaligned buffer before playback. The device reported a 4,800-frame capacity and clock frequency 384,000. This does not establish alternate-rate, exclusive, encoded-receiver or unplug coverage. Normal requests can still use the ordinary PCM16 path.

## Long compressed seek and cancellation

From a fresh folder in .temp run generate-long.py with the pinned SDK binaries in REDUX_TEST_FFMPEG and REDUX_TEST_FFPROBE. Append long-audio.rs to the end of crates/blood-ui/src/decode.rs only in a disposable source copy, then set REDUX_LONG_AUDIO to one of the generated absolute .mkv paths. Run the linked test binary with independent_long_eac3:: --nocapture --test-threads=1, repeating with each generated input. The high.mkv control uses HEVC Main 10. The others use different AVC profiles and B-frame settings.

The initial extended15 run used 1,800 pictures and 5,625 E-AC3 packets per 180-second file. All nine nonsequential targets on each admitted file matched the uninterrupted reference for five audio blocks and three pictures, including their times. Cancellation interrupted the replay. Seeking to 179.5 seconds took approximately 80 ms on this host. This replay cost grows with the seek position. The non-reordered Baseline file, four High Profile AVC variants and the HEVC file passed. The three ultrafast Main Profile AVC files with B frames used the fallback reader and therefore failed the direct-route assertion. The controls and failures are independent of the registered suite.

## Random access verification

Append container-seeks.rs in a disposable copy as with containers.rs and run independent_container_seeks::frame_suffix_after_seeking with CONTAINER_CONTROLS pointing to the same 44 generated clips. It compares complete picture suffixes after seeking to four offsets, including a backward seek and a rewind. It requires a direct reader for every case, verifies that the hardware decoder actually ran when requested and rejects a nonmonotonic uninterrupted control. In transport18, 71 of 72 had exact decoded results and 58 of 72 met the full requirement. The missing final timestamp on the MPEG-4 AVI reference and the 13 fallback routes are recorded as failures.

The audio-edges.rs probe extends the independent 32-file presentation check to 24 offsets. These include positions inside the start block, near 250 ms and around one second. Use independent_seek_edges::edge_seek_checks with REDUX_VERIFY_AUDIO. This extra test does not replace the original decoder-suffix or graph-trim checks.

## Encoded packet pairing

Append encoded-packets.rs to crates/blood-ui/src/encoded.rs only in a disposable checkout. Run the linked test with independent_packet_pairing and coded_audio_remains_paired as filters, with --include-ignored --test-threads=1 --nocapture. No device is opened. The test uses deterministic non-silent synthetic noise, retains a linear packet and PCM reference, compares every linear encoded byte to the source and checks matching packet bytes, timestamp, length, sequence and duplicate rejection after 13 seeks per format. It reports PCM sample identity separately from the packet result.

On the affected snapshot pairs22, 20 of 39 seek comparisons failed. An unaligned 600 ms AC-3 or E-AC3 seek returned only 384 of 1,536 PCM frames for its first packet. DTS packet bytes and timing passed. Some far-seek DTS PCM differed from uninterrupted output, which is a separate decoder issue.

## Encoded pairing after the slice API change

The encoded route now compares the actual PCM data against the currently submitted packet. In a copy of the repaired source use encoded-packets-slice.rs instead of encoded-packets.rs. The sole change in the probe is passing the decoded slice at each Route::frame call. All assertions and 39 targets remain identical.

The candidate24 verification at pairaudit25 passed all 39 packet comparisons, the unmodified existing pairing assertion, all 32 presentation cases and all 768 edge comparisons. Both AC-3 and E-AC3 matched uninterrupted PCM at all 13 targets. The DTS coded packets were correct at all 13 targets, while seven DTS PCM comparisons differed. A receiver was not used. This path is currently limited to proven 48 kHz sources. Resampled sources use PCM fallback. The two 1 ms MP3 cases continue to return warm decoder preroll and present exact audio after graph trimming.
