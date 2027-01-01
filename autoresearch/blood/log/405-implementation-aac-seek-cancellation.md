# 405 · Make the integrated indexed AAC seek replay safely interruptible, preserving 398 exact reference results.

Part of experimental candidate 001. Depends on 398 exact AAC path now passes the linked 44.1 and 48 kHz matrices. I verified WavPack, IMA4, FLAC and AAC together..

## Exclusive ownership

blood/codecs/{decode.c,direct.h,audio_unpack.h}, blood/{decode.blood,aac_seek*.blood,sample_seek.blood,demux_mp4*.blood} and crates/blood-ui/src/{demux_mp4.rs,mp4_seek_tests.rs,mp4_cancel_tests.rs}.

## Verification

On DFBEA76D708C the three actual cancellation and unsupported-clock tests passed together with the original eight-fixture exact AAC matrix. See .cache/blood-linked-d.log. The remaining failure in that run was an unrelated early VobSub fixture.
