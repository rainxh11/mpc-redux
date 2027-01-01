# 414 · Integrate the existing Blood Shoutcast station and PLS code currently unused in the release into actual explicit HTTP .pls radio opening.

Part of experimental candidate 001. Depends on 408 finished. Former action 360 handoff .cache/blood-shoutcast-station-config/interface.md. Current ICY tests and HTTP range gates must remain intact..

## Exclusive ownership

crates/blood-ui/src/{icy.rs,icy_station*.rs,reader.rs,reader_http_net.rs,decode.rs,radio_station*.rs}, blood/{icy_station*.blood,radio_station*.blood}. Do not modify direct.rs, playlist.rs, engine.rs, pipeline.rs or codec files. Granted exclusive blood/codecs/{decode.c,decode.h,icy_avio.h,radio.h}, blood/decode.blood for narrowly scoped codec input, crates/blood-ui/Cargo.toml and Cargo.lock for existing locked optional deps only. Station title fallback in decoder only, pipeline.rs released. blood/icy.blood and blood/icy_tests.blood for safe validation of station fallback.

## Verification

Player J passed eight ICY station tests including explicit PLS decoding, source-order fallback, real station names, redirects, nested-target rejection and cancellation in .cache/blood-full-j.log.

Long decoded title fallback remains for 423. No external stations or TLS services exercised.
