# 421 · Port active favorites/history mutation and selection policy from library.rs and library_store.rs into Blood while preserving native recent, duplicate, move, remove and resume semantics.

Part of experimental candidate 001. Depends on 411 playlist identity and storage checks passed. Independent of 418 title clock..

## Exclusive ownership

crates/blood-ui/src/{library.rs,library_store*.rs,library_actions*.rs,library_tests.rs}, blood/{library*.blood,favorites*.blood}. No playlist, devices, player, host or other edits.

## Verification

Linked L passed ABI mutations and resume, stale selection, publication failure and native selection comparison. See the 71-case .cache/blood-linked-l.log on D58487CDAC3D.

Verified with synthetic files and isolated profiles.
