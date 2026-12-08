# Signing out of an OAuth 2.0 session never works on a homeserver on plain HTTP

**Status 2026-12-08** (checked against matrix-rust-sdk `main` 7e06889 and its issues): Not reported. Still on `main`: `logout` uses `RevocationUrl::from_url` + `revoke_token` (oauth/mod.rs:1633-1640), with oauth2 5.0.0. Only plain-HTTP homeservers (lab, development) are affected. Priority: low.
matrix-rust-sdk's CONTRIBUTING (AI policy) forbids issues and comments generated with AI: these are facts
for Sander to write up in his own words.

Smaltino tests sign-out on a local HTTP homeserver as well as HTTPS sign-in flows. The [QR sign-in tests](../../crates/smaltino-core/tests/qr.rs) verify that a token from a signed-out device can no longer be used.
