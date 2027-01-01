# 457 · Move substantive playlist collect_inner and nested import ordering, cycle handling, duplicate/append grouping and dispatch policy from the active Rust path into Blood.

Candidate 001. 445,437. Preserve WPL and XSPF and DPL regressions.

## Exclusive files

blood/playlist*.blood, crates/blood-ui/src/playlist*.rs.

## Decision summary

Worker report received. Pending independent validation.

Action 457 is complete and integrated. Blood now controls depth-first playlist collection and nested metadata decisions; Rust retains filesystem access, decoding and record marshaling.

Verification passed: **26 native Blood tests**, Blood check and lint, **7 linked import tests**, and **47 existing linked playlist tests**. The ABI coverage includes nested WPL, XSPF, DPL, PLS and CUE imports, duplicates, cycles, depth limits and preservation of current playlist state after rejection.

The  records the reference checks, the initial test correction and remaining limits. The native MPC-BE executable was not run as a differential oracle. Scratch storage was left for the coordinator’s verified cleanup.
