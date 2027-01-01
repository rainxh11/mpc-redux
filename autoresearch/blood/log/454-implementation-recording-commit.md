# 454 · Resolve the publication crash window fully as a standalone change to the coordinator and schedule store.

Candidate 001. 447,446,439. Existing synthetic suite and direct no-overwrite and recovery tests must all pass. Physical capture and scheduling gate remain outside this unit.

## Exclusive files

blood/tuner_schedule*.blood and crates/blood-ui/src/{tuner_schedule_store.rs,tuner_schedule_coordinator.rs,tuner_schedule_coordinator_tests.rs,tuner_schedule_recovery*.rs}.

## Decision summary

Worker report received. Pending independent validation.

Implemented and integrated the scheduled-recording publication recovery protocol. It persists the schedule snapshot and original staging-file identity, publishes without replacing an existing output, and rejects changed or ambiguous evidence.

The focused schedule suite passed **7/7**, including subprocess restart and staging-substitution cases. The Blood recovery test, check, and lint passed. No hardware, UI, real-recording, or power-loss tests were run.

A crash during final cleanup can leave an orphaned staging link; it must be preserved because its ownership can no longer be proved. Concurrent external schedule writes are not serialized across the final snapshot check and replacement. Details and the preserved reader draft are in the .
