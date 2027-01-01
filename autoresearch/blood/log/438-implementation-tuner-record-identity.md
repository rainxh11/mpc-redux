# 438 · Continue 427 with scheduled live broadcast prerequisites, step one of your handoff.

Part of experimental candidate 001. Depends on 427 verified local stable schedule access. Broadcast identity goes first, overlapping independent work on the capture adapter..

## Exclusive ownership

blood/{tuner_schedule*.blood,tuner_runtime*.blood}, crates/blood-ui/src/{tuner_schedule_store.rs,tuner_schedule_ui.rs,tuner_schedule_ui_tests.rs,tuner_schedule_identity*.rs}. Only those files. Request permission for dependencies from parent. Do not edit devices.rs, tuner_live.rs, tuner_graph.rs, tuner_sink.rs or src/tuner*.rs.

## Verification

The Q linked scheduler fixture exercised persist, reload and stale scan rejection. It passed with the rest of the 54 focused checks. No physical tuner tested.

Persist and compare broadcast identity before starting a scheduled recording. Recording integration remains with 439 and 446.
