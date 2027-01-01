# 417 · Complete the actual DVD menu HLI and SPU cross-cell chain beyond the immediate previous cell from 389.

Part of experimental candidate 001. Depends on 389 immediate predecessor and 413 disc stepping delivered. Independent of ongoing UI and remux work..

## Exclusive ownership

crates/blood-ui/src/{disc_nav*.rs,disc_menu*.rs,disc_spu*.rs,dvd_controls_tests.rs}, blood/{disc_hli*.blood,disc_menu*.blood}. No other sources including disc.rs or tracks.rs.

## Verification

The integrated K run passed 147 linked tests, including generated multi-cell HLI, broken framing and continuity control. A/B, trimmed stepping and HLI tests passed 40 more across five isolated runs. See .cache/blood-linked-k.log and .cache/blood-disc-soak-k-*.log.

SPU reuse still needs a complete packet in a loaded cell.
