# player

The first two staged releases displayed a synthetic silent video, advanced, paused and resumed inside DISPLAY2. Windows native and Blood builds both succeeded. The combined Rust adapter passed 109 tests with D3D11 enabled and with software decoding. All 215 then-current Blood tests passed. Keep the candidate open for further integration and the single evaluation.

## Integration

Part of candidate 001. Component checks do not award points. The fixed evaluation covers the assembled player.

## Single integrated evaluation, 1 January 2027

**8 of 10 functional areas passed.** Retain candidate 001. Full feature equivalence is still open. The score is the integer returned by the unchanged evaluator. It is independent of implementation estimates and is not recalculated from later focused checks.

The unmodified command was pwsh -NoProfile -File scripts/evaluate-blood.ps1. It ran once on joined20 from 06:39:08 to 06:50:58 UTC. All 1,298 scoped input hashes matched before and after the evaluation. Another 35 workspace test files and 138 reference assembly and include files were compared. The SHA-256 of the source manifest is 17EC3B05A710E0EEAA1A47B84AC8A602806494E9828631676C5DECA4EE8CE48D. The release executable built in the evaluation had SHA-256 494CF8DD2B1E17F599731A9192D0CA78BC8A24DAD60295A41B530C16B64E32FA. It was kept separate from the user-facing player.

| Area | Outcome | Evidence |
|---|---|---|
| Transport and timing | Pass | 136 linked tests |
| Playlists and library | Pass | 119 linked tests |
| Subtitles and captions | Pass | 74 linked tests |
| Audio output | Pass | 34 linked tests, including silent endpoint checks |
| Video | Pass | 75 linked tests |
| Settings and devices | Pass | 142 linked tests |
| Decode and file formats | Fail | 285 of 286 software cases passed. A partial AC-3 frame after seeking broke the encoded-packet pairing check at encoded.rs line 112. The script stops that area before acceleration. A separate hardware run passed 97 of 98 with the same failure. |
| Static link | Fail | 1,018 native tests passed, check and lint were clean, then the compiler could not read a temporary LLVM input for shard 129. |
| Player | Pass | 34 linked tests, release build, CLI and physical secondary-display motion, pause, resume and DVD menu interaction |
| Legacy | Pass | 231 workspace tests passed and the native player built. Three existing ignored tests require a large memory allocation, a separate complete torrent cache or API quota. |

The linked binary listed 875 unique tests. Area filters overlap. The linked gate does not establish real receiver, all file reader, or 4K throughput parity.

An independent clean database rebuilt the same static inputs. All 1,018 native tests passed with zero skips or refusals and lint reported zero findings. Both the rebuilt archive and the release archive contain every required link sentinel and the same set of 1,249 declared redux symbols. All 1,249 appeared in the release PDB. The experimental executable passes the import check and the 14 remux controls. These focused results leave the original failure and score intact.

The independently generated coded-packet controls reproduced 20 failures in 39 seeks. AC-3 and E-AC3 each failed ten nonaligned targets. DTS packet matching passed, although PCM from some distant DTS seeks differed from uninterrupted decoding. Action 475 owns the encoded pairing repair. Local result files are in .cache/blood-jan01b/official, official-result.txt, official-inputs.sha256, joined20-static.log and pairs22-pairs.log. This result is not a request to run a second evaluation.
