# An in-room verification loses messages when the room has no subscription

During in-room verification, Smaltino subscribes to the room for the duration of the request. This lets both participants receive the verification events while another room is open.

[Matrix Rust SDK issue #7492](https://github.com/matrix-org/matrix-rust-sdk/issues/7492)
