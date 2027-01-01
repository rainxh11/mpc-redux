# 404 · Implement real external VobSub bitmap subtitle export through mpc_subtitle_export_open and save like native/save_subtitle.inc and CVobSubFile.

Part of experimental candidate 001. Depends on 402 complete. Match native export path for CVobSubFile..

## Exclusive ownership

crates/blood-ui/src/{subtitles.rs,vobsub.rs,vobsub*.rs,subtitle_export*.rs,subtitle_bitmap*.rs} and blood/{vobsub*.blood,subtitle_export*.blood,subtitle_bitmap*.blood}. Only experimental-specific src/save_subtitle.rs UI if required.

## Verification

After two fixture corrections, the paired export test and both text regressions passed as part of 16 focused tests and the 718-case software run on CF0C023A0FD8. See .cache/blood-linked-f.log and .cache/blood-full-f.log.

External VobSub exports now stage both files. Unsupported embedded VobSub and SUP remain explicit. Source bytes are retained for the export.
