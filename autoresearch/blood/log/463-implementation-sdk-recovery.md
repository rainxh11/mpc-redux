# 463 · Restore pinned decoder SDK and exercise checkout identity guards.

Candidate 001. 455. Require cold and warm runs, real logical bytes and no modifications to custom SDKs.

## Owned files

scripts/{blood-codecs,build-blood,blood-runtime-tests,blood-source-identity-test}.ps1.

## Decision summary

The actual metadata-tagged sample set passed 21 of 21 logical hashes after the fix. The private hash tests and wrong-root test, check and lint controls passed. Starting ffmpeg.exe from the original cache still produced Windows error 1450.

Action 464 owns runnable-cache verification. The alternate SDK was verified against the pinned archive and all 217 expected file hashes.
