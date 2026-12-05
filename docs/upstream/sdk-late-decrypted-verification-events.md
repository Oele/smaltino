# An in-room verification message that is decrypted late never reaches the verification machine

A verification request can become readable only after the room key arrives. The client must let the participants retry when the SDK cannot resume that verification flow.

[Matrix Rust SDK issue #7490](https://github.com/matrix-org/matrix-rust-sdk/issues/7490)
