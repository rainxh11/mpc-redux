# 395 · Persist and apply subtitle export style choices using the actual player ABI.

Part of experimental candidate 001. Depends on 001 bridge audit and native save_subtitle behavior.

## Exclusive ownership

Blood settings, settings_profile and subtitle_export. Rust settings, settings_tests, subtitles and subtitle_export modules.

## Verification

The real export_abi_persists_after_saved_and_handles_real_files test passed directly against the linked player ABI in .cache/blood-integrate-1.log. Rich formats and encodings tracked separately.

The empty export preference callback was replaced with a profile update on successful publication.
