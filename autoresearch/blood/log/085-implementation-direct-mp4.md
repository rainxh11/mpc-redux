# direct mp4

Non-fragmented MP4/MOV. Prioritize H264 with B-frames, AAC, then HEVC. Parse sample descriptions including avcC/hvcC and esds DecoderSpecificInfo, account for edit lists, priming, chapter and track labels or reject when uncertain. Do not touch demux_fmp4 files.

## Integration

Part of candidate 001. Component checks do not award points. The fixed evaluation covers the assembled player.
