# 456 · Port non-UI library persistence and mutation to Blood on the active path.

Candidate 001. 421 previously moved history action decisions; the remaining active serialization is in library_store.rs. No playback changes or edits outside this family.

## Exclusive files

blood/library*.blood, crates/blood-ui/src/library*.rs.

## Decision summary

Worker report received. Pending independent validation.

Integrated the library persistence port. Blood now encodes and decodes the existing v1 format and decides favorite add/edit eligibility; Rust retains filesystem operations and rollback.

Verification passed: **13 Blood tests**, Blood check and lint, and **14 linked library tests**, including byte compatibility, truncation, stale actions, and write-failure rollback. The linked filter also ran existing local UDP tests. The first build hit an inaccessible SDK header; the retry passed with the verified alternate SDK.

The durable handoff is . No combined integration suite was run.
