# A limited answer lets go of all the open room holds but the answer

**Status 2026-12-08** (checked against matrix-rust-sdk `main` 7e06889 and its issues): Not reported. Background: #4694 (design), #4956 (not planned); `handle_sync` is unchanged on `main`. A design discussion with low odds. Priority: low.
matrix-rust-sdk's CONTRIBUTING (AI policy) forbids issues and comments generated with AI: these are facts
for Sander to write up in his own words.

A limited sync response can describe only part of an open conversation. The vendored event cache preserves the previously loaded history while its timeline is in use, including entries on the older side of a gap. The [event-cache tests](../../crates/smaltino-core/tests/event_cache.rs) exercise this behaviour using a stand-in homeserver.
