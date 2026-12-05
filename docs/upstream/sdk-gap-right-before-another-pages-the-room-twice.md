# A gap left right before another one has the room paged back a second time

Overlapping sync and pagination responses can leave adjacent gaps in the event cache. The vendored SDK removes obsolete gaps so scrolling back in a room does not fetch the same events repeatedly.

[Matrix Rust SDK issue #7168](https://github.com/matrix-org/matrix-rust-sdk/issues/7168)
