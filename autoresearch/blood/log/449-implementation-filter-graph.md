# 449 · Migrate filter construction and eligibility. Reject stale graph settings.

Candidate 001. Existing filter controls must retain equivalent live state.

## Exclusive files

crates/blood-ui/src/{filters.rs,filter_graph*.rs,filter_control*.rs,filters_tests*.rs}, blood/{filters.blood,filter_controls*.blood,filter_graph*.blood,filters_tests.blood}.

## Decision summary

Snapshot merge03 passed all 816 tests in software and hardware-enabled runs with REDUX_TEST_TMP absent, including the per-field snapshot policy comparison.

Graph and output snapshot validation is in Blood. Graph construction, stream selection and effective controls still need work.
