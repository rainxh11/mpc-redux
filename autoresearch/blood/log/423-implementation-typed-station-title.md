# 423 · Apply and verify the typed PLS title fallback prepared during 414.

Part of experimental candidate 001. Depends on 418 released pipeline and playback. 414 explicit PLS active path verified in snapshot J..

## Exclusive ownership

crates/blood-ui/src/{pipeline.rs,playback.rs,decode.rs,icy.rs,icy_station*.rs,radio_station*.rs}, blood/{icy.blood,icy_tests.blood,icy_station*.blood,radio_station*.blood}. No other modules including engine.rs.

## Verification

Integrated L passed the typed long station title, real-header precedence and loopback PLS checks in .cache/blood-linked-l.log.

No public endpoints exercised.
