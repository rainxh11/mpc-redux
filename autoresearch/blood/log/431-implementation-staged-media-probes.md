# 431 · Add a permanent independent headless regression for the real staged player remux and copy routes, using .cache/blood-resume/{cli-matrix.py,audio-matrix.py,font-matrix.py} as observations rather than production code.

Part of experimental candidate 001. Depends on Existing scripts/blood-cli-test.py covers only generated WAV; staged CLI caught two issues ordinary tests missed. 420 reverse packet operation is verified on L..

## Exclusive ownership

scripts/blood-remux-matrix.py only. No frozen evaluator or product changes.

## Verification

Independent invocation with pinned FFmpeg and ffprobe on isolated staged player L passed all 14 cases. See .cache/blood-resume/remux-l.log and .cache/blood-staged-media-probes/matrix-40dc54mu.

Regression uses the staged player's actual copy and remux commands including H.264/PCM DSM reversal, input hashes, packet timing/flags, exact decoded bytes, and preserved destinations.
