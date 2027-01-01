# 407 · Update the existing test area filters for the expanded candidate.

Part of experimental candidate 001. Depends on 393 hardened runner and the 711-test integration run. Existing score and evaluation boundaries are frozen..

## Exclusive ownership

scripts/test-blood.ps1 and new scripts/blood-test-coverage.ps1 if needed. Maintain existing script interfaces. No other product files.

## Verification

Independently verified the actual 718-name list with its summary and four negative controls, including a new unmatched test, duplicate, missing count and malformed line. The execution of all 718 cases passed. Stored checks in .cache/blood-resume/check-f/.
