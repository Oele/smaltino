# A key the backup does not have is asked for again at every start

**Status 2026-12-08** (checked against matrix-rust-sdk `main` 7e06889 and its issues): Not reported. Still on `main`: tasks.rs:303-311 puts every `Err(_)`, 404 included, into the in-memory `FailuresCache`. The production server sees about 172 such 404s a minute. Priority: high.
matrix-rust-sdk's CONTRIBUTING (AI policy) forbids issues and comments generated with AI: these are facts
for Sander to write up in his own words.

A missing room key can trigger the same backup lookup each time a device restarts.
The vendored SDK limits repeat requests for keys the backup did not contain.
The fault tests in [the core](../../crates/smaltino-core/tests/faults.rs) cover
client behaviour across restarts. See [the vendor notes](../../vendor/README.md)
for how the lookup result is stored and when a client can try again.
