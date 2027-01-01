# 425 · Implement the bounded font format extension that 424 identified.

Part of experimental candidate 001. Depends on 424 verified parser bounds and rejection by the current deliberately narrow render validator. Extend support without violating the negative controls..

## Exclusive ownership

crates/blood-ui/src/{demux_mkv*.rs,direct.rs,embedded_fonts*.rs}, blood/{demux_mkv*.blood,embedded_fonts*.blood}. Cargo.toml within crates/blood-ui and Cargo.lock only if needed for an existing pinned library dependency. No other files. In particular 420 owns mux files for now. Exclusive crates/blood-ui/src/mux_dsm.rs for font validation after 420 released it. Also crates/blood-ui/src/demux_dsm.rs (420 remaining work exclusively Matroska). Also crates/blood-ui/src/mux_mkv.rs for DSM copy policy. Exclusive mux_mkv.rs, mux_dsm.rs, demux_dsm.rs, blood/{mux_mkv*.blood,mux_dsm*.blood,demux_dsm*.blood} released by 420 for lossless Matroska metadata mapping and reverse conversion.

## Verification

Worker report received. Independent verification pending.
