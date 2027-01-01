# 388 · Reconstruct FLIC delta frames and palette before presenting the actual seek target.

Part of experimental candidate 001. Depends on 358.

## Exclusive ownership

Blood flic_seek and flic_decode. Codec decode.c and video_flic.h. Rust flic_decode and flic_media_tests. Extended to Blood sample_seek and codec audio_unpack.h for WavPack sample trim.

## Verification

Independent FLIC and WavPack runs passed with the pinned FFmpeg. Blood test snapshot verify-a passed 872 tests and its check and lint gates.

Seeking reconstructs preceding FLIC frames and trims WavPack on the 48 kHz grid. The reconstruction cost grows with the number of preceding dependent packets.
