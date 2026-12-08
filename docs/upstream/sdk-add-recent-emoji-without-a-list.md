# `Account::add_recent_emoji` fails for an account that has no recent emoji yet

**Status 2026-12-08** (checked against matrix-rust-sdk `main` 7e06889 and its issues): Not reported. Related but not the same: #7192 (stable `m.recent_emoji`, open). Still on `main`: `add_recent_emoji` → `get_recent_emojis(true)` → `send(...).await?` (account.rs:1569/1619), so a 404 still errors. Priority: low.
matrix-rust-sdk's CONTRIBUTING (AI policy) forbids issues and comments generated with AI: these are facts
for Sander to write up in his own words.

A new account has no recent emoji account-data event. The client treats that case as an empty list when writing the first entry. The [core implementation](../../crates/smaltino-core/src/recent_emoji.rs) also keeps the counts synchronised across devices.
