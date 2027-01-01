# 416 · Fix the actual stale static link seen when two source snapshots share Cargo target or BLOOD_DB.

Part of experimental candidate 001. Depends on Two integration snapshots evidenced on-disk aliasing, enough to require a corrected path guard. 407 test mapping finished..

## Exclusive ownership

crates/blood-ui/build.rs and scripts/{blood-static.ps1,blood-source-identity*.ps1,blood-digest.ps1} only. Do not edit other scripts, original media sources, SDK or user configuration.

## Verification

scripts/blood-source-identity-test.ps1 passed in .cache/blood-resume/identity-live.log including wrong-root rejection. J built against a separate compiler store and the shared Cargo target with 242 software and 80 accelerated checks.

Same DB across checkouts is rejected without clearing it.
