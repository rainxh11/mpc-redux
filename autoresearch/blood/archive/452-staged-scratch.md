# Action 452: staged-scratch

Source: current checkout scripts/blood-remux-matrix.py and scripts/blood-cli-test.py. The remux default now points to target/player-blood/MPC-REDUX-Blood.exe; both scripts accept an optional player path and --report JSON output. Each run creates and cleans its own unique directory below checkout .temp, including on exceptions. Reports record passed or failed after cleanup. Existing assertions were compared structurally and retained (22 remux, 9 CLI).

Checks: python scripts/blood-test-scratch-tests.py passed (2 tests), covering isolated directories, cleanup on success and errors, unrelated sentinel preservation, report results, override, and simulated subprocess failure. Both --help commands passed. No real executable was launched, no linked media comparison performed, and no player build was required. Blood tests/check/lint are not applicable to these Python-only changes. Repair attempts: none.
