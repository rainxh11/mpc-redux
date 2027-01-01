# 453 - dvd-settings

Source: current checkout snapshot copied to `.temp/action-453/source`; native references `native/catalog.cpp`, `native/catalog_network.cpp`, `native/settings_dialogs.h`, `native/open_media.cpp`, and MPC-BE `DSUtil/FileHandle.cpp`.

Implemented: snapshot-aware DVD browse classification and dispatch; owned STA Windows folder picker with native owner checks; Blood dialog eligibility, path validation, profile encoding/decoding and source-folder policy; persisted DVD folder; disc options report it; successful non-image, non-drive disc discovery records the source folder. Existing image and drive handling is unchanged. Empty selection is an error, cancellation leaves the value unchanged, stale snapshots reject results, and persistence failure rolls back the change. Tests inject picker results only under `cfg(test)`.

Integration: copied only assigned `crates/blood-ui/src/settings.rs`, `disc.rs`, `settings_dialog.rs`, `settings_dvd_tests.rs`, and `blood/settings_dvd.blood`; existing files matched base01 hashes immediately before copying. Copies matched private hashes.

Checks: native Blood `settings_dvd.blood` test passed 1/1; `blood check` passed and `blood lint` reported 0 findings. Private `cargo test --locked -j 1 -p mpc-blood-ui --features backend --lib -- dvd_dialog_abi_transitions_and_persistence --include-ignored --test-threads=1` passed 1/1 (811 filtered); build had existing unrelated warnings. Linked assertions cover classification, dispatch, set rejection, cancellation, invalid and stale results, failed save rollback, Unicode reload, malformed records, disc-options output, and Windows folder parsing. Path examples were compared with `PathRemoveFileSpecW` without UI or media.

Limitations: no live folder picker or playback was launched and no optical hardware or real media was touched. Thus UI interaction and end-to-end playback remain coordinator acceptance items. No failures requiring repair escalation.

Cleanup: removed the verified private scratch tree. Retained the action-specific Blood database because it contains reparse points; no unsafe recursive deletion was attempted.
