// Copyright 2020 The Matrix.org Foundation C.I.C.
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// Changed for smaltino on 2026-12-18: tests for a pre-key message that does
// not decrypt with its session. And on 2026-12-22: tests for a new Olm session
// stored with what its message brought. See vendor/README.md and
// vendor/matrix-sdk-crypto.patch in the smaltino repository.

use std::{
    collections::BTreeMap,
    iter,
    sync::Arc,
    time::{Duration, SystemTime},
};

use matrix_sdk_common::deserialized_responses::{
    ProcessedToDeviceEvent, ToDeviceUnableToDecryptReason,
};
use matrix_sdk_test::async_test;
use ruma::{
    DeviceKeyAlgorithm, DeviceKeyId, SecondsSinceUnixEpoch, UserId,
    canonical_json::to_canonical_value,
    device_id,
    events::{AnyToDeviceEvent, dummy::ToDeviceDummyEventContent},
    room_id,
    serde::Raw,
    user_id,
};
use serde_json::{Value, json};
use strass::assert_let;
use vodozemac::{Ed25519SecretKey, base64_decode, base64_encode, olm::PreKeyMessage};

use crate::{
    DecryptionSettings, DeviceData, EncryptionSettings, OlmMachine, OlmMachineBuilder,
    TrustRequirement,
    machine::{
        test_helpers::{
            build_session_for_pair, create_session, get_machine_pair,
            get_machine_pair_with_session, get_machine_pair_with_setup_sessions_test_helper,
            receive_encrypted_to_device_test_helper,
            send_and_receive_encrypted_to_device_test_helper,
        },
        tests::{self, megolm_sender_data::receive_to_device_event},
    },
    olm::{SessionType, utility::SignJson},
    store::{CryptoStore, MemoryStore, types::Changes},
    types::{
        DeviceKeys,
        events::{ToDeviceEvent, room::encrypted::ToDeviceEncryptedEventContent},
    },
};

#[async_test]
async fn test_session_creation() {
    let (alice_machine, bob_machine, mut one_time_keys) =
        get_machine_pair(tests::alice_id(), tests::user_id(), false).await;
    let (key_id, one_time_key) = one_time_keys.pop_first().unwrap();

    create_session(
        &alice_machine,
        bob_machine.user_id(),
        bob_machine.device_id(),
        key_id,
        one_time_key,
    )
    .await;

    let session = alice_machine
        .store()
        .get_sessions(&bob_machine.store().static_account().identity_keys().curve25519.to_base64())
        .await
        .unwrap()
        .unwrap();

    assert!(!session.lock().await.is_empty())
}

#[async_test]
async fn test_getting_most_recent_session() {
    let (alice_machine, bob_machine, mut one_time_keys) =
        get_machine_pair(tests::alice_id(), tests::user_id(), false).await;
    let (key_id, one_time_key) = one_time_keys.pop_first().unwrap();

    let device = alice_machine
        .get_device(bob_machine.user_id(), bob_machine.device_id(), None)
        .await
        .unwrap()
        .unwrap();

    assert!(device.get_most_recent_session().await.unwrap().is_none());

    create_session(
        &alice_machine,
        bob_machine.user_id(),
        bob_machine.device_id(),
        key_id,
        one_time_key.to_owned(),
    )
    .await;

    for _ in 0..10 {
        let (key_id, one_time_key) = one_time_keys.pop_first().unwrap();

        create_session(
            &alice_machine,
            bob_machine.user_id(),
            bob_machine.device_id(),
            key_id,
            one_time_key.to_owned(),
        )
        .await;
    }

    let mut changes = Changes::default();

    // Since the sessions are created quickly in succession and our timestamps
    // have a resolution in seconds, it's very likely that we're going to end up
    // with the same timestamps, so we manually masage them to be 10s apart.
    let session_id = {
        let sessions = alice_machine
            .store()
            .get_sessions(&bob_machine.identity_keys().curve25519.to_base64())
            .await
            .unwrap()
            .unwrap();

        let mut sessions = sessions.lock().await;

        let mut use_time = SystemTime::now();

        let mut session_id = None;

        // Iterate through the sessions skipping the first and last element so
        // we know that the correct session isn't the first nor the last one.
        let (_, sessions_slice) = sessions.as_mut_slice().split_last_mut().unwrap();

        for session in sessions_slice.iter_mut().skip(1) {
            session.creation_time = SecondsSinceUnixEpoch::from_system_time(use_time).unwrap();
            use_time += Duration::from_secs(10);

            session_id = Some(session.session_id().to_owned());
            changes.sessions.push(session.clone());
        }

        session_id.unwrap()
    };

    alice_machine.store().save_changes(changes).await.unwrap();

    let newest_session = device.get_most_recent_session().await.unwrap().unwrap();

    assert_eq!(
        newest_session.session_id(),
        session_id,
        "The session we found is the one that was most recently created"
    );
}

#[async_test]
async fn test_get_most_recent_session_of_device_with_no_curve_key() {
    let alice_machine =
        OlmMachine::new(user_id!("@alice:example.org"), device_id!("ALICE_DEVICE")).await;
    let bob_user_id = user_id!("@bob:example.com");
    let bob_device_id = device_id!("BOB_DEVICE");

    let bob_device_data = {
        // Create a device with no Curve25519 key. It has to have an Ed25519
        // key, and be signed, for us to accept it
        let bob_signing_key = Ed25519SecretKey::new();

        // Generate the unsigned structure
        let mut bob_device_keys = DeviceKeys::new(
            bob_user_id.to_owned(),
            bob_device_id.to_owned(),
            vec![],
            BTreeMap::from([(
                DeviceKeyId::from_parts(DeviceKeyAlgorithm::Ed25519, bob_device_id),
                bob_signing_key.public_key().into(),
            )]),
            Default::default(),
        );

        // Add the signature
        bob_device_keys.signatures.add_signature(
            bob_user_id.to_owned(),
            DeviceKeyId::from_parts(DeviceKeyAlgorithm::Ed25519, bob_device_id),
            bob_signing_key
                .sign_json(to_canonical_value(&bob_device_keys).unwrap())
                .expect("Could not sign device data"),
        );

        DeviceData::try_from(&bob_device_keys).unwrap()
    };

    alice_machine.store().save_device_data(&[bob_device_data]).await.unwrap();

    // Now, fetch the device from the store, and the most recent session should
    // be None.
    let device = alice_machine.get_device(bob_user_id, bob_device_id, None).await.unwrap().unwrap();
    let newest_session = device.get_most_recent_session().await.unwrap();
    assert!(newest_session.is_none());
}

async fn olm_encryption_test_helper(use_fallback_key: bool) {
    let (alice, bob) =
        get_machine_pair_with_session(tests::alice_id(), tests::user_id(), use_fallback_key).await;

    let bob_device = alice.get_device(bob.user_id(), bob.device_id(), None).await.unwrap().unwrap();

    let (_, content, _) = bob_device
        .encrypt("m.dummy", ToDeviceDummyEventContent::new())
        .await
        .expect("We should be able to encrypt a dummy event.");

    let event = ToDeviceEvent::new(
        alice.user_id().to_owned(),
        content
            .deserialize_as_unchecked()
            .expect("We should be able to deserialize the encrypted content"),
    );

    let decryption_settings =
        DecryptionSettings { sender_device_trust_requirement: TrustRequirement::Untrusted };

    // Decrypting the first time should succeed.
    let decrypted = bob
        .store()
        .with_transaction(async |tr| {
            let res = bob
                .decrypt_to_device_event(tr, &event, &mut Changes::default(), &decryption_settings)
                .await?;
            Ok(res)
        })
        .await
        .expect("We should be able to decrypt the event.")
        .result
        .raw_event
        .deserialize()
        .expect("We should be able to deserialize the decrypted event.");

    assert_let!(AnyToDeviceEvent::Dummy(decrypted) = decrypted);
    assert_eq!(&decrypted.sender, alice.user_id());

    // Replaying the event should now result in a decryption failure.
    bob.store()
        .with_transaction(async |tr| {
            let res = bob
                .decrypt_to_device_event(tr, &event, &mut Changes::default(), &decryption_settings)
                .await?;
            Ok(res)
        })
        .await
        .expect_err(
            "Decrypting a replayed event should not succeed, even if it's a pre-key message",
        );
}

// Ours (smaltino): a pre-key message that does not decrypt with its session.

/// A pre-key message that belongs to an Olm session the recipient has, but does
/// not decrypt with it, marks the sender's device as wedged, and a new session
/// is made with it. The error carried the recipient's own user ID instead of
/// the sender's (matrix-org/matrix-rust-sdk#7631), so the device was looked up
/// in the wrong account, and for a device of another account nothing was done.
#[async_test]
async fn test_a_wedged_pre_key_message_from_another_account_is_unwedged() {
    wedged_pre_key_message_test_helper(tests::alice_id(), tests::user_id()).await;
}

/// The same for another device of our own account, which the lookup found
/// with either user ID.
#[async_test]
async fn test_a_wedged_pre_key_message_from_our_other_device_is_unwedged() {
    wedged_pre_key_message_test_helper(tests::user_id(), tests::user_id()).await;
}

async fn wedged_pre_key_message_test_helper(alice_id: &UserId, bob_id: &UserId) {
    let (alice, bob) = get_machine_pair_with_session(alice_id, bob_id, false).await;
    let bob_device = alice.get_device(bob.user_id(), bob.device_id(), None).await.unwrap().unwrap();
    let decryption_settings =
        DecryptionSettings { sender_device_trust_requirement: TrustRequirement::Untrusted };

    // Alice writes twice before Bob answers: both are pre-key messages of one
    // session.
    let mut contents = Vec::new();
    for _ in 0..2 {
        let (session, content, _) =
            bob_device.encrypt("m.dummy", ToDeviceDummyEventContent::new()).await.unwrap();
        alice.store().save_sessions(&[session]).await.unwrap();
        contents.push(content);
    }

    // Bob takes the first, which makes his session.
    let first = receive_encrypted_to_device_test_helper(
        alice.user_id(),
        &bob,
        &decryption_settings,
        contents.remove(0),
    )
    .await;
    assert_let!(ProcessedToDeviceEvent::Decrypted { .. } = first);

    // His session is older than the time within which a device is not
    // unwedged again.
    let alice_curve_key = alice.identity_keys().curve25519.to_base64();
    let mut changes = Changes::default();
    {
        let sessions = bob.store().get_sessions(&alice_curve_key).await.unwrap().unwrap();
        let mut sessions = sessions.lock().await;
        assert_eq!(sessions.len(), 1);
        let an_hour_ago = SystemTime::now() - Duration::from_secs(3601);
        sessions[0].creation_time = SecondsSinceUnixEpoch::from_system_time(an_hour_ago).unwrap();
        changes.sessions.push(sessions[0].clone());
    }
    bob.store().save_changes(changes).await.unwrap();

    // The second comes damaged: still one of that session (it has its ID), but
    // it does not decrypt with it.
    let mut second: Value = serde_json::from_str(contents[0].json().get()).unwrap();
    let body = &mut second["ciphertext"][bob.identity_keys().curve25519.to_base64()]["body"];
    let sent = body.as_str().unwrap().to_owned();
    let mut bytes = base64_decode(&sent).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    let damaged = base64_encode(&bytes);
    assert_eq!(
        PreKeyMessage::from_base64(&damaged).unwrap().session_id(),
        PreKeyMessage::from_base64(&sent).unwrap().session_id(),
    );
    *body = damaged.into();
    let second = receive_encrypted_to_device_test_helper(
        alice.user_id(),
        &bob,
        &decryption_settings,
        serde_json::from_value(second).unwrap(),
    )
    .await;
    assert_let!(ProcessedToDeviceEvent::UnableToDecrypt { .. } = second);

    // Bob marks Alice's device as wedged, and claims a one-time key of it for a
    // new session.
    let alice_device =
        bob.store().get_device_data(alice.user_id(), alice.device_id()).await.unwrap().unwrap();
    assert!(
        bob.inner.session_manager.is_device_wedged(&alice_device),
        "the sender's device is not marked as wedged"
    );
    let (_, request) = bob
        .get_missing_sessions(iter::empty())
        .await
        .unwrap()
        .expect("no one-time key is claimed for the sender's device");
    assert!(
        request.one_time_keys.get(alice.user_id()).is_some_and(|d| d.contains_key(alice.device_id())),
        "the key claim is not for the sender's device: {request:?}"
    );
}

// Ours (smaltino): a new Olm session is stored with what its message brought.

/// The process that takes in a pre-key message with a room key ends before the
/// changes of its sync answer are stored (a notification extension stopped by
/// the system, say), and the next process gets the message again from the
/// server. matrix-sdk-crypto 0.21.0 stored the new Olm session on its own, as
/// it made it: the next process had the session without the room key, could
/// not decrypt the message with it a second time, and the room key was lost
/// (matrix-org/matrix-rust-sdk#7653).
#[async_test]
async fn test_a_new_olm_session_is_stored_with_the_room_key_it_brought() {
    let (alice, bob, bob_store) = bob_on_a_store_of_his_own().await;
    let room_id = room_id!("!test:example.org");
    let decryption_settings =
        DecryptionSettings { sender_device_trust_requirement: TrustRequirement::Untrusted };
    let requests = alice
        .share_room_key(room_id, iter::once(bob.user_id()), EncryptionSettings::default())
        .await
        .unwrap();
    let message: Raw<ToDeviceEncryptedEventContent> = requests[0]
        .messages
        .values()
        .next()
        .unwrap()
        .values()
        .next()
        .unwrap()
        .clone()
        .cast_unchecked();
    let event = ToDeviceEvent::new(
        alice.user_id().to_owned(),
        tests::to_device_requests_to_content(requests),
    );

    // Bob's process decrypts it, and ends before it stores what its sync
    // answer brought.
    let session_id = {
        let mut transaction = bob.store().transaction().await;
        let decrypted = bob
            .decrypt_to_device_event(
                &mut transaction,
                &event,
                &mut Changes::default(),
                &decryption_settings,
            )
            .await
            .unwrap();
        assert_let!(SessionType::New(_) = &decrypted.session);
        decrypted.inbound_group_session.expect("a room key").session_id().to_owned()
    };
    let stored_alone = sessions_stored(&bob_store, &alice).await;
    drop(bob);

    // The next process gets the message again.
    let bob = bob_on(&bob_store).await;
    let processed = receive_encrypted_to_device_test_helper(
        alice.user_id(),
        &bob,
        &decryption_settings,
        message,
    )
    .await;
    assert!(
        matches!(processed, ProcessedToDeviceEvent::Decrypted { .. }),
        "the message did not decrypt again ({stored_alone} Olm session stored without its room \
         key): {processed:?}"
    );
    assert!(
        bob.store().get_inbound_group_session(room_id, &session_id).await.unwrap().is_some(),
        "the room key is lost"
    );
    assert_eq!(stored_alone, 0, "the new Olm session was stored on its own");
    assert_eq!(sessions_stored(&bob_store, &alice).await, 1);
}

/// A new Olm session is kept when what its message brought is not taken: a
/// room key of an algorithm Bob does not know (the message decrypts, the key
/// is left out), and one whose content does not parse (the message fails once
/// decrypted). The next process has the session, and decrypts Alice's next
/// message with it.
#[async_test]
async fn test_a_new_olm_session_is_kept_when_what_its_message_brought_is_not_taken() {
    let decryption_settings =
        DecryptionSettings { sender_device_trust_requirement: TrustRequirement::Untrusted };
    let not_known = json!({
        "algorithm": "m.megolm.v9.not-known",
        "room_id": "!test:example.org",
        "session_id": "a session",
        "session_key": "a key",
    });
    let not_parsed = json!({
        "algorithm": "m.megolm.v1.aes-sha2",
        "room_id": "!test:example.org",
        "session_id": "a session",
        "session_key": "not a session key",
    });
    for (content, decrypts) in [(not_known, true), (not_parsed, false)] {
        let (alice, bob, bob_store) = bob_on_a_store_of_his_own().await;
        let processed = send_and_receive_encrypted_to_device_test_helper(
            &alice,
            &bob,
            "m.room_key",
            &content,
            &decryption_settings,
        )
        .await;
        assert_eq!(
            matches!(processed, ProcessedToDeviceEvent::Decrypted { .. }),
            decrypts,
            "{content}: {processed:?}"
        );
        assert_eq!(
            sessions_stored(&bob_store, &alice).await,
            1,
            "{content}: the new Olm session is not stored"
        );
        drop(bob);

        let bob = bob_on(&bob_store).await;
        let next = send_and_receive_encrypted_to_device_test_helper(
            &alice,
            &bob,
            "m.dummy",
            &json!({}),
            &decryption_settings,
        )
        .await;
        assert!(
            matches!(next, ProcessedToDeviceEvent::Decrypted { .. }),
            "{content}: Alice's next message, in the next process: {next:?}"
        );
    }
}

/// Bob on a store that outlives his process, with one-time keys, and Alice
/// with an Olm session to him made from one of them: her next message to Bob
/// is a pre-key message, from which Bob makes a new session.
async fn bob_on_a_store_of_his_own() -> (OlmMachine, OlmMachine, Arc<MemoryStore>) {
    let store = Arc::new(MemoryStore::new());
    let bob = bob_on(&store).await;
    let one_time_keys = bob
        .store()
        .with_transaction(async |tr| {
            let account = tr.account().await?;
            account.update_uploaded_key_count(0);
            account.generate_one_time_keys_if_needed();
            Ok(bob.keys_for_upload(account).await.expect("keys to upload").one_time_keys)
        })
        .await
        .unwrap();
    let alice = OlmMachine::new(tests::alice_id(), tests::alice_device_id()).await;
    let alice_device = DeviceData::from_machine_test_helper(&alice).await.unwrap();
    let bob_device = DeviceData::from_machine_test_helper(&bob).await.unwrap();
    alice.store().save_device_data(&[bob_device]).await.unwrap();
    bob.store().save_device_data(&[alice_device]).await.unwrap();
    let (alice, bob) = build_session_for_pair(alice, bob, one_time_keys).await;
    (alice, bob, store)
}

/// Bob's machine on `store`, as a process that starts on it makes it.
async fn bob_on(store: &Arc<MemoryStore>) -> OlmMachine {
    OlmMachineBuilder::new(tests::user_id(), tests::bob_device_id())
        .with_crypto_store(store.clone())
        .build()
        .await
        .unwrap()
}

/// How many Olm sessions with Alice's device `store` holds: the store itself,
/// not a machine's cache of it.
async fn sessions_stored(store: &MemoryStore, alice: &OlmMachine) -> usize {
    store
        .get_sessions(&alice.identity_keys().curve25519.to_base64())
        .await
        .unwrap()
        .map_or(0, |sessions| sessions.len())
}

#[async_test]
async fn test_olm_encryption() {
    olm_encryption_test_helper(false).await;
}

#[async_test]
async fn test_olm_encryption_with_fallback_key() {
    olm_encryption_test_helper(true).await;
}

/// Encrypted to-device messages which hold a `sender_device_keys`, but that
/// data is unsigned, should not be decrypted.
#[async_test]
async fn test_decrypt_to_device_message_with_unsigned_sender_keys() {
    let (alice, bob) = get_machine_pair_with_setup_sessions_test_helper(
        tests::alice_id(),
        tests::user_id(),
        false,
    )
    .await;

    let mut alice_session = alice
        .get_device(bob.user_id(), bob.device_id(), None)
        .await
        .unwrap()
        .unwrap()
        .get_most_recent_session()
        .await
        .unwrap()
        .unwrap();

    let mut malformed_device_keys = alice_session.our_device_keys.clone();
    malformed_device_keys.signatures.clear();
    let plaintext = serde_json::to_string(&json!({
        "sender": alice.user_id(),
        "sender_device": alice.device_id(),
        "keys": { "ed25519": alice.identity_keys().ed25519.to_base64() },
        "recipient": bob.user_id(),
        "recipient_keys": { "ed25519": bob.identity_keys().ed25519.to_base64() },
        "type": "org.matrix.test",
        "content": {"a": "b"},
        "sender_device_keys": malformed_device_keys,
    }))
    .unwrap();

    let ciphertext = alice_session.encrypt_helper(&plaintext).await.unwrap();
    let event = ToDeviceEvent::new(
        alice.user_id().to_owned(),
        alice_session.build_encrypted_event(ciphertext, None).await.unwrap(),
    );

    let decryption_settings =
        DecryptionSettings { sender_device_trust_requirement: TrustRequirement::Untrusted };

    // Bob receives the to-device message
    let (to_device_events, _) = receive_to_device_event(&bob, &event, &decryption_settings).await;

    let event = to_device_events.first().expect("Bob did not get a to-device event").clone();

    // The to-device event should remain encrypted.
    assert_let!(ProcessedToDeviceEvent::UnableToDecrypt { encrypted_event, utd_info } = event);
    assert_eq!(encrypted_event.get_field("type").unwrap(), Some("m.room.encrypted"));

    assert_eq!(utd_info.reason, ToDeviceUnableToDecryptReason::DecryptionFailure);
}
