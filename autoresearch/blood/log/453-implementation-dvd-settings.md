# 453 · Replace constant dialog dispatch with the real DVD path picker and setting.

Candidate 001. Preserve drive and image selection. Reject any stale mutation or persisted change on cancel.

## Exclusive files

crates/blood-ui/src/{settings.rs,settings_dialog*.rs,settings_dvd*.rs,disc.rs,disc_options*.rs}, blood/{settings_dialog*.blood,settings_dvd*.blood}.

## Decision summary

Snapshot merge03 passed all 816 tests in software and hardware-enabled runs with REDUX_TEST_TMP absent, including DVD dialog transition and persistence through the ABI.

The Rust picker and Blood path policy are integrated. Live directory picker interaction has not been tested.
