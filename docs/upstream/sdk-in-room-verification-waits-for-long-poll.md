# In-room verification messages wait for the encryption sync's long poll

**Status 2026-12-08** (checked against matrix-rust-sdk `main` 7e06889 and its issues): Reported as #7424, closed 2026-11-24 by #6753, but only half fixed: on `main`, sliding_sync/mod.rs:719 sends queued E2EE requests only after a response on an `is_e2ee_enabled()` connection, and in-room verification events come over the room-list connection, so they still wait. Belongs on #7424 as a comment. Priority: medium.
matrix-rust-sdk's CONTRIBUTING (AI policy) forbids issues and comments generated with AI: these are facts
for Sander to write up in his own words.

In-room verification messages can wait for the next encryption sync request. This adds a visible delay between steps of an otherwise interactive exchange.

[Matrix Rust SDK issue #7424](https://github.com/matrix-org/matrix-rust-sdk/issues/7424)
