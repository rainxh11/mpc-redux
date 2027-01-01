# 419 · Port remaining live DVB program selection, scan-plan and scheduling decisions still in the Rust device adapter to Blood.

Part of experimental candidate 001. Depends on 410 channel catalogue verified. Keep 417 disc and 418 engine/host files separate..

## Exclusive ownership

crates/blood-ui/src/{devices.rs,devices_channels*.rs,tuner_live*.rs,tuner_scan*.rs,tuner_schedule*.rs,channel_catalog*.rs}, blood/{devices*.blood,channel_catalog*.blood,tuner*.blood}. No other modules or Rust frontend.

## Verification

Linked L passed real synthetic TS scan, cancellation, invalid updates, schedule overlaps/expiry and restart in .cache/blood-linked-l.log. 923 native tests also passed.

No physical tuner used. 427 handles reliable identities and ABI.
