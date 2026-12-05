# In-room verification messages wait for the encryption sync's long poll

In-room verification messages can wait for the next encryption sync request. This adds a visible delay between steps of an otherwise interactive exchange.

[Matrix Rust SDK issue #7424](https://github.com/matrix-org/matrix-rust-sdk/issues/7424)
