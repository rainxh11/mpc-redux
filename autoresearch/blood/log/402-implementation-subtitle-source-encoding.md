# 402 · Port external subtitle source encoding detection and output defaults from native/save_subtitle.inc and the MPC-BE source to Blood and use in the actual subtitle load, reload and export path.

Part of experimental candidate 001. Depends on 395 preference hook now exists. Native source and existing subtitle load/export tests..

## Exclusive ownership

crates/blood-ui/src/{subtitles.rs,subtitles/*.rs,subtitle_export*.rs,subtitle_encoding*.rs} and blood/{subtitle_export*.blood,subtitle_encoding*.blood,subtitle_text*.blood}. No settings changes, 401 owns settings files. Extended to experimental code in src/save_subtitle.rs for real encoding selection and export defaults.

## Verification

Real linked player ABI encoding test passed on binary 58B8E23FD169 across 10 consecutive runs alongside the five HTTP checks. Export preference regression also passed. Legacy guessing and cached-file reload remain open.
