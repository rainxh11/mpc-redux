# 455 · Fix the real clean-build and staged test failure when Windows reports a cached pinned FFmpeg regular file as a sparse metadata reparse file with tag 0x00005a44 and ordinary Copy-Item or executable launch fails with WinError 1450.

Candidate 001. 452 and release-a.log. When reparse data is unreadable reject it. Prefer a simple byte-preserving cache/staging procedure.

## Exclusive files

scripts/blood-codecs.ps1, scripts/build-blood.ps1 for FFmpeg staging only, new scripts/blood-runtime-tests.ps1. No frozen evaluator or other script changes.

## Decision summary

Cold and warm private SDK verification each passed for 217 files and synthetic tests passed. In a live read-only comparison 21 of 21 driver-managed sparse files disagreed with the trusted hashes when read by the new helper. Normal reads matched all 21.

Follow-up required for actual cache reads. See .cache/blood-jan01/455-real-hashes.json.
