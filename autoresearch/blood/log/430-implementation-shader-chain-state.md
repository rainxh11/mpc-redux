# 430 · Port active stock shader chain, editing, pass order and resource reuse decisions from the Rust shader adapters into Blood.

Part of experimental candidate 001. Depends on 371 shader render state integrated. New work is active policy migration within existing modules..

## Exclusive ownership

crates/blood-ui/src/{shaders.rs,shaders_*.rs,shader_chain*.rs}, blood/{shaders*.blood,shader_chain*.blood}. No settings, video, library or other edits. Exclusive shader_gpu.rs for the same D3D interface. Worker disclosed the path omission after editing. No concurrent owner, scope expansion recorded before acceptance.

## Verification

Snapshot N 91/91 included 21 shader tests, software chain fallbacks, profile edits and offscreen WARP comparisons. Video software area passed 65/65. All 776 suite tests were covered by the area filters.

Route, reuse and preview behavior verified in software and WARP. A physical display was not exercised.
