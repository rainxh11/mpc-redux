# 406 · Complete the fullscreen output settings bridge and remove the fake updater ABI from the experimental player.

Part of experimental candidate 001. Depends on 401 output handoff. Native updater remains for default releases only..

## Exclusive ownership

crates/blood-ui/src/{display.rs,display*.rs,host.rs}, blood/{display*.blood,refresh*.blood}, src/updates.rs and experimental-specific src/about.rs paths only. No settings or player edits.

## Verification

Both synthetic display selection and failed-restoration checks passed. Product name MPC-REDUX Blood (experimental) 0.1.32 confirmed with link/import checks and .cache/blood-resume/cli-i.log. Native 0.1.32 workspace 228 passed with three preexisting ignores.

No physical mode switching or update checks performed.
