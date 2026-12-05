# A forgotten room cannot be opened again until the client restarts

Rejoining a forgotten room creates a new timeline. The SDK needs to release the old room cache when leaving or declining an invitation so that the next timeline can open.

[Matrix Rust SDK issue #7442](https://github.com/matrix-org/matrix-rust-sdk/issues/7442)
