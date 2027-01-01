# 461 · Port MPC Video Renderer 0.11.1 into the active Blood renderer and Rust presentation crate.

Candidate 001. Dedicated worker until completion. Require actual frame-path integration, pixels and timing.

## Owned files

blood/{mpcvr*,video,compositor,renderer_stats*,shaders*,display*}.blood and crates/blood-ui/src/{mpcvr*,video,compositor,renderer_stats*,shader*,surface*,display*,window}.rs. Also crates/blood-ui/src/{pipeline,engine,playback,settings_output_tests,playback_queue_tests,icy_station_integration_tests}.rs for plane lifetime and transport. Also playback_queue_pipeline_tests.rs for event payload propagation. Also crates/blood-ui/src/lib.rs for color_convert and renderer module declarations only. Added decode.rs, decode_planes_tests.rs, blood/codecs/{decode.c,color_planes.h,decoder_planes.h} for opt-in presentation transport after 468 released decode.c. Renderer-owned attributions in licenses/mpc-video-renderer/ and related stage notice in scripts/build-blood.ps1. Released blood/codecs/decode.c after lazy transport to 471, subsequently 472. Also crates/blood-ui/src/stills.rs and directly affected crates/blood-ui/src/*stills*tests*.rs for retaining full-resolution capture with GPU-scaled display previews.

After three failed repairs, the specific 4K files below pass to action 474. Action 461 retains blood/{shaders,compositor,renderer_stats*,display*}.blood and crates/blood-ui/src/{compositor,renderer_stats*,display*,window}.rs for separate work. No further changes to the private preview copy until review. Additional exclusive scope for the renderer subtitle compositor: crates/blood-ui/src/subtitles.rs and directly affected subtitle tests. Stills.rs is returned by 474 to 461 exclusively for subtitle capture. The Sol escalation and encoded repair have finished. Renderer files and the video-only queue path returned to 461. Preserve corrected PCM pairing and the slice call.

## Decision summary

The dedicated renderer assignment finished after the coordinator stopped. The final logs show 37 of 37 compositor, subtitle and still-image tests passed. The prior integrated build passed physical PQ and HLG color checks. The unmerged borrowed-plane trial passed pixel and fallback checks but stalled at 1,417 ms for about one second and did not sustain 24 fps.

Partial renderer parity. No worker remains active. See archive/461-renderer.md and archive/461-borrowed-planes-unmerged.patch. The final style changes are source-only. Device recovery, display timing, full subtitle-provider behavior and smooth 4K playback remain open.
