# Output and demux comparison probes

## Decision summary

Check the experimental backend against actual FFmpeg frame/sample data and the original MPC Video Renderer shaders. See the [repeatable probe instructions](../archive/467-output-probes/README.md).

The 22 software and hardware raw-output cases matched. The 4K sample used a library demux fallback but its decoded frames matched. HDR patch accuracy improved to all 24 patches for both PQ and HLG on the physical secondary display. The new motion test showed HDR stalls. Audio seek tails and HEVC parameter sets carried in the stream remain separate failures. These findings drive further iterations within candidate 001. Do not promote this into another experiment or infer full parity from the passing component checks.
