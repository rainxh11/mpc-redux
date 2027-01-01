# 410 · Port the active tuner channel catalogue parsing, validation, selection and duplicate handling from Rust into Blood.

Part of experimental candidate 001. Depends on 403 capture changes complete. Retain capture and existing tuner selection and playback..

## Exclusive ownership

crates/blood-ui/src/{devices.rs,devices_channels*.rs,channel_catalog*.rs} and blood/{devices*.blood,channel_catalog*.blood}. No other files including capture UI, tuner_live or codec adapters.

## Verification

The profile-isolated catalogue ABI test and legacy comparison passed on linked 86950FA15A16 with the extra fixture environment unset. See .cache/blood-linked-i.log.

Tuner hardware was not exercised.
