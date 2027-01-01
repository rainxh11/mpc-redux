# 408 · Port the active HTTP range admission, response framing and validator policy still in Rust to Blood.

Part of experimental candidate 001. Depends on 397 reader is now active. Keep the current network scope, focus on porting the non-UI behavior..

## Exclusive ownership

blood/{reader_http*.blood,http_range*.blood} and crates/blood-ui/src/{reader_http.rs,reader_http_net*.rs,reader_http_policy*.rs}. No lib.rs, decode.rs or read_cache edits.

## Verification

Player I linked 86950FA15A16 ran 12 HTTP policy and loopback tests in .cache/blood-linked-i.log. 903 native tests passed with 1,066 of 1,066 static symbols verified. No remote services.

Range and validator policy tested with real decoder requests.
