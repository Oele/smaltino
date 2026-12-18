# Two crypto faults reported by others, shown here in tests: a null forwarding chain (#7629) and our own user ID in `SessionWedged` (#7631)

**Status 2026-12-18** (checked against matrix-rust-sdk `main` at 9d1a09c, its issues and its pull
requests): both reported by someone else, matrix-org/matrix-rust-sdk#7629 (2026-12-12) and #7631
(2026-12-13); both open, with no answer and no pull request; both still in 0.21.0 and on `main`.
Smaltino carries a fix for each (`vendor/README.md`). What we have that the issues lack: tests that
show each fault and its fix, and for #7631 the reproduction its reporter did not have. So each fits as
a comment on its issue. Priority: medium (messages stay unreadable, but only for keys these writers
backed up, and after an Olm message that does not decrypt).
matrix-rust-sdk's CONTRIBUTING (AI policy) forbids issues and comments generated with AI: these are facts
for Sander to write up in his own words.

## 1. A backed up key whose forwarding chain is null is skipped (#7629)

- Where: `crates/matrix-sdk-crypto/src/types/mod.rs`, `deserialize_curve_key_vec`, lines 315-324 in
  0.21.0 and at 9d1a09c, reads the chain into a `Vec<String>`. `BackedUpRoomKey` and `ExportedRoomKey`
  mark the field `#[serde(default)]`, so a chain left out is taken and a null one is not;
  `ForwardedMegolmV1AesSha2Content` (`m.forwarded_room_key`) has no default, so there neither is taken.
- Effect: `matrix-sdk/src/encryption/backups/mod.rs` (`handle_downloaded_room_keys`) logs "Couldn't
  decrypt a room key we downloaded from backups" and skips the key; the messages of that session stay
  unreadable on a device that recovered.
- The fix the issue proposes, `Option::<Vec<String>>::deserialize(de)?.unwrap_or_default()`, is the one
  Smaltino carries, unchanged. It keeps every check on what a chain holds.
- Unit tests (in the crate, beside `test_deserialize_backed_up_key`): a backed up key with its chain
  left out, `null`, `[]` and two keys is taken, with 0, 0, 0 and 2 keys, and serializes its chain as a
  list again each time; with a chain `["<key>", "not a key"]`, `["AAAA"]`, `[null]`, `[3]`, a key as a
  string, or `{}`, it is refused, with the fix as without. An exported key with a null chain is taken.
  Without the fix, the null cases fail with "invalid type: null, expected a sequence".
- End to end, through Smaltino's core against Synapse and asaroton (sliding sync): five keys put
  into an account's backup through the API, encrypted to the backup's public key as another app does,
  with the chain left out, null, empty, one key, and `["not a key"]`; a new device recovers with the
  recovery key and opens the room. Without the fix the message whose key has the null chain stays
  unreadable (beside the one with the word); with it, all but the one with the word are read.

## 2. A failed pre-key message names our own user, so another account's device is never unwedged (#7631)

- Where: `crates/matrix-sdk-crypto/src/olm/account.rs`, `decrypt_olm_message`, lines 1408-1411 in
  0.21.0 and at 9d1a09c: `OlmError::SessionWedged(session.our_device_keys.user_id.to_owned(),
  session.sender_key())`. The function's two other `SessionWedged` errors pass `sender.to_owned()`.
- Effect, as the issue says: `OlmMachine` passes the user ID to `SessionManager::mark_device_as_wedged`,
  which looks up the sender's Curve25519 key under our own user, finds no device, and returns `Ok(())`
  without a log line. For another device of our own account the lookup succeeds.
- Reproduction (the test the issue sketches, in `machine/tests/olm_encryption.rs`, through
  `OlmMachine::receive_sync_changes`): Alice makes an Olm session to Bob and encrypts two `m.dummy`
  messages, both pre-key messages of one session. Bob decrypts the first. Bob's session is backdated
  3601 s (past `UNWEDGING_INTERVAL`). The last byte of the second message's body is flipped: it still
  parses as a pre-key message with the same session ID (the inner message, and its MAC, come last), so
  it does not decrypt, and it is not a replay. Bob gets it as `UnableToDecrypt`.
  - Alice another user: without the fix `is_device_wedged(alice_device)` is false and
    `get_missing_sessions(iter::empty())` returns `None`; with it the device is wedged and the key
    claim names Alice's device.
  - Alice a second device of Bob's account: wedged and claimed, with the fix and without.
- The fix the issue proposes, `SessionWedged(sender.to_owned(), session.sender_key())`, is the one
  Smaltino carries, unchanged.
