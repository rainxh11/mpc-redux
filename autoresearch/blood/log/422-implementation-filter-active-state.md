# 422 · Move the remaining active filter property and media-type decisions from mpc_active_set and associated helpers into Blood, using actual filter state and effective settings.

Part of experimental candidate 001. Depends on 366 graph reporting already present. Synthetic active controls and effective output verification needed..

## Exclusive ownership

crates/blood-ui/src/{filters.rs,filter_controls*.rs,filters_*.rs,filter_tests.rs}, blood/{filters*.blood,filter_controls*.blood}. No settings, host, device, shader or engine edits.

## Verification

Active control validation and stale rejection passed on D58487CDAC3D with the rest of the filter cases in .cache/blood-linked-l.log. 923 new native test executions.

Device property pages and COM-specific capabilities remain separate.
