# 447 · Reconcile interrupted publication and schedule saves, then connect live program capture to the coordinator.

Candidate 001. 439, 446. Require no replacement, recovery ambiguity or false finish.

## Exclusive files

blood/tuner_schedule*.blood, tuner_runtime*.blood and crates/blood-ui/src/{devices.rs,tuner_schedule*.rs}. Also crates/blood-ui/src/tuner_record_tests.rs for the generated two-service fixture scratch default.

## Decision summary

Snapshot merge03 passed all 816 tests in software and hardware-enabled runs with REDUX_TEST_TMP absent, including the generated two-service decoder case.

Scratch handling is fixed. Reader wiring and interrupted publication require further work. Action 454 owns crash recovery.
