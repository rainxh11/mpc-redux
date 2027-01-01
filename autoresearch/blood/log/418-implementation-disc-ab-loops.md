# 418 · Port real authored-title A/B loop behavior and command/menu state to Blood, using the native reference as authority.

Part of experimental candidate 001. Depends on 409 playback queue, 413 cross-segment clock and 415 reload all released. 417 owns only HLI/SPU submodules..

## Exclusive ownership

crates/blood-ui/src/{engine.rs,playback.rs,commands.rs,tracks.rs,transport.rs,disc.rs,disc_ab*.rs,playback_ab*.rs}, blood/{commands*.blood,transport*.blood,disc_ab*.blood,playback_ab*.blood,graph*.blood}. No other modules. Keep 415 command 1173 and all 413 stepping changes intact. No disc_nav, disc_menu, disc_spu, pipeline, decode, playlist or subtitle module edits. Exclusive crates/blood-ui/src/{pipeline.rs,host.rs} for active seekability and marker snapshots.

## Verification

Integrated binary AC033AB9B2F5 passed all four real A/B title tests, plus five runs of all eight disc boundary cases with zero failures. See .cache/blood-linked-k.log and .cache/blood-disc-soak-k-*.log.

Media switches, DVD and Blu-ray crossings and nonseekable/live rejection covered.
