# The send queue's copy of a sent event has no transaction ID, so a timeline can show it beside its local echo

**Status 2026-12-08** (checked against matrix-rust-sdk `main` 7e06889 and its issues): Not reported. Nearest: #1260; #7418 (pending) does not cover it, so a remark there is one way. Not fixed. Priority: medium.
matrix-rust-sdk's CONTRIBUTING (AI policy) forbids issues and comments generated with AI: these are facts
for Sander to write up in his own words.

A local echo appears while a message is being sent. When its server event arrives, the timeline needs to identify both as the same message. The vendored send queue retains the transaction ID on its copy of the event. See [SDK patches](../../vendor/README.md) for the corresponding change.
