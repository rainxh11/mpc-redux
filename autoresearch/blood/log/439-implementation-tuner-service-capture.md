# 439 · Implement and test bounded capture of one service from a transport stream.

Part of experimental candidate 001. Depends on 427 local scheduler. 438 independently owns BroadcastIdentity, persistence, flags and guards. This task owns the actual live adapter..

## Exclusive ownership

crates/blood-ui/src/{tuner_live.rs,tuner_graph.rs,tuner_sink.rs,tuner_record*.rs,tuner_service*.rs}, blood/{tuner_record*.blood,tuner_service*.blood}. Register under the existing tuner_live module. No devices.rs, existing scheduler files, codec bridge or GUI edits. Ask for more scope before editing other files.

## Verification

Worker reports 3 native Blood tests, 14 linked callback and recording tests, and a differential decode of a generated two-program stream passing. No physical tuner or OS capture test.

The reader selects the requested service and distinguishes clean stop, cancellation and failure. Changing or multi-section service maps remain unsupported. Live scheduler and UI integration remain gated. See .cache/blood-tuner-service-capture/interface.md.
