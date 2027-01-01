# 428 · Port configured versus active audio time-shift control semantics to Blood.

Part of experimental candidate 001. Depends on 418, 422, and 423 released all involved files. See .cache/blood-command-state-labels/interface.md for native differences..

## Exclusive ownership

crates/blood-ui/src/{engine.rs,engine_tests.rs,playback.rs,commands.rs,tracks.rs,filters.rs,filter_controls*.rs,audio_delay*.rs}, blood/{commands*.blood,tracks*.blood,filter_controls*.blood,audio_delay*.blood}. Do not edit other files including settings, pipeline.rs or library. Extension for audio shifts only: crates/blood-ui/src/{settings.rs,settings_audio*.rs}, blood/settings*.blood.

## Verification

Snapshot N linked 91/91 including separate session and configured shifts, launch override, filter readback and native settings persistence in an isolated process. Audio area passed 26/26. Profile test and fresh media cases appear in .cache/blood-linked-n.log.

Audio delay persists only its configured values. Configured range is ten minutes in either direction and transient adjustments retain their existing safety cap.
