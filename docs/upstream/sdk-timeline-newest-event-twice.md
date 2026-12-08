# A timeline can hold the newest event twice for a moment

**Status 2026-12-08** (checked against matrix-rust-sdk `main` 7e06889 and its issues): Not reported, and probably fixed: it was seen on 0.19.1 (2026-11-19), and #7468 (timeline diffs sent under the state lock, in 0.20.0) and #7570 (stale updates after lag, merged 2026-11-30) cover its likely causes. It was never reduced. Check whether it still happens on 0.20.0 before anything else: if not, remove this note. Priority: low.
matrix-rust-sdk's CONTRIBUTING (AI policy) forbids issues and comments generated with AI: these are facts
for Sander to write up in his own words.

A timeline can temporarily contain two entries for the same event while it updates. Tests of conversation export use stable event IDs to check that each message appears once. See [the core integration tests](../../crates/smaltino-core/tests/lab.rs).
