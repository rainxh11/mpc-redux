# 434 · Port the remaining non-UI input state and command-routing decisions from input.rs input_proc and queue handling to Blood, preserving actual MPC-BE behaviors and existing edited-state, menu, modifier, press/hold, cancellation, multi-report and accelerator semantics.

Part of experimental candidate 001. Depends on 370 HID mappings plus prior Blood keys and policy tests exist. Non-UI routing and live queue transitions remain within Rust callbacks..

## Exclusive ownership

crates/blood-ui/src/{input.rs,input_policy.rs,input_dispatch*.rs,input_raw.rs}, blood/{input.blood,input_dispatch*.blood,input_tests.blood}. No remote service, settings, frontend or other edits.

## Verification

In the frozen Q suite all three linked dispatch traces passed alongside 37 other input checks. The full software rerun reproduced no input failures.

Press, release, editor and focus loss, repeat, queue capacity and priority now exercise the linked Blood decisions.
