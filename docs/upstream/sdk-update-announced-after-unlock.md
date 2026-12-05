# A subscriber of the event cache can get a sync update twice

A subscriber joining during an event-cache update can receive the same event in the initial snapshot and a subsequent notification. Clients need a consistent boundary between the two.

[Matrix Rust SDK issue #7445](https://github.com/matrix-org/matrix-rust-sdk/issues/7445)
