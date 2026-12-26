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

/// `sender` asks Ben's device directly to verify, as the devices of one person do; and as
/// strangers can, who share no room with him.
fn asks_directly(sender: &str, from: &str, id: &str, sent: u64) -> Raw<AnyToDeviceEvent> {
    let asked = json!({
        "type": "m.key.verification.request", "sender": sender,
        "content": {
            "from_device": from, "transaction_id": id,
            "methods": ["m.sas.v1"], "timestamp": sent,
        },
    });
    Raw::from_json_string(asked.to_string()).unwrap()
}

/// A message of `sender` that follows the request `of`: one of the kinds a verification goes on
/// with, or ends.
fn follows(kind: &str, sender: &str, of: &str) -> AnyMessageLikeEvent {
    let mut content = match kind {
        "ready" => json!({ "from_device": "OLD", "methods": ["m.sas.v1"] }),
        "start" => json!({
            "from_device": "STUDIO", "method": "m.sas.v1", "hashes": ["sha256"],
            "key_agreement_protocols": ["curve25519-hkdf-sha256"],
            "message_authentication_codes": ["hkdf-hmac-sha256.v2"],
            "short_authentication_string": ["emoji", "decimal"],
        }),
        "cancel" => json!({ "code": "m.user", "reason": "not now" }),
        _ => json!({}),
    };
    content["m.relates_to"] = json!({ "rel_type": "m.reference", "event_id": of });
    let id = format!("{of}-{kind}");
    message(
        &format!("m.key.verification.{kind}"),
        sender,
        &id,
        ago(0),
        &content,
    )
}

/// `sender` calls the request `of` off.
fn calls_off(sender: &str, of: &str) -> AnyMessageLikeEvent {
    follows("cancel", sender, of)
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

async fn waits(here: &OlmMachine, sender: &str, id: &str) -> bool {
    let sender = <&UserId>::try_from(sender).unwrap();
    let waits = here.is_verification_request_waiting(sender, id).await;
    waits.unwrap()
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
    assert!(waits(&ben, ADA, "$first").await);
    // Keys of others change nothing.
    learns(&ben, &device(EVE, "ATTIC").await).await;
    learns(&ben, &device(ADA, "KITCHEN").await).await;
    assert!(waits(&ben, ADA, "$first").await);

    learns(&ben, &ada).await;
    assert!(is_open(&ben, ADA, "$first"));
    assert!(!waits(&ben, ADA, "$first").await);
    // A device that is known is not waited for.
    syncs(&ben, Vec::new()).await;
    hears(&ben, &asks(ADA, "STUDIO", "$first", ago(3))).await;
    assert!(is_open(&ben, ADA, "$first"));
}

/// The same between two devices of one person, who ask each other directly.
#[tokio::test]
async fn a_request_of_an_own_device_waits_for_its_keys() {
    let (new, ben) = (device(BEN, "NEW").await, device(BEN, "OLD").await);
    syncs(&ben, vec![asks_directly(BEN, "NEW", "asked", ago(1))]).await;
    assert!(request(&ben, BEN, "asked").is_none());
    assert!(waits(&ben, BEN, "asked").await);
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
    assert!(waits(&ben, ADA, "$first").await);
    hears(&ben, &calls_off(ADA, "$first")).await;
    assert!(!waits(&ben, ADA, "$first").await);
    // It comes by again.
    hears(&ben, &asks(ADA, "STUDIO", "$first", ago(5))).await;
    assert!(!waits(&ben, ADA, "$first").await);

    hears(&ben, &calls_off(ADA, "$second")).await;
    hears(&ben, &asks(ADA, "STUDIO", "$second", ago(4))).await;
    assert!(!waits(&ben, ADA, "$second").await);

    hears(&ben, &asks(ADA, "STUDIO", "$old", ago(601))).await;
    assert!(!waits(&ben, ADA, "$old").await);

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
    assert!(waits(&ben, ADA, "$second").await && !waits(&ben, ADA, "$first").await);
    hears(&ben, &asks(ADA, "STUDIO", "$first", ago(5))).await;
    assert!(waits(&ben, ADA, "$second").await && !waits(&ben, ADA, "$first").await);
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
    assert!(request(&ben, ADA, "$waited").is_none() && !waits(&ben, ADA, "$waited").await);
    // Nor when it comes by again.
    hears(&ben, &asks(ADA, "KITCHEN", "$waited", ago(5))).await;
    assert!(is_open(&ben, ADA, "$going"));
    assert!(request(&ben, ADA, "$waited").is_none());
}

/// Answered, declined or gone on with on another device of Ben's: it is over for this one, which
/// was not there. So say his own message in the room, and those of the one who asked that come
/// after an answer; also where they are read before the request.
#[tokio::test]
async fn a_request_answered_on_another_device_does_not_wait() {
    let ada = device(ADA, "STUDIO").await;
    let follow_ups = [
        ("ready", BEN),
        ("cancel", BEN),
        ("start", ADA),
        ("done", ADA),
        ("cancel", ADA),
    ];
    for (kind, sender) in follow_ups {
        for request_first in [true, false] {
            let ben = device(BEN, "NEW").await;
            let asked = asks(ADA, "STUDIO", "$first", ago(3));
            if request_first {
                hears(&ben, &asked).await;
                // (What somebody else says of it is nothing to go by.)
                hears(&ben, &follows(kind, EVE, "$first")).await;
                assert!(waits(&ben, ADA, "$first").await, "{kind} of somebody else");
            }
            hears(&ben, &follows(kind, sender, "$first")).await;
            assert!(!waits(&ben, ADA, "$first").await, "{kind} of {sender}");
            hears(&ben, &asked).await;
            assert!(
                !waits(&ben, ADA, "$first").await,
                "again, {kind} of {sender}"
            );
            learns(&ben, &ada).await;
            assert!(request(&ben, ADA, "$first").is_none(), "{kind} of {sender}");
            // The next one is another matter.
            hears(&ben, &asks(ADA, "STUDIO", "$second", ago(1))).await;
            assert!(is_open(&ben, ADA, "$second"), "after {kind} of {sender}");
        }
    }
}

/// A request stands for ten minutes. Once they are over it waits no more, also where nothing has
/// come in since that would have had it tidied away: the app is paused, or its session has
/// ended.
#[tokio::test]
async fn a_request_waits_for_as_long_as_it_stands() {
    let ben = device(BEN, "NEW").await;
    hears(&ben, &asks(ADA, "STUDIO", "$first", ago(597))).await;
    assert!(waits(&ben, ADA, "$first").await);
    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    assert!(!waits(&ben, ADA, "$first").await);
}

/// However many one person sends, few wait. Of the many strangers who can write to a device
/// without sharing a room, none takes the place of somebody in a room with Ben; that takes as
/// many people in rooms with him. And his own devices make room for nobody.
#[tokio::test]
async fn few_requests_wait() {
    let ben = device(BEN, "NEW").await;
    hears(&ben, &asks(ADA, "STUDIO", "$ada", ago(5))).await;
    syncs(&ben, vec![asks_directly(BEN, "OLD", "own", ago(5))]).await;
    let sent = ago(4);
    for n in 0..100 {
        let id = format!("$eve{n}");
        hears(&ben, &asks(EVE, &format!("FAKE{n}"), &id, sent)).await;
    }
    let mut waiting = Vec::new();
    for n in 0..100 {
        if waits(&ben, EVE, &format!("$eve{n}")).await {
            waiting.push(n);
        }
    }
    assert_eq!(waiting, [96, 97, 98, 99]);
    assert!(waits(&ben, ADA, "$ada").await && waits(&ben, BEN, "own").await);

    let many = |n: usize| (format!("@many{n}:example.org"), format!("$many{n}"));
    let strangers = (0..100).map(many);
    let asked = strangers.map(|(user, id)| asks_directly(&user, "ONE", &id, sent));
    syncs(&ben, asked.collect()).await;
    let mut waiting = 0;
    for (user, id) in (0..100).map(many) {
        waiting += usize::from(waits(&ben, &user, &id).await);
    }
    assert_eq!(waiting, 32 - 5);
    assert!(waits(&ben, ADA, "$ada").await, "pushed out by strangers");
    assert!(waits(&ben, BEN, "own").await, "pushed out by strangers");

    let mut waiting = 0;
    for (user, id) in (100..200).map(many) {
        hears(&ben, &asks(&user, "ONE", &id, sent)).await;
    }
    for (user, id) in (0..200).map(many) {
        waiting += usize::from(waits(&ben, &user, &id).await);
    }
    assert_eq!(waiting, 32);
    // With that many people in rooms with him, the oldest goes, whoever's it is.
    assert!(!waits(&ben, ADA, "$ada").await);
    assert!(waits(&ben, BEN, "own").await, "pushed out by others");
}

/// Cancellations of requests that never were do not have a real one forgotten that has ended.
#[tokio::test]
async fn what_ended_is_not_forgotten_for_what_never_was() {
    let (ada, ben) = (device(ADA, "STUDIO").await, device(BEN, "NEW").await);
    learns(&ben, &ada).await;
    let first = asks(ADA, "STUDIO", "$first", ago(5));
    hears(&ben, &first).await;
    hears(&ben, &calls_off(ADA, "$first")).await;
    syncs(&ben, Vec::new()).await;
    // One that was called off before it could be read, too.
    hears(&ben, &calls_off(ADA, "$second")).await;
    for n in 0..100 {
        hears(&ben, &calls_off(EVE, &format!("$never{n}"))).await;
    }
    hears(&ben, &first).await;
    hears(&ben, &asks(ADA, "STUDIO", "$second", ago(4))).await;
    for id in ["$first", "$second"] {
        assert!(request(&ben, ADA, id).is_none(), "{id}");
    }
    for n in 0..100 {
        let user = format!("@many{n}:example.org");
        hears(&ben, &calls_off(&user, &format!("$never{n}"))).await;
    }
    hears(&ben, &first).await;
    assert!(request(&ben, ADA, "$first").is_none());
}
