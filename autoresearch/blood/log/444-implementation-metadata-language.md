# 444 · Preserve the distinction between an absent language tag and an explicit undefined language during remux.

Part of experimental candidate 001. Depends on 425 diagnostics in .cache/blood-resume/player-p-metadata-n8vkxa66/report.json. Prior unknown tag refusals and 14 staged cases verified..

## Exclusive ownership

crates/blood-ui/src/{demux_mkv*.rs,direct.rs,embedded_fonts*.rs,mux_mkv.rs,mux_dsm.rs,demux_dsm.rs}, blood/{demux_mkv*.blood,embedded_fonts*.blood,mux_mkv*.blood,mux_dsm*.blood,demux_dsm*.blood}. No other files.

## Verification

The worker reports 15 linked cases and a native marker check passing with fresh equivalent media. Includes omitted language, explicit und, eng and fra through Matroska and DSM. No independent rerun of the original saved fixtures.

Empty normalized languages can retain their presence flag across round trips. Existing nonempty language and font metadata checks were retained. See .cache/blood-metadata-language/interface.md.
