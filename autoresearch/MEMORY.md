## Best

Candidate 001 reached 8/8, up from 0 at baseline 000.

## Status

One implementation experiment completed. The score measures test groups. Windows smoke results and remaining parity checks are recorded in [the integration report](log/001-experiment-integrated-player.md).

## Additional requirements

The user authorized the Sintel torrent and supplied a 4K HDR sample. The player also gained transfer statistics, direct paste, configurable HTTP downloads with range support and a sequential warning. A requested UI worker applied FontPlan 1.1. The supplied logo and file-type artwork are embedded in the Windows executable.

## Recent

The local single-peer fixture originally delayed selecting its file until after disconnecting its HTTP reader. The test timed out in the first integrated run. Selecting before opening the reader matches the production path, and four focused repeats passed. The timeout and full-file comparison remain enforced. The fixed evaluator then returned 8.

## Queue

No further candidate authorized. Additional acceptance work includes full renderer and keyboard comparison, display HDR verification and validation across monitors.
