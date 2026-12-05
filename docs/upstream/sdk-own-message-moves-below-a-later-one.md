# A message of the user's own moves below one they sent after it, until the next sync

When two messages are sent in quick succession, replacing a local echo can briefly change their order. The client needs stable ordering between remote events and messages still in its send queue.

[Matrix Rust SDK issue #6398](https://github.com/matrix-org/matrix-rust-sdk/issues/6398)
