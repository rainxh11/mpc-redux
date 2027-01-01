# 460 · Implement the active MPC-BE conditional device navigation behavior.

Candidate 001. 439 plus 453. Do not weaken tests or mark active just because a broadcast is selected.

## Exclusive files

crates/blood-ui/src/{devices.rs,devices_tests.rs,devices_channels.rs,navigation*.rs,commands.rs}, blood/{devices*.blood,navigation*.blood,commands.blood}. No tuner_schedule files or changes to coordinator owned by 454. If a narrow hook into engine.rs or another file is needed, request ownership first. Exclusive narrow command-drain hook in crates/blood-ui/src/input.rs. Narrow read-only live capture accessor and test fixture in engine.rs.

## Decision summary

Worker report received. Pending independent validation.

Action 460 is integrated. Navigation requests now follow loaded live tuner state, respect the saved hide preference, and reject stale requests after a close or source change.

The focused Blood test, check and lint passed, as did the linked navigation test and two existing input and channel regressions. No UI or hardware was used. Command 802 and default capture selection remain separate work; physical tuner and visual acceptance remain untested.

The  records the files and results. Scratch data was retained for coordinator cleanup as instructed.
