# 464 · Fix actual runnable SDK validation.

Candidate 001. 463, .cache/blood-jan01b/driver-verify.json. 21 actual matching files and passing identity test, residual OS launch failure.

## Owned files

scripts/blood-codecs.ps1, scripts/blood-runtime-tests.ps1, and scripts/build-blood.ps1 for the SDK call site only.

## Decision summary

The default SDK resolver preserved the unusable directory, returned one fresh recovery, then reused it. Both passes matched all 217 reference hashes and executed ffmpeg.exe and ffprobe.exe. Evidence in .cache/blood-jan01b/sdk-reuse-{1,2}.log.

SDK byte comparison and actual tool launches are separate checks. No global storage setting was changed.
