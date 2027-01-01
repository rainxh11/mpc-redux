# 452 · Use the actual staged player and clean generated comparison files after success and error.

Candidate 001. 431. Keep all staged comparisons and require zero abandoned fixtures.

## Exclusive files

scripts/{blood-remux-matrix.py,blood-cli-test.py,blood-test-scratch-tests.py}.

## Decision summary

Both independent scratch tests passed on the checkout. The staged 0.1.33 player passed the copy/remux suite and all 14 format comparisons.

Explicit reports in .cache/blood-jan01/base01-blood-cli-test.json and base01-blood-remux-matrix.json. Workspace temporary directories replace the removed historical snapshot as scratch roots.
