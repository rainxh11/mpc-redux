# 459 · Continue 451 by porting the actual EncodedSink state machine and delivery transitions from Rust to Blood.

Candidate 001. 451 moved batch preview and commit; EncodedSink still in Rust. Do not touch tracks, devices or active selection code.

## Exclusive files

crates/blood-ui/src/{bitstream*.rs,encoded_playback*.rs}, blood/{bitstream*.blood,encoded_delivery*.blood,encoded_sink*.blood}.

## Decision summary

Worker report received. Pending independent validation.

Action 459 is integrated. Blood now manages the encoded sink’s admission, timing, queued-burst, reconfiguration, pause, fault, and flush transitions; Rust retains device handles and owned buffers.

Verification passed: **23 linked bitstream tests**, **5 paired-playback tests**, and **2 native Blood tests**, plus Blood check and lint. The tests used synthetic devices; actual WASAPI receiver behavior was not tested.

The private Blood database reported corruption during the finish checks. It was preserved, and the checks passed with a fresh database. The handoff is in . I’ve stopped after this assignment.
