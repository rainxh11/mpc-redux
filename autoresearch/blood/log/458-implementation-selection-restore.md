# 458 · Port actual track identity matching, selection restore and persistence from tracks_selection.rs to Blood, including embedded and external sources, duplicate labels, source replacement, off/forced/default semantics, and corruption rejection.

Candidate 001. Current saved track preferences must round-trip, with no stale application or ambiguous selection.

## Exclusive files

blood/tracks*.blood, blood/track_selection*.blood, crates/blood-ui/src/tracks*.rs.

## Decision summary

Worker report received. Pending independent validation.

**Action 458 is integrated.** Blood now owns the saved-track record format and validation, external selection decisions, and source, item, and graph guards during restoration.

Verification passed: three new native Blood tests, 31 existing track-policy tests, Blood check and lint, and six headless linked selection tests. The linked tests verify compatibility with a fixed legacy record, corruption rejection, ambiguous choices, and default, forced, and off preferences.

The stale-source tests exercise the linked guard ABI; they do not simulate an asynchronous end-to-end Player source replacement. Scratch storage remains for the coordinator’s requested cleanup.

Details are in .
