# Sending a room message can wait five seconds for a `/keys/query` that it is itself blocking

Sending an encrypted room message can delay delivery while the device list is refreshed. The upstream report describes the interaction between the send path and key queries.

[Matrix Rust SDK issue #7491](https://github.com/matrix-org/matrix-rust-sdk/issues/7491)
