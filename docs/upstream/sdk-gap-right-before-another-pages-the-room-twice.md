# A gap left right before another one has the room paged back a second time

**Status 2026-12-08** (checked against matrix-rust-sdk `main` 7e06889 and its issues): Reported as #7168 (open, assigned, no pull request); this draft adds the cause, so it belongs there as a comment. Not fixed. Priority: medium.
matrix-rust-sdk's CONTRIBUTING (AI policy) forbids issues and comments generated with AI: these are facts
for Sander to write up in his own words.

Overlapping sync and pagination responses can leave adjacent gaps in the event cache. The vendored SDK removes obsolete gaps so scrolling back in a room does not fetch the same events repeatedly.

[Matrix Rust SDK issue #7168](https://github.com/matrix-org/matrix-rust-sdk/issues/7168)

Added 2026-12-24: a thread's cache does the same, seen on 0.21.0. The page the earlier gap brings is the thread's latest answers once more; where all of them are the user's own, the deduplicator does not take them for known, and they are moved above the thread's root. The vendored SDK takes such a gap away in threads too.
