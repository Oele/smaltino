# Signing out of an OAuth 2.0 session never works on a homeserver on plain HTTP

Smaltino tests sign-out on a local HTTP homeserver as well as HTTPS sign-in flows. The [QR sign-in tests](../../crates/smaltino-core/tests/qr.rs) verify that a token from a signed-out device can no longer be used.
