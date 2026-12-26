//! What our copy of the SDK's crypto machine does with a request to verify that comes before the
//! keys of the device it is from (vendor/README.md), tried out on two devices without a server:
//! the test hands each what the other published and said. With a server and all of the core, in
//! `tests/early_request/`.

use std::{collections::BTreeMap, sync::Arc};

use matrix_sdk::ruma::{
    EventId, MilliSecondsSinceUnixEpoch, OwnedDeviceId, RoomId, TransactionId, UserId,
    api::client::{keys::get_keys, message::send_message_event, sync::sync_events::DeviceLists},
    events::{
        AnyMessageLikeEvent, AnyToDeviceEvent, MessageLikeEventContent,
        key::verification::{VerificationMethod, cancel::CancelCode},
    },
    serde::Raw,
};
use matrix_sdk_crypto::{
    DecryptionSettings, EncryptionSyncChanges, OlmMachine, OlmMachineBuilder, TrustRequirement,
    UserIdentity, Verification, VerificationRequest, VerificationRequestState,
    store::MemoryStore,
    types::requests::{AnyOutgoingRequest, OutgoingVerificationRequest, RoomMessageRequest},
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

/// The ID of a request in a room is known to all who are there, and anybody can ask Ben directly
/// under that very ID. His answer on another device is for the one in the room all the same.
#[tokio::test]
async fn an_answer_on_another_device_is_for_the_request_of_that_room() {
    let (ada, eve) = (device(ADA, "STUDIO").await, device(EVE, "ATTIC").await);
    let ben = device(BEN, "NEW").await;
    learns(&ben, &eve).await;
    hears(&ben, &asks(ADA, "STUDIO", "$first", ago(5))).await;
    syncs(&ben, vec![asks_directly(EVE, "ATTIC", "$first", ago(4))]).await;
    assert!(waits(&ben, ADA, "$first").await && is_open(&ben, EVE, "$first"));
    hears(&ben, &follows("ready", BEN, "$first")).await;
    assert!(!waits(&ben, ADA, "$first").await, "answered, and waits on");
    assert!(is_open(&ben, EVE, "$first"), "hers was not answered");
    learns(&ben, &ada).await;
    assert!(request(&ben, ADA, "$first").is_none());

    // The same once hers has ended and was tidied away.
    request(&ben, EVE, "$first").unwrap().cancel();
    let ben = device(BEN, "NEW").await;
    learns(&ben, &eve).await;
    syncs(&ben, vec![asks_directly(EVE, "ATTIC", "$first", ago(4))]).await;
    request(&ben, EVE, "$first").unwrap().cancel();
    syncs(&ben, Vec::new()).await;
    hears(&ben, &asks(ADA, "STUDIO", "$first", ago(5))).await;
    hears(&ben, &follows("ready", BEN, "$first")).await;
    assert!(!waits(&ben, ADA, "$first").await, "answered, and waits on");
}

/// However many requests somebody has made and ended, what has ended of others is known.
#[tokio::test]
async fn what_ended_is_not_forgotten_for_the_requests_of_somebody_else() {
    let (ada, eve) = (device(ADA, "STUDIO").await, device(EVE, "ATTIC").await);
    let ben = device(BEN, "NEW").await;
    learns(&ben, &ada).await;
    learns(&ben, &eve).await;
    let first = asks(ADA, "STUDIO", "$first", ago(5));
    hears(&ben, &first).await;
    request(&ben, ADA, "$first").unwrap().cancel();
    syncs(&ben, Vec::new()).await;
    let sent = ago(3);
    let hers = (0..200).map(|n| asks_directly(EVE, "ATTIC", &format!("eve{n}"), sent));
    syncs(&ben, hers.collect()).await;
    syncs(&ben, Vec::new()).await;
    hears(&ben, &first).await;
    assert!(request(&ben, ADA, "$first").is_none(), "open again");
}

/// The device becomes known without an answer about keys here (another process on the same store
/// had it), and its next request is taken up and declined: the first one, which waited, is not
/// taken up after it.
#[tokio::test]
async fn a_request_that_waited_does_not_come_up_after_a_later_one() {
    let ada = device(ADA, "STUDIO").await;
    let store = Arc::new(MemoryStore::new());
    let (user, id) = (
        <&UserId>::try_from(BEN).unwrap(),
        OwnedDeviceId::from("NEW"),
    );
    let on_the_store = async || {
        let builder = OlmMachineBuilder::new(user, &id).with_crypto_store(store.clone());
        builder.build().await.unwrap()
    };
    let (ben, other) = (on_the_store().await, on_the_store().await);
    hears(&ben, &asks(ADA, "STUDIO", "$first", ago(5))).await;
    learns(&other, &ada).await;
    hears(&ben, &asks(ADA, "STUDIO", "$second", ago(2))).await;
    assert!(is_open(&ben, ADA, "$second"));
    request(&ben, ADA, "$second").unwrap().cancel();
    syncs(&ben, Vec::new()).await;
    assert!(!waits(&ben, ADA, "$first").await);
    assert!(request(&ben, ADA, "$first").is_none(), "taken up after all");
}

/// The cancellations that `here` has to send, by the request they are of.
async fn calling_off(here: &OlmMachine) -> Vec<String> {
    let mut called_off = Vec::new();
    for out in here.outgoing_requests().await.unwrap() {
        let content = match out.request() {
            AnyOutgoingRequest::RoomMessage(r) => serde_json::to_value(&r.content).unwrap(),
            AnyOutgoingRequest::ToDeviceRequest(r) => {
                let to = r
                    .messages
                    .values()
                    .flat_map(|devices| devices.values())
                    .next();
                serde_json::from_str(to.unwrap().json().get()).unwrap()
            }
            _ => continue,
        };
        assert!(content["code"].is_string(), "not a cancellation: {content}");
        let of = [
            &content["m.relates_to"]["event_id"],
            &content["transaction_id"],
        ];
        called_off.push(of.iter().find_map(|of| of.as_str()).unwrap().to_owned());
    }
    called_off
}

/// A request that is left out for the one going on is called off, as one that comes in its midst
/// is: whoever asked would wait ten minutes for nothing. The one going on is not.
#[tokio::test]
async fn who_is_left_out_is_told() {
    let (studio, kitchen) = (device(ADA, "STUDIO").await, device(ADA, "KITCHEN").await);
    for directly in [false, true] {
        let ben = device(BEN, "NEW").await;
        if directly {
            syncs(&ben, vec![asks_directly(ADA, "KITCHEN", "$waited", ago(5))]).await;
        } else {
            hears(&ben, &asks(ADA, "KITCHEN", "$waited", ago(5))).await;
        }
        learns(&ben, &studio).await;
        hears(&ben, &asks(ADA, "STUDIO", "$going", ago(2))).await;
        assert_eq!(calling_off(&ben).await, [""; 0]);
        learns(&ben, &kitchen).await;
        assert_eq!(calling_off(&ben).await, ["$waited"], "directly: {directly}");
        assert!(is_open(&ben, ADA, "$going"));
        assert!(request(&ben, ADA, "$waited").is_none());
    }
}

/// A request that is here, and is answered or declined on another device of Ben's: it is over on
/// this one too, with nothing to say to anybody; and it is not in the way of the next one.
#[tokio::test]
async fn a_request_answered_on_another_device_is_over_on_this_one() {
    let (ada, eve) = (device(ADA, "STUDIO").await, device(EVE, "ATTIC").await);
    for kind in ["ready", "cancel"] {
        let ben = device(BEN, "NEW").await;
        learns(&ben, &ada).await;
        learns(&ben, &eve).await;
        hears(&ben, &asks(ADA, "STUDIO", "$first", ago(3))).await;
        let first = request(&ben, ADA, "$first").unwrap();
        hears(&ben, &follows(kind, EVE, "$first")).await;
        assert!(is_open(&ben, ADA, "$first"), "{kind} of somebody else");
        hears(&ben, &follows(kind, BEN, "$first")).await;
        let VerificationRequestState::Cancelled(info) = first.state() else {
            panic!("{kind}: still {:?}", first.state());
        };
        assert_eq!(*info.cancel_code(), CancelCode::Accepted, "{kind}");
        assert!(!info.cancelled_by_us(), "{kind}");
        assert!(calling_off(&ben).await.is_empty(), "{kind}");
        hears(&ben, &asks(ADA, "STUDIO", "$second", ago(1))).await;
        assert!(is_open(&ben, ADA, "$second"), "after {kind}");
    }

    // One that is answered here goes on, whatever this device hears of its own words.
    let ben = device(BEN, "NEW").await;
    learns(&ben, &ada).await;
    hears(&ben, &asks(ADA, "STUDIO", "$first", ago(3))).await;
    let first = request(&ben, ADA, "$first").unwrap();
    first.accept().unwrap();
    hears(&ben, &follows("ready", BEN, "$first")).await;
    assert!(first.is_ready());
}

/// Has `here` learn of `other` and its user's identity, both made for this.
async fn learns_who_it_is(here: &OlmMachine, other: &OlmMachine) {
    let made = other.bootstrap_cross_signing(false).await.unwrap();
    let published = other.outgoing_requests().await.unwrap();
    let keys = made.upload_keys_req.iter().chain(&published);
    let mut keys = keys.filter_map(|request| match request.request() {
        AnyOutgoingRequest::KeysUpload(upload) => upload.device_keys.clone(),
        _ => None,
    });
    let keys = keys.next_back().expect("the keys of a new device");
    let user = other.user_id().to_owned();
    let signing = made.upload_signing_keys_req;
    let mut answer = get_keys::v3::Response::new();
    let devices = BTreeMap::from([(other.device_id().to_owned(), keys)]);
    answer.device_keys.insert(user.clone(), devices);
    let key = signing.master_key.unwrap().to_raw();
    answer.master_keys.insert(user.clone(), key);
    let key = signing.self_signing_key.unwrap().to_raw();
    answer.self_signing_keys.insert(user, key);
    here.mark_request_as_sent(&TransactionId::new(), &answer)
        .await
        .unwrap();
}

/// Has `to` hear what `from` sends in the room.
async fn says(from: &OlmMachine, to: &OlmMachine, said: &RoomMessageRequest) {
    let content = serde_json::to_value(&said.content).unwrap();
    let kind = said.content.event_type().to_string();
    let id = format!("${}", said.txn_id);
    let sender = from.user_id().as_str();
    hears(to, &message(&kind, sender, &id, ago(0), &content)).await;
}

async fn says_at_once(from: &OlmMachine, to: &OlmMachine, said: OutgoingVerificationRequest) {
    let OutgoingVerificationRequest::InRoom(said) = said else {
        panic!("not in the room: {said:?}");
    };
    says(from, to, &said).await;
}

/// Has the two hear what the other's machine has queued for the room, until there is nothing.
async fn talk(one: &OlmMachine, two: &OlmMachine) {
    let mut quiet = false;
    while !quiet {
        quiet = true;
        for (from, to) in [(one, two), (two, one)] {
            for out in from.outgoing_requests().await.unwrap() {
                let AnyOutgoingRequest::RoomMessage(said) = out.request() else {
                    continue;
                };
                quiet = false;
                let id = EventId::parse(format!("${}", said.txn_id)).unwrap();
                let sent = send_message_event::v3::Response::new(id);
                from.mark_request_as_sent(out.request_id(), &sent)
                    .await
                    .unwrap();
                says(from, to, said).await;
            }
        }
    }
}

/// Two verifications of the same two people, one right behind the other: the first one, done and
/// not tidied away yet (the encryption sync does that), does not end the second.
#[tokio::test]
async fn two_verifications_in_a_row_are_both_done() {
    let (ada, ben) = (device(ADA, "STUDIO").await, device(BEN, "NEW").await);
    learns_who_it_is(&ada, &ben).await;
    learns_who_it_is(&ben, &ada).await;
    let emoji = || vec![VerificationMethod::SasV1];
    let room = <&RoomId>::try_from("!studio:example.org").unwrap();
    for (id, sent) in [("$first", ago(9)), ("$second", ago(3))] {
        let who = ada.get_identity(ben.user_id(), None).await.unwrap();
        let Some(UserIdentity::Other(who)) = who else {
            panic!("no identity");
        };
        let event = <&EventId>::try_from(id).unwrap();
        let asked = who.request_verification(room, event, Some(emoji()));
        hears(&ben, &asks(ADA, "STUDIO", id, sent)).await;
        assert!(is_open(&ben, ADA, id), "{id}");
        let got = request(&ben, ADA, id).unwrap();
        says_at_once(&ben, &ada, got.accept_with_methods(emoji()).unwrap()).await;
        let (hers, start) = asked.start_sas().await.unwrap().expect("a comparison");
        says_at_once(&ada, &ben, start).await;
        let Some(Verification::SasV1(his)) = ben.get_verification(ada.user_id(), id) else {
            panic!("no comparison");
        };
        assert!(!his.is_cancelled(), "{id}: {:?}", his.cancel_info());
        says_at_once(&ben, &ada, his.accept().unwrap()).await;
        talk(&ada, &ben).await;
        for (sas, from, to) in [(&hers, &ada, &ben), (&*his, &ben, &ada)] {
            for said in sas.confirm().await.unwrap().0 {
                says_at_once(from, to, said).await;
            }
        }
        talk(&ada, &ben).await;
        assert!(asked.is_done() && got.is_done(), "{id}");
        assert!(hers.is_done() && his.is_done(), "{id}");
    }
}
