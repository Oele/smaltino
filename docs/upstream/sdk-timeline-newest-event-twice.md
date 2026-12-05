# A timeline can hold the newest event twice for a moment

A timeline can temporarily contain two entries for the same event while it updates. Tests of conversation export use stable event IDs to check that each message appears once. See [the core integration tests](../../crates/smaltino-core/tests/lab.rs).
