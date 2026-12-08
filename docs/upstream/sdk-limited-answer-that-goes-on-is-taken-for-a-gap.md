# A limited sync answer that goes on from what the event cache holds is taken for a gap

**Status 2026-12-08** (checked against matrix-rust-sdk `main` 7e06889 and its issues): Not reported. Nearest: #7168 and #7036 (thread cache gap on every sync). Not fixed. Priority: medium.
matrix-rust-sdk's CONTRIBUTING (AI policy) forbids issues and comments generated with AI: these are facts
for Sander to write up in his own words.

A limited sync response can overlap the newest cached events. The vendored event cache checks the overlap before adding a gap, while retaining real gaps in room and thread timelines. The [event-cache tests](../../crates/smaltino-core/tests/event_cache.rs) cover both cases.
