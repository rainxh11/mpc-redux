# 473 · Remove six confirmed native-reader fallbacks in MPEG-TS/M2TS and verify continuous decode and rewind fidelity against the uninterrupted reference.

Candidate 001. 465,470. Treat B-frame reordering and no-B AVC as separate coverage. Preserve cancellation, timing, integer bounds and assembly. Please finish your checked integration by 06:39 UTC to free the quota slot.

## Owned files

blood/demux_ts*.blood, blood/ts_*.blood, crates/blood-ui/src/demux_ts*.rs and crates/blood-ui/src/ts_*.rs only. Do not change direct.h, decoder, seek, playlist or other demux modules without permission.

## Decision summary

After the VUI fix, the independent strict container probe improved from 29 to 32 out of 44 and the direct exact picture-seek result from 52 to 58 out of 72. Transport18 and confirm21 passed all six new linked TS cases including the later FFprobe format checks. The controls 12, 13 and 42 now use the direct path. All 28 generated AVC or HEVC accelerated opens showed active hardware and exact video suffixes.

HEVC B-frame transport cases 18 and 19 still need valid CRA/RASL behavior and presentation clock reconstruction. M2TS E-AC3 case 43 needs type 0x84 registration and codec handling. See archive/473-transport-streams.md and the unintegrated draft patch.
