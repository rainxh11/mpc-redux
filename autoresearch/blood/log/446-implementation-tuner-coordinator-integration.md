# 446 · Integrate recording reservations and exercise the scheduled transport coordinator.

Part of experimental candidate 001. Depends on 438 identity and 441 orchestration drafts, 439 reader contract..

## Exclusive ownership

crates/blood-ui/src/{devices.rs,tuner_schedule*.rs}, blood/{tuner_schedule*.blood,tuner_runtime*.blood}. No tuner_live, tuner_graph, tuner_sink, tuner_record*, tuner_service*, codecs, or frontend changes. No new integrated calls to missing modules.

## Verification

Worker reports 5 focused Cargo scheduler tests, 7 Blood tests, check and lint passed. No physical tuner, real recording or visible UI test.

A shared reservation covers manual and scheduled sessions. The coordinator has synthetic coverage. Live scheduling remains disabled. Integration with the live reader and crash recovery between output publication and schedule-state commit are unresolved. See .cache/blood-tuner-coordinator-integration/interface.md.
