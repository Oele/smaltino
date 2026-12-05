# A device keeps the key of a replaced backup, and never asks for the new one

When another device replaces a key backup, a signed-in device may still hold the previous recovery key. The core integration tests exercise replacing a backup and recovering the new key.

[Matrix Rust SDK issue #7493](https://github.com/matrix-org/matrix-rust-sdk/issues/7493)
