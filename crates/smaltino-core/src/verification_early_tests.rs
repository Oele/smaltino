//! What our copy of the SDK's crypto machine does with a request to verify that comes before the
//! keys of the device it is from (vendor/README.md), tried out on two devices without a server:
//! the test hands each what the other published and said. With a server and all of the core, in
//! `tests/early_request/`.

use std::collections::BTreeMap;

use matrix_sdk::ruma::{
    MilliSecondsSinceUnixEpoch, OwnedDeviceId, TransactionId, UserId,
    api::client::{keys::get_keys, sync::sync_events::DeviceLists},
    events::{AnyMessageLikeEvent, AnyToDeviceEvent},
    serde::Raw,
};
use matrix_sdk_crypto::{
    DecryptionSettings, EncryptionSyncChanges, OlmMachine, TrustRequirement, VerificationRequest,
    VerificationRequestState, types::requests::AnyOutgoingRequest,
};
use serde_json::json;

const ADA: &str = "@ada:example.org";
const BEN: &str = "@ben:example.org";
const EVE: &str = "@eve:example.org";

async fn device(user: &str, id: &str) -> OlmMachine {
    let user = <&UserId>::try_from(user).unwrap();
    OlmMachine::new(user, &OwnedDeviceId::from(id)).await
}

/// Has `here` learn of `other`: the server's answer to who asks for its user's devices.
async fn learns(here: &OlmMachine, other: &OlmMachine) {
    let published = other.outgoing_requests().await.unwrap();
    let keys = published
        .iter()
        .find_map(|request| match request.request() {
            AnyOutgoingRequest::KeysUpload(upload) => upload.device_keys.clone(),
            _ => None,
        })
        .expect("the keys of a new device");
    let mut answer = get_keys::v3::Response::new();
    answer.device_keys.insert(
        other.user_id().to_owned(),
        BTreeMap::from([(other.device_id().to_owned(), keys)]),
    );
    here.mark_request_as_sent(&TransactionId::new(), &answer)
        .await
        .unwrap();
}

/// The moment that was `seconds` ago.
fn ago(seconds: u64) -> u64 {
    u64::from(MilliSecondsSinceUnixEpoch::now().0) - 1000 * seconds
}

/// A message of `sender` in the conversation, as the sync brings it once it is read.
fn message(
    kind: &str,
    sender: &str,
    id: &str,
    sent: u64,
    content: &serde_json::Value,
) -> AnyMessageLikeEvent {
    let event = json!({
        "type": kind, "sender": sender, "event_id": id, "room_id": "!studio:example.org",
        "origin_server_ts": sent, "content": content,
    });
    serde_json::from_str(&event.to_string()).unwrap()
}

/// `sender` asks Ben to verify, from the device `from`.
fn asks(sender: &str, from: &str, id: &str, sent: u64) -> AnyMessageLikeEvent {
    let content = json!({
        "msgtype": "m.key.verification.request", "body": "asks to verify",
        "from_device": from, "to": BEN, "methods": ["m.sas.v1"],
    });
    message("m.room.message", sender, id, sent, &content)
}

/// `sender` calls the request `of` off.
fn calls_off(sender: &str, of: &str) -> AnyMessageLikeEvent {
    let content = json!({
        "code": "m.user", "reason": "not now",
        "m.relates_to": { "rel_type": "m.reference", "event_id": of },
    });
    message(
        "m.key.verification.cancel",
        sender,
        "$off",
        ago(0),
        &content,
    )
}

async fn hears(here: &OlmMachine, message: &AnyMessageLikeEvent) {
    here.receive_verification_event(message).await.unwrap();
}

/// What the encryption sync brings; with nothing, `here` still tidies up what is over.
async fn syncs(here: &OlmMachine, to_device: Vec<Raw<AnyToDeviceEvent>>) {
    let changes = EncryptionSyncChanges {
        to_device_events: to_device,
        changed_devices: &DeviceLists::new(),
        one_time_keys_counts: &BTreeMap::new(),
        unused_fallback_keys: None,
        next_batch_token: None,
    };
    let settings = DecryptionSettings {
        sender_device_trust_requirement: TrustRequirement::Untrusted,
    };
    here.receive_sync_changes(changes, &settings).await.unwrap();
}

fn request(here: &OlmMachine, sender: &str, id: &str) -> Option<VerificationRequest> {
    here.get_verification_request(<&UserId>::try_from(sender).unwrap(), id)
}

fn waits(here: &OlmMachine, sender: &str, id: &str) -> bool {
    here.is_verification_request_waiting(<&UserId>::try_from(sender).unwrap(), id)
}

/// Whether `here` has the request, with nothing said to it yet.
fn is_open(here: &OlmMachine, sender: &str, id: &str) -> bool {
    request(here, sender, id)
        .is_some_and(|r| matches!(r.state(), VerificationRequestState::Requested { .. }))
}

#[tokio::test]
async fn a_request_waits_for_the_keys_of_the_device_it_is_from() {
    let (ada, ben) = (device(ADA, "STUDIO").await, device(BEN, "NEW").await);
    hears(&ben, &asks(ADA, "STUDIO", "$first", ago(3))).await;
    assert!(request(&ben, ADA, "$first").is_none());
    assert!(waits(&ben, ADA, "$first"));
    // Keys of others change nothing.
    learns(&ben, &device(EVE, "ATTIC").await).await;
    learns(&ben, &device(ADA, "KITCHEN").await).await;
    assert!(waits(&ben, ADA, "$first"));

    learns(&ben, &ada).await;
    assert!(is_open(&ben, ADA, "$first"));
    assert!(!waits(&ben, ADA, "$first"));
    // A device that is known is not waited for.
    syncs(&ben, Vec::new()).await;
    hears(&ben, &asks(ADA, "STUDIO", "$first", ago(3))).await;
    assert!(is_open(&ben, ADA, "$first"));
}

/// The same between two devices of one person, who ask each other directly.
#[tokio::test]
async fn a_request_of_an_own_device_waits_for_its_keys() {
    let (new, ben) = (device(BEN, "NEW").await, device(BEN, "OLD").await);
    let asked = json!({
        "type": "m.key.verification.request", "sender": BEN,
        "content": {
            "from_device": "NEW", "transaction_id": "asked",
            "methods": ["m.sas.v1"], "timestamp": ago(1),
        },
    });
    let asked = Raw::from_json_string(asked.to_string()).unwrap();
    syncs(&ben, vec![asked]).await;
    assert!(request(&ben, BEN, "asked").is_none());
    assert!(waits(&ben, BEN, "asked"));
    syncs(&ben, Vec::new()).await;
    learns(&ben, &new).await;
    assert!(is_open(&ben, BEN, "asked"));
}

/// Called off while it waits, or before it could be read, or sent longer ago than a request
/// stands: it is not taken up.
#[tokio::test]
async fn a_request_that_is_over_does_not_wait() {
    let (ada, ben) = (device(ADA, "STUDIO").await, device(BEN, "NEW").await);
    hears(&ben, &asks(ADA, "STUDIO", "$first", ago(5))).await;
    // (Somebody else cannot call it off.)
    hears(&ben, &calls_off(EVE, "$first")).await;
    assert!(waits(&ben, ADA, "$first"));
    hears(&ben, &calls_off(ADA, "$first")).await;
    assert!(!waits(&ben, ADA, "$first"));
    // It comes by again.
    hears(&ben, &asks(ADA, "STUDIO", "$first", ago(5))).await;
    assert!(!waits(&ben, ADA, "$first"));

    hears(&ben, &calls_off(ADA, "$second")).await;
    hears(&ben, &asks(ADA, "STUDIO", "$second", ago(4))).await;
    assert!(!waits(&ben, ADA, "$second"));

    hears(&ben, &asks(ADA, "STUDIO", "$old", ago(601))).await;
    assert!(!waits(&ben, ADA, "$old"));

    learns(&ben, &ada).await;
    for id in ["$first", "$second", "$old"] {
        assert!(request(&ben, ADA, id).is_none(), "{id}");
    }
}

/// A device that asks again has given up on its request before: only the latest is taken up,
/// also when the first comes by again after it. Two of them would end each other.
#[tokio::test]
async fn of_the_requests_of_a_device_the_latest_waits() {
    let (ada, ben) = (device(ADA, "STUDIO").await, device(BEN, "NEW").await);
    hears(&ben, &asks(ADA, "STUDIO", "$first", ago(5))).await;
    hears(&ben, &asks(ADA, "STUDIO", "$second", ago(2))).await;
    assert!(waits(&ben, ADA, "$second") && !waits(&ben, ADA, "$first"));
    hears(&ben, &asks(ADA, "STUDIO", "$first", ago(5))).await;
    assert!(waits(&ben, ADA, "$second") && !waits(&ben, ADA, "$first"));
    learns(&ben, &ada).await;
    assert!(is_open(&ben, ADA, "$second"));
    assert!(request(&ben, ADA, "$first").is_none());
}

/// A request that has been called off and asked again comes by again with the sync, or is read
/// only after the second one: that one goes on.
#[tokio::test]
async fn a_request_of_the_past_does_not_end_the_one_asked_after_it() {
    let (ada, ben) = (device(ADA, "STUDIO").await, device(BEN, "NEW").await);
    learns(&ben, &ada).await;
    let first = asks(ADA, "STUDIO", "$first", ago(5));
    hears(&ben, &first).await;
    assert!(is_open(&ben, ADA, "$first"));
    hears(&ben, &calls_off(ADA, "$first")).await;
    // (Forgotten here by now, but for having ended.)
    syncs(&ben, Vec::new()).await;
    assert!(request(&ben, ADA, "$first").is_none());
    hears(&ben, &asks(ADA, "STUDIO", "$second", ago(2))).await;
    hears(&ben, &first).await;
    assert!(is_open(&ben, ADA, "$second"));
    assert!(request(&ben, ADA, "$first").is_none());

    hears(&ben, &asks(ADA, "STUDIO", "$unread", ago(3))).await;
    assert!(is_open(&ben, ADA, "$second"));
    assert!(request(&ben, ADA, "$unread").is_none());
}

/// The keys come in while another verification with the same person is going on: it goes on.
#[tokio::test]
async fn a_request_that_waited_does_not_end_the_one_going_on() {
    let (studio, kitchen) = (device(ADA, "STUDIO").await, device(ADA, "KITCHEN").await);
    let ben = device(BEN, "NEW").await;
    hears(&ben, &asks(ADA, "KITCHEN", "$waited", ago(5))).await;
    learns(&ben, &studio).await;
    hears(&ben, &asks(ADA, "STUDIO", "$going", ago(2))).await;
    learns(&ben, &kitchen).await;
    assert!(is_open(&ben, ADA, "$going"));
    assert!(request(&ben, ADA, "$waited").is_none() && !waits(&ben, ADA, "$waited"));
}

/// However many one person sends, few wait, and others' are not lost for them.
#[tokio::test]
async fn few_requests_wait() {
    let ben = device(BEN, "NEW").await;
    hears(&ben, &asks(ADA, "STUDIO", "$ada", ago(5))).await;
    let sent = ago(4);
    for n in 0..100 {
        let id = format!("$eve{n}");
        hears(&ben, &asks(EVE, &format!("FAKE{n}"), &id, sent)).await;
    }
    assert!(waits(&ben, ADA, "$ada"));
    let waiting = (0..100).filter(|n| waits(&ben, EVE, &format!("$eve{n}")));
    assert_eq!(waiting.collect::<Vec<_>>(), [96, 97, 98, 99]);
    for n in 0..100 {
        let (user, id) = (format!("@many{n}:example.org"), format!("$many{n}"));
        hears(&ben, &asks(&user, "ONE", &id, sent)).await;
    }
    let waiting =
        (0..100).filter(|n| waits(&ben, &format!("@many{n}:example.org"), &format!("$many{n}")));
    assert_eq!(waiting.count(), 32);
}
