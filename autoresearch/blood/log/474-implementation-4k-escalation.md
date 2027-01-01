# 474 · Restore sustained 4K motion while preserving picture data, capture and clock behavior.

Candidate 001. 461 released the relevant files after three failed prototype repairs. See archive/461-4k-escalation.md. Main owns physical tests.

## Owned files

blood/{mpcvr*,video,graph}.blood, blood/codecs/{color_planes.h,decoder_planes.h}, crates/blood-ui/src/{mpcvr*,decode,engine,pipeline,playback,surface*,video,stills,lib,shader*}.rs and directly related renderer, queue, decoder-plane and stills tests. No decode.c, audio, or unrelated edits. Released decode.c to 475 before any edits. Stills.rs returned to 461. Related test registration may include existing test-blood and test-coverage filters, additions only. Shared pipeline.rs released temporarily to 475 for PCM provenance. Pipeline.rs returned to the 4K worker after integrating the slice argument.

## Decision summary

Sol completed the three additional repair attempts. The coordinator rejects all four private patch snapshots for production. The first physical attempt ranged from one picture to 111 PQ codes and 96 to 113 HLG codes in five seconds. In the overload-recovery build, hardware showed 54 PQ, 100 HLG and six BT.709 picture codes. Both forced software 4K controls showed one frame. The final Sol software check stopped at seven codes and 250 ms. No production integration.

The source and test changes in archive/474-renderer-checkpoints remain unaccepted. The current worker retains the renderer scope. The next remedy should reduce conversion, copies and presentation costs while preserving the timeline and full-size capture.
