# 400 · Port the real UDP Save a Copy path to Blood with thin Rust I/O.

Part of experimental candidate 001. Depends on 001 native bridge audit.

## Exclusive ownership

blood/drive_through*.blood, blood/copy_udp*.blood, crates/blood-ui/src/{library.rs,drive_through.rs,copy_udp*.rs}. Extended exclusively to blood/playlist*.blood, crates/blood-ui/src/playlist*.rs for UDP open.

## Verification

All four UDP ABI tests and the local hardlink, overwrite and cancellation control passed on 58B8E23FD169 in the 711-case suite. UDP uses a loopback socket. Multicast and GUI capture are unverified.

Explicit UDP opens now reach Save a Copy. Nested playlist entries still reject UDP. The keep flag preserves recorded bytes and cancellation discards them. A worker interrupted one command after a relative path error may have selected the default compiler store, then passed its private checks.
