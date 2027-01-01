# 4K experiments held out of the player

These are alternative patches, not a series. None has passed the full 2160p acceptance. Check applicability with git apply --check against a fresh disposable copy. The source moved during this work. Do not replace the current audio code. See ../474-4k-escalation.md for the earlier experiments and their original scratch paths. The archived copies here supersede those temporary patch paths.

The physical overlap23 release used checkpoint1. Hardware 4K PQ showed one picture and then 111 in a repeat. HLG showed 96 then 113. The BT.709 version stalled. The overlap26 release used checkpoint2. Hardware 4K PQ showed 54 different pictures and HLG 100. BT.709 showed six. Forced software 4K PQ and HLG showed one each. Both lower-resolution PQ controls advanced at 24 fps. The deadline remained unchanged.

Checkpoint2b moved expiry earlier. The final readiness trial in checkpoint3 still failed with seven codes in five seconds in the headless software test. Logs are under .cache/blood-jan01b/474-*.log and live23*, repeat23* and live26*. The working build contains none of these prototypes.
