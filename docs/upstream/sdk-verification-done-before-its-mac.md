# A done that arrives before the MAC it follows is dropped, and the comparison never ends

**Status 2026-12-08** (checked against matrix-rust-sdk `main` 7e06889 and its issues): Not reported. Still on `main`: inner_sas.rs:408-413 accepts `Done` only in `WaitingForDone`, and the catch-all `_ => (self, None)` drops it, so the verification hangs. Priority: high.
matrix-rust-sdk's CONTRIBUTING (AI policy) forbids issues and comments generated with AI: these are facts
for Sander to write up in his own words.

During device verification the confirmation messages can arrive in a different order than they were sent. Smaltino carries SDK changes for ordering these messages so both participants can complete verification. The [vendor notes](../../vendor/README.md) track the changes in the SDK and its crypto crate.
