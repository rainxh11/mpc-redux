# 470 · Port missing HEVC Matroska in-band parameter-set demuxing in Blood, including the actual read-only 4K sample.

Candidate 001. 465 window validation. Use the authoritative active reader path for 0/2/54 subtitle fixtures and the existing read-only sample, no GUI. Coordinator verified both hardware and software decoded reference planes through the fallback path. Do not modify the independent coordinator fixtures.

## Owned files

blood/{demux_mkv*.blood,hevc_config*.blood}, crates/blood-ui/src/{demux_mkv*.rs,hevc_inband*.rs}. Request further files before use; no overlapping direct.h, decode.c, decode.rs, audio or renderer edits.

## Decision summary

The independent seekafter13 snapshot passed all seven HEVC Matroska tests with software and hardware enabled after 472 repaired E-AC3 replay. This includes the real 56-track 4K sample and all three previously failing controls. The separate generated non-silent compressed_eac3 test also passed. Earlier validation11 confirmed all six controlled streams and exact 4K planes.

HEVC in-band controls passed. Other container and codec profiles still need work. This does not establish uninterrupted 4K presentation. See archive/470-hevc-inband.md for the original failure.
