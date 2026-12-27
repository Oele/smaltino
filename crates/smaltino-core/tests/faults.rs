//! End-to-end tests of the core with a proxy between it and the homeserver that makes chosen
//! requests go wrong (`scripts/lab-proxy.py`): answers that come late, never, or without a
//! part. Each test forces an ordering that otherwise shows up once in dozens of runs, so one
//! run is enough to know.
//!
//! They run like the tests in `lab.rs`, when `SMALTINO_LAB_URL` is set, and need `python3`.

#![recursion_limit = "256"]

use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

use matrix_sdk::{
    encryption::vodozemac::{
        self, Curve25519PublicKey, Curve25519SecretKey, Ed25519PublicKey, Ed25519SecretKey,
        megolm::{GroupSession, SessionConfig, SessionKey},
        pk_encryption::PkEncryption,
    },
    ruma::{UserId, events::room::message::RoomMessageEventContent},
};
use matrix_sdk_crypto::{
    backups::MegolmV1BackupKey,
    olm::{ExportedRoomKey, InboundGroupSession},
};
use serde_json::json;
use smaltino_core::{
    Announcement, App, Attachment, BundledPreview, CallHandle, CallStatus, CallUpdate, Device,
    DeviceTrust, EventBody, Failure, Hearing, Membership, Notifying, OutgoingPreview,
    RecoveryStatus, Ring, RoomListHandle, RoomSummary, SearchFilter, Security, SendState,
    SignOutRisk, Status, StoreConfig, SyncState, TimelineHandle, TimelineItem, Verification,
};
use tokio::sync::watch;

mod call_outage;
mod common;
mod dead_connection;
mod early_request;
mod missed_wakeups;
mod other_app;
use common::{
    Passed, Proxy, TIMEOUT, accept_until_comparing, api_create_encrypted_room, api_login,
    ask_and_see, channel, collecting, emoji_shown, find, has_text, is_sent, is_trusted, lab_url,
    register, security, sign_in, syncing, text_of, token, verification, wait_for,
    wait_until_client_knows, wait_until_known, wait_until_reachable, wait_while_sending,
    wait_within,
};
use other_app::another_app;

/// The sliding sync request, as the `path` of a proxy rule.
// Sliding sync in either form: the unstable one, or `/_matrix/client/v4/sync` as MSC4186 was
// accepted, which the client speaks to a server that offers it.
const SYNC: &str = "(simplified_msc3575|client/v4)/sync";
/// With [`SYNC`], as the `body` of a rule: the connection that carries what encryption
/// needs, which is device lists, key counts and to-device messages.
const ENCRYPTION: &str = r#""conn_id":"encryption""#;
/// The other connection: rooms and what happens in them.
const ROOM_LIST: &str = r#""conn_id":"room-list""#;
/// Where a sync answer says whose devices have changed, as the `member` of a `strip` rule.
const DEVICE_LISTS: [&str; 3] = ["extensions", "e2ee", "device_lists"];
/// Where a sync answer brings what the account keeps for itself, among it its rules for what
/// is heard of (`m.push_rules`), as the `member` of a `strip` rule.
const ACCOUNT_DATA: [&str; 3] = ["extensions", "account_data", "global"];
/// With [`SYNC`], as the `response` of a rule: a sync answer that brings the account's rules
/// for what is heard of.
const BRINGS_RULES: &str = r#""type":"m\.push_rules""#;

fn store_in(dir: &tempfile::TempDir) -> StoreConfig {
    StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    }
}

/// `query` with more members: a rule made from the description of the requests it is about.
fn with(query: &serde_json::Value, more: serde_json::Value) -> serde_json::Value {
    let mut rule = query.clone();
    if let (Some(rule), serde_json::Value::Object(more)) = (rule.as_object_mut(), more) {
        rule.extend(more);
    }
    rule
}

/// How many of a room's message keys are in the account's backup on the server.
async fn backed_up_sessions(lab: &str, token: &str, room_id: &str) -> usize {
    let http = reqwest::Client::new();
    let get = |path: String| {
        let request = http
            .get(format!("{lab}/_matrix/client/v3/room_keys/{path}"))
            .bearer_auth(token);
        async move {
            let response = request.send().await.expect("lab server reachable");
            response
                .json::<serde_json::Value>()
                .await
                .expect("a JSON response")
        }
    };
    let Some(version) = get("version".to_owned()).await["version"]
        .as_str()
        .map(str::to_owned)
    else {
        return 0;
    };
    get(format!("keys/{room_id}?version={version}")).await["sessions"]
        .as_object()
        .map_or(0, serde_json::Map::len)
}

/// Over sliding sync the SDK uploads new message keys to the backup only when the next
/// answer of its encryption sync arrives. Here none arrives, and the key of a sent message
/// must be in the backup all the same: the core asks for the upload itself.
#[tokio::test(flavor = "multi_thread")]
async fn message_key_reaches_the_backup_without_an_encryption_sync_answer() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let name = format!("uma{}", common::run());
    register(&lab, &name, "uma-secret-1").await;
    let (uma, _uma_sub, mut uma_rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "uma-secret-1").await;
    let (_security_sub, mut uma_security) = security(&uma);
    wait_for(&mut uma_security, "the device backing up", is_trusted).await;
    let room = uma
        .create_room(Some("Diary"), &[], true, None)
        .await
        .unwrap();
    // A room can show up before the server has finished setting it up; a message sent then
    // would not be encrypted and have no key to back up.
    wait_for(&mut uma_rooms, "the room, encrypted", |rooms| {
        find(rooms, &room).filter(|r| r.is_encrypted).map(|_| ())
    })
    .await;
    let (on_items, mut uma_items) = channel::<Vec<TimelineItem>>();
    let timeline = uma.open_timeline(&room, on_items).await.unwrap();

    // From here on no answer of the encryption sync reaches the device, whatever makes the
    // homeserver give one.
    let token = token(&uma);
    let encryption_sync = json!({ "path": SYNC, "body": ENCRYPTION, "token": token });
    proxy
        .add(&with(&encryption_sync, json!({ "action": "hold" })))
        .await;

    timeline.send_text("dear diary").await.unwrap();
    wait_for(&mut uma_items, "the message sent", |i| {
        is_sent(i, "dear diary")
    })
    .await;
    let started = std::time::Instant::now();
    while backed_up_sessions(&lab, &token, &room).await == 0 {
        assert!(
            started.elapsed() < TIMEOUT,
            "the key of the message never reached the backup"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    eprintln!(
        "{:>6} ms  the key of the message is in the backup",
        started.elapsed().as_millis()
    );

    // The proxy did see the encryption sync, and its last request is still without an
    // answer: the upload did not ride on one.
    let seen = proxy.log(&encryption_sync).await;
    let last = seen
        .last()
        .expect("the encryption sync went through the proxy");
    assert_ne!(last.state, "done", "an encryption sync answer got through");
}

/// The SDK drops a verification request from a device it has not heard of. A new sign-in
/// that asks at once meets that when the homeserver is late in telling the account's other
/// devices about it, as Synapse sometimes is. Here the trusted device is
/// not told at all. The core then asks the homeserver for the account's devices itself, and
/// the request, kept until then, is taken up without being asked again.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn verification_request_from_a_device_the_receiver_was_not_told_of() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("vera{}", common::run());
    register(&lab, &name, "vera-secret-1").await;

    let (laptop, _laptop_sub, _laptop_rooms) =
        syncing(&store, proxy.url(), &name, "vera-secret-1").await;
    let (_laptop_security_sub, mut laptop_security) = security(&laptop);
    wait_for(&mut laptop_security, "the first device trusted", is_trusted).await;
    let (_laptop_stage_sub, mut laptop_stage) = verification(&laptop);

    // From here on the laptop's sync answers arrive without the part that says whose
    // devices have changed. To-device messages, in the same answers, still come through.
    let laptop_sync = json!({ "path": SYNC, "body": ENCRYPTION, "token": token(&laptop) });
    let untold = json!({ "action": "strip", "member": DEVICE_LISTS });
    proxy.add(&with(&laptop_sync, untold)).await;

    let (phone, _phone_sub, _phone_rooms) = syncing(&store, &lab, &name, "vera-secret-1").await;
    let (_phone_security_sub, mut phone_security) = security(&phone);
    wait_for(&mut phone_security, "the phone unverified", |s| {
        s.as_ref()
            .filter(|s| s.device == DeviceTrust::Unverified)
            .map(|_| ())
    })
    .await;
    let (_phone_stage_sub, mut phone_stage) = verification(&phone);

    // The phone asks. The request reaches the laptop in a sync answer, and the laptop asks
    // for the account's devices, which it is told a moment later.
    let devices = json!({ "path": "/keys/query$", "token": token(&laptop) });
    let late = proxy
        .add(&with(&devices, json!({ "action": "hold" })))
        .await;
    phone.request_verification().await.unwrap();
    let carried_request = json!({ "response": r"m\.key\.verification\.request" });
    let delivered = proxy
        .wait_for(
            "the request delivered to the laptop",
            &with(&laptop_sync, carried_request),
            |answers| answers.iter().find(|a| a.state == "done").map(|a| a.id),
        )
        .await;
    proxy
        .wait_for(
            "the laptop asking for the account's devices",
            &with(&devices, json!({ "since": delivered })),
            one_held,
        )
        .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        *laptop_stage.borrow(),
        Verification::Idle,
        "the laptop was not to know the phone yet"
    );
    proxy.remove(late).await;
    wait_for(&mut laptop_stage, "the request taken up", |stage| {
        matches!(stage, Verification::Requested { device_id, .. } if device_id == phone.device_id())
            .then_some(())
    })
    .await;

    // What the laptop learned that way is enough to see the verification through and to
    // hand the phone the account's secrets.
    let (on_phone, on_laptop) =
        accept_until_comparing(&laptop, &mut laptop_stage, &mut phone_stage).await;
    assert_eq!(on_phone, on_laptop);
    phone.confirm_verification().await.unwrap();
    wait_for(
        &mut phone_stage,
        "the phone waiting for the laptop",
        |stage| (*stage == Verification::Confirmed).then_some(()),
    )
    .await;
    laptop.confirm_verification().await.unwrap();
    for (stage, what) in [
        (&mut phone_stage, "done on the phone"),
        (&mut laptop_stage, "done on the laptop"),
    ] {
        wait_for(stage, what, |stage| {
            (*stage == Verification::Done).then_some(())
        })
        .await;
    }
    wait_for(&mut phone_security, "the phone trusted", is_trusted).await;
}

/// The everyday way into the same corner: the trusted device is out of reach while the new
/// one signs in and asks. Back in reach, it gets the news of the new device and the request
/// in one answer; the SDK reads the request first, and used to drop it. It is taken up once
/// the new device's keys have been asked for, and need not be asked again.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn verification_request_that_arrives_with_the_news_of_its_device() {
    let Some(lab) = lab_url() else { return };
    // Only the laptop is behind the proxy: it is the one that is out of reach for a while.
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("walt{}", common::run());
    register(&lab, &name, "walt-secret-1").await;
    let (laptop, _laptop_sub, _laptop_rooms) =
        syncing(&store, proxy.url(), &name, "walt-secret-1").await;
    let (_laptop_security_sub, mut laptop_security) = security(&laptop);
    wait_for(&mut laptop_security, "the first device trusted", is_trusted).await;
    let (_laptop_stage_sub, mut laptop_stage) = verification(&laptop);

    // While the phone signs in and asks, the laptop's encryption sync gets nowhere: an
    // answer on its way to the laptop is lost, and what the laptop asks next waits at the
    // proxy. (Failing its requests instead would have the SDK give up after a few tries and
    // start its sync afresh, and how that goes depends on how long the phone takes.)
    let laptop_sync = json!({ "path": SYNC, "body": ENCRYPTION, "token": token(&laptop) });
    let before_the_rules = proxy.log(&laptop_sync).await.len();
    let waiting = proxy
        .add(&with(&laptop_sync, json!({ "action": "stall" })))
        .await;
    let losing = proxy
        .add(&with(&laptop_sync, json!({ "action": "drop" })))
        .await;
    let (phone, _phone_sub, _phone_rooms) = syncing(&store, &lab, &name, "walt-secret-1").await;
    let (_phone_security_sub, mut phone_security) = security(&phone);
    wait_for(&mut phone_security, "the phone unverified", |s| {
        s.as_ref()
            .filter(|s| s.device == DeviceTrust::Unverified)
            .map(|_| ())
    })
    .await;
    // The phone asks once its own keys are on the server. Asking sooner, the request can
    // overtake the news of the phone on its way to the laptop.
    wait_until_reachable(&lab, &phone).await;
    phone.request_verification().await.unwrap();
    // The laptop is out of reach once nothing of its encryption sync is with the server
    // any more and its next request waits at the proxy. A busy server takes up to a second
    // to answer a waiting request that has news; taking the rules away before that would
    // let the news of the phone through ahead of the request.
    proxy
        .wait_for("the laptop out of reach", &laptop_sync, |requests| {
            let waiting_here = requests
                .iter()
                .any(|r| r.state == "held" && r.fault.as_deref() == Some("stall"));
            let with_the_server = requests.iter().any(|r| r.state == "upstream");
            (waiting_here && !with_the_server).then_some(())
        })
        .await;
    proxy.remove(losing).await;
    proxy.remove(waiting).await;

    // The request reaches the laptop in the answer that also announces the phone, and the
    // laptop is done with that answer when it sends its next sync request.
    let carried_request = json!({ "response": r"m\.key\.verification\.request" });
    let delivered = proxy
        .wait_for(
            "the request delivered to the laptop",
            &with(&laptop_sync, carried_request),
            |answers| answers.iter().find(|a| a.state == "done").map(|a| a.id),
        )
        .await;
    let announced = json!({ "response": r#""changed":\s*\["@"# });
    let announcing = |answers: Vec<Passed>| answers.iter().map(|a| a.id).collect::<Vec<_>>();
    let announcements = announcing(proxy.log(&with(&laptop_sync, announced.clone())).await);
    if !announcements.contains(&delivered) {
        // Not the situation this test is about: the server handed over the request without
        // the news of the device that sent it. Seen about once in fifty runs against
        // asaroton and not explained. Whether the news came afterwards is worth knowing.
        tokio::time::sleep(Duration::from_secs(3)).await;
        let later = announcing(proxy.log(&with(&laptop_sync, announced)).await);
        // Each answer as "number@start+duration state/fault", with a star if it had news.
        let all = proxy
            .log(&laptop_sync)
            .await
            .iter()
            .map(|a| {
                format!(
                    "{}@{}+{}ms {}/{}{}",
                    a.id,
                    a.at,
                    a.ms.map_or_else(|| "?".to_owned(), |ms| ms.to_string()),
                    a.state,
                    a.fault.as_deref().unwrap_or("-"),
                    if later.contains(&a.id) { "*" } else { "" }
                )
            })
            .collect::<Vec<_>>();
        eprintln!(
            "NOTED: the verification request came in answer {delivered} of the laptop's \
             encryption sync without the news of a changed device, which was in \
             {announcements:?}; three seconds later the answers were {all:?}, the first \
             {before_the_rules} from before the laptop was cut off; the laptop's stage: {:?}",
            *laptop_stage.borrow()
        );
        return;
    }
    wait_for(&mut laptop_stage, "the request on the laptop", |stage| {
        matches!(stage, Verification::Requested { device_id, .. } if device_id == phone.device_id())
            .then_some(())
    })
    .await;
}

/// Two devices of one account comparing emoji, both signed in through a proxy: the laptop
/// trusted, the phone new and the one that asked.
struct Comparing {
    laptop: App,
    laptop_stage: watch::Receiver<Verification>,
    phone: App,
    phone_stage: watch::Receiver<Verification>,
    phone_security: watch::Receiver<Option<smaltino_core::Security>>,
    /// What keeps the updates above coming.
    _kept: (
        [smaltino_core::RoomListHandle; 2],
        [watch::Receiver<Vec<RoomSummary>>; 2],
        [smaltino_core::Subscription; 4],
    ),
}

/// Signs `name` in twice at `proxy` and has the second device ask the first to verify it,
/// up to where both show what to compare.
async fn comparing_through(lab: &str, proxy: &Proxy, store: &StoreConfig, name: &str) -> Comparing {
    register(lab, name, "mira-secret-1").await;
    let (laptop, laptop_sub, laptop_rooms) =
        syncing(store, proxy.url(), name, "mira-secret-1").await;
    let (laptop_security_sub, mut laptop_security) = security(&laptop);
    wait_for(&mut laptop_security, "the first device trusted", is_trusted).await;
    let (laptop_stage_sub, mut laptop_stage) = verification(&laptop);
    let (phone, phone_sub, phone_rooms) = syncing(store, proxy.url(), name, "mira-secret-1").await;
    let (phone_security_sub, mut phone_security) = security(&phone);
    wait_for(&mut phone_security, "the phone unverified", |s| {
        s.as_ref()
            .filter(|s| s.device == DeviceTrust::Unverified)
            .map(|_| ())
    })
    .await;
    let (phone_stage_sub, mut phone_stage) = verification(&phone);
    ask_and_see(&phone, &mut laptop_stage).await;
    let (on_phone, on_laptop) =
        accept_until_comparing(&laptop, &mut laptop_stage, &mut phone_stage).await;
    assert_eq!(on_phone, on_laptop);
    Comparing {
        laptop,
        laptop_stage,
        phone,
        phone_stage,
        phone_security,
        _kept: (
            [laptop_sub, phone_sub],
            [laptop_rooms, phone_rooms],
            [
                laptop_security_sub,
                laptop_stage_sub,
                phone_security_sub,
                phone_stage_sub,
            ],
        ),
    }
}

/// The flow a verification message belongs to, from the body of the request that sent it
/// to a device (a proxy log entry asked for with `"bodies": true`).
fn flow_of(sent: &Passed) -> Option<String> {
    let body: serde_json::Value = serde_json::from_str(sent.body.as_deref()?).ok()?;
    let to_device = body["messages"].as_object()?.values().next()?;
    let content = to_device.as_object()?.values().next()?;
    content["transaction_id"].as_str().map(str::to_owned)
}

/// Waits until both devices are done, and the phone trusted.
async fn both_done(
    phone_stage: &mut watch::Receiver<Verification>,
    laptop_stage: &mut watch::Receiver<Verification>,
    phone_security: &mut watch::Receiver<Option<smaltino_core::Security>>,
) {
    for (stage, what) in [
        (phone_stage, "done on the phone"),
        (laptop_stage, "done on the laptop"),
    ] {
        wait_for(stage, what, |stage| {
            (*stage == Verification::Done).then_some(())
        })
        .await;
    }
    wait_for(phone_security, "the phone trusted", is_trusted).await;
}

/// The phone confirms first, and has the laptop's "done" before the laptop's MAC: the done
/// sent by the test, with the laptop's access token (see the test below). The done the laptop
/// sends itself, behind its MAC, is answered at the proxy without reaching the server. Ready for
/// the laptop to confirm; returns which requests are the laptop's own done.
async fn with_an_early_done(
    proxy: &Proxy,
    lab: &str,
    comparing: &mut Comparing,
) -> serde_json::Value {
    let Comparing {
        laptop,
        phone,
        phone_stage,
        ..
    } = comparing;
    // The phone confirms first; its MAC names the flow.
    phone.confirm_verification().await.unwrap();
    wait_for(phone_stage, "the phone waiting for the laptop", |stage| {
        (*stage == Verification::Confirmed).then_some(())
    })
    .await;
    let phone_mac = json!({
        "method": "PUT", "path": r"/sendToDevice/m\.key\.verification\.mac/",
        "token": token(phone), "bodies": true,
    });
    let flow_id = proxy
        .wait_for("the phone's MAC sent", &phone_mac, |sent| {
            sent.iter()
                .find(|s| s.state == "done" && s.status == Some(200))
                .and_then(flow_of)
        })
        .await;

    // The laptop's done reaches the phone ahead of the laptop's MAC.
    let early_done = json!({
        "messages": { phone.user_id(): { phone.device_id(): { "transaction_id": flow_id } } },
    });
    let response = reqwest::Client::new()
        .put(format!(
            "{lab}/_matrix/client/v3/sendToDevice/m.key.verification.done/early-{}",
            common::run()
        ))
        .bearer_auth(token(laptop))
        .json(&early_done)
        .send()
        .await
        .expect("lab server reachable");
    assert!(
        response.status().is_success(),
        "the early done: {response:?}"
    );
    let phone_sync = json!({ "path": SYNC, "body": ENCRYPTION, "token": token(phone) });
    let carries_done = json!({ "response": r"m\.key\.verification\.done" });
    let delivered = proxy
        .wait_for(
            "the early done at the phone",
            &with(&phone_sync, carries_done),
            |answers| answers.iter().find(|a| a.state == "done").map(|a| a.id),
        )
        .await;
    proxy
        .wait_for(
            "the phone done with that answer",
            &with(&phone_sync, json!({ "since": delivered })),
            |next| (!next.is_empty()).then_some(()),
        )
        .await;

    // When the laptop confirms, its MAC goes to the phone, its done no further than the proxy.
    let laptop_done = json!({
        "method": "PUT", "path": r"/sendToDevice/m\.key\.verification\.done/",
        "token": token(laptop),
    });
    proxy
        .add(&with(
            &laptop_done,
            json!({ "action": "answer", "json": {} }),
        ))
        .await;
    laptop_done
}

/// The other device's "done" can overtake its MAC on the way here. An app on an SDK that
/// sends its done the moment it is due does that when this device's MAC reaches it while
/// its own MAC is still on its way: smaltino did until 2026-12-01
/// (`a_verification_done_goes_out_behind_its_mac`), and other apps on matrix-sdk-crypto,
/// Element X among them, still do. The SDK dropped a done that came before the MAC, and
/// then waited for it for good: this device stayed at "waiting for the other device" while
/// the other said done, and never got the account's secrets. Now it keeps such a done (our
/// change to matrix-sdk-crypto, vendor/README.md). Seen as
/// `verification_request_from_a_device_the_receiver_was_not_told_of` timing out on a busy
/// machine (2026-11-30: "done on the phone; last seen: Confirmed").
///
/// Since smaltino sends its done behind its MAC, the test sends the laptop's early done
/// itself, with the laptop's access token, and the done the laptop sends after its MAC is
/// answered at the proxy without reaching the server: the early one is all the phone gets.
#[tokio::test(flavor = "multi_thread")]
async fn a_verification_done_that_arrives_before_its_mac_still_ends_it() {
    let Some(lab) = lab_url() else { return };
    // Both devices behind the proxy: the laptop's own done stays there, and the phone's
    // requests and sync answers show which flow this is and when the early done is in.
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("mira{}", common::run());
    let mut comparing = comparing_through(&lab, &proxy, &store, &name).await;
    let laptop_done = with_an_early_done(&proxy, &lab, &mut comparing).await;
    let Comparing {
        laptop,
        mut laptop_stage,
        mut phone_stage,
        mut phone_security,
        ..
    } = comparing;
    laptop.confirm_verification().await.unwrap();
    both_done(&mut phone_stage, &mut laptop_stage, &mut phone_security).await;
    let held_back = proxy.log(&laptop_done).await;
    assert!(
        !held_back.is_empty()
            && held_back
                .iter()
                .all(|done| done.fault.as_deref() == Some("answer")),
        "the laptop's own done was to stay at the proxy: {held_back:#?}"
    );
}

/// A device that is done comparing emoji asks the other devices of its account for the
/// account's secrets (the keys of cross-signing and of the backup) at once, in the same batch
/// of requests as its own "done", and the requests can reach the other device first: they go
/// out side by side, each on a connection of its own over HTTP/1.1, and on a slow network one
/// may wait where another does not. They are sent so when the other device's MAC and done come
/// in together, or the done first (the test above). The SDK on the other side answered a secret
/// request only from a device it had verified by then, and dropped these: the new device was
/// verified, but never got the backup's key, nor the keys to verify others with. Its user
/// could not read older encrypted messages there. Now such a request is kept for a while and
/// answered once its device is verified (our change to matrix-sdk-crypto, vendor/README.md).
/// Found with every answer of the lab proxy slowed (`LAB_PROXY_SLOW_MS=300`, the test above
/// timed out with the phone verified and not backing up, 2026-12-21).
///
/// Smaltino itself sends its secret requests behind its done since (the test below); the
/// phone here plays an app that sends them beside it, as Element X does
/// (`send_secret_requests_behind_done(false)`). Its done stays at the proxy until the laptop
/// has had what the phone asks for.
#[tokio::test(flavor = "multi_thread")]
async fn a_secret_request_that_overtakes_its_done_is_answered_once_verified() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("tove{}", common::run());
    let mut comparing = comparing_through(&lab, &proxy, &store, &name).await;
    comparing
        .phone
        .client()
        .encryption()
        .send_secret_requests_behind_done(false);
    // With the laptop's done in early, the phone is done the moment the laptop's MAC comes,
    // and sends its done and its secret requests in one batch.
    with_an_early_done(&proxy, &lab, &mut comparing).await;
    let Comparing {
        laptop,
        mut laptop_stage,
        phone,
        mut phone_stage,
        mut phone_security,
        ..
    } = comparing;
    let phone_done = json!({
        "method": "PUT", "path": r"/sendToDevice/m\.key\.verification\.done/",
        "token": token(&phone),
    });
    let done_kept = proxy
        .add(&with(&phone_done, json!({ "action": "stall" })))
        .await;
    laptop.confirm_verification().await.unwrap();
    let laptop_sync = json!({ "path": SYNC, "body": ENCRYPTION, "token": token(&laptop) });
    let carries_requests = json!({ "response": r"m\.secret\.request" });
    let delivered = proxy
        .wait_for(
            "the phone's secret requests at the laptop",
            &with(&laptop_sync, carries_requests),
            |answers| answers.iter().find(|a| a.state == "done").map(|a| a.id),
        )
        .await;
    proxy
        .wait_for(
            "the laptop done with that answer",
            &with(&laptop_sync, json!({ "since": delivered })),
            |next| (!next.is_empty()).then_some(()),
        )
        .await;
    proxy
        .wait_for("the phone's done kept", &phone_done, |sent| {
            sent.iter().any(|s| s.state == "held").then_some(())
        })
        .await;
    proxy.remove(done_kept).await;
    both_done(&mut phone_stage, &mut laptop_stage, &mut phone_security).await;
}

/// How long the phone's done stays at the proxy in
/// `secret_requests_go_out_behind_their_done`: requests sent beside it are through by then.
const DONE_KEPT: Duration = Duration::from_secs(3);

/// A device that is done comparing emoji asks the account's other devices for its secrets
/// only once its own "done" is through. It asked in the same batch of requests as the done,
/// and the requests went out side by side (the test above): an app on matrix-sdk-crypto
/// without our change for the receiving side, Element X among them, dropped a request that
/// came before the done that makes the new device verified, and the new device was verified
/// without the backup's key or the keys to verify others with. Now the SDK sends the secret
/// requests behind the done (our change to matrix-sdk, vendor/README.md).
///
/// The laptop here drops early requests as such an app does
/// (`keep_secret_requests_until_verified(false)`). The phone's done stays at the proxy for a
/// while, and no secret request may leave the phone meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn secret_requests_go_out_behind_their_done() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("sela{}", common::run());
    let mut comparing = comparing_through(&lab, &proxy, &store, &name).await;
    comparing
        .laptop
        .client()
        .encryption()
        .keep_secret_requests_until_verified(false)
        .await;
    // As in the test above, the phone is done the moment the laptop's MAC comes.
    with_an_early_done(&proxy, &lab, &mut comparing).await;
    let Comparing {
        laptop,
        mut laptop_stage,
        phone,
        mut phone_stage,
        mut phone_security,
        ..
    } = comparing;
    let phone_done = json!({
        "method": "PUT", "path": r"/sendToDevice/m\.key\.verification\.done/",
        "token": token(&phone),
    });
    let phone_asks = json!({
        "method": "PUT", "path": r"/sendToDevice/m\.secret\.request/",
        "token": token(&phone),
    });
    let done_kept = proxy
        .add(&with(&phone_done, json!({ "action": "stall" })))
        .await;
    laptop.confirm_verification().await.unwrap();
    proxy
        .wait_for("the phone's done kept", &phone_done, |sent| {
            sent.iter().any(|s| s.state == "held").then_some(())
        })
        .await;
    tokio::time::sleep(DONE_KEPT).await;
    let early = proxy.log(&phone_asks).await;
    proxy.remove(done_kept).await;
    // The laptop answers what the phone asks once the phone is verified there.
    both_done(&mut phone_stage, &mut laptop_stage, &mut phone_security).await;
    assert!(
        early.is_empty(),
        "the phone asked for its secrets while its done was still on its way: {early:#?}"
    );
    let done = proxy
        .wait_for("the phone's done through", &phone_done, |sent| {
            sent.iter()
                .find(|s| s.state == "done" && s.status == Some(200))
                .cloned()
        })
        .await;
    let asked = proxy
        .wait_for("the phone's secret requests sent", &phone_asks, |sent| {
            sent.first().cloned()
        })
        .await;
    // `at` and `ms` are whole milliseconds, each rounded.
    assert!(
        asked.at + 2 >= done.at + done.ms.unwrap_or_default(),
        "the phone asked for its secrets before its done was through: {done:#?} {asked:#?}"
    );
}

/// How long a done sent beside its MAC takes at most to show at the proxy, counted from
/// the sync request that follows the answer which made it due.
const EARLY_DONE: Duration = Duration::from_secs(3);

/// This device's "done" goes out only once its MAC is through. The done is due when the
/// other device's MAC reaches this one while this one's own MAC is still on its way: the
/// SDK then sent it with the next batch of what its crypto had queued, beside the MAC, and
/// the two could reach the server in either order. An app on matrix-sdk-crypto without our
/// change for the receiving side (Element X, among others) drops a done that comes before
/// the MAC and waits for one for good (see
/// `a_verification_done_that_arrives_before_its_mac_still_ends_it`). Now the SDK keeps the
/// done until the MAC is sent (our change to matrix-sdk and matrix-sdk-crypto,
/// vendor/README.md). The phone here would take an early done; the order on the wire is
/// what is checked.
#[tokio::test(flavor = "multi_thread")]
async fn a_verification_done_goes_out_behind_its_mac() {
    let Some(lab) = lab_url() else { return };
    // Both devices behind the proxy: the laptop's MAC is kept there, and the phone's MAC
    // is kept from the laptop until then.
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("odin{}", common::run());
    let Comparing {
        laptop,
        mut laptop_stage,
        phone,
        mut phone_stage,
        mut phone_security,
        _kept,
    } = comparing_through(&lab, &proxy, &store, &name).await;

    // The phone confirms first. Its MAC reaches the laptop only once the laptop has
    // confirmed too and its own MAC is on its way, and that one stays at the proxy.
    let laptop_sync = json!({ "path": SYNC, "body": ENCRYPTION, "token": token(&laptop) });
    let carries_mac = json!({ "response": r"m\.key\.verification\.mac" });
    let mac_for_laptop = proxy
        .add(&with(
            &with(&laptop_sync, carries_mac.clone()),
            json!({ "action": "hold" }),
        ))
        .await;
    let laptop_mac = json!({
        "method": "PUT", "path": r"/sendToDevice/m\.key\.verification\.mac/",
        "token": token(&laptop),
    });
    let mac_from_laptop = proxy
        .add(&with(&laptop_mac, json!({ "action": "stall" })))
        .await;
    phone.confirm_verification().await.unwrap();
    wait_for(
        &mut phone_stage,
        "the phone waiting for the laptop",
        |stage| (*stage == Verification::Confirmed).then_some(()),
    )
    .await;
    proxy
        .wait_for(
            "the phone's MAC kept from the laptop",
            &with(&laptop_sync, carries_mac.clone()),
            |answers| answers.iter().any(|a| a.state == "held").then_some(()),
        )
        .await;
    let laptop_done = json!({
        "method": "PUT", "path": r"/sendToDevice/m\.key\.verification\.done/",
        "token": token(&laptop),
    });
    let (confirmed, ()) = tokio::join!(laptop.confirm_verification(), async {
        proxy
            .wait_for("the laptop's MAC kept at the proxy", &laptop_mac, |sent| {
                sent.iter().any(|s| s.state == "held").then_some(())
            })
            .await;
        // The laptop gets the phone's MAC while its own waits: its done is due now.
        proxy.remove(mac_for_laptop).await;
        let delivered = proxy
            .wait_for(
                "the phone's MAC at the laptop",
                &with(&laptop_sync, carries_mac),
                |answers| answers.iter().find(|a| a.state == "done").map(|a| a.id),
            )
            .await;
        proxy
            .wait_for(
                "the laptop done with that answer",
                &with(&laptop_sync, json!({ "since": delivered })),
                |next| (!next.is_empty()).then_some(()),
            )
            .await;
        tokio::time::sleep(EARLY_DONE).await;
        let early = proxy.log(&laptop_done).await;
        assert!(
            early.is_empty(),
            "the laptop sent its done while its MAC was still on its way: {early:#?}"
        );
        proxy.remove(mac_from_laptop).await;
    });
    confirmed.unwrap();

    let mac = proxy
        .wait_for("the laptop's MAC through", &laptop_mac, |sent| {
            sent.iter()
                .find(|s| s.state == "done" && s.status == Some(200))
                .cloned()
        })
        .await;
    let done = proxy
        .wait_for("the laptop's done sent", &laptop_done, |sent| {
            sent.first().cloned()
        })
        .await;
    // `at` and `ms` are whole milliseconds, each rounded.
    let through = mac.at + mac.ms.unwrap_or_default();
    assert!(
        done.at + 2 >= through,
        "the laptop's done left before its MAC was through: {mac:#?} {done:#?}"
    );
    both_done(&mut phone_stage, &mut laptop_stage, &mut phone_security).await;
}

/// A device that asks again while the other device is taking up its earlier request gets
/// the other device's beginning in the request it gave up. Once that request was gone here,
/// the SDK took such a beginning for one of the old kind, made without a request, and kept
/// a comparison for it. When that beginning came in the same sync answer as the acceptance
/// and the beginning of the request asked for instead, the comparison counted as a second
/// verification under way: the SDK ended both, and the user saw "Both devices began
/// comparing at the same moment" (`verifying_with_an_app_that_begins_the_comparison_itself`
/// in the nightly soak, 2026-11-25). The core ends such a comparison itself
/// (`drop_stray_start`), but only once the SDK is through the whole answer. Now the SDK
/// leaves a beginning in a request that has ended here alone (our change to
/// matrix-sdk-crypto, vendor/README.md).
///
/// The other app accepts and begins at once. The new device's encryption sync waits at the
/// proxy while it asks, asks again, and the other app takes up both requests; then all of
/// it reaches the new device in one answer.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_beginning_in_a_request_given_up_does_not_end_the_next() {
    let Some(lab) = lab_url() else { return };
    // Both behind the proxy: the new device's sync waits there, and what the other app
    // sends is seen there.
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("greta{}", common::run());
    register(&lab, &name, "greta-secret-1").await;
    let (other, mut compared) = another_app(
        proxy.url(),
        &name,
        "greta-secret-1",
        "0000000000",
        Duration::ZERO,
    )
    .await;
    let (new, _new_sub, _new_rooms) = syncing(&store, proxy.url(), &name, "greta-secret-1").await;
    let (_security_sub, mut new_security) = security(&new);
    wait_for(&mut new_security, "the new device not verified yet", |s| {
        s.as_ref()
            .filter(|s| s.device == DeviceTrust::Unverified)
            .map(|_| ())
    })
    .await;
    let (_stage_sub, mut stage) = verification(&new);
    // The other app drops a request from a device it has not heard of.
    wait_until_client_knows(&other, &new).await;

    // From here the new device's encryption sync gets nowhere: an answer on its way is lost
    // (what it carried comes again in the next), and what it asks next waits at the proxy.
    let new_sync = json!({ "path": SYNC, "body": ENCRYPTION, "token": token(&new) });
    let waiting = proxy
        .add(&with(&new_sync, json!({ "action": "stall" })))
        .await;
    let losing = proxy
        .add(&with(&new_sync, json!({ "action": "drop" })))
        .await;

    // The new device asks, and the other app accepts and begins. Then the new device asks
    // again, which withdraws the first request, and the other app takes up the second too.
    // Which request a beginning is in, the proxy sees.
    let other_starts = json!({
        "method": "PUT", "path": r"/sendToDevice/m\.key\.verification\.start/",
        "token": other.access_token().expect("signed in"), "bodies": true,
    });
    let begun = |sent: &[Passed]| {
        sent.iter()
            .filter(|s| s.status == Some(200))
            .filter_map(flow_of)
            .collect::<Vec<_>>()
    };
    new.request_verification().await.unwrap();
    wait_for(&mut compared, "the first request taken up", |c| {
        c.as_ref().map(|_| ())
    })
    .await;
    let first = proxy
        .wait_for(
            "the other app's beginning in the first request on the server",
            &other_starts,
            |sent| begun(sent).first().cloned(),
        )
        .await;
    new.request_verification().await.unwrap();
    tokio::time::timeout(TIMEOUT, compared.changed())
        .await
        .expect("the second request taken up")
        .expect("the other app still there");
    let second = proxy
        .wait_for(
            "the other app's beginning in the second request on the server",
            &other_starts,
            |sent| begun(sent).into_iter().find(|flow| *flow != first),
        )
        .await;
    proxy
        .wait_for("the new device out of reach", &new_sync, |requests| {
            let waiting_here = requests
                .iter()
                .any(|r| r.state == "held" && r.fault.as_deref() == Some("stall"));
            let with_the_server = requests.iter().any(|r| r.state == "upstream");
            (waiting_here && !with_the_server).then_some(())
        })
        .await;
    proxy.remove(losing).await;
    proxy.remove(waiting).await;

    // What the other app sent in either request reaches the new device in one answer.
    let carrying = |flow: &str| with(&new_sync, json!({ "response": flow }));
    let answered = |answers: &[Passed]| {
        answers
            .iter()
            .filter(|a| a.state == "done" && a.status == Some(200))
            .map(|a| a.id)
            .collect::<Vec<_>>()
    };
    let delivered = proxy
        .wait_for(
            "the second request's beginning delivered to the new device",
            &carrying(&second),
            |answers| answered(answers).first().copied(),
        )
        .await;
    // (Read once the proxy has noted each answer: an earlier one with the first request's
    // messages could be in the client's hands and still without its status here.)
    let first_delivered = answered(&proxy.log_settled(&carrying(&first)).await);
    assert_eq!(
        first_delivered.first(),
        Some(&delivered),
        "the first request's messages were to come in the answer that brought the second's"
    );

    // The second request goes on to the comparison on both devices.
    let here = wait_for(&mut stage, "emoji on the new device", emoji_shown).await;
    let comparison = tokio::time::timeout(TIMEOUT, async {
        loop {
            let comparison = compared.borrow_and_update().clone();
            if let Some(comparison) = comparison.filter(|sas| sas.emoji().is_some()) {
                return comparison;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("emoji on the other app's device");
    assert_eq!(
        here.iter().map(|e| e.symbol.as_str()).collect::<Vec<_>>(),
        comparison
            .emoji()
            .expect("emoji")
            .iter()
            .map(|e| e.symbol)
            .collect::<Vec<_>>(),
    );
    new.confirm_verification().await.unwrap();
    comparison.confirm().await.unwrap();
    wait_for(&mut stage, "done on the new device", |stage| {
        (*stage == Verification::Done).then_some(())
    })
    .await;
    wait_for(&mut new_security, "the new device verified", |s| {
        s.as_ref()
            .filter(|s| s.device == DeviceTrust::Verified)
            .map(|_| ())
    })
    .await;
}

/// A beginning that arrives in a comparison already under way does not replace it. Two
/// beginnings in one request are settled by the order of the devices that sent them, and
/// before matrix-sdk-crypto 0.20.1 the SDK did that whatever stage the comparison had
/// reached: a beginning from the device that comes first in that order swapped a comparison
/// of its own in, which a server could send (GHSA-45gv-27rj-p9hg). Here the device that
/// comes first sends that second beginning itself, with its own access token, once both
/// show their emoji: the comparison goes on as it was and ends on both devices.
#[tokio::test(flavor = "multi_thread")]
async fn a_second_beginning_does_not_replace_a_comparison_under_way() {
    let Some(lab) = lab_url() else { return };
    // Both devices behind the proxy: the beginnings are seen there, and when the second one
    // has reached the device it is sent to.
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("ilka{}", common::run());
    let Comparing {
        laptop,
        mut laptop_stage,
        phone,
        mut phone_stage,
        mut phone_security,
        _kept,
    } = comparing_through(&lab, &proxy, &store, &name).await;
    let starts = json!({
        "method": "PUT", "path": r"/sendToDevice/m\.key\.verification\.start/", "bodies": true,
    });
    let flow_id = proxy
        .wait_for("the comparison's beginning", &starts, |sent| {
            sent.iter()
                .filter(|s| s.status == Some(200))
                .find_map(flow_of)
        })
        .await;

    // The SDK replaced a comparison only for a beginning from a device that comes before
    // its own (of one account, by device ID).
    let laptop_first = laptop.device_id() < phone.device_id();
    let (sender, receiver) = if laptop_first {
        (&laptop, &phone)
    } else {
        (&phone, &laptop)
    };
    let before = emoji_shown(&if laptop_first {
        phone_stage.borrow().clone()
    } else {
        laptop_stage.borrow().clone()
    })
    .expect("emoji on the device the second beginning is for");
    let second = json!({
        "messages": { receiver.user_id(): { receiver.device_id(): {
            "from_device": sender.device_id(),
            "method": "m.sas.v1",
            "transaction_id": flow_id,
            "key_agreement_protocols": ["curve25519-hkdf-sha256"],
            "hashes": ["sha256"],
            "message_authentication_codes": ["hkdf-hmac-sha256.v2"],
            "short_authentication_string": ["decimal", "emoji"],
            "net.oele.smaltino.test": "a second beginning",
        } } },
    });
    let response = reqwest::Client::new()
        .put(format!(
            "{lab}/_matrix/client/v3/sendToDevice/m.key.verification.start/second-{}",
            common::run()
        ))
        .bearer_auth(token(sender))
        .json(&second)
        .send()
        .await
        .expect("lab server reachable");
    assert!(
        response.status().is_success(),
        "the second beginning: {response:?}"
    );
    let receiver_sync = json!({ "path": SYNC, "body": ENCRYPTION, "token": token(receiver) });
    let carries_it = json!({ "response": "a second beginning" });
    let delivered = proxy
        .wait_for(
            "the second beginning at the device",
            &with(&receiver_sync, carries_it),
            |answers| answers.iter().find(|a| a.state == "done").map(|a| a.id),
        )
        .await;
    proxy
        .wait_for(
            "the device done with that answer",
            &with(&receiver_sync, json!({ "since": delivered })),
            |next| (!next.is_empty()).then_some(()),
        )
        .await;
    let after = if laptop_first {
        phone_stage.borrow().clone()
    } else {
        laptop_stage.borrow().clone()
    };
    assert_eq!(
        emoji_shown(&after),
        Some(before),
        "the comparison changed under the second beginning"
    );

    phone.confirm_verification().await.unwrap();
    laptop.confirm_verification().await.unwrap();
    both_done(&mut phone_stage, &mut laptop_stage, &mut phone_security).await;
}

/// Has `host` create an encrypted room with `guest` in it, and returns its ID once each of
/// them can write to the other.
async fn shared_room(
    lab: &str,
    (host, host_rooms): (&App, &mut watch::Receiver<Vec<RoomSummary>>),
    (guest, guest_rooms): (&App, &mut watch::Receiver<Vec<RoomSummary>>),
) -> String {
    let room = host
        .create_room(Some("Faults"), &[guest.user_id().to_owned()], true, None)
        .await
        .unwrap();
    wait_for(guest_rooms, "the invitation", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    guest.join_room(&room).await.unwrap();
    for (rooms, whose) in [(host_rooms, "host"), (guest_rooms, "guest")] {
        wait_for(
            rooms,
            &format!("both in the encrypted room, for the {whose}"),
            |rooms| {
                find(rooms, &room)
                    .filter(|r| {
                        r.membership == Membership::Joined && r.is_encrypted && r.member_count == 2
                    })
                    .map(|_| ())
            },
        )
        .await;
    }
    wait_until_reachable(lab, host).await;
    wait_until_reachable(lab, guest).await;
    // The host has to know the guest's device before it writes. It asks who is in the
    // room, as it does when the conversation is opened: the sync may never have told it
    // of the guest (their joining is passed on only when it is the latest event of an
    // answer), and of someone it was not told, it fetches no keys. (The guest learns of
    // the host's devices when it first writes: nothing to wait for.)
    let id = matrix_sdk::ruma::RoomId::parse(&room).expect("a room ID");
    let known = host.client().get_room(&id).expect("the host's room");
    known.sync_members().await.expect("the room's members");
    wait_until_known(host, guest).await;
    room
}

/// Fails unless the message with this text is in the timeline exactly once, as one that
/// has reached the server. The callers first wait until the message can be read: one that
/// arrives before its key is unreadable for a moment and shows as something else until
/// then. A message that is not there, or there twice, is the SDK
/// applying its changes to a timeline in the wrong order; what those changes were is the
/// thing to know then, so the failure lists the latest of them.
fn assert_there_once(items: &[TimelineItem], wanted: &str, whose: &str, timeline: &TimelineHandle) {
    let copies: Vec<_> = items
        .iter()
        .filter(|i| text_of(i) == Some(wanted))
        .collect();
    assert_eq!(
        copies.len(),
        1,
        "{wanted:?} in {whose}'s timeline: {copies:#?}; all of the timeline: {:#?}; the \
         latest changes to it: {:#?}",
        items
            .iter()
            .map(|item| match item {
                TimelineItem::Event { event_id, .. } => format!(
                    "{} {:?}",
                    event_id.as_deref().unwrap_or("(local echo)"),
                    text_of(item).unwrap_or("(not a text)")
                ),
                other => format!("{other:?}"),
            })
            .collect::<Vec<_>>(),
        timeline.recent_changes()
    );
    assert!(
        matches!(
            copies[0],
            TimelineItem::Event {
                event_id: Some(_),
                send_state: None | Some(SendState::Sent),
                ..
            }
        ),
        "{wanted:?} does not count as sent for {whose}: {:#?}",
        copies[0]
    );
}

/// As [`assert_there_once`], for a sender's own timeline after a reconnect. There the SDK
/// was seen to list the message twice under one event ID, once in about a hundred runs
/// against asaroton: the copy its send queue records and the copy sync delivers were not
/// taken for the same message. That doubling is noted, not failed on.
/// Anything else is.
fn assert_there_once_or_doubled_by_the_sdk(
    items: &[TimelineItem],
    wanted: &str,
    whose: &str,
    timeline: &TimelineHandle,
) {
    let event_ids: Vec<_> = items
        .iter()
        .filter(|i| text_of(i) == Some(wanted))
        .map(|i| match i {
            TimelineItem::Event { event_id, .. } => event_id.clone(),
            _ => None,
        })
        .collect();
    if let [Some(one), Some(other)] = event_ids.as_slice()
        && one == other
    {
        eprintln!("NOTED: {whose}'s timeline lists {wanted:?} twice under one event ID");
        return;
    }
    assert_there_once(items, wanted, whose, timeline);
}

/// The homeserver stores a message, and the answer that says so is lost on its way back.
/// The client can only send again. The message must end up in both timelines once, and
/// count as sent.
#[tokio::test(flavor = "multi_thread")]
async fn lost_answer_to_a_send() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (wes_name, xena_name) = (format!("wes{run}"), format!("xena{run}"));
    register(&lab, &wes_name, "wes-secret-1").await;
    register(&lab, &xena_name, "xena-secret-1").await;
    let (wes, _wes_sub, mut wes_rooms) =
        syncing(&store, proxy.url(), &wes_name, "wes-secret-1").await;
    let (xena, _xena_sub, mut xena_rooms) =
        syncing(&store, &lab, &xena_name, "xena-secret-1").await;
    let room = shared_room(&lab, (&wes, &mut wes_rooms), (&xena, &mut xena_rooms)).await;
    let (on_items, mut wes_items) = channel::<Vec<TimelineItem>>();
    let wes_timeline = wes.open_timeline(&room, on_items).await.unwrap();
    let (on_items, mut xena_items) = channel::<Vec<TimelineItem>>();
    let xena_timeline = xena.open_timeline(&room, on_items).await.unwrap();

    // The answer to Wes's next send does not come back, once.
    let sends = json!({ "method": "PUT", "path": "/send/", "token": token(&wes) });
    proxy
        .add(&with(&sends, json!({ "action": "drop", "times": 1 })))
        .await;
    wes_timeline.send_text("did you get this?").await.unwrap();

    // The client asks a second time for the same thing to be sent. The homeserver said
    // yes both times; only the second yes arrived.
    let attempts = proxy
        .wait_for("wes's second attempt answered", &sends, |attempts| {
            (attempts.len() > 1 && attempts[1].state == "done").then(|| attempts.to_vec())
        })
        .await;
    assert_eq!(attempts.len(), 2, "{attempts:#?}");
    assert_eq!(attempts[0].path, attempts[1].path);
    assert_eq!(
        (attempts[0].upstream, attempts[0].status),
        (Some(200), Some(0)),
        "{attempts:#?}"
    );
    assert_eq!(
        (attempts[1].upstream, attempts[1].status),
        (Some(200), Some(200)),
        "{attempts:#?}"
    );
    wait_for(
        &mut wes_items,
        "the message sent, as far as wes knows",
        |i| is_sent(i, "did you get this?"),
    )
    .await;

    // A message each way marks the point up to which the other's timeline is complete.
    wes_timeline.send_text("and this?").await.unwrap();
    wait_for(&mut xena_items, "the second message at xena", |i| {
        has_text(i, "and this?")
    })
    .await;
    wait_for(&mut xena_items, "the earlier message readable too", |i| {
        has_text(i, "did you get this?")
    })
    .await;
    assert_there_once(
        &xena_items.borrow(),
        "did you get this?",
        "xena",
        &xena_timeline,
    );
    xena_timeline.send_text("both, once each").await.unwrap();
    wait_for(&mut wes_items, "xena's answer at wes", |i| {
        has_text(i, "both, once each")
    })
    .await;
    wait_for(&mut wes_items, "the earlier message readable too", |i| {
        has_text(i, "did you get this?")
    })
    .await;
    assert_there_once(
        &wes_items.borrow(),
        "did you get this?",
        "wes",
        &wes_timeline,
    );
}

/// A device loses its connection and gets it back. The sync state says so both times, and
/// a message written in between goes out afterwards, once.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn offline_and_back() {
    let Some(lab) = lab_url() else { return };
    // Only Yara is behind the proxy: it is her connection that goes away.
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (yara_name, zoe_name) = (format!("yara{run}"), format!("zoe{run}"));
    register(&lab, &yara_name, "yara-secret-1").await;
    register(&lab, &zoe_name, "zoe-secret-1").await;
    let (yara, _yara_sub, mut yara_rooms) =
        syncing(&store, proxy.url(), &yara_name, "yara-secret-1").await;
    let (on_state, mut yara_state) = channel::<Option<SyncState>>();
    let _yara_state_sub = yara.subscribe_sync_state(Box::new(move |s| on_state(Some(s))));
    let (zoe, _zoe_sub, mut zoe_rooms) = syncing(&store, &lab, &zoe_name, "zoe-secret-1").await;
    let room = shared_room(&lab, (&yara, &mut yara_rooms), (&zoe, &mut zoe_rooms)).await;
    let (on_items, mut yara_items) = channel::<Vec<TimelineItem>>();
    let yara_timeline = yara.open_timeline(&room, on_items).await.unwrap();
    let (on_items, mut zoe_items) = channel::<Vec<TimelineItem>>();
    let zoe_timeline = zoe.open_timeline(&room, on_items).await.unwrap();
    yara_timeline.send_text("still here").await.unwrap();
    wait_for(&mut zoe_items, "a first message at zoe", |i| {
        has_text(i, "still here")
    })
    .await;
    // Zoe can have the message before Yara has the server's answer to sending it. An
    // outage that begins in between fails that send: the SDK then stops the room's queue,
    // and what is written next waits behind it as "sending" without being tried. That is
    // `lost_answer_to_a_send`'s subject, not this test's, so the answer is waited for.
    proxy
        .wait_for(
            "the answer to yara's first message",
            &json!({ "method": "PUT", "path": "/send/" }),
            |sent| {
                sent.iter()
                    .any(|s| s.state == "done" && s.status == Some(200))
                    .then_some(())
            },
        )
        .await;

    // The connection goes: nothing gets through, and what was under way breaks off.
    let outage = proxy.add(&json!({ "action": "fail" })).await;
    wait_for(&mut yara_state, "yara offline", |state| {
        matches!(state, Some(SyncState::Offline | SyncState::Error { .. })).then_some(())
    })
    .await;
    let before_writing = proxy.log(&json!({})).await.len();
    yara_timeline.send_text("written offline").await.unwrap();
    // The client tries, gives up and lets the user know. Only from then on does sending
    // depend on something starting it again. Once in about sixty runs under load it did
    // not try for half a minute; what the proxy saw of Yara in that time is the first
    // thing to know then, so it is printed before the wait gives up.
    let marked = wait_for(&mut yara_items, "the message marked as not sent", |items| {
        items
            .iter()
            .any(|item| {
                text_of(item) == Some("written offline")
                    && matches!(
                        item,
                        TimelineItem::Event {
                            event_id: None,
                            send_state: Some(SendState::Failed {
                                recoverable: true,
                                ..
                            }),
                            ..
                        }
                    )
            })
            .then_some(())
    });
    if tokio::time::timeout(Duration::from_secs(25), marked)
        .await
        .is_err()
    {
        let since: Vec<String> = proxy
            .log(&json!({}))
            .await
            .iter()
            .skip(before_writing)
            .map(|a| {
                format!(
                    "{} {} {}@{}+{:?}ms {}/{}",
                    a.id,
                    a.method,
                    a.path.split('?').next().unwrap_or_default(),
                    a.at,
                    a.ms,
                    a.state,
                    a.fault.as_deref().unwrap_or("-")
                )
            })
            .collect();
        panic!(
            "the message written offline was not marked as not sent in 25 seconds; Yara's \
             requests since it was written: {since:#?}; her sync state: {:?}",
            *yara_state.borrow()
        );
    }

    // The connection comes back.
    proxy.remove(outage).await;
    wait_for(&mut yara_state, "yara syncing again", |state| {
        (*state == Some(SyncState::Running)).then_some(())
    })
    .await;
    wait_for(&mut zoe_items, "the message at zoe", |i| {
        has_text(i, "written offline")
    })
    .await;
    // Zoe's answer marks the point up to which Yara's timeline is complete.
    zoe_timeline.send_text("welcome back").await.unwrap();
    wait_for(&mut yara_items, "zoe's answer at yara", |i| {
        has_text(i, "welcome back")
    })
    .await;
    assert_there_once_or_doubled_by_the_sdk(
        &yara_items.borrow(),
        "written offline",
        "yara",
        &yara_timeline,
    );
    yara_timeline.send_text("good to be back").await.unwrap();
    wait_for(&mut zoe_items, "a last message at zoe", |i| {
        has_text(i, "good to be back")
    })
    .await;
    wait_for(&mut zoe_items, "the earlier message readable too", |i| {
        has_text(i, "written offline")
    })
    .await;
    assert_there_once(&zoe_items.borrow(), "written offline", "zoe", &zoe_timeline);
}

/// The app is started while the server cannot be reached: in a tunnel, or by a phone that
/// has no network yet. It has to come up all the same, as the device it was, show the
/// rooms and messages it holds, and connect by itself once it can. It used to ask the
/// server where it lives and what it offers before anything else, and without an answer
/// the user stood before the sign-in form, with the session still there.
#[tokio::test(flavor = "multi_thread")]
async fn a_start_without_the_server_shows_what_is_kept_and_connects_later() {
    let Some(lab) = lab_url() else { return };
    // Only Una is behind the proxy: it is her connection that is not there.
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (una_name, vik_name) = (format!("una{run}"), format!("vik{run}"));
    register(&lab, &una_name, "una-secret-1").await;
    register(&lab, &vik_name, "vik-secret-1").await;
    let (una, una_sub, mut una_rooms) =
        syncing(&store, proxy.url(), &una_name, "una-secret-1").await;
    let (vik, _vik_sub, mut vik_rooms) = syncing(&store, &lab, &vik_name, "vik-secret-1").await;
    let room = shared_room(&lab, (&una, &mut una_rooms), (&vik, &mut vik_rooms)).await;
    let (on_items, mut una_items) = channel::<Vec<TimelineItem>>();
    let una_timeline = una.open_timeline(&room, on_items).await.unwrap();
    let (on_items, mut vik_items) = channel::<Vec<TimelineItem>>();
    let vik_timeline = vik.open_timeline(&room, on_items).await.unwrap();
    vik_timeline.send_text("before the tunnel").await.unwrap();
    wait_for(&mut una_items, "vik's message at una", |i| {
        has_text(i, "before the tunnel")
    })
    .await;

    // The app is closed, and the connection goes.
    let session = smaltino_core::Session::from_json(&una.session().to_json()).unwrap();
    drop(una_timeline);
    drop(una_sub);
    // (Put away, so that nothing of it writes to the store once the app restored on it has
    // loaded from there: one app on a store at a time, docs/ARCHITECTURE.md.)
    una.put_away().await.unwrap();
    drop(una);
    let outage = proxy.add(&json!({ "action": "fail" })).await;
    // What the closed app still had under way can reach the proxy a moment later, on a busy
    // machine (seen in the nightly soak, two requests): that is not the start's asking, and
    // is waited out, up to ten seconds of it.
    let mut asked_before = proxy.log(&json!({})).await.len();
    for _ in 0..10 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let now = proxy.log(&json!({})).await.len();
        if now == asked_before {
            break;
        }
        asked_before = now;
    }

    // Started again, it is the same device, with its rooms and what was said in them.
    let una = App::restore(session, None)
        .await
        .expect("a start without the server");
    let asked: Vec<String> = proxy.log(&json!({})).await[asked_before..]
        .iter()
        .map(|p| format!("{} {} at {} ms, {}", p.method, p.path, p.at, p.state))
        .collect();
    assert!(asked.is_empty(), "starting asked the server: {asked:?}");
    let (on_state, mut una_state) = channel::<Option<SyncState>>();
    let _una_state_sub = una.subscribe_sync_state(Box::new(move |s| on_state(Some(s))));
    let (on_rooms, mut una_rooms) = channel::<Vec<RoomSummary>>();
    let _una_sub = una.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    una.start_sync().await;
    wait_for(&mut una_rooms, "the room, from what una kept", |rooms| {
        rooms.iter().any(|r| r.id == room).then_some(())
    })
    .await;
    let (on_items, mut una_items) = channel::<Vec<TimelineItem>>();
    let una_timeline = una.open_timeline(&room, on_items).await.unwrap();
    wait_for(&mut una_items, "what was said, from what una kept", |i| {
        has_text(i, "before the tunnel")
    })
    .await;
    wait_for(&mut una_state, "una offline", |state| {
        matches!(state, Some(SyncState::Offline | SyncState::Error { .. })).then_some(())
    })
    .await;

    // Vik writes in the meantime. The connection comes, and with it what was missed.
    vik_timeline.send_text("while una was away").await.unwrap();
    proxy.remove(outage).await;
    wait_for(&mut una_state, "una syncing", |state| {
        (*state == Some(SyncState::Running)).then_some(())
    })
    .await;
    wait_for(&mut una_items, "what una missed", |i| {
        has_text(i, "while una was away")
    })
    .await;
    una_timeline.send_text("back above ground").await.unwrap();
    wait_for(&mut vik_items, "una's answer at vik", |i| {
        has_text(i, "back above ground")
    })
    .await;
}

/// A sync answer is lost on its way to the client. The client asks again from where it
/// was, and the homeserver must then say the same again. Here the answer that carries a
/// message is lost once, and so is the one that carries the key to it. The message must
/// arrive all the same, once and readable.
#[tokio::test(flavor = "multi_thread")]
async fn lost_sync_answers() {
    let Some(lab) = lab_url() else { return };
    // Only Finn is behind the proxy: it is what is on its way to him that gets lost.
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (enid_name, finn_name) = (format!("enid{run}"), format!("finn{run}"));
    register(&lab, &enid_name, "enid-secret-1").await;
    register(&lab, &finn_name, "finn-secret-1").await;
    let (enid, _enid_sub, mut enid_rooms) =
        syncing(&store, &lab, &enid_name, "enid-secret-1").await;
    let (finn, _finn_sub, mut finn_rooms) =
        syncing(&store, proxy.url(), &finn_name, "finn-secret-1").await;
    let room = shared_room(&lab, (&enid, &mut enid_rooms), (&finn, &mut finn_rooms)).await;
    let (on_items, _enid_items) = channel::<Vec<TimelineItem>>();
    let enid_timeline = enid.open_timeline(&room, on_items).await.unwrap();
    let (on_items, mut finn_items) = channel::<Vec<TimelineItem>>();
    let finn_timeline = finn.open_timeline(&room, on_items).await.unwrap();

    // Nothing in the room is encrypted yet. The first message is, and so is the to-device
    // message that brings its key; they come over different connections.
    let encrypted = json!({
        "path": SYNC, "token": token(&finn), "response": r"m\.room\.encrypted",
        "action": "drop", "times": 1,
    });
    let lost_key = proxy
        .add(&with(&encrypted, json!({ "body": ENCRYPTION })))
        .await;
    let lost_message = proxy
        .add(&with(&encrypted, json!({ "body": ROOM_LIST })))
        .await;
    enid_timeline.send_text("one").await.unwrap();
    wait_for(&mut finn_items, "the message at finn, readable", |i| {
        has_text(i, "one")
    })
    .await;
    let synced = proxy.log(&json!({ "path": SYNC })).await;
    for (rule, what) in [(lost_key, "key"), (lost_message, "message")] {
        assert!(
            synced.iter().any(|answer| answer.rule == Some(rule)),
            "the answer with the {what} was not lost"
        );
    }

    // A second message marks the point up to which Finn's timeline is complete.
    enid_timeline.send_text("two").await.unwrap();
    wait_for(&mut finn_items, "a second message at finn", |i| {
        has_text(i, "two")
    })
    .await;
    wait_for(&mut finn_items, "the earlier message readable too", |i| {
        has_text(i, "one")
    })
    .await;
    assert_there_once(&finn_items.borrow(), "one", "finn", &finn_timeline);
    let unreadable = finn_items.borrow().iter().any(|item| {
        matches!(
            item,
            TimelineItem::Event {
                body: EventBody::UnableToDecrypt,
                ..
            }
        )
    });
    assert!(!unreadable, "finn has a message without its key");
}

/// A sender encrypts for the devices it knows of, and relies on its homeserver to say when
/// someone's devices change. Synapse does not say so over sliding sync when someone joins
/// who got their device while only invited; here no homeserver says it.
/// The first message after they join must be readable all the same: the core asks for the
/// keys of people who just joined before it encrypts.
#[tokio::test(flavor = "multi_thread")]
async fn first_message_to_someone_whose_device_was_not_announced() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (cora_name, dirk_name) = (format!("cora{run}"), format!("dirk{run}"));
    register(&lab, &cora_name, "cora-secret-1").await;
    let dirk_id = register(&lab, &dirk_name, "dirk-secret-1").await;
    // The room and the invitation are there before either has a device with keys.
    let api_token = api_login(&lab, &cora_name, "cora-secret-1").await;
    let room = api_create_encrypted_room(&lab, &api_token, "Unannounced", &dirk_id).await;

    // Cora's sync answers arrive without the part that says whose devices have changed.
    let proxy = Proxy::start(&lab);
    proxy
        .add(&json!({ "action": "strip", "path": SYNC, "member": DEVICE_LISTS }))
        .await;
    let (cora, _cora_sub, mut cora_rooms) =
        syncing(&store, proxy.url(), &cora_name, "cora-secret-1").await;
    wait_for(&mut cora_rooms, "cora's room", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    // She writes before Dirk has signed in anywhere. To encrypt, her client asks for his
    // devices and learns that he has none: that is what it goes on believing. (Nobody
    // could encrypt this message for him; it is the next one that counts.)
    let (on_items, mut cora_items) = channel::<Vec<TimelineItem>>();
    let cora_timeline = cora.open_timeline(&room, on_items).await.unwrap();
    cora_timeline.send_text("anyone there?").await.unwrap();
    wait_for(&mut cora_items, "cora's early message sent", |i| {
        is_sent(i, "anyone there?")
    })
    .await;
    let asked = json!({ "method": "POST", "path": "/keys/query", "body": dirk_id.as_str() });
    // (Once the proxy has noted the answer, which it does after the client has it.)
    let asked = proxy.log_settled(&asked).await;
    assert!(
        asked.iter().any(|a| a.state == "done"),
        "cora did not ask for dirk's devices: {asked:#?}"
    );

    let (dirk, _dirk_sub, mut dirk_rooms) =
        syncing(&store, &lab, &dirk_name, "dirk-secret-1").await;
    wait_for(&mut dirk_rooms, "dirk's invitation", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    dirk.join_room(&room).await.unwrap();
    wait_for(&mut dirk_rooms, "dirk joined", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Joined)
            .map(|_| ())
    })
    .await;
    wait_until_reachable(&lab, &dirk).await;

    wait_for(&mut cora_items, "dirk's join in cora's timeline", |items| {
        items
            .iter()
            .any(|item| {
                matches!(
                    item,
                    TimelineItem::Event { body: EventBody::Membership { user_id, .. }, sender, .. }
                        if user_id == dirk_id.as_str() && sender == dirk_id.as_str()
                )
            })
            .then_some(())
    })
    .await;
    cora_timeline.send_text("first words").await.unwrap();
    let (on_items, mut dirk_items) = channel::<Vec<TimelineItem>>();
    let _dirk_timeline = dirk.open_timeline(&room, on_items).await.unwrap();
    wait_for(&mut dirk_items, "cora's first message at dirk", |i| {
        has_text(i, "first words")
    })
    .await;
}

/// A room this device makes encrypted is encrypted here from the start, whatever the server
/// says of it afterwards. Before matrix-sdk 0.20.1 the SDK learnt that a new room is
/// encrypted only from the server, and took it for unencrypted while the server kept the
/// room's encryption back (GHSA-pmx6-3xfv-mh87): `create_room` then waited ten seconds and
/// gave up ("could not confirm that it is encrypted"), and the room stood in the list as
/// one without encryption. Now the SDK keeps the encryption the request asked for. Here the
/// server's sync answers that bring the new room's encryption reach the device without any
/// room, and asked for the room's encryption the server says there is none: the room is
/// made all the same, and its first message reaches the server encrypted.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_room_is_encrypted_when_the_server_keeps_its_encryption_back() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("sigrid{}", common::run());
    register(&lab, &name, "sigrid-secret-1").await;
    let (sigrid, _sigrid_sub, _sigrid_rooms) =
        syncing(&store, proxy.url(), &name, "sigrid-secret-1").await;
    let (_security_sub, mut sigrid_security) = security(&sigrid);
    wait_for(&mut sigrid_security, "sigrid's device trusted", is_trusted).await;
    let rooms_sync = json!({ "path": SYNC, "body": ROOM_LIST, "token": token(&sigrid) });
    let brings_encryption = json!({
        "response": r"m\.room\.encryption", "action": "strip", "member": ["rooms"],
    });
    let kept_back = proxy.add(&with(&rooms_sync, brings_encryption)).await;
    let asked = json!({
        "method": "GET", "path": r"/state/m\.room\.encryption", "token": token(&sigrid),
    });
    let none = json!({
        "action": "answer", "status": 404,
        "json": { "errcode": "M_NOT_FOUND", "error": "Event not found" },
    });
    proxy.add(&with(&asked, none)).await;

    let room = sigrid
        .create_room(Some("Kept back"), &[], true, None)
        .await
        .unwrap();
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = sigrid.open_timeline(&room, on_items).await.unwrap();
    timeline.send_text("for these eyes only").await.unwrap();
    wait_for(&mut items, "the first message sent", |items| {
        is_sent(items, "for these eyes only")
    })
    .await;
    // The server did keep the encryption back: the answer that brought the room came
    // without it. (Waited for: the message can be sent before that answer comes, as the
    // device knows the room from the request that made it.)
    proxy
        .wait_for("the room's encryption kept back", &rooms_sync, |passed| {
            passed
                .iter()
                .any(|a| a.rule == Some(kept_back))
                .then_some(())
        })
        .await;

    // What the server holds, which is what anyone running it can read. (Asked again until
    // the message is there, as Synapse may leave one just sent out of `/messages` for a
    // moment; never in plain text.)
    let http = reqwest::Client::new();
    let mut types = Vec::new();
    for _ in 0..50 {
        let history: serde_json::Value = http
            .get(format!(
                "{lab}/_matrix/client/v3/rooms/{room}/messages?dir=b&limit=50"
            ))
            .bearer_auth(token(&sigrid))
            .send()
            .await
            .expect("lab server reachable")
            .json()
            .await
            .expect("a JSON response");
        types = history["chunk"]
            .as_array()
            .expect("events")
            .iter()
            .filter_map(|event| event["type"].as_str().map(str::to_owned))
            .collect();
        assert!(
            !types.iter().any(|t| t == "m.room.message"),
            "a message went out in plain text: {types:?}"
        );
        if types.iter().any(|t| t == "m.room.encrypted") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    assert!(types.iter().any(|t| t == "m.room.encrypted"), "{types:?}");
}

/// Someone who joined a room on this device, is removed from it and invited back before the
/// device hears of either, hears of both in one sync answer: the SDK has the room go from
/// joined to an invitation and never sees it left. The list shows the invitation once the
/// core has asked the server whether they are in the room (`mend` in src/rooms.rs). Until
/// 2026-12-18 it went on showing the room as joined: the answer let go of the mark that the
/// room was joined through this device a moment ago, but nothing changed in the SDK with
/// it, and the list was not drawn again.
#[tokio::test(flavor = "multi_thread")]
async fn removed_and_invited_back_in_one_answer_is_an_invitation() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (host_name, guest_name) = (format!("evictor{run}"), format!("evicted{run}"));
    register(&lab, &host_name, "evictor-secret-1").await;
    let guest_id = register(&lab, &guest_name, "evicted-secret-1").await;
    let (host, _host_sub, _host_rooms) =
        syncing(&store, &lab, &host_name, "evictor-secret-1").await;
    let (guest, _guest_sub, mut guest_rooms) =
        syncing(&store, proxy.url(), &guest_name, "evicted-secret-1").await;
    let invite = [guest_id.to_string()];
    let room = host
        .create_room(Some("Throwing night"), &invite, false, None)
        .await
        .unwrap();
    // A second room, where a change wakes the guest's waiting sync.
    let notices = host
        .create_room(Some("Notices"), &invite, false, None)
        .await
        .unwrap();
    for id in [&room, &notices] {
        wait_for(&mut guest_rooms, "an invitation", |rooms| {
            find(rooms, id)
                .filter(|r| r.membership == Membership::Invited)
                .map(|_| ())
        })
        .await;
        guest.join_room(id).await.unwrap();
        wait_for(&mut guest_rooms, "joined", |rooms| {
            find(rooms, id)
                .filter(|r| r.membership == Membership::Joined)
                .map(|_| ())
        })
        .await;
    }

    // The guest's room list sync waits at the proxy from its next request on; the request
    // that is with the server now ends with a change in the other room.
    let rooms_sync = json!({ "path": SYNC, "body": ROOM_LIST, "token": token(&guest) });
    let waiting = proxy
        .add(&with(&rooms_sync, json!({ "action": "stall" })))
        .await;
    host.set_room_topic(&notices, "Doors open at eight")
        .await
        .unwrap();
    proxy
        .wait_for(
            "the guest's room list out of reach",
            &rooms_sync,
            |requests| {
                let waiting_here = requests
                    .iter()
                    .any(|r| r.state == "held" && r.fault.as_deref() == Some("stall"));
                let with_the_server = requests.iter().any(|r| r.state == "upstream");
                (waiting_here && !with_the_server).then_some(())
            },
        )
        .await;
    host.remove_member(&room, guest_id.as_str()).await.unwrap();
    host.invite(&room, guest_id.as_str()).await.unwrap();
    proxy.remove(waiting).await;

    let started = std::time::Instant::now();
    wait_for(&mut guest_rooms, "invited back, in the list", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    eprintln!("the invitation showed after {:?}", started.elapsed());
    guest.join_room(&room).await.unwrap();
    wait_for(&mut guest_rooms, "joined again", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Joined)
            .map(|_| ())
    })
    .await;
}

/// A request of the plain API, as another client would make it; returns the answer.
async fn api(
    lab: &str,
    token: &str,
    method: reqwest::Method,
    path: &str,
    body: serde_json::Value,
) -> serde_json::Value {
    let response = reqwest::Client::new()
        .request(method, format!("{lab}/_matrix/client/v3/{path}"))
        .bearer_auth(token)
        .json(&body)
        .send()
        .await
        .expect("lab server reachable");
    let status = response.status();
    let answer = response.json().await.expect("a JSON response");
    assert!(status.is_success(), "{path}: {answer}");
    answer
}

/// Someone who takes the name of a member who keeps quiet is told apart by their Matrix ID
/// beside the name (`sender_name_ambiguous`), though the sync never names the quiet member:
/// his joining lies further back than the events it carries. Only the server's answer to who
/// is in the room, which the core asks for as the room opens, says that two go by the name.
/// Here that answer is held back until the newcomer's message is in the timeline, as from a
/// busy server. Until 2026-12-18 the SDK's timeline kept the item as it was made then, by the
/// name alone, for good (vendor/README.md: "a timeline takes its senders' profiles anew when
/// the members are loaded"); seen now and then in the browser tests on Synapse.
#[tokio::test(flavor = "multi_thread")]
async fn a_name_taken_from_a_quiet_member_is_told_apart_when_the_members_come_late() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let names = [
        format!("hushria{run}"),
        format!("hushtom{run}"),
        format!("hushuma{run}"),
    ];
    let mut ids = Vec::new();
    let mut tokens = Vec::new();
    for name in &names {
        ids.push(register(&lab, name, "hush-secret-1").await);
        tokens.push(api_login(&lab, name, "hush-secret-1").await);
    }
    let (ria, tom, uma) = (&tokens[0], &tokens[1], &tokens[2]);
    let twin = format!("Twin {run}");
    for (id, token) in [(&ids[1], tom), (&ids[2], uma)] {
        let path = format!("profile/{id}/displayname");
        api(
            &lab,
            token,
            reqwest::Method::PUT,
            &path,
            json!({ "displayname": twin }),
        )
        .await;
    }
    let made = json!({ "name": "Hush", "preset": "private_chat", "invite": [ids[1], ids[2]] });
    let room = api(&lab, ria, reqwest::Method::POST, "createRoom", made).await["room_id"]
        .as_str()
        .expect("a room ID")
        .to_owned();
    let joining = format!("rooms/{room}/join");
    let say = |token: &String, n: usize, text: &str| {
        let path = format!("rooms/{room}/send/m.room.message/hush{n}");
        let (lab, token, text) = (lab.clone(), token.clone(), text.to_owned());
        async move {
            api(
                &lab,
                &token,
                reqwest::Method::PUT,
                &path,
                json!({ "msgtype": "m.text", "body": text }),
            )
            .await;
        }
    };
    api(&lab, tom, reqwest::Method::POST, &joining, json!({})).await;
    // More than the twenty latest events a room is opened with: his joining is not among them.
    for n in 1..=25 {
        say(ria, n, &format!("note {n}")).await;
    }
    api(&lab, uma, reqwest::Method::POST, &joining, json!({})).await;
    say(uma, 26, "hello, it is me").await;

    // Ria signs in through the proxy, which holds back the answer to who is in the room.
    let members = json!({ "path": "/members" });
    let held = proxy
        .add(&with(&members, json!({ "action": "hold", "seconds": 60 })))
        .await;
    let (app, _sub, mut rooms) = syncing(&store, proxy.url(), &names[0], "hush-secret-1").await;
    wait_for(&mut rooms, "the room", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let _timeline = app.open_timeline(&room, on_items).await.unwrap();
    let hers = |items: &Vec<TimelineItem>| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                sender_name: Some(name),
                sender_name_ambiguous,
                ..
            } if text_of(item) == Some("hello, it is me") && *name == twin => {
                Some(*sender_name_ambiguous)
            }
            _ => None,
        })
    };
    let told_apart = wait_for(&mut items, "her message, under her name", hers).await;
    assert!(
        !told_apart,
        "told apart before the server said who is in the room"
    );
    proxy
        .wait_for(
            "the answer to who is in the room, held",
            &members,
            |asked| asked.iter().any(|r| r.state == "held").then_some(()),
        )
        .await;
    proxy.remove(held).await;
    wait_for(
        &mut items,
        "her message told apart from the quiet member",
        |items| hers(items).filter(|told_apart| *told_apart).map(|_| ()),
    )
    .await;
}

/// Using the recovery key signs the device with the account's identity, and a homeserver
/// refuses a signature for a device whose keys it does not hold. The SDK neither waits for
/// its own key upload nor looks at the refusal, so the device would stay unverified without
/// a word. Here the upload takes five seconds to reach the homeserver and the key is
/// entered within them: the core must wait for the upload before it lets the SDK go on.
#[tokio::test(flavor = "multi_thread")]
async fn recovery_key_entered_before_the_devices_keys_are_on_the_server() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("abel{}", common::run());
    register(&lab, &name, "abel-secret-1").await;

    // A first device, connected directly, makes the recovery key.
    let (first, _first_sub, _first_rooms) = syncing(&store, &lab, &name, "abel-secret-1").await;
    let (_first_security_sub, mut first_security) = security(&first);
    wait_for(&mut first_security, "the first device trusted", is_trusted).await;
    let key = first.new_recovery_key().await.unwrap();
    wait_for(&mut first_security, "recovery on", |s| {
        s.as_ref()
            .filter(|s| s.recovery == RecoveryStatus::Enabled)
            .map(|_| ())
    })
    .await;

    // The second device signs in through the proxy, where its first key upload, the one
    // with the device's keys, waits before it goes on.
    let proxy = Proxy::start(&lab);
    let uploads = json!({ "method": "POST", "path": "/keys/upload$" });
    let slow = json!({ "action": "stall", "seconds": 5, "times": 1 });
    proxy.add(&with(&uploads, slow)).await;
    let (second, _second_sub, _second_rooms) =
        syncing(&store, proxy.url(), &name, "abel-secret-1").await;
    let (_second_security_sub, mut second_security) = security(&second);
    wait_for(
        &mut second_security,
        "the second device unverified, recovery incomplete",
        |s| {
            s.as_ref()
                .filter(|s| {
                    s.device == DeviceTrust::Unverified && s.recovery == RecoveryStatus::Incomplete
                })
                .map(|_| ())
        },
    )
    .await;
    proxy
        .wait_for(
            "the device's keys on their way, kept at the proxy",
            &uploads,
            |uploads| {
                let first = uploads.first()?;
                assert_eq!(
                    first.state, "held",
                    "the upload was to be on its way still when the key is entered"
                );
                Some(())
            },
        )
        .await;

    second.recover(&key).await.unwrap();
    // Only the device's trust is waited for. The SDK works out the recovery state in
    // several places at once, and with the key upload landing in the middle of a recovery
    // an older "incomplete" was seen to win over the newer "enabled", once in twenty runs.
    wait_for(&mut second_security, "the second device verified", |s| {
        s.as_ref()
            .filter(|s| s.device == DeviceTrust::Verified)
            .map(|_| ())
    })
    .await;
}

/// Right after signing in the SDK is still setting up the account's key backup in the
/// background. Making a recovery key in the middle of that fails with "a backup already
/// exists": the homeserver has the backup, the client does not know yet. Here that moment
/// lasts two seconds and the recovery key is asked for within it: the core must let the
/// set-up finish first.
#[tokio::test(flavor = "multi_thread")]
async fn recovery_key_asked_for_while_the_backup_is_set_up() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let created = json!({ "method": "POST", "path": "/room_keys/version$" });
    proxy
        .add(&with(&created, json!({ "action": "delay", "seconds": 2 })))
        .await;
    let dir = tempfile::tempdir().unwrap();
    let name = format!("bea{}", common::run());
    register(&lab, &name, "bea-secret-1").await;
    let (bea, _bea_sub, _bea_rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "bea-secret-1").await;
    let (_security_sub, mut bea_security) = security(&bea);
    proxy
        .wait_for(
            "the backup made, the answer still on its way",
            &created,
            |made| made.iter().any(|m| m.state == "held").then_some(()),
        )
        .await;
    bea.new_recovery_key().await.unwrap();
    wait_for(
        &mut bea_security,
        "recovery on and keys being backed up",
        |s| {
            s.as_ref()
                .filter(|s| s.recovery == RecoveryStatus::Enabled && s.backing_up)
                .map(|_| ())
        },
    )
    .await;
}

/// The keys of the account's identity, as the secret storage keeps them in account data.
const IDENTITY_SECRETS: &str =
    r"/account_data/m\.cross_signing\.(master|self_signing|user_signing)$";

/// A recovery key proves a device's place in the account through the keys of the account's
/// identity, which the server keeps under that key. A server that keeps those back, and
/// answers as if the account had none, leaves the key right and nothing proven: before
/// matrix-sdk-crypto 0.20.1 the SDK still took the identity the server gave for the
/// account's own, and trusted it (GHSA-f7mj-mq4w-h54w), so that a server could have a
/// device trust an identity of its own making. Now the identity stays untrusted, the device
/// unverified, and `recover` says why.
#[tokio::test(flavor = "multi_thread")]
async fn a_recovery_key_without_its_identity_proves_nothing() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("ruuda{}", common::run());
    register(&lab, &name, "ruuda-secret-1").await;

    // A first device, connected directly, makes the identity and the recovery key.
    let (first, _first_sub, _first_rooms) = syncing(&store, &lab, &name, "ruuda-secret-1").await;
    let (_first_security_sub, mut first_security) = security(&first);
    wait_for(&mut first_security, "the first device trusted", is_trusted).await;
    let key = first.new_recovery_key().await.unwrap();
    wait_for(&mut first_security, "recovery on", |s| {
        s.as_ref()
            .filter(|s| s.recovery == RecoveryStatus::Enabled)
            .map(|_| ())
    })
    .await;

    // The second device signs in through the proxy, where the identity's keys are not to
    // be found.
    let proxy = Proxy::start(&lab);
    let (second, _second_sub, _second_rooms) =
        syncing(&store, proxy.url(), &name, "ruuda-secret-1").await;
    let (_second_security_sub, mut second_security) = security(&second);
    wait_for(
        &mut second_security,
        "the second device unverified, recovery incomplete",
        |s| {
            s.as_ref()
                .filter(|s| {
                    s.device == DeviceTrust::Unverified && s.recovery == RecoveryStatus::Incomplete
                })
                .map(|_| ())
        },
    )
    .await;
    let secrets = json!({ "method": "GET", "path": IDENTITY_SECRETS, "token": token(&second) });
    let not_found = json!({
        "action": "answer", "status": 404,
        "json": { "errcode": "M_NOT_FOUND", "error": "Account data not found" },
    });
    let withheld = proxy.add(&with(&secrets, not_found)).await;

    let recovered = second.recover(&key).await;
    assert!(
        matches!(
            recovered,
            Err(smaltino_core::Error::RecoveryWithoutIdentity)
        ),
        "{recovered:?}"
    );
    // The identity's three keys were asked for, and none came.
    let asked = proxy.log(&secrets).await;
    assert!(
        asked.iter().filter(|a| a.rule == Some(withheld)).count() >= 3,
        "{asked:#?}"
    );
    // The identity the server gave is not trusted as the account's own, and nothing has
    // vouched for this device.
    let own = UserId::parse(second.user_id()).unwrap();
    let identity = second
        .client()
        .encryption()
        .get_user_identity(&own)
        .await
        .unwrap()
        .expect("the account's identity, from the server");
    assert!(
        !identity.is_verified(),
        "the identity the server gave was trusted without its master key"
    );
    let now = second_security
        .borrow_and_update()
        .clone()
        .expect("the security state");
    assert_eq!(
        (now.device, now.recovery),
        (DeviceTrust::Unverified, RecoveryStatus::Incomplete)
    );
}

/// A reset of the identity that a fault interrupts, as [`started_over_with`] leaves it.
struct StartedOver {
    lab: String,
    _proxy: Proxy,
    old: App,
    _old_sub: RoomListHandle,
    new: App,
    _new_sub: RoomListHandle,
    _new_security_sub: smaltino_core::Subscription,
    new_security: watch::Receiver<Option<smaltino_core::Security>>,
    /// A conversation without encryption, which both devices are in.
    room: String,
    /// The backup that the old device made with the recovery key.
    old_backup: String,
    /// What finishing the reset with the password gave.
    confirmed: Result<(), smaltino_core::Error>,
    /// Where both devices keep their stores (last: dropped after the apps).
    _dir: tempfile::TempDir,
}

/// The version of the account's backup on the server, if it has one.
async fn backup_version(lab: &str, token: &str) -> Option<String> {
    let answer: serde_json::Value = reqwest::Client::new()
        .get(format!("{lab}/_matrix/client/v3/room_keys/version"))
        .bearer_auth(token)
        .send()
        .await
        .expect("lab server reachable")
        .json()
        .await
        .expect("a JSON response");
    answer["version"].as_str().map(str::to_owned)
}

/// An account of `who`, whose recovery key is lost, starts over with a new identity on a new
/// device, which goes through the proxy; `fault` (a rule without the device's token, which is
/// added to it) breaks requests of that device while the password finishes the reset.
#[allow(clippy::too_many_lines)] // one story, told in order
async fn started_over_with(who: &str, fault: serde_json::Value) -> Option<StartedOver> {
    let lab = lab_url()?;
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("{who}{}", common::run());
    register(&lab, &name, "reset-secret-1").await;
    // The first device, connected directly, makes the recovery key that will be lost, and a
    // conversation.
    let (old, old_sub, mut old_rooms) = syncing(&store, &lab, &name, "reset-secret-1").await;
    let (_old_security_sub, mut old_security) = security(&old);
    wait_for(&mut old_security, "the first device trusted", is_trusted).await;
    old.new_recovery_key().await.unwrap();
    wait_for(&mut old_security, "recovery on", |s| {
        s.as_ref()
            .filter(|s| s.recovery == RecoveryStatus::Enabled)
            .map(|_| ())
    })
    .await;
    let old_backup = backup_version(&lab, &token(&old))
        .await
        .expect("the first device's backup");
    let room = old
        .create_room(Some("Notes"), &[], false, None)
        .await
        .unwrap();
    wait_for(&mut old_rooms, "the notes room", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;

    // The new device, with neither the key nor the old device to hand.
    let (new, new_sub, mut new_rooms) = syncing(&store, proxy.url(), &name, "reset-secret-1").await;
    let (new_security_sub, mut new_security) = security(&new);
    wait_for(
        &mut new_security,
        "the new device unverified, recovery incomplete",
        |s| {
            s.as_ref()
                .filter(|s| {
                    s.device == DeviceTrust::Unverified && s.recovery == RecoveryStatus::Incomplete
                })
                .map(|_| ())
        },
    )
    .await;
    wait_for(
        &mut new_rooms,
        "the notes room on the new device",
        |rooms| find(rooms, &room).map(|_| ()),
    )
    .await;
    match new.reset_identity().await.unwrap() {
        smaltino_core::IdentityReset::Password => {}
        other => panic!("the lab's servers ask for the password before a reset, not {other:?}"),
    }
    proxy
        .add(&with(&fault, json!({ "token": token(&new) })))
        .await;
    let confirmed = new
        .confirm_identity_reset(Some("reset-secret-1".to_owned()))
        .await;
    eprintln!("finishing the reset gave {confirmed:?}");
    if confirmed.is_err() {
        // Once, a reset the server had taken was left without the new identity's private
        // keys on this device (`MissingSigningKey`, one run in some hundreds, 2026-12-12).
        // What the device holds then tells where they went: the account's identity as it
        // was before (and whether this device ever had it verified), or the new one.
        let encryption = new.client().encryption();
        let user = new.client().user_id().expect("signed in").to_owned();
        let held = encryption.cross_signing_status().await;
        let known = encryption.get_user_identity(&user).await.ok().flatten();
        let keys: serde_json::Value = reqwest::Client::new()
            .post(format!("{lab}/_matrix/client/v3/keys/query"))
            .bearer_auth(token(&new))
            .json(&json!({ "device_keys": { user.as_str(): [] } }))
            .send()
            .await
            .expect("lab server reachable")
            .json()
            .await
            .expect("a JSON response");
        eprintln!(
            "the new device holds {held:?}; it knows the account's master key as {:?} \
             (verified here once: {:?}); the server has {}",
            known
                .as_ref()
                .and_then(|identity| identity.master_key().get_first_key())
                .map(|key| key.to_base64()),
            known
                .as_ref()
                .map(matrix_sdk::encryption::identities::UserIdentity::was_previously_verified),
            keys["master_keys"][user.as_str()]["keys"]
        );
    }
    Some(StartedOver {
        lab,
        _dir: dir,
        _proxy: proxy,
        old,
        _old_sub: old_sub,
        new,
        _new_sub: new_sub,
        _new_security_sub: new_security_sub,
        new_security,
        room,
        old_backup,
        confirmed,
    })
}

impl StartedOver {
    /// Something said on the old device reaches the new one: it syncs.
    async fn new_device_hears_the_old_one(&self, words: &str) {
        let (on_old_items, mut old_items) = channel::<Vec<TimelineItem>>();
        let old_timeline = self
            .old
            .open_timeline(&self.room, on_old_items)
            .await
            .unwrap();
        let (on_new_items, mut new_items) = channel::<Vec<TimelineItem>>();
        let _new_timeline = self
            .new
            .open_timeline(&self.room, on_new_items)
            .await
            .unwrap();
        old_timeline.send_text(words).await.unwrap();
        wait_for(&mut old_items, "the old device's message sent", |i| {
            is_sent(i, words)
        })
        .await;
        wait_for(
            &mut new_items,
            "the old device's message on the new device",
            |i| has_text(i, words),
        )
        .await;
    }

    /// The old backup is gone from the server, and so is the old recovery: the new device is
    /// verified, and its message keys go to a backup of its own.
    async fn only_the_new_identity_is_left(&mut self) {
        wait_for(
            &mut self.new_security,
            "the new device verified, no recovery, backing up",
            |s| {
                s.as_ref()
                    .filter(|s| {
                        s.device == DeviceTrust::Verified
                            && s.recovery == RecoveryStatus::Disabled
                            && s.backing_up
                    })
                    .map(|_| ())
            },
        )
        .await;
        let now = backup_version(&self.lab, &token(&self.new)).await;
        assert!(
            now.is_some() && now.as_ref() != Some(&self.old_backup),
            "the backup on the server is {now:?}, the old one was {}",
            self.old_backup
        );
    }

    /// A new recovery key can be made, and with it recovery is on.
    async fn a_new_recovery_key_works(&mut self) {
        self.new.new_recovery_key().await.unwrap();
        wait_for(
            &mut self.new_security,
            "a new recovery key, keys backed up",
            |s| {
                s.as_ref()
                    .filter(|s| {
                        s.device == DeviceTrust::Verified
                            && s.recovery == RecoveryStatus::Enabled
                            && s.backing_up
                    })
                    .map(|_| ())
            },
        )
        .await;
    }
}

/// The server has taken the new identity when the SDK deletes the old backup, and that
/// request fails: the new identity stays, and the SDK, asked again, would say it is done
/// without deleting anything. The core finishes the reset itself (the old backup goes and
/// recovery is switched off, as a reset does) and sync goes on; before, the reset kept
/// waiting with sync stopped, while the apps took the device, verified by then, for done.
#[tokio::test(flavor = "multi_thread")]
async fn an_identity_reset_cut_off_after_the_server_took_it_is_finished() {
    let deletion = json!({
        "method": "DELETE", "path": "/room_keys/version/", "action": "fail", "times": 1,
    });
    let Some(mut reset) = started_over_with("rosa", deletion).await else {
        return;
    };
    reset.confirmed.as_ref().unwrap();
    reset.new_device_hears_the_old_one("after the reset").await;
    reset.only_the_new_identity_is_left().await;
    reset.a_new_recovery_key_works().await;
}

/// As above, and finishing it here fails too: the user is told the new identity is in
/// place and to try again, sync goes on all the same, and making the new recovery key
/// finishes what was left.
#[tokio::test(flavor = "multi_thread")]
async fn an_identity_reset_left_unfinished_is_finished_by_the_new_recovery_key() {
    let deletion = json!({
        "method": "DELETE", "path": "/room_keys/version/", "action": "fail", "times": 2,
    });
    let Some(mut reset) = started_over_with("sanne", deletion).await else {
        return;
    };
    assert!(
        matches!(
            reset.confirmed,
            Err(smaltino_core::Error::IdentityResetUnfinished(_))
        ),
        "{:?}",
        reset.confirmed
    );
    reset.new_device_hears_the_old_one("after the reset").await;
    wait_for(&mut reset.new_security, "the new device verified", |s| {
        s.as_ref()
            .filter(|s| s.device == DeviceTrust::Verified)
            .map(|_| ())
    })
    .await;
    reset.a_new_recovery_key_works().await;
    let now = backup_version(&reset.lab, &token(&reset.new)).await;
    assert_ne!(
        now,
        Some(reset.old_backup.clone()),
        "the old backup is still there"
    );
}

impl StartedOver {
    /// The new device's app, ended and started again from its stores.
    #[allow(clippy::used_underscore_binding)] // (Its subscription is only kept.)
    async fn start_again(&mut self) {
        self.new.stop_sync().await;
        let again = App::restore(self.new.session().clone(), None)
            .await
            .unwrap();
        let (security_sub, new_security) = security(&again);
        self._new_security_sub = security_sub;
        self.new_security = new_security;
        self.new = again;
        self.new.start_sync().await;
    }
}

/// As above, and the app is ended before the user tries again: the next start finishes what
/// was left by itself, and a new recovery key can be made. (Before, the app had forgotten it:
/// a new recovery key was refused from then on, since the old backup was still there.)
#[tokio::test(flavor = "multi_thread")]
async fn an_identity_reset_left_unfinished_is_finished_at_the_next_start() {
    let deletion = json!({
        "method": "DELETE", "path": "/room_keys/version/", "action": "fail", "times": 2,
    });
    let Some(mut reset) = started_over_with("thirza", deletion).await else {
        return;
    };
    assert!(reset.confirmed.is_err(), "{:?}", reset.confirmed);
    reset.start_again().await;
    reset.only_the_new_identity_is_left().await;
    reset.a_new_recovery_key_works().await;
}

/// What is given up then is the recovery and the backup of before the reset, and nothing that
/// another device of the account has made since.
#[tokio::test(flavor = "multi_thread")]
async fn an_unfinished_identity_reset_leaves_a_newer_recovery_alone() {
    let deletion = json!({
        "method": "DELETE", "path": "/room_keys/version/", "action": "fail", "times": 2,
    });
    let Some(mut reset) = started_over_with("wies", deletion).await else {
        return;
    };
    assert!(reset.confirmed.is_err(), "{:?}", reset.confirmed);
    let default_key = format!(
        "{}/_matrix/client/v3/user/{}/account_data/m.secret_storage.default_key",
        reset.lab,
        reset.new.user_id()
    );
    let http = reqwest::Client::new();
    let made = http
        .put(&default_key)
        .bearer_auth(token(&reset.old))
        .json(&json!({ "key": "made_elsewhere" }))
        .send()
        .await
        .expect("lab server reachable");
    assert!(made.status().is_success());
    reset.start_again().await;
    wait_for(&mut reset.new_security, "a backup of its own", |s| {
        s.as_ref().filter(|s| s.backing_up).map(|_| ())
    })
    .await;
    let now = backup_version(&reset.lab, &token(&reset.new)).await;
    assert_ne!(now, Some(reset.old_backup.clone()), "the old backup");
    let kept: serde_json::Value = http
        .get(&default_key)
        .bearer_auth(token(&reset.old))
        .send()
        .await
        .expect("lab server reachable")
        .json()
        .await
        .expect("a JSON response");
    assert_eq!(kept, json!({ "key": "made_elsewhere" }));
}

/// Where the new identity itself does not reach the server, nothing has changed: the reset
/// still waits (with sync at rest, as it does while it waits), and given up, sync goes on
/// and the old backup and recovery are there as before.
#[tokio::test(flavor = "multi_thread")]
async fn an_identity_reset_cut_off_before_the_server_took_it_can_be_given_up() {
    let upload = json!({
        "method": "POST", "path": "/keys/device_signing/upload$", "action": "fail", "times": 1,
    });
    let Some(reset) = started_over_with("ulla", upload).await else {
        return;
    };
    assert!(
        matches!(reset.confirmed, Err(smaltino_core::Error::Recovery(_))),
        "{:?}",
        reset.confirmed
    );
    reset.new.cancel_identity_reset().await;
    reset.new_device_hears_the_old_one("after giving up").await;
    assert_eq!(
        reset
            .new_security
            .borrow()
            .as_ref()
            .map(|s| (s.device, s.recovery)),
        Some((DeviceTrust::Unverified, RecoveryStatus::Incomplete)),
        "a reset the server did not take changed what the account has"
    );
    let now = backup_version(&reset.lab, &token(&reset.new)).await;
    assert_eq!(now.as_ref(), Some(&reset.old_backup));
}

/// The first request after the server has taken the new identity carries this device's
/// signature by it. Where that fails, the core signs the device again as it finishes the
/// reset: the server has the device as the new identity's, and the rest is as a reset leaves
/// it.
#[tokio::test(flavor = "multi_thread")]
async fn an_identity_reset_whose_signature_was_lost_signs_the_device_again() {
    let signatures = json!({
        "method": "POST", "path": "/keys/signatures/upload$", "action": "fail", "times": 1,
    });
    let Some(mut reset) = started_over_with("tilde", signatures).await else {
        return;
    };
    reset.confirmed.as_ref().unwrap();
    reset.new_device_hears_the_old_one("after the reset").await;
    reset.only_the_new_identity_is_left().await;
    // What the server says: the device is signed by the account's self-signing key.
    let user = reset.new.user_id().to_owned();
    let device = reset.new.device_id().to_owned();
    let keys: serde_json::Value = reqwest::Client::new()
        .post(format!("{}/_matrix/client/v3/keys/query", reset.lab))
        .bearer_auth(token(&reset.old))
        .json(&json!({ "device_keys": { &user: [] } }))
        .send()
        .await
        .expect("lab server reachable")
        .json()
        .await
        .expect("a JSON response");
    let self_signing = keys["self_signing_keys"][&user]["keys"]
        .as_object()
        .expect("the account's self-signing key");
    let signatures = keys["device_keys"][&user][&device]["signatures"][&user]
        .as_object()
        .expect("the device's signatures");
    assert!(
        self_signing.keys().any(|id| signatures.contains_key(id)),
        "the device is not signed by the new identity: {signatures:?}"
    );
    reset.a_new_recovery_key_works().await;
}

/// A sync answer that the server put together just before a join can arrive after it, and
/// says "invited" once more. That is the invitation the user has just accepted, not a new
/// one, and it is announced once. Here the answer waits at the proxy until the join is
/// through; without the proxy this showed once in some hundred and fifty runs.
#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_that_comes_by_again_after_joining_is_announced_once() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (otto_name, pia_name) = (format!("otto{run}"), format!("pia{run}"));
    register(&lab, &otto_name, "otto-secret-1").await;
    let pia_id = register(&lab, &pia_name, "pia-secret-1").await;
    let (otto, _otto_sub, mut otto_rooms) =
        syncing(&store, &lab, &otto_name, "otto-secret-1").await;
    let (pia, _pia_sub, pia_rooms) = syncing(&store, proxy.url(), &pia_name, "pia-secret-1").await;
    let (on_announcement, mut pia_news) = collecting::<Announcement>();
    let _pia_news_sub = pia.subscribe_announcements(on_announcement);

    let room = otto
        .create_room(Some("Plans"), &[pia_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut pia_news, "pia's invitation announced", |news| {
        news.first().map(|_| ())
    })
    .await;

    // From here on an answer that tells pia of the invitation stays at the proxy.
    // Inviting her again, in other words, makes the server send it once more.
    let invited_again = json!({
        "path": SYNC, "token": token(&pia), "body": ROOM_LIST,
        // (`stripped_state` in the accepted form of /v4/sync, `invite_state` in the unstable one.)
        "response": "invite_state|stripped_state",
    });
    let held = proxy
        .add(&with(
            &invited_again,
            json!({ "action": "hold", "times": 1 }),
        ))
        .await;
    let invited = reqwest::Client::new()
        .post(format!("{lab}/_matrix/client/v3/rooms/{room}/invite"))
        .bearer_auth(token(&otto))
        .json(&json!({ "user_id": pia_id, "reason": "do come" }))
        .send()
        .await
        .expect("lab server reachable");
    assert!(invited.status().is_success(), "{}", invited.status());
    proxy
        .wait_for(
            "the invitation on its way once more, kept at the proxy",
            &invited_again,
            |answers| answers.iter().any(|a| a.state == "held").then_some(()),
        )
        .await;

    // Pia joins, the server says yes, and only then does the older answer arrive.
    let (joined, ()) = tokio::join!(pia.join_room(&room), async {
        wait_for(
            &mut otto_rooms,
            "pia in the room, as otto sees it",
            |rooms| {
                find(rooms, &room)
                    .filter(|r| r.member_count == 2)
                    .map(|_| ())
            },
        )
        .await;
        proxy.release(held).await;
    });
    joined.unwrap();

    // The older answer makes the SDK take the room for an invitation once more, and it
    // would go on doing so until something happens in the room. The room list does not
    // follow it there: pia is in the room, as her own membership says.
    let started = std::time::Instant::now();
    while started.elapsed() < Duration::from_secs(3) {
        let listed = pia_rooms.borrow().clone();
        let membership = find(&listed, &room).map(|r| r.membership);
        assert_eq!(membership, Some(Membership::Joined), "{listed:#?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let (on_items, _otto_items) = channel::<Vec<TimelineItem>>();
    let otto_timeline = otto.open_timeline(&room, on_items).await.unwrap();
    otto_timeline.send_text("lunch at one?").await.unwrap();
    let news = wait_for(&mut pia_news, "otto's message announced", |news| {
        news.iter().any(|n| !n.is_invitation).then(|| news.clone())
    })
    .await;
    let texts: Vec<&str> = news
        .iter()
        .map(|n| {
            if n.is_invitation {
                "(invitation)"
            } else {
                n.text.as_str()
            }
        })
        .collect();
    assert_eq!(texts, ["(invitation)", "lunch at one?"]);
}

/// A new sign-in to the account is listed with what the account's identity says about it,
/// also when sync never said that the account's devices changed. Seen once against Synapse
/// under load: the new device stayed "unknown" in the list for over half a minute. Here
/// the laptop's sync answers arrive without that part, and it looks at the list afterwards.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_device_is_listed_with_its_keys_without_news_of_it() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("gus{}", common::run());
    register(&lab, &name, "gus-secret-1").await;
    let (laptop, _laptop_sub, _laptop_rooms) =
        syncing(&store, proxy.url(), &name, "gus-secret-1").await;
    let (_laptop_security_sub, mut laptop_security) = security(&laptop);
    wait_for(&mut laptop_security, "the first device trusted", is_trusted).await;

    let laptop_sync = json!({ "path": SYNC, "body": ENCRYPTION, "token": token(&laptop) });
    let untold = json!({ "action": "strip", "member": DEVICE_LISTS });
    proxy.add(&with(&laptop_sync, untold)).await;

    let (phone, _phone_sub, _phone_rooms) = syncing(&store, &lab, &name, "gus-secret-1").await;
    wait_until_reachable(&lab, &phone).await;

    let (on_devices, mut laptop_devices) = channel::<Vec<Device>>();
    let _laptop_devices_sub = laptop.subscribe_devices(on_devices);
    wait_for(
        &mut laptop_devices,
        "the phone in the laptop's list, not verified",
        |devices| {
            devices
                .iter()
                .find(|d| d.id == phone.device_id())
                .filter(|d| d.trust == DeviceTrust::Unverified)
                .map(|_| ())
        },
    )
    .await;
}

/// What the server calls the device of `app`.
async fn called(app: &App) -> Option<String> {
    let devices = app.client().devices().await.unwrap().devices;
    let own = devices
        .into_iter()
        .find(|d| d.device_id == app.device_id())
        .expect("the device on the server");
    own.display_name
}

/// A device is given a name of its own, also where it had no way to say it when it signed in;
/// at the next start where the server did not take it at first; and only once, and never in
/// the place of a name that somebody chose.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_is_given_its_name_once_and_no_chosen_name_is_replaced() {
    const NAME: &str = "Smaltino web (Firefox, Windows)";
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    // (A name no other test of this program takes: a second one of the same run is refused.)
    let (user, password) = (format!("pien{}", common::run()), "pien-secret-1");
    register(&lab, &user, password).await;
    let signed_in = async |name: &str| {
        App::login(&store, proxy.url(), &user, password, name)
            .await
            .unwrap()
    };

    // One that is called what every browser was called before.
    let browser = signed_in("Smaltino web").await;
    let refused = proxy
        .add(&json!({
            "path": "/devices/", "method": "PUT", "action": "fail", "status": 403,
            "json": { "errcode": "M_FORBIDDEN", "error": "not now" },
        }))
        .await;
    browser.name_device(NAME, false).await;
    assert_eq!(called(&browser).await.as_deref(), Some("Smaltino web"));
    proxy.remove(refused).await;
    browser.name_device(NAME, false).await;
    assert_eq!(called(&browser).await.as_deref(), Some(NAME));
    // Renamed with another app since: it keeps that, whatever the app would call it.
    let id = browser.client().device_id().unwrap().to_owned();
    let renamed = browser.client().rename_device(&id, "Smaltino web").await;
    renamed.unwrap();
    browser.name_device(NAME, false).await;
    assert_eq!(called(&browser).await.as_deref(), Some("Smaltino web"));

    // One that was renamed before the app gave names: that was somebody's choice.
    let kitchen = signed_in("Kitchen").await;
    kitchen.name_device(NAME, false).await;
    assert_eq!(called(&kitchen).await.as_deref(), Some("Kitchen"));

    // One that has just signed in, under what the server made of the app's name.
    let new = signed_in("Smaltino on some system").await;
    new.name_device(NAME, true).await;
    assert_eq!(called(&new).await.as_deref(), Some(NAME));
}

/// What is searched for in an encrypted room is not for the homeserver to know: the
/// search happens on the device, and no request carries the words. The proxy, which sees
/// every request, is the witness; a search in an unencrypted room shows that it would
/// have seen one.
#[tokio::test(flavor = "multi_thread")]
async fn a_search_in_an_encrypted_room_tells_the_server_nothing() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let name = format!("hedy{}", common::run());
    register(&lab, &name, "hedy-secret-1").await;
    let (hedy, _hedy_sub, _hedy_rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "hedy-secret-1").await;

    let mut rooms = Vec::new();
    for encrypted in [true, false] {
        let room = hedy.create_room(None, &[], encrypted, None).await.unwrap();
        let (on_items, mut items) = channel::<Vec<TimelineItem>>();
        let timeline = hedy.open_timeline(&room, on_items).await.unwrap();
        timeline.send_text("the cobalt arrived").await.unwrap();
        wait_for(&mut items, "the message on the server", |items| {
            is_sent(items, "the cobalt arrived")
        })
        .await;
        rooms.push(room);
    }
    let (secret, open) = (&rooms[0], &rooms[1]);

    // A message of one's own is stored here once it has come back through sync, which is
    // a moment after the server took it.
    let started = std::time::Instant::now();
    let found = loop {
        let found = hedy
            .search_room(secret, "cobalt", &SearchFilter::default(), None)
            .await
            .unwrap();
        if !found.hits.is_empty() || started.elapsed() > TIMEOUT {
            break found;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert!(!found.on_server && found.hits.len() == 1, "{found:?}");
    let found = hedy
        .search_room(open, "cobalt", &SearchFilter::default(), None)
        .await
        .unwrap();
    assert!(found.on_server && found.hits.len() == 1, "{found:?}");

    let searches = proxy.log(&json!({ "path": "/search" })).await;
    assert_eq!(searches.len(), 1, "{searches:#?}");
    let about_the_open_room = proxy
        .log(&json!({ "path": "/search", "body": open.replace('$', r"\$") }))
        .await;
    assert_eq!(about_the_open_room.len(), 1, "{about_the_open_room:#?}");
    // The word itself went to the server twice, both times for the open room: when it was
    // written there, which nothing hides, and when it was searched for.
    let with_the_word = proxy.log(&json!({ "body": "cobalt" })).await;
    assert_eq!(with_the_word.len(), 2, "{with_the_word:#?}");
    assert!(
        with_the_word.iter().all(
            |request| request.path.ends_with("/search") || request.path.contains(open.as_str())
        ),
        "{with_the_word:#?}"
    );

    // Across all rooms the same holds room by room: the server is asked once more, about
    // the open room, and is not told that the other is searched; what is in that one
    // this device finds.
    let found = hedy
        .search_all("cobalt", &SearchFilter::default(), None)
        .await
        .unwrap();
    assert_eq!(
        (found.rooms_on_server, found.rooms_here),
        (1, 1),
        "{found:#?}"
    );
    let mut found_in: Vec<&str> = found.hits.iter().map(|hit| hit.room_id.as_str()).collect();
    found_in.sort_unstable();
    let mut both = [secret.as_str(), open.as_str()];
    both.sort_unstable();
    assert_eq!(found_in, both, "{found:#?}");
    let searches = proxy.log(&json!({ "path": "/search" })).await;
    assert_eq!(searches.len(), 2, "{searches:#?}");
    let naming_the_secret_room = proxy
        .log(&json!({ "path": "/search", "body": secret.replace('$', r"\$") }))
        .await;
    assert!(
        naming_the_secret_room.is_empty(),
        "{naming_the_secret_room:#?}"
    );
}

/// Two people, each on a device that vouches for itself, with the first asking the second
/// to verify: where the two tests below begin. The one named in `through_proxy` talks to
/// the server through the proxy, or [`BOTH`] do.
struct Pair {
    wanda: App,
    yusuf: App,
    wanda_stage: watch::Receiver<Verification>,
    yusuf_stage: watch::Receiver<Verification>,
    yusuf_rooms: watch::Receiver<Vec<RoomSummary>>,
    yusuf_id: String,
    /// What must live as long as the two do: their subscriptions and open rooms.
    kept: Vec<Box<dyn std::any::Any>>,
}

/// For [`pair`]: both are behind the proxy.
const BOTH: usize = 2;

async fn pair(
    lab: &str,
    proxy: &Proxy,
    dir: &tempfile::TempDir,
    names: [&str; 2],
    through_proxy: usize,
) -> Pair {
    let store = store_in(dir);
    let run = common::run();
    let (wanda_name, yusuf_name) = (format!("{}{run}", names[0]), format!("{}{run}", names[1]));
    register(lab, &wanda_name, "wanda-secret-1").await;
    let yusuf_id = register(lab, &yusuf_name, "yusuf-secret-1").await;
    let at = |who: usize| {
        if who == through_proxy || through_proxy == BOTH {
            proxy.url()
        } else {
            lab
        }
    };
    let (wanda, wanda_sub, _wanda_rooms) =
        syncing(&store, at(0), &wanda_name, "wanda-secret-1").await;
    let (yusuf, yusuf_sub, yusuf_rooms) =
        syncing(&store, at(1), &yusuf_name, "yusuf-secret-1").await;
    let (wanda_security_sub, mut wanda_security) = security(&wanda);
    let (yusuf_security_sub, mut yusuf_security) = security(&yusuf);
    wait_for(
        &mut wanda_security,
        "the first one's device trusted",
        is_trusted,
    )
    .await;
    wait_for(
        &mut yusuf_security,
        "the second one's device trusted",
        is_trusted,
    )
    .await;
    let (wanda_stage_sub, wanda_stage) = verification(&wanda);
    let (yusuf_stage_sub, yusuf_stage) = verification(&yusuf);
    Pair {
        wanda,
        yusuf,
        wanda_stage,
        yusuf_stage,
        yusuf_rooms,
        yusuf_id: yusuf_id.to_string(),
        kept: vec![
            Box::new(wanda_sub),
            Box::new(yusuf_sub),
            Box::new(wanda_security_sub),
            Box::new(yusuf_security_sub),
            Box::new(wanda_stage_sub),
            Box::new(yusuf_stage_sub),
        ],
    }
}

impl Pair {
    /// The second one takes the invitation that the request brought and looks at the
    /// room, which is what brings its messages.
    async fn joined(&mut self) -> String {
        let room = wait_for(&mut self.yusuf_rooms, "the invitation", |rooms| {
            rooms
                .iter()
                .find(|r| r.membership == Membership::Invited)
                .map(|r| r.id.clone())
        })
        .await;
        self.yusuf.join_room(&room).await.unwrap();
        let (on_items, _items) = channel::<Vec<TimelineItem>>();
        let timeline = self.yusuf.open_timeline(&room, on_items).await.unwrap();
        self.kept.push(Box::new(timeline));
        room
    }

    /// Both see the same emoji, say so, and are done.
    async fn compare_to_the_end(&mut self) {
        let on_yusuf = wait_for(
            &mut self.yusuf_stage,
            "emoji on the second one's side",
            emoji_shown,
        )
        .await;
        let on_wanda = wait_for(
            &mut self.wanda_stage,
            "emoji on the first one's side",
            emoji_shown,
        )
        .await;
        assert_eq!(on_yusuf, on_wanda);
        self.wanda.confirm_verification().await.unwrap();
        wait_for(
            &mut self.wanda_stage,
            "the first one waiting for the second to confirm",
            |stage| (*stage == Verification::Confirmed).then_some(()),
        )
        .await;
        self.yusuf.confirm_verification().await.unwrap();
        for (stage, what) in [
            (&mut self.wanda_stage, "done on the first one's side"),
            (&mut self.yusuf_stage, "done on the second one's side"),
        ] {
            wait_for(stage, what, |stage| {
                (*stage == Verification::Done).then_some(())
            })
            .await;
        }
    }
}

/// The answer of a device's encryption sync that brings it a room key, as a rule's query:
/// while it waits at the proxy, a message encrypted with that key arrives unreadable.
fn brings_a_key(app: &App) -> serde_json::Value {
    json!({ "path": SYNC, "body": ENCRYPTION, "token": token(app), "response": r"m\.room\.encrypted" })
}

/// Whether the proxy comes to hold an answer to `query` within the time such an answer
/// usually takes.
///
/// The key to someone's message is on its way only if that message is the first they
/// write in the room.
async fn held_soon(proxy: &Proxy, query: &serde_json::Value) -> bool {
    let started = std::time::Instant::now();
    while started.elapsed() < Duration::from_secs(5) {
        if proxy.log(query).await.iter().any(|a| a.state == "held") {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

/// A request to verify arrives in the room before the key that reads it, which travels on
/// the other connection. The SDK reads the request once the key is there and does not take
/// it up by itself: the core hands it on, and the two go on as if nothing had been. The one
/// who asked is not told, and does not ask again.
#[tokio::test(flavor = "multi_thread")]
async fn a_verification_request_that_arrives_before_its_key_is_taken_up_with_it() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let mut pair = pair(&lab, &proxy, &dir, ["wilma", "ynte"], 1).await;

    // What brings the second one a room key waits at the proxy from here on.
    let key = brings_a_key(&pair.yusuf);
    let held = proxy
        .add(&with(&key, json!({ "action": "hold", "times": 1 })))
        .await;
    pair.wanda
        .request_verification_of_person(&pair.yusuf_id)
        .await
        .unwrap();
    pair.joined().await;
    proxy
        .wait_for(
            "the key to the request, kept at the proxy",
            &key,
            |answers| answers.iter().any(|a| a.state == "held").then_some(()),
        )
        .await;
    // The request is in the room by now, and nothing has come of it.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(*pair.yusuf_stage.borrow(), Verification::Idle);
    let (on_stage, first_saw) = collecting::<Verification>();
    let _seeing = pair.wanda.subscribe_verification(on_stage);
    proxy.release(held).await;

    wait_for(
        &mut pair.yusuf_stage,
        "the request on the second one's side",
        |stage| matches!(stage, Verification::Requested { is_self: false, .. }).then_some(()),
    )
    .await;
    pair.yusuf.accept_verification().await.unwrap();
    pair.compare_to_the_end().await;
    let saw = first_saw.borrow();
    let waiting = saw
        .iter()
        .filter(|stage| matches!(stage, Verification::Waiting { .. }))
        .count();
    assert_eq!(waiting, 1, "asked once: {saw:?}");
}

/// While the homeserver is asked for its SFU, a third person is invited to the conversation
/// that a call to one person is to be joined in. Even before they accept, nobody is called
/// there any more.
#[tokio::test(flavor = "multi_thread")]
async fn a_person_call_rechecks_invites_after_transport_discovery() {
    Box::pin(change_during_transport_discovery(CallRoomChange::Invite)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_person_call_rechecks_m_direct_after_transport_discovery() {
    Box::pin(change_during_transport_discovery(CallRoomChange::Unmark)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_person_call_skips_a_room_with_a_joined_successor() {
    Box::pin(change_during_transport_discovery(CallRoomChange::Replace)).await;
}

#[derive(Debug)]
enum CallRoomChange {
    Invite,
    Unmark,
    Replace,
}

async fn change_during_transport_discovery(change: CallRoomChange) {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let run = common::run();
    let case = format!("{change:?}").to_ascii_lowercase();
    let name = format!("callivy{case}{run}");
    register(&lab, &name, "ivy-secret-1").await;
    let peer = register(&lab, &format!("calljack{case}{run}"), "jack-secret-1").await;
    let (ivy, _sub, mut rooms) = syncing(&store_in(&dir), proxy.url(), &name, "ivy-secret-1").await;
    let room = ivy
        .direct_call_room(peer.as_str(), true)
        .await
        .unwrap()
        .unwrap();
    wait_for(&mut rooms, "the encrypted direct room", |list| {
        find(list, &room)
            .filter(|r| r.is_encrypted && r.call_partner.as_deref() == Some(peer.as_str()))
            .map(|_| ())
    })
    .await;

    let dm = ivy
        .client()
        .get_room(&matrix_sdk::ruma::RoomId::parse(&room).unwrap())
        .unwrap();
    let transports = json!({ "method": "GET", "path": "/rtc/transports", "token": token(&ivy) });
    let held = proxy
        .add(&with(&transports, json!({ "action": "hold", "times": 1 })))
        .await;
    let (listener, updates) = collecting::<CallUpdate>();
    let (joined, ()) = tokio::join!(
        ivy.join_person_call(&room, peer.as_str(), true, listener),
        async {
            proxy
                .wait_for("the call service lookup held back", &transports, one_held)
                .await;
            match change {
                CallRoomChange::Invite => {
                    let extra =
                        register(&lab, &format!("callkim{case}{run}"), "kim-secret-1").await;
                    ivy.invite(&room, extra.as_str()).await.unwrap();
                }
                CallRoomChange::Unmark => {
                    // Only the account data changes. Both people are still there.
                    dm.set_is_direct(false).await.unwrap();
                    wait_for(&mut rooms, "the room removed from m.direct", |list| {
                        find(list, &room)?.direct_with.is_none().then_some(())
                    })
                    .await;
                }
                CallRoomChange::Replace => {
                    let next = ivy
                        .create_room(Some("New kiln"), &[], false, None)
                        .await
                        .unwrap();
                    dm.send_state_event_raw(
                        "m.room.tombstone",
                        "",
                        json!({ "body": "Moved", "replacement_room": next }),
                    )
                    .await
                    .unwrap();
                    wait_for(&mut rooms, "the old DM and its joined successor", |list| {
                        let old = find(list, &room)?;
                        (old.direct_with.as_deref() == Some(peer.as_str())
                            && old.replaced_by.as_deref() == Some(next.as_str())
                            && find(list, &next)?.membership == Membership::Joined)
                            .then_some(())
                    })
                    .await;
                }
            }
            proxy.remove(held).await;
        }
    );
    assert!(matches!(joined, Err(smaltino_core::Error::NotAPersonCall)));
    assert!(updates.borrow().is_empty());
    // Neither a call membership nor a ring went out, even in encrypted form.
    let outgoing = json!({ "method": "PUT", "path": "/rooms/[^/]+/(send/|state/.*call)" });
    assert!(proxy.log(&outgoing).await.is_empty());
    // There is no conversation to call them in now: a new one is for the user to choose.
    assert_eq!(
        ivy.direct_call_room(peer.as_str(), false).await.unwrap(),
        None
    );
}

/// The word that a call has started reaches the one called before the key that reads it,
/// which travels on the other connection: it is often the first thing the caller says in
/// the room. The room shows the caller in the call, and nothing rings; the ring comes on
/// when the key has come and the word can be read.
#[tokio::test(flavor = "multi_thread")]
async fn a_ring_that_arrives_before_its_key_rings_when_the_key_comes() {
    Box::pin(a_ring_read_late(0, ("ringxena", "ringyuri"))).await;
}

/// The same on a device whose clock is two minutes ahead, by which the ring, of a minute and a
/// half, was over before it came: when it was sent is told by what it said as it came
/// (`src/clock.rs`).
#[tokio::test(flavor = "multi_thread")]
async fn a_ring_read_late_rings_on_a_device_whose_clock_is_ahead() {
    Box::pin(a_ring_read_late(120_000, ("aheadxena", "aheadyuri"))).await;
}

/// Yuri's clock is `off` milliseconds ahead.
async fn a_ring_read_late(off: i64, names: (&str, &str)) {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (xena_name, yuri_name) = (format!("{}{run}", names.0), format!("{}{run}", names.1));
    let xena_id = register(&lab, &xena_name, "xena-secret-1").await;
    register(&lab, &yuri_name, "yuri-secret-1").await;
    let (xena, _xena_sub, mut xena_rooms) =
        syncing(&store, &lab, &xena_name, "xena-secret-1").await;
    let (yuri, _yuri_sub, mut yuri_rooms) =
        syncing(&store, proxy.url(), &yuri_name, "yuri-secret-1").await;
    yuri.put_clock_wrong(off);
    let room = shared_room(&lab, (&xena, &mut xena_rooms), (&yuri, &mut yuri_rooms)).await;
    let (to_rings, mut yuri_rings) = collecting::<Vec<Ring>>();
    let _ringing = yuri.subscribe_rings(to_rings);

    // What brings Yuri a room key waits at the proxy from here on.
    let key = brings_a_key(&yuri);
    let held = proxy
        .add(&with(&key, json!({ "action": "hold", "times": 1 })))
        .await;
    let (to_xena, mut xena_heard) = collecting::<CallUpdate>();
    let _xenas = match xena.join_call(&room, to_xena).await {
        Ok(call) => call,
        // A homeserver without an SFU has no calls to join: nothing to test against it.
        Err(e) if e.to_string().contains("transport") || e.to_string().contains("SFU") => {
            eprintln!("SKIPPED: this homeserver offers no calls ({e})");
            return;
        }
        Err(e) => panic!("xena could not join the call: {e}"),
    };
    let joined = wait_for(&mut xena_heard, "xena joined, or told why not", |all| {
        all.iter().find_map(|u| match u {
            CallUpdate::Status {
                status: CallStatus::Joined,
            } => Some(true),
            // (A homeserver without an SFU, as the lab Synapse: the call ends at once.)
            CallUpdate::Ended { problem: Some(why) }
                if *why == smaltino_core::Error::NoCallServer.to_string() =>
            {
                Some(false)
            }
            _ => None,
        })
    })
    .await;
    if !joined {
        eprintln!("SKIPPED: this homeserver offers no calls");
        return;
    }
    proxy
        .wait_for(
            "the key to the word of the call, kept at the proxy",
            &key,
            |answers| answers.iter().any(|a| a.state == "held").then_some(()),
        )
        .await;
    // The call is known of, its word is in the room unread, and nothing rings.
    wait_for(
        &mut yuri_rooms,
        "xena in the call, in yuri's list",
        |rooms| {
            find(rooms, &room)
                .filter(|r| r.in_call.iter().any(|p| p.user_id == xena_id.as_str()))
                .map(|_| ())
        },
    )
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        yuri_rings.borrow().iter().all(Vec::is_empty),
        "a ring before its word could be read: {:?}",
        yuri_rings.borrow()
    );

    proxy.release(held).await;
    let ring = wait_for(
        &mut yuri_rings,
        "the ring at yuri, the key having come",
        |all| all.last().and_then(|rings| rings.first().cloned()),
    )
    .await;
    assert_eq!(ring.room_id, room);
    assert_eq!(ring.caller.user_id, xena_id.as_str());
    assert!(ring.rings, "a conversation of two is rung, not merely told");
    let right = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    let here = i64::try_from(right.as_millis()).unwrap() + off;
    let left = i64::try_from(ring.until).unwrap() - here;
    assert!((60_000..=90_500).contains(&left), "{left} ms left of it");
}

/// The room can echo our membership before the join request returns. The call
/// reports changes to the member list, so it need not send that list again when
/// the status becomes Joined. Wait for both observations in either order.
async fn joined_member(
    call: &mut vermiculatum_matrix_sdk::Call,
    user_id: &str,
) -> vermiculatum::Member {
    use futures_util::StreamExt;
    use vermiculatum::{call::Event, upkeep::Status};

    tokio::time::timeout(TIMEOUT, async {
        let mut joined = false;
        let mut own = None;
        while let Some(event) = call.events().next().await {
            match event {
                Event::Status(Status::Joined) => joined = true,
                Event::Status(Status::Failed(kind)) => panic!("call failed: {kind:?}"),
                Event::Members(members) => {
                    own = members.into_iter().find(|m| m.user_id == user_id);
                }
                _ => {}
            }
            if joined && let Some(member) = own {
                return member;
            }
        }
        panic!("call ended before joining");
    })
    .await
    .expect("joined and in the member list")
}

/// The one who called is in the call by a sticky membership (MSC4354, as Element X sends
/// it) that this device cannot read, its key held back; this device joins their call, and
/// they hang up with a leave it can read. The call here then sees itself alone, as if it had
/// begun it: it must not ring them. It did (vermiculatum before dc5d041 took the membership
/// as replaced and the call as its own to announce): an iPhone that answered a ring from
/// Element X rang the caller back when they hung up (build 1172, 2 December 2026).
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_call_joined_beside_a_membership_it_cannot_read_rings_nobody_when_that_one_leaves() {
    use matrix_sdk::room::MessagesOptions;
    use vermiculatum::{Format, Slot};
    let Some(lab) = lab_url() else { return };
    if !common::advertises(&lab, "org.matrix.msc4354").await {
        eprintln!("SKIPPED: this homeserver has no sticky events");
        return;
    }
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (xena_name, yuri_name) = (format!("backxena{run}"), format!("backyuri{run}"));
    let xena_id = register(&lab, &xena_name, "xena-secret-1").await;
    register(&lab, &yuri_name, "yuri-secret-1").await;
    let (xena, _xena_sub, mut xena_rooms) =
        syncing(&store, &lab, &xena_name, "xena-secret-1").await;
    let (yuri, _yuri_sub, mut yuri_rooms) =
        syncing(&store, proxy.url(), &yuri_name, "yuri-secret-1").await;
    let room = shared_room(&lab, (&xena, &mut xena_rooms), (&yuri, &mut yuri_rooms)).await;
    let id = matrix_sdk::ruma::RoomId::parse(&room).expect("a room ID");

    // What brings Yuri a room key waits at the proxy from here on: what Xena now sends in
    // the room with a key of its own, he cannot read.
    let key = brings_a_key(&yuri);
    let held = proxy
        .add(&with(&key, json!({ "action": "hold", "times": 1 })))
        .await;
    // Xena is in the call, her membership a sticky event, encrypted (and she rings nobody).
    let at_xena = xena.client().get_room(&id).expect("the room, at xena");
    let mut config = vermiculatum_matrix_sdk::default_config(&at_xena)
        .await
        .unwrap();
    config.membership = Format::Sticky;
    config.notify = None;
    let mut xenas =
        match vermiculatum_matrix_sdk::join(&at_xena, Slot::room_call(), Some(config)).await {
            Ok(call) => call,
            Err(e) => {
                eprintln!("SKIPPED: this homeserver offers no calls ({e})");
                return;
            }
        };
    let member_id = joined_member(&mut xenas, xena_id.as_str()).await.member_id;
    assert!(
        held_soon(&proxy, &key).await,
        "the key to her membership was not held back"
    );
    // (Her membership reaches yuri's sync meanwhile, unreadable.)
    tokio::time::sleep(Duration::from_secs(2)).await;

    // Yuri joins the call: as far as he can tell, nobody is in it. (A conversation of two:
    // were it his to begin, he would ring her.)
    let Some((_yuris, yuri_heard)) = in_a_call(&yuri, &room).await else {
        return;
    };
    tokio::time::sleep(Duration::from_secs(2)).await;
    // She hangs up, with a leave he can read: in the clear, in the place of her membership.
    let left = reqwest::Client::new()
        .put(format!(
            "{lab}/_matrix/client/v3/rooms/{room}/send/{}/{}?org.matrix.msc4354.sticky_duration_ms=3600000",
            vermiculatum::sticky::EVENT_TYPE,
            vermiculatum::sticky::new_member_id(),
        ))
        .bearer_auth(token(&xena))
        .json(&vermiculatum::sticky::leave_content(&Slot::room_call(), &member_id))
        .send()
        .await
        .unwrap();
    assert!(left.status().is_success(), "{}", left.status());
    xenas.leave().await.expect("xena out of her call");

    // Past the ten seconds that a call that would ring waits for what it cannot read: no
    // word of a call from him in the room.
    tokio::time::sleep(Duration::from_secs(15)).await;
    let mut said = Vec::new();
    let messages = at_xena
        .messages(MessagesOptions::backward())
        .await
        .expect("the room's latest events, at xena");
    for event in &messages.chunk {
        let raw = event.raw();
        let kind = raw
            .get_field::<String>("type")
            .ok()
            .flatten()
            .unwrap_or_default();
        let sender = raw
            .get_field::<String>("sender")
            .ok()
            .flatten()
            .unwrap_or_default();
        if sender == yuri.user_id() {
            said.push(kind);
        }
    }
    assert!(
        !said.iter().any(|kind| kind.contains("rtc.notification")),
        "yuri's call rang her back: {said:?}"
    );
    assert!(
        !said.iter().any(|kind| kind == "m.room.encrypted"),
        "something of yuri's that she could not read: {said:?}"
    );
    // His call is still his: nothing ended it.
    assert!(
        !yuri_heard
            .borrow()
            .iter()
            .any(|u| matches!(u, CallUpdate::Ended { .. })),
        "{:?}",
        yuri_heard.borrow()
    );
    proxy.release(held).await;
}

/// Xena in the call of an encrypted room by a sticky membership (MSC4354, as Element X sends
/// it) that Yuri cannot read: the key to it waits at the proxy (`held`) until released. She
/// rings nobody herself. With what the tests below need of it; `None` where the homeserver
/// has no sticky events or no calls.
struct BesideUnreadable {
    proxy: Proxy,
    lab: String,
    xena: App,
    yuri: App,
    xena_id: matrix_sdk::ruma::OwnedUserId,
    room: String,
    xenas: vermiculatum_matrix_sdk::Call,
    member_id: String,
    held: u64,
    _dir: tempfile::TempDir,
    _subs: Vec<RoomListHandle>,
}

async fn beside_unreadable(names: (&str, &str)) -> Option<BesideUnreadable> {
    use vermiculatum::{Format, Slot};
    let lab = lab_url()?;
    if !common::advertises(&lab, "org.matrix.msc4354").await {
        eprintln!("SKIPPED: this homeserver has no sticky events");
        return None;
    }
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (xena_name, yuri_name) = (format!("{}{run}", names.0), format!("{}{run}", names.1));
    let xena_id = register(&lab, &xena_name, "xena-secret-1").await;
    register(&lab, &yuri_name, "yuri-secret-1").await;
    let (xena, xena_sub, mut xena_rooms) = syncing(&store, &lab, &xena_name, "xena-secret-1").await;
    let (yuri, yuri_sub, mut yuri_rooms) =
        syncing(&store, proxy.url(), &yuri_name, "yuri-secret-1").await;
    let room = shared_room(&lab, (&xena, &mut xena_rooms), (&yuri, &mut yuri_rooms)).await;
    let id = matrix_sdk::ruma::RoomId::parse(&room).expect("a room ID");
    let key = brings_a_key(&yuri);
    let held = proxy
        .add(&with(&key, json!({ "action": "hold", "times": 1 })))
        .await;
    let at_xena = xena.client().get_room(&id).expect("the room, at xena");
    let mut config = vermiculatum_matrix_sdk::default_config(&at_xena)
        .await
        .unwrap();
    config.membership = Format::Sticky;
    config.notify = None;
    let mut xenas =
        match vermiculatum_matrix_sdk::join(&at_xena, Slot::room_call(), Some(config)).await {
            Ok(call) => call,
            Err(e) => {
                eprintln!("SKIPPED: this homeserver offers no calls ({e})");
                return None;
            }
        };
    let member_id = joined_member(&mut xenas, xena_id.as_str()).await.member_id;
    assert!(
        held_soon(&proxy, &key).await,
        "the key to her membership was not held back"
    );
    // (Her membership reaches yuri's sync meanwhile, unreadable.)
    tokio::time::sleep(Duration::from_secs(2)).await;
    Some(BesideUnreadable {
        proxy,
        lab,
        xena,
        yuri,
        xena_id,
        room,
        xenas,
        member_id,
        held,
        _dir: dir,
        _subs: vec![xena_sub, yuri_sub],
    })
}

/// The kinds of event that `sender` has in the room lately, as `at` reads them.
async fn kinds_from(at: &App, room: &str, sender: &str) -> Vec<String> {
    use matrix_sdk::room::MessagesOptions;
    let id = matrix_sdk::ruma::RoomId::parse(room).expect("a room ID");
    let messages = at
        .client()
        .get_room(&id)
        .expect("the room")
        .messages(MessagesOptions::backward())
        .await
        .expect("the room's latest events");
    messages
        .chunk
        .iter()
        .filter(|event| {
            event
                .raw()
                .get_field::<String>("sender")
                .ok()
                .flatten()
                .as_deref()
                == Some(sender)
        })
        .filter_map(|event| event.raw().get_field::<String>("type").ok().flatten())
        .collect()
}

/// Yuri joins a call that Xena is in by a membership he cannot read, and she hangs up with a
/// leave that he cannot read either: encrypted with the key of her membership, as a client
/// can send it (vermiculatum's own leave goes out in the clear). The call here must not ring
/// her then: vermiculatum before 17a79f4 took only an event it could read for a sign that
/// she had been there, and rang ten seconds after it had joined, a ring that holds for a
/// minute and a half, to be heard by whoever is no longer in the call.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_joined_beside_a_membership_it_cannot_read_rings_nobody_when_that_one_leaves_unreadably()
 {
    let Some(beside) = beside_unreadable(("unrdxena", "unrdyuri")).await else {
        return;
    };
    let BesideUnreadable {
        proxy,
        xena,
        yuri,
        room,
        xenas,
        member_id,
        held,
        ..
    } = beside;
    // Yuri joins the call: as far as he can tell, nobody is in it.
    let Some((_yuris, yuri_heard)) = in_a_call(&yuri, &room).await else {
        return;
    };
    tokio::time::sleep(Duration::from_secs(2)).await;
    // She hangs up, with a leave he cannot read: encrypted, as her membership was.
    let at_xena = xena
        .client()
        .get_room(&matrix_sdk::ruma::RoomId::parse(&room).expect("a room ID"))
        .expect("the room, at xena");
    at_xena
        .send_raw(
            vermiculatum::sticky::EVENT_TYPE,
            vermiculatum::sticky::leave_content(&vermiculatum::Slot::room_call(), &member_id),
        )
        .with_sticky_duration(Duration::from_secs(3600))
        .await
        .expect("her leave, encrypted");
    // Past the ten seconds that a call that would ring waits for what it cannot read.
    tokio::time::sleep(Duration::from_secs(15)).await;
    let said = kinds_from(&xena, &room, yuri.user_id()).await;
    assert!(
        !said.iter().any(|kind| kind.contains("rtc.notification")),
        "yuri's call rang her back: {said:?}"
    );
    assert!(
        !yuri_heard
            .borrow()
            .iter()
            .any(|u| matches!(u, CallUpdate::Ended { .. })),
        "{:?}",
        yuri_heard.borrow()
    );
    proxy.release(held).await;
    xenas.leave().await.expect("xena out of her call");
}

/// Yuri is rung by Xena, in their conversation of two, whose membership he cannot read, and
/// answers: the call he joins answers her ring, and rings nobody, also when nothing of her
/// shows in it. When she hangs up, with a leave that he can read, his call is over: a
/// conversation of two is hung up as a phone is, also where she was never seen in the call.
/// An iPhone that answered Element X from the lock screen, before its sync showed Element X
/// in the call, rang it back (Element X rang as soon as it had hung
/// up, the ring still good), and stayed alone in the call, "Calling phonetest…" (build 1238,
/// 3 December 2026).
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn an_answered_ring_rings_nobody_back_and_ends_when_the_caller_leaves() {
    let Some(beside) = beside_unreadable(("answxena", "answyuri")).await else {
        return;
    };
    let BesideUnreadable {
        proxy,
        lab,
        xena,
        yuri,
        xena_id,
        room,
        xenas,
        member_id,
        held,
        ..
    } = beside;
    // Their conversation of two, for him, as one that Element X starts is once he takes it.
    let at_yuri = yuri
        .client()
        .get_room(&matrix_sdk::ruma::RoomId::parse(&room).unwrap())
        .unwrap();
    at_yuri.set_is_direct(true).await.unwrap();
    let marked = tokio::time::timeout(Duration::from_secs(20), async {
        while !at_yuri.is_direct().await.unwrap_or(false) {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await;
    assert!(
        marked.is_ok(),
        "the room never became a conversation of two for yuri"
    );
    let (to_rings, mut yuri_rings) = collecting::<Vec<Ring>>();
    let _ringing = yuri.subscribe_rings(to_rings);
    // She rings him, in a word he can read.
    let now = u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap();
    let sent = reqwest::Client::new()
        .put(format!(
            "{lab}/_matrix/client/v3/rooms/{room}/send/org.matrix.msc4075.rtc.notification/ring{now}",
        ))
        .bearer_auth(token(&xena))
        .json(&json!({
            "m.mentions": { "room": true }, "notification_type": "ring",
            "m.call.intent": "audio", "sender_ts": now, "lifetime": 90_000,
        }))
        .send()
        .await
        .unwrap();
    assert!(sent.status().is_success(), "{}", sent.status());
    let ring = wait_for(&mut yuri_rings, "the ring at yuri", |all| {
        all.last().and_then(|rings| rings.first().cloned())
    })
    .await;
    assert_eq!(ring.caller.user_id, xena_id.as_str());

    // He answers, as the apps do: the ring goes, and he joins.
    yuri.dismiss_ring(&room);
    let Some((_yuris, mut yuri_heard)) = in_a_call(&yuri, &room).await else {
        return;
    };
    // Past the ten seconds that a call that would ring waits for what it cannot read: no
    // ring from him, and his call is still on.
    tokio::time::sleep(Duration::from_secs(15)).await;
    let said = kinds_from(&xena, &room, yuri.user_id()).await;
    assert!(
        !said.iter().any(|kind| kind.contains("rtc.notification")),
        "yuri's answer rang her: {said:?}"
    );
    assert!(
        !yuri_heard
            .borrow()
            .iter()
            .any(|u| matches!(u, CallUpdate::Ended { .. })),
        "yuri's call ended while xena was in it: {:?}",
        yuri_heard.borrow()
    );

    // She hangs up, with a leave he can read, in the place of her membership: his call is
    // over, as left.
    let left = reqwest::Client::new()
        .put(format!(
            "{lab}/_matrix/client/v3/rooms/{room}/send/{}/{}?org.matrix.msc4354.sticky_duration_ms=3600000",
            vermiculatum::sticky::EVENT_TYPE,
            vermiculatum::sticky::new_member_id(),
        ))
        .bearer_auth(token(&xena))
        .json(&vermiculatum::sticky::leave_content(
            &vermiculatum::Slot::room_call(),
            &member_id,
        ))
        .send()
        .await
        .unwrap();
    assert!(left.status().is_success(), "{}", left.status());
    xenas.leave().await.expect("xena out of her call");
    let trouble = wait_for(&mut yuri_heard, "the end of the call, at yuri", |all| {
        all.iter().find_map(|u| match u {
            CallUpdate::Ended { problem } => Some(problem.clone()),
            _ => None,
        })
    })
    .await;
    assert_eq!(trouble, None, "yuri's call ended with trouble");
    tokio::time::sleep(Duration::from_secs(3)).await;
    let said = kinds_from(&xena, &room, yuri.user_id()).await;
    assert!(
        !said.iter().any(|kind| kind.contains("rtc.notification")),
        "yuri rang her back: {said:?}"
    );
    proxy.release(held).await;
}

/// Has `host` create a room that is not encrypted with `guest` in it, for a call, and
/// returns its ID once both are in it. Not encrypted: the proxy can then tell which sync
/// answer brings what, and no key that comes late is in the way.
async fn call_room(
    (host, host_rooms): (&App, &mut watch::Receiver<Vec<RoomSummary>>),
    (guest, guest_rooms): (&App, &mut watch::Receiver<Vec<RoomSummary>>),
) -> String {
    let room = host
        .create_room(Some("Calls"), &[guest.user_id().to_owned()], false, None)
        .await
        .unwrap();
    wait_for(guest_rooms, "the invitation", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    guest.join_room(&room).await.unwrap();
    for (rooms, whose) in [(host_rooms, "host"), (guest_rooms, "guest")] {
        wait_for(
            rooms,
            &format!("both in the room, for the {whose}"),
            |rooms| {
                find(rooms, &room)
                    .filter(|r| r.membership == Membership::Joined && r.member_count == 2)
                    .map(|_| ())
            },
        )
        .await;
    }
    room
}

/// `app` joins the call of `room`, and is in it: what it is told of the call comes on the
/// channel returned. `None` where the homeserver offers no calls: nothing to test there.
async fn in_a_call(
    app: &App,
    room: &str,
) -> Option<(CallHandle, watch::Receiver<Vec<CallUpdate>>)> {
    let (on_update, mut heard) = collecting::<CallUpdate>();
    let call = match app.join_call(room, on_update).await {
        Ok(call) => call,
        Err(e) if e.to_string().contains("transport") || e.to_string().contains("SFU") => {
            eprintln!("SKIPPED: this homeserver offers no calls ({e})");
            return None;
        }
        Err(e) => panic!("could not join the call: {e}"),
    };
    let joined = wait_for(&mut heard, "in the call, or told why not", |all| {
        all.iter().find_map(|u| match u {
            CallUpdate::Status {
                status: CallStatus::Joined,
            } => Some(true),
            // (A homeserver without an SFU, as the lab Synapse: the call ends at once.)
            CallUpdate::Ended { problem: Some(why) }
                if *why == smaltino_core::Error::NoCallServer.to_string() =>
            {
                Some(false)
            }
            _ => None,
        })
    })
    .await;
    if !joined {
        eprintln!("SKIPPED: this homeserver offers no calls");
        return None;
    }
    Some((call, heard))
}

/// An emoji shown in a call is encrypted as a message is, and is often the first thing its
/// sender says in the room: it can be there before the key that reads it, which travels on the
/// other connection. It is shown when the key has come. (Before, it was never seen there.)
#[tokio::test(flavor = "multi_thread")]
async fn an_emoji_in_a_call_that_arrives_before_its_key_is_shown_when_the_key_comes() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (una_name, vic_name) = (format!("lateuna{run}"), format!("latevic{run}"));
    register(&lab, &una_name, "una-secret-1").await;
    register(&lab, &vic_name, "vic-secret-1").await;
    let (una, _una_sub, mut una_rooms) = syncing(&store, &lab, &una_name, "una-secret-1").await;
    let (vic, _vic_sub, mut vic_rooms) =
        syncing(&store, proxy.url(), &vic_name, "vic-secret-1").await;
    let room = shared_room(&lab, (&una, &mut una_rooms), (&vic, &mut vic_rooms)).await;
    let Some((unas, mut una_heard)) = in_a_call(&una, &room).await else {
        return;
    };
    let Some((_vics, mut vic_heard)) = in_a_call(&vic, &room).await else {
        return;
    };
    // Both have the keys to the other's voice: the next one that comes is to the emoji.
    for (heard, who) in [(&mut una_heard, "una"), (&mut vic_heard, "vic")] {
        wait_for(heard, &format!("the other's key, at {who}"), |all| {
            all.iter()
                .any(|u| matches!(u, CallUpdate::Key { key } if !key.own))
                .then_some(())
        })
        .await;
    }
    let shown = |all: &Vec<CallUpdate>| {
        all.iter()
            .any(|u| {
                matches!(u, CallUpdate::Gestures { emoji, .. }
                    if emoji.len() == 1 && emoji[0].emoji == "👍")
            })
            .then_some(())
    };

    // (With a new key: the word that the call began was encrypted too, and brought the first.)
    let id = <&matrix_sdk::ruma::RoomId>::try_from(room.as_str()).unwrap();
    let unas_room = una.client().get_room(id).unwrap();
    unas_room.discard_room_key().await.unwrap();
    let key = brings_a_key(&vic);
    let held = proxy
        .add(&with(&key, json!({ "action": "hold", "times": 1 })))
        .await;
    unas.react("👍").await.unwrap();
    wait_for(&mut una_heard, "una's emoji, at una", shown).await;
    proxy
        .wait_for("the key to the emoji, kept at the proxy", &key, |answers| {
            answers.iter().any(|a| a.state == "held").then_some(())
        })
        .await;
    // Time enough for the emoji itself, which cannot be read yet.
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(shown(&vic_heard.borrow()).is_none(), "read without its key");
    proxy.release(held).await;
    wait_for(&mut vic_heard, "una's emoji, at vic", shown).await;
}

/// Has the room list's sync of `app` wait at the proxy from its next request on, until the
/// rule returned is taken out: whatever happens meanwhile comes to `app` in one answer.
///
/// First waits until that sync asks for `room` in full, which a call there or a ring has
/// it do (`full_rooms.rs`), so that the answer is to that question. `nudge` is to end the
/// request that is with the server meanwhile, which waits there for news.
async fn one_answer_for(
    proxy: &Proxy,
    app: &App,
    room: &str,
    nudge: impl Future<Output = ()>,
) -> u64 {
    let syncs = json!({ "path": SYNC, "body": ROOM_LIST, "token": token(app) });
    let bodies = with(&syncs, json!({ "bodies": true }));
    proxy
        .wait_for("the room asked for in full", &bodies, |requests| {
            requests
                .iter()
                .any(|r| r.body.as_deref().is_some_and(|body| body.contains(room)))
                .then_some(())
        })
        .await;
    hold_the_list(proxy, app, nudge).await
}

/// Has the room list's sync of `app` wait at the proxy from its next request on, until the
/// rule returned is taken out, as [`one_answer_for`] does, for whatever room.
async fn hold_the_list(proxy: &Proxy, app: &App, nudge: impl Future<Output = ()>) -> u64 {
    let syncs = json!({ "path": SYNC, "body": ROOM_LIST, "token": token(app) });
    let waiting = proxy.add(&with(&syncs, json!({ "action": "stall" }))).await;
    nudge.await;
    proxy
        .wait_for("the room list's sync waiting", &syncs, |requests| {
            let waiting_here = requests
                .iter()
                .any(|r| r.state == "held" && r.fault.as_deref() == Some("stall"));
            let with_the_server = requests.iter().any(|r| r.state == "upstream");
            (waiting_here && !with_the_server).then_some(())
        })
        .await;
    waiting
}

/// Something new for the sync of `whom` at once: `by` invites them to another room.
async fn invite_elsewhere(by: &App, whom: &App) {
    by.create_room(Some("Elsewhere"), &[whom.user_id().to_owned()], false, None)
        .await
        .unwrap();
}

/// What `who` says in `room`, sent straight to the server, the room not opened for it; the
/// ID the server gave it.
async fn say(who: &App, room: &str, text: &str) -> String {
    let id = matrix_sdk::ruma::RoomId::parse(room).expect("a room ID");
    let room = who.client().get_room(&id).expect("the room");
    room.send(RoomMessageEventContent::text_plain(text))
        .await
        .unwrap()
        .response
        .event_id
        .to_string()
}

/// A search on the device looks through what the device holds. Right after a start that is
/// without what was said while the app was away, until sync brings it: a search made in that
/// moment missed the newest messages of every encrypted room, and nothing told the app to
/// look again (seen on the web after a reload, December 2026). Its results now say that the
/// device was behind, and the core when it no longer is.
#[tokio::test(flavor = "multi_thread")]
async fn a_search_before_the_app_has_caught_up_says_so_and_finds_the_rest_after() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (wolf_name, bibi_name) = (format!("wolf{run}"), format!("bibi{run}"));
    register(&lab, &wolf_name, "wolf-secret-1").await;
    let bibi_id = register(&lab, &bibi_name, "bibi-secret-1").await;
    let (wolf, _wolf_sub, _wolf_rooms) = syncing(&store, &lab, &wolf_name, "wolf-secret-1").await;
    let (bibi, bibi_sub, mut bibi_rooms) =
        syncing(&store, proxy.url(), &bibi_name, "bibi-secret-1").await;
    // (Or Wolf would write what her device can never read.)
    wait_until_reachable(&lab, &bibi).await;
    let room = wolf
        .create_room(Some("Shelves"), &[bibi_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut bibi_rooms, "bibi's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    bibi.join_room(&room).await.unwrap();
    let known = matrix_sdk::ruma::RoomId::parse(&room).unwrap();
    let started = std::time::Instant::now();
    while wolf
        .client()
        .get_room(&known)
        .unwrap()
        .joined_members_count()
        < 2
    {
        assert!(started.elapsed() < TIMEOUT, "wolf never saw bibi join");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    say(&wolf, &room, "cobalt on the first shelf").await;
    let search = |app: App| async move {
        let found = app
            .search_all("cobalt", &SearchFilter::default(), None)
            .await
            .unwrap();
        (app, found)
    };
    let started = std::time::Instant::now();
    let mut bibi = bibi;
    loop {
        let found;
        (bibi, found) = search(bibi).await;
        if found.hits.len() == 1 && !found.behind {
            break;
        }
        assert!(started.elapsed() < TIMEOUT, "before the start: {found:#?}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    // Bibi's app is closed, and Wolf says one more thing. Started again, the answers of its
    // sync are slow to come.
    let session = bibi.session().clone();
    let theirs = token(&bibi);
    drop(bibi_sub);
    bibi.put_away().await.unwrap();
    drop(bibi);
    let mut handout = common::Handout::open(&lab, &theirs, &room).await;
    let second = say(&wolf, &room, "cobalt on the second shelf").await;
    handout.events(&[&second]).await;
    let slow = proxy
        .add(&json!({ "action": "hold", "path": SYNC, "token": theirs }))
        .await;
    let bibi = App::restore(session, None).await.unwrap();
    bibi.start_sync().await;
    let (bibi, early) = search(bibi).await;
    assert!(
        early.hits.len() == 1 && early.behind,
        "before it has caught up: {early:#?}"
    );
    assert!(
        tokio::time::timeout(Duration::from_secs(2), bibi.caught_up())
            .await
            .is_err(),
        "said to have caught up while the server had not answered"
    );

    proxy.remove(slow).await;
    assert!(bibi.caught_up().await, "caught up");
    let (_bibi, later) = search(bibi).await;
    assert!(
        later.hits.len() == 2 && !later.behind,
        "once it has caught up: {later:#?}"
    );
}

/// The answers to the room list's sync of `app` that brought `what` (a regular expression),
/// as a query of the proxy's log.
fn brought(app: &App, what: &str) -> serde_json::Value {
    json!({ "path": SYNC, "body": ROOM_LIST, "token": token(app), "response": what })
}

/// Who is in a call this device is in, as it was told last.
fn members(all: &[CallUpdate]) -> Option<Vec<String>> {
    all.iter().rev().find_map(|u| match u {
        CallUpdate::Members { members, .. } => {
            Some(members.iter().map(|m| m.user_id.clone()).collect())
        }
        _ => None,
    })
}

/// Someone joins a call this device is in, in a room it does not have open, with a sticky
/// event (MSC4354, as the reference client does), and says something right after: both
/// come to this device in one sync answer, and the call sees who joined. Of a room that is
/// not open the room list asks for the latest event alone, and the membership was dropped
/// from such an answer: the call looked empty until the membership was renewed, up to an
/// hour on. So the room of a call is delivered in full (`full_rooms.rs`). Seen with the
/// membership that a call sends again for someone who joins after it, beside that one's
/// ring (2026-12-01); here the room list waits at the proxy until the server hands out both
/// (`common::Handout`: with the machine busy they came in two answers otherwise, 2026-12-08,
/// and also after a sync without a position had seen both, 2026-12-12).
#[tokio::test(flavor = "multi_thread")]
async fn who_joins_a_call_beside_more_in_one_answer_is_in_it() {
    use vermiculatum::{Format, Slot};
    let Some(lab) = lab_url() else { return };
    if !common::advertises(&lab, "org.matrix.msc4354").await {
        eprintln!("SKIPPED: this homeserver has no sticky events");
        return;
    }
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (xena_name, yuri_name) = (format!("burstxena{run}"), format!("burstyuri{run}"));
    let xena_id = register(&lab, &xena_name, "xena-secret-1").await;
    let yuri_id = register(&lab, &yuri_name, "yuri-secret-1").await;
    let (xena, _xena_sub, mut xena_rooms) =
        syncing(&store, &lab, &xena_name, "xena-secret-1").await;
    let (yuri, _yuri_sub, mut yuri_rooms) =
        syncing(&store, proxy.url(), &yuri_name, "yuri-secret-1").await;
    let room = call_room((&xena, &mut xena_rooms), (&yuri, &mut yuri_rooms)).await;

    // Yuri is in the call, from the list: the room is not open at his.
    let Some((_yuris, mut yuri_heard)) = in_a_call(&yuri, &room).await else {
        return;
    };
    let waiting = one_answer_for(&proxy, &yuri, &room, invite_elsewhere(&xena, &yuri)).await;
    let mut handout = common::Handout::open(&lab, &token(&yuri), &room).await;

    // Xena joins in a sticky event, and then says something.
    let id = matrix_sdk::ruma::RoomId::parse(&room).expect("a room ID");
    let at_xena = xena.client().get_room(&id).expect("the room, at xena");
    let mut config = vermiculatum_matrix_sdk::default_config(&at_xena)
        .await
        .unwrap();
    config.membership = Format::Sticky;
    let mut xenas = vermiculatum_matrix_sdk::join(&at_xena, Slot::room_call(), Some(config))
        .await
        .expect("xena in the call");
    let membership = joined_member(&mut xenas, xena_id.as_str()).await.event_id;
    let said = say(&xena, &room, "there you are").await;

    // The two come to yuri in one answer, and his call has her in it.
    handout.events(&[&membership, &said]).await;
    proxy.remove(waiting).await;
    let answer = proxy
        .wait_for(
            "what she said, at yuri",
            &brought(&yuri, "there you are"),
            |answers| answers.iter().find(|a| a.state == "done").map(|a| a.id),
        )
        .await;
    let with_membership = proxy
        .log(&brought(&yuri, &membership.replace('$', r"\$")))
        .await;
    assert!(
        with_membership.iter().any(|a| a.id == answer),
        "her membership was not in the answer that brought what she said"
    );
    // He is told of the two of them. His own membership can come back to him in the same
    // answer, and reach his call a moment after hers: vermiculatum (since bc51585) takes
    // sticky events from the SDK as soon as the SDK has them, before the room's state is
    // handed out. For that moment the call has her alone (8 runs in 16, 2026-12-01).
    let in_it = wait_for(
        &mut yuri_heard,
        "xena and yuri in the call, at yuri",
        |all| {
            members(all).filter(|m| {
                m.iter().any(|m| m == xena_id.as_str()) && m.iter().any(|m| m == yuri_id.as_str())
            })
        },
    )
    .await;
    assert_eq!(in_it.len(), 2, "{in_it:?}");
}

/// One's own membership of a call, in room state, and someone's sticky membership (MSC4354)
/// come back in one sync answer, and the apps are shown her from the first list on, never
/// the call without her. vermiculatum (since bc51585) takes sticky events from the SDK as
/// soon as the SDK has them, before the room's state reaches the event handlers, so the
/// call reports her alone and then the two of them. The core holds a list for
/// `MEMBERS_SETTLE` (`calls.rs`) for a newer one to take its place, and mostly the apps are
/// told once, of the two of them. But between the two lists the SDK stores the answer in
/// its event cache, which has no bound: 5 to 40 ms here, and more than the 50 ms with the
/// machine busy, when the apps are told of her alone first (2026-12-02, when this test
/// still asked for one list: 4 runs in 20, and 3 in 36 with twelve copies at once). That
/// shows nothing: the apps leave their own device out of who they show in the call, so
/// both lists show "In the call with" her. What would show is a list without her, as the
/// room's state coming first would give: that is what this checks. Here his room list
/// waits at the proxy from before he joins until she has joined, so that both memberships
/// come in one answer.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)]
async fn own_membership_and_anothers_in_one_answer_show_her_from_the_first_list() {
    use vermiculatum::{Format, Slot};
    let Some(lab) = lab_url() else { return };
    if !common::advertises(&lab, "org.matrix.msc4354").await {
        eprintln!("SKIPPED: this homeserver has no sticky events");
        return;
    }
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (xena_name, yuri_name) = (format!("oncexena{run}"), format!("onceyuri{run}"));
    let xena_id = register(&lab, &xena_name, "xena-secret-1").await;
    let yuri_id = register(&lab, &yuri_name, "yuri-secret-1").await;
    let (xena, _xena_sub, mut xena_rooms) =
        syncing(&store, &lab, &xena_name, "xena-secret-1").await;
    let (yuri, _yuri_sub, mut yuri_rooms) =
        syncing(&store, proxy.url(), &yuri_name, "yuri-secret-1").await;
    let room = call_room((&xena, &mut xena_rooms), (&yuri, &mut yuri_rooms)).await;

    // His room list waits from before he joins: his own membership does not come back to
    // him until she is in the call too. (Joined is when the server took it.)
    let waiting = hold_the_list(&proxy, &yuri, invite_elsewhere(&xena, &yuri)).await;
    let Some((_yuris, mut yuri_heard)) = in_a_call(&yuri, &room).await else {
        return;
    };
    assert_eq!(
        members(&yuri_heard.borrow()),
        None,
        "told who is in the call before his own membership could come back"
    );
    let state: serde_json::Value = reqwest::Client::new()
        .get(format!("{lab}/_matrix/client/v3/rooms/{room}/state"))
        .bearer_auth(token(&yuri))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .expect("the room's state")
        .json()
        .await
        .unwrap();
    let his = state
        .as_array()
        .expect("a list of state events")
        .iter()
        .find(|e| {
            e["type"] == vermiculatum::room_state::EVENT_TYPE
                && e["sender"] == yuri_id.as_str()
                && e["content"].as_object().is_some_and(|c| !c.is_empty())
        })
        .and_then(|e| e["event_id"].as_str())
        .expect("his membership in the room's state")
        .to_owned();

    // She joins in a sticky event.
    let id = matrix_sdk::ruma::RoomId::parse(&room).expect("a room ID");
    let at_xena = xena.client().get_room(&id).expect("the room, at xena");
    let mut config = vermiculatum_matrix_sdk::default_config(&at_xena)
        .await
        .unwrap();
    config.membership = Format::Sticky;
    let mut xenas = vermiculatum_matrix_sdk::join(&at_xena, Slot::room_call(), Some(config))
        .await
        .expect("xena in the call");
    let hers = joined_member(&mut xenas, xena_id.as_str()).await.event_id;

    // The two come to him in one answer.
    proxy.remove(waiting).await;
    let with_hers: Vec<u64> = proxy
        .wait_for(
            "her membership, at yuri",
            &brought(&yuri, &hers.replace('$', r"\$")),
            |answers| {
                let done: Vec<u64> = answers
                    .iter()
                    .filter(|a| a.state == "done")
                    .map(|a| a.id)
                    .collect();
                (!done.is_empty()).then_some(done)
            },
        )
        .await;
    let with_his = proxy.log(&brought(&yuri, &his.replace('$', r"\$"))).await;
    assert!(
        with_his.iter().any(|a| with_hers.contains(&a.id)),
        "his own membership was not in the answer that brought hers"
    );

    // And the apps are shown her from the first list on: every list they are told has her,
    // and nobody but the two of them.
    let told = wait_for(
        &mut yuri_heard,
        "xena and yuri in the call, at yuri",
        |all| {
            let lists: Vec<Vec<String>> = all
                .iter()
                .filter_map(|u| match u {
                    CallUpdate::Members { members, .. } => {
                        Some(members.iter().map(|m| m.user_id.clone()).collect())
                    }
                    _ => None,
                })
                .collect();
            lists
                .iter()
                .any(|m| {
                    m.iter().any(|m| m == xena_id.as_str())
                        && m.iter().any(|m| m == yuri_id.as_str())
                })
                .then_some(lists)
        },
    )
    .await;
    let shown: Vec<Vec<&str>> = told
        .iter()
        .map(|list| {
            list.iter()
                .map(String::as_str)
                .filter(|m| *m != yuri_id.as_str())
                .collect()
        })
        .collect();
    assert!(
        shown.iter().all(|others| *others == [xena_id.as_str()]),
        "the apps were shown the call without her, or with someone else: {told:?}"
    );
    if told.len() > 1 {
        // The SDK took longer than `MEMBERS_SETTLE` between the two lists of the answer.
        eprintln!("told {} lists for one answer: {told:?}", told.len());
    }
    drop(xenas);
}

/// Someone joins a call in a room this device is not in a call in and does not have open,
/// with a sticky event (MSC4354) and nothing in the room's state, and says something right
/// after: both come in one sync answer, and the room list says that she is in a call. Of
/// such a room the list asks for the latest event alone, so the membership is not in the
/// room's timeline of that answer, and comes in the sticky events extension beside it. The
/// room list did not ask for that extension (matrix-sdk-ui's `unstable-msc4354` was off),
/// and the bridge to sliding sync as it was accepted (`/v4/sync`, `vendor/matrix-sdk`) left
/// it out: against asaroton the list showed no call (2026-12-01). The room list's sync
/// waits at the proxy until the server hands out both (`common::Handout`).
#[tokio::test(flavor = "multi_thread")]
async fn a_sticky_membership_beside_more_in_one_answer_shows_in_the_list() {
    /// How long her membership is sticky: longer than the test.
    const STICKY_MS: u64 = 600_000;
    let Some(lab) = lab_url() else { return };
    if !common::advertises(&lab, "org.matrix.msc4354").await {
        eprintln!("SKIPPED: this homeserver has no sticky events");
        return;
    }
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (xena_name, yuri_name) = (format!("listxena{run}"), format!("listyuri{run}"));
    let xena_id = register(&lab, &xena_name, "xena-secret-1").await;
    register(&lab, &yuri_name, "yuri-secret-1").await;
    let (xena, _xena_sub, mut xena_rooms) =
        syncing(&store, &lab, &xena_name, "xena-secret-1").await;
    let (yuri, _yuri_sub, mut yuri_rooms) =
        syncing(&store, proxy.url(), &yuri_name, "yuri-secret-1").await;
    let room = call_room((&xena, &mut xena_rooms), (&yuri, &mut yuri_rooms)).await;
    wait_for(
        &mut yuri_rooms,
        "nobody in a call, in yuri's list",
        |rooms| {
            find(rooms, &room)
                .filter(|r| r.in_call.is_empty())
                .map(|_| ())
        },
    )
    .await;
    let waiting = hold_the_list(&proxy, &yuri, invite_elsewhere(&xena, &yuri)).await;
    let mut handout = common::Handout::open(&lab, &token(&yuri), &room).await;

    // Her membership, a sticky event that rings no one, and then a word.
    let device = xena.session().matrix.meta.device_id.to_string();
    let member_id = vermiculatum::sticky::new_member_id();
    let content = vermiculatum::sticky::join_content(
        xena_id.as_str(),
        &device,
        &member_id,
        &vermiculatum::Slot::room_call(),
        &[],
        Some("m.video"),
    );
    let sent: serde_json::Value = reqwest::Client::new()
        .put(format!(
            "{lab}/_matrix/client/v3/rooms/{room}/send/{}/{member_id}?org.matrix.msc4354.sticky_duration_ms={STICKY_MS}",
            vermiculatum::sticky::EVENT_TYPE
        ))
        .bearer_auth(token(&xena))
        .json(&content)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .expect("her membership sent")
        .json()
        .await
        .unwrap();
    let membership = sent["event_id"].as_str().expect("an event ID").to_owned();
    let said = say(&xena, &room, "in the kitchen").await;

    // The two come to yuri in one answer, and his list says that she is in a call.
    handout.events(&[&membership, &said]).await;
    proxy.remove(waiting).await;
    let answer = proxy
        .wait_for(
            "what she said, at yuri",
            &brought(&yuri, "in the kitchen"),
            |answers| answers.iter().find(|a| a.state == "done").map(|a| a.id),
        )
        .await;
    let seen = wait_for(&mut yuri_rooms, "xena in a call, in yuri's list", |rooms| {
        find(rooms, &room)
            .filter(|r| !r.in_call.is_empty())
            .map(|r| r.in_call.clone())
    })
    .await;
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].user_id, xena_id.as_str());
    let with_membership = proxy
        .log(&brought(&yuri, &membership.replace('$', r"\$")))
        .await;
    assert!(
        with_membership.iter().any(|a| a.id == answer),
        "her membership was not in the answer that brought what she said"
    );
}

/// The one who rang, in a room that is not open, hears that the ring was declined also
/// when more comes in the same sync answer: the decline was dropped from it, as all but
/// the latest event of a room that is not open, and the caller waited for nobody until
/// they gave up (`full_rooms.rs`).
#[tokio::test(flavor = "multi_thread")]
async fn a_decline_beside_more_in_one_answer_reaches_who_rang() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (xena_name, yuri_name) = (format!("nayxena{run}"), format!("nayyuri{run}"));
    register(&lab, &xena_name, "xena-secret-1").await;
    let yuri_id = register(&lab, &yuri_name, "yuri-secret-1").await;
    let (xena, _xena_sub, mut xena_rooms) =
        syncing(&store, proxy.url(), &xena_name, "xena-secret-1").await;
    let (yuri, _yuri_sub, mut yuri_rooms) =
        syncing(&store, &lab, &yuri_name, "yuri-secret-1").await;
    let room = call_room((&xena, &mut xena_rooms), (&yuri, &mut yuri_rooms)).await;
    let (to_rings, mut yuri_rings) = collecting::<Vec<Ring>>();
    let _ringing = yuri.subscribe_rings(to_rings);

    // Xena calls from the list, the room not open; yuri is rung.
    let Some((_xenas, mut xena_heard)) = in_a_call(&xena, &room).await else {
        return;
    };
    wait_for(&mut yuri_rings, "the ring at yuri", |all| {
        all.last().and_then(|rings| rings.first().cloned())
    })
    .await;
    // Her ring has come back to her: what a decline is matched with.
    proxy
        .wait_for(
            "the ring back at xena",
            &brought(&xena, r"rtc\.notification"),
            |answers| answers.iter().any(|a| a.state == "done").then_some(()),
        )
        .await;
    let waiting = one_answer_for(&proxy, &xena, &room, invite_elsewhere(&yuri, &xena)).await;

    // Yuri declines, and says why.
    yuri.decline_ring(&room).await.unwrap();
    say(&yuri, &room, "not now, at the wheel").await;
    proxy.remove(waiting).await;
    proxy
        .wait_for(
            "why, at xena",
            &brought(&xena, "not now, at the wheel"),
            |answers| answers.iter().any(|a| a.state == "done").then_some(()),
        )
        .await;
    wait_for(&mut xena_heard, "the decline, at xena", |all| {
        all.iter()
            .any(|u| matches!(u, CallUpdate::Declined { user_id, .. } if user_id == yuri_id.as_str()))
            .then_some(())
    })
    .await;
}

/// A ring that is declined on another device of the user's stops on this one also when more
/// comes in the same sync answer, and is no missed call. The decline was dropped from such
/// an answer, as all but the latest event of a room that is not open: the device rang on
/// until the caller gave up, and then said that a call was missed (`full_rooms.rs`).
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_ring_declined_elsewhere_beside_more_in_one_answer_stops_here() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (xena_name, yuri_name) = (format!("elsexena{run}"), format!("elseyuri{run}"));
    register(&lab, &xena_name, "xena-secret-1").await;
    register(&lab, &yuri_name, "yuri-secret-1").await;
    let (xena, _xena_sub, mut xena_rooms) =
        syncing(&store, &lab, &xena_name, "xena-secret-1").await;
    // Yuri's phone is behind the proxy; his laptop is not.
    let (phone, _phone_sub, mut phone_rooms) =
        syncing(&store, proxy.url(), &yuri_name, "yuri-secret-1").await;
    let (laptop, _laptop_sub, mut laptop_rooms) =
        syncing(&store, &lab, &yuri_name, "yuri-secret-1").await;
    let room = call_room((&xena, &mut xena_rooms), (&phone, &mut phone_rooms)).await;
    wait_for(&mut laptop_rooms, "the room, at the laptop", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Joined)
            .map(|_| ())
    })
    .await;
    let (to_rings, mut phone_rings) = collecting::<Vec<Ring>>();
    let _phone_ringing = phone.subscribe_rings(to_rings);
    let (to_missed, phone_missed) = collecting::<Ring>();
    let _phone_missing = phone.subscribe_missed_calls(to_missed);
    let (to_rings, mut laptop_rings) = collecting::<Vec<Ring>>();
    let _laptop_ringing = laptop.subscribe_rings(to_rings);

    // Xena calls; both of yuri's devices ring.
    let Some((xenas, _xena_heard)) = in_a_call(&xena, &room).await else {
        return;
    };
    let rung = |all: &Vec<Vec<Ring>>| all.last().and_then(|rings| rings.first().cloned());
    wait_for(&mut phone_rings, "the ring at the phone", rung).await;
    wait_for(&mut laptop_rings, "the ring at the laptop", rung).await;
    let waiting = one_answer_for(&proxy, &phone, &room, invite_elsewhere(&xena, &phone)).await;

    // Declined on the laptop; and xena says something after it.
    laptop.decline_ring(&room).await.unwrap();
    say(&xena, &room, "call me back").await;
    proxy.remove(waiting).await;

    // The phone rings no more, and nothing was missed.
    wait_for(&mut phone_rings, "the ring gone at the phone", |all| {
        all.last().filter(|rings| rings.is_empty()).map(|_| ())
    })
    .await;
    assert!(
        phone_missed.borrow().is_empty(),
        "a missed call: {:?}",
        phone_missed.borrow()
    );
    // Nor once she has given up: a ring that is gone is gone for good.
    xenas.leave();
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(
        phone_missed.borrow().is_empty(),
        "a missed call: {:?}",
        phone_missed.borrow()
    );
}

/// The same for the answer to a request: "accept" reaches the one who asked before its key
/// does. That one calls the flow off, saying why, and asks again; the other's "accept"
/// holds for the request that takes its place, so that neither is asked anything twice.
#[tokio::test(flavor = "multi_thread")]
async fn a_verification_answer_that_arrives_before_its_key_is_asked_for_again() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let mut pair = pair(&lab, &proxy, &dir, ["xander", "zofia"], 0).await;

    pair.wanda
        .request_verification_of_person(&pair.yusuf_id)
        .await
        .unwrap();
    pair.joined().await;
    wait_for(
        &mut pair.yusuf_stage,
        "the request on the second one's side",
        |stage| matches!(stage, Verification::Requested { is_self: false, .. }).then_some(()),
    )
    .await;

    // What brings the first one a room key waits at the proxy from here on: the key to
    // the answer, which is the first thing the second one writes in this room.
    let key = brings_a_key(&pair.wanda);
    let held = proxy
        .add(&with(&key, json!({ "action": "hold", "times": 1 })))
        .await;
    pair.yusuf.accept_verification().await.unwrap();
    if held_soon(&proxy, &key).await {
        // The answer is in the room by now, and the first one still waits for it.
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(matches!(
            *pair.wanda_stage.borrow(),
            Verification::Waiting { .. }
        ));
        proxy.release(held).await;
    } else {
        proxy.remove(held).await;
    }

    // No second "accept": the first one's holds.
    pair.compare_to_the_end().await;
}

/// And for a "no": the refusal reaches the one who asked before its key does. Read late,
/// it ends the verification there as a refusal read in time would, and nobody is asked
/// again.
#[tokio::test(flavor = "multi_thread")]
async fn a_verification_refusal_that_arrives_before_its_key_is_not_asked_again() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let mut pair = pair(&lab, &proxy, &dir, ["vigo", "zelda"], 0).await;

    pair.wanda
        .request_verification_of_person(&pair.yusuf_id)
        .await
        .unwrap();
    pair.joined().await;
    wait_for(
        &mut pair.yusuf_stage,
        "the request on the second one's side",
        |stage| matches!(stage, Verification::Requested { is_self: false, .. }).then_some(()),
    )
    .await;

    let key = brings_a_key(&pair.wanda);
    let held = proxy
        .add(&with(&key, json!({ "action": "hold", "times": 1 })))
        .await;
    pair.yusuf.end_verification().await;
    if held_soon(&proxy, &key).await {
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(matches!(
            *pair.wanda_stage.borrow(),
            Verification::Waiting { .. }
        ));
        proxy.release(held).await;
    } else {
        proxy.remove(held).await;
    }

    wait_for(
        &mut pair.wanda_stage,
        "the refusal on the first one's side",
        |stage| matches!(stage, Verification::Cancelled { by_us: false, .. }).then_some(()),
    )
    .await;
    // Time enough for a request to arrive, had one been sent.
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(*pair.yusuf_stage.borrow(), Verification::Idle);
    assert!(matches!(
        *pair.wanda_stage.borrow(),
        Verification::Cancelled { by_us: false, .. }
    ));
}

/// A link in a message gets a preview from the homeserver, which fetches the page. In an
/// encrypted room that would show the server a link it cannot otherwise read, so there it
/// is asked nothing until the user says it may be. (The lab's servers only fetch pages on
/// the public internet, so the proxy answers for them.)
#[tokio::test(flavor = "multi_thread")]
async fn a_link_in_an_encrypted_room_is_not_shown_to_the_server_unasked() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let name = format!("ilse{}", common::run());
    register(&lab, &name, "ilse-secret-1").await;
    let (ilse, _ilse_sub, _ilse_rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "ilse-secret-1").await;
    let secret = ilse.create_room(None, &[], true, None).await.unwrap();
    let open = ilse.create_room(None, &[], false, None).await.unwrap();
    proxy
        .add(&json!({
            "action": "answer", "path": "/media/preview_url",
            "json": {
                "og:title": "Smaltino,  the pigment",
                "og:description": "Potash glass coloured with cobalt oxide.",
                "og:site_name": "Glass Notes",
                "og:image": "mxc://smalt.lab/abcdef",
                "og:image:width": 640,
            },
        }))
        .await;
    // Whatever the server says of previews: the lab Synapse says it makes none.
    proxy.add(&previews_said(None, None)).await;
    let asked = || async { proxy.log(&json!({ "path": "/media/preview_url" })).await };
    let said = "have a look at https://glass.example.org/smaltino, it is all there";

    // No link, no question; and none about the encrypted room.
    assert_eq!(
        ilse.link_preview(&open, "nothing to see", None, false)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        ilse.link_preview(&secret, said, None, false).await.unwrap(),
        None
    );
    assert_eq!(asked().await.len(), 0);

    // The open room's messages the server can read anyway.
    let preview = ilse
        .link_preview(&open, said, None, false)
        .await
        .unwrap()
        .expect("a preview");
    assert_eq!(preview.url, "https://glass.example.org/smaltino");
    assert_eq!(preview.title.as_deref(), Some("Smaltino, the pigment"));
    assert_eq!(
        preview.description.as_deref(),
        Some("Potash glass coloured with cobalt oxide.")
    );
    assert_eq!(preview.site.as_deref(), Some("Glass Notes"));
    // Beside what the page calls itself, where the link leads.
    assert_eq!(preview.host, "glass.example.org");
    assert_eq!(preview.image.as_deref(), Some("mxc://smalt.lab/abcdef"));
    let requests = asked().await;
    assert_eq!(requests.len(), 1, "{requests:#?}");
    assert!(
        requests[0].path.contains("glass.example.org"),
        "{requests:#?}"
    );
    // Asked once: the answer is kept.
    ilse.link_preview(&open, said, None, false)
        .await
        .unwrap()
        .expect("a preview");
    assert_eq!(asked().await.len(), 1);

    // That the link is known from the open room does not make it known from the other.
    assert_eq!(
        ilse.link_preview(&secret, said, None, false).await.unwrap(),
        None
    );
    // With the user's word the encrypted room gets previews too.
    let other = "and https://glass.example.org/cobalt";
    assert_eq!(
        ilse.link_preview(&secret, other, None, false)
            .await
            .unwrap(),
        None
    );
    assert_eq!(asked().await.len(), 1);
    ilse.link_preview(&secret, other, None, true)
        .await
        .unwrap()
        .expect("a preview");
    assert_eq!(asked().await.len(), 2);

    // A formatted message whose words name one page and whose link leads to another: the
    // preview is of where the link leads, which is what the message shows and opens.
    let shown = ilse
        .link_preview(
            &open,
            "pay at https://glass.example.org/pay",
            Some(
                "pay at <a href=\"https://kiln.example.net/pay\">https://glass.example.org/pay</a>",
            ),
            false,
        )
        .await
        .unwrap()
        .expect("a preview");
    assert_eq!(shown.url, "https://kiln.example.net/pay");
    assert_eq!(shown.host, "kiln.example.net");
    let requests = asked().await;
    assert_eq!(requests.len(), 3, "{requests:#?}");
    assert!(
        requests[2].path.contains("kiln.example.net"),
        "{requests:#?}"
    );
}

/// What a message with this text, once it reached the server, says of its preview.
fn preview_of(items: &[TimelineItem], wanted: &str) -> Option<BundledPreview> {
    items.iter().find_map(|item| match item {
        TimelineItem::Event {
            event_id: Some(_),
            body: EventBody::Text { text, .. },
            link_preview,
            ..
        } if text == wanted => Some(link_preview.clone()),
        _ => None,
    })
}

/// The item ID of the message with this text.
fn item_of(items: &[TimelineItem], wanted: &str) -> Option<String> {
    items.iter().find_map(|item| match item {
        TimelineItem::Event {
            id,
            event_id: Some(_),
            body: EventBody::Text { text, .. },
            ..
        } if text == wanted => Some(id.clone()),
        _ => None,
    })
}

/// How often `who`'s homeserver was asked for a link's preview, through the proxy.
async fn previews_asked(proxy: &Proxy, who: &App) -> usize {
    proxy
        .log(&json!({ "path": "/media/preview_url", "token": token(who) }))
        .await
        .len()
}

/// The content of the latest message in `room` whose plain text is `body`, as the server
/// keeps it (so not in an encrypted room).
async fn content_sent(lab: &str, who: &App, room: &str, body: &str) -> serde_json::Value {
    for _ in 0..50 {
        let history: serde_json::Value = reqwest::Client::new()
            .get(format!(
                "{lab}/_matrix/client/v3/rooms/{room}/messages?dir=b&limit=30"
            ))
            .bearer_auth(token(who))
            .send()
            .await
            .expect("lab server reachable")
            .json()
            .await
            .expect("a JSON response");
        if let Some(event) = history["chunk"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|event| event["content"]["body"] == body)
        {
            return event["content"].clone();
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    panic!("{body:?} never reached the server");
}

/// A link's preview goes along with its message (MSC4095): the sender's homeserver is
/// asked for it once, and the reader's not at all. Its picture is uploaded anew for the
/// message (encrypted in an encrypted room, and shown to the reader decrypted), and it goes
/// under the proposal's name and Beeper's. A card taken away says that none is wanted; an
/// edit keeps a preview where it keeps its link and drops it where it does not; and a
/// preview of a link the message does not hold is not shown.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_preview_sent_along_is_shown_without_asking_the_server() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (ada_name, bo_name) = (format!("ada{run}"), format!("bo{run}"));
    register(&lab, &ada_name, "ada-secret-1").await;
    register(&lab, &bo_name, "bo-secret-1").await;
    let (ada, _ada_sub, mut ada_rooms) =
        syncing(&store, proxy.url(), &ada_name, "ada-secret-1").await;
    let (bo, _bo_sub, mut bo_rooms) = syncing(&store, proxy.url(), &bo_name, "bo-secret-1").await;

    // The page's picture, as the sender's homeserver keeps it once it fetched the page.
    let kept = ada
        .client()
        .media()
        .upload(&mime::IMAGE_PNG, PICTURE.to_vec(), None)
        .await
        .unwrap()
        .content_uri
        .to_string();
    proxy
        .add(&json!({
            "action": "answer", "path": format!("/media/preview_url.*bundled{run}"),
            "json": {
                "og:title": "Smaltino, sent along",
                "og:description": "Potash glass coloured with cobalt oxide.",
                "og:site_name": "Glass Notes",
                "og:image": kept,
            },
        }))
        .await;
    proxy.add(&previews_said(None, None)).await;

    let open = ada
        .create_room(Some("Sent along"), &[bo.user_id().to_owned()], false, None)
        .await
        .unwrap();
    wait_for(&mut bo_rooms, "the invitation to the open room", |rooms| {
        find(rooms, &open)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    bo.join_room(&open).await.unwrap();
    let secret = shared_room(&lab, (&ada, &mut ada_rooms), (&bo, &mut bo_rooms)).await;
    let (on_items, mut ada_open_items) = channel::<Vec<TimelineItem>>();
    let ada_open = ada.open_timeline(&open, on_items).await.unwrap();
    let (on_items, mut bo_open_items) = channel::<Vec<TimelineItem>>();
    let _bo_open = bo.open_timeline(&open, on_items).await.unwrap();

    // The sender's app asks its own server, once, and sends what it gave along.
    let page = format!("https://glass.example.org/bundled{run}");
    let said = format!("the pigment: {page} (all of it)");
    let preview = ada
        .link_preview(&open, &said, None, false)
        .await
        .unwrap()
        .expect("a preview from ada's server");
    assert_eq!(previews_asked(&proxy, &ada).await, 1);
    ada_open
        .send_message_with_preview(
            &said,
            &[],
            Some(&OutgoingPreview::Bundle {
                preview: preview.clone(),
            }),
        )
        .await
        .unwrap();
    let given = wait_for(
        &mut bo_open_items,
        "the message with its preview at bo",
        |items| preview_of(items, &said),
    )
    .await;
    let BundledPreview::Given { preview: shown } = given else {
        panic!("not sent along: {given:?}");
    };
    assert_eq!(shown.url, page);
    assert_eq!(shown.host, "glass.example.org");
    assert_eq!(shown.title.as_deref(), Some("Smaltino, sent along"));
    assert_eq!(shown.site.as_deref(), Some("Glass Notes"));
    let image = shown.image.clone().expect("its picture");
    assert!(
        image.starts_with("mxc://") && image != kept,
        "uploaded anew for the message: {image}"
    );
    let picture = bo.avatar(&image, 64).await.unwrap();
    assert!(
        picture.starts_with(b"\x89PNG") || picture.starts_with(b"\xff\xd8"),
        "not a picture: {:?}",
        &picture[..picture.len().min(16)]
    );
    // Under both names, as the server keeps it.
    let content = content_sent(&lab, &ada, &open, &said).await;
    assert_eq!(
        content["m.url_previews"][0]["matrix:matched_url"],
        page.as_str()
    );
    assert_eq!(content["m.url_previews"][0]["og:image"], image.as_str());
    assert_eq!(
        content["com.beeper.linkpreviews"][0]["matched_url"],
        page.as_str()
    );
    assert_eq!(
        content["com.beeper.linkpreviews"][0]["og:title"],
        "Smaltino, sent along"
    );

    // An edit that keeps the link keeps the preview, picture and all, without asking.
    let item = wait_for(&mut ada_open_items, "ada's message, sent", |items| {
        item_of(items, &said)
    })
    .await;
    let kept_link = format!("the pigment, again: {page}");
    ada_open.edit(&item, &kept_link).await.unwrap();
    let given = wait_for(
        &mut bo_open_items,
        "the edit with its preview at bo",
        |items| preview_of(items, &kept_link),
    )
    .await;
    assert!(
        matches!(&given, BundledPreview::Given { preview } if preview.image.as_deref() == Some(image.as_str())),
        "{given:?}"
    );
    // One that changes the link drops it: the readers' apps do as they did before.
    let other_link = format!("no, this one: https://kiln.example.net/{run}");
    ada_open.edit(&item, &other_link).await.unwrap();
    let given = wait_for(&mut bo_open_items, "the second edit at bo", |items| {
        preview_of(items, &other_link)
    })
    .await;
    assert_eq!(given, BundledPreview::Absent);

    // A card taken away: none wanted, under both names.
    let bare = format!("no card for {page}/bare");
    let removed = OutgoingPreview::Removed {
        url: format!("{page}/bare"),
    };
    ada_open
        .send_message_with_preview(&bare, &[], Some(&removed))
        .await
        .unwrap();
    let given = wait_for(
        &mut bo_open_items,
        "the message without a card at bo",
        |items| preview_of(items, &bare),
    )
    .await;
    assert_eq!(given, BundledPreview::Refused);
    let content = content_sent(&lab, &ada, &open, &bare).await;
    assert_eq!(content["m.url_previews"], json!([]));
    assert_eq!(content["com.beeper.linkpreviews"], json!([]));
    // Taken away of a link the message no longer begins with: that is no choice of this
    // one, which says nothing of previews.
    let moved = format!("a card for {page}/moved, not the bare one");
    ada_open
        .send_message_with_preview(&moved, &[], Some(&removed))
        .await
        .unwrap();
    let given = wait_for(&mut bo_open_items, "the moved link at bo", |items| {
        preview_of(items, &moved)
    })
    .await;
    assert_eq!(given, BundledPreview::Absent);
    let content = content_sent(&lab, &ada, &open, &moved).await;
    assert!(content.get("m.url_previews").is_none(), "{content}");
    assert!(
        content.get("com.beeper.linkpreviews").is_none(),
        "{content}"
    );

    // A preview of a link the message does not hold, from another app: not shown.
    let words = format!("nothing but words, and https://kiln.example.net/real{run}");
    reqwest::Client::new()
        .put(format!(
            "{lab}/_matrix/client/v3/rooms/{open}/send/m.room.message/false{run}"
        ))
        .bearer_auth(token(&bo))
        .json(&json!({
            "msgtype": "m.text",
            "body": words,
            "m.url_previews": [{ "matrix:matched_url": "https://bank.example.org", "og:title": "Your bank" }],
        }))
        .send()
        .await
        .expect("lab server reachable")
        .error_for_status()
        .expect("sent");
    let given = wait_for(&mut ada_open_items, "the false preview at ada", |items| {
        preview_of(items, &words)
    })
    .await;
    assert_eq!(given, BundledPreview::Refused);

    // The sender sees what they sent along at once, before the server has the message, and
    // also when it could not be sent.
    let refused = json!({
        "method": "PUT", "path": "/send/m.room.message", "token": token(&ada), "action": "fail",
        "status": 413, "times": 1,
    });
    proxy.add(&refused).await;
    let stuck = format!("not sent: {page}");
    ada_open
        .send_message_with_preview(
            &stuck,
            &[],
            Some(&OutgoingPreview::Bundle {
                preview: preview.clone(),
            }),
        )
        .await
        .unwrap();
    let given = wait_for(&mut ada_open_items, "the unsent message at ada", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                event_id: None,
                body: EventBody::Text { text, .. },
                send_state: Some(SendState::Failed { .. }),
                link_preview,
                ..
            } if *text == stuck => Some(link_preview.clone()),
            _ => None,
        })
    })
    .await;
    assert!(
        matches!(&given, BundledPreview::Given { preview: own } if own.url == page && own.image.is_some()),
        "{given:?}"
    );

    // In the encrypted room the sender asks its server only when the user says so, and the
    // picture goes encrypted; the reader sees it decrypted, and its server is asked nothing.
    let (on_items, _ada_secret_items) = channel::<Vec<TimelineItem>>();
    let ada_secret = ada.open_timeline(&secret, on_items).await.unwrap();
    let (on_items, mut bo_secret_items) = channel::<Vec<TimelineItem>>();
    let _bo_secret = bo.open_timeline(&secret, on_items).await.unwrap();
    let sealed_page = format!("https://glass.example.org/bundled{run}/sealed");
    let sealed = format!("and sealed: {sealed_page}");
    assert_eq!(
        ada.link_preview(&secret, &sealed, None, false)
            .await
            .unwrap(),
        None
    );
    assert_eq!(previews_asked(&proxy, &ada).await, 1);
    let preview = ada
        .link_preview(&secret, &sealed, None, true)
        .await
        .unwrap()
        .expect("a preview, asked for");
    assert_eq!(previews_asked(&proxy, &ada).await, 2);
    ada_secret
        .send_message_with_preview(&sealed, &[], Some(&OutgoingPreview::Bundle { preview }))
        .await
        .unwrap();
    let given = wait_for(
        &mut bo_secret_items,
        "the sealed message with its preview at bo",
        |items| preview_of(items, &sealed),
    )
    .await;
    let BundledPreview::Given { preview: shown } = given else {
        panic!("not sent along: {given:?}");
    };
    assert_eq!(shown.host, "glass.example.org");
    let image = shown.image.expect("its picture");
    assert!(
        image.starts_with('{') && image.contains("\"key\""),
        "a handle of an encrypted picture: {image}"
    );
    let picture = bo.avatar(&image, 64).await.unwrap();
    assert!(
        picture.starts_with(b"\x89PNG") || picture.starts_with(b"\xff\xd8"),
        "not decrypted: {:?}",
        &picture[..picture.len().min(16)]
    );

    // Bo's server was asked about no link at all; Ada's twice, once for each.
    assert_eq!(previews_asked(&proxy, &bo).await, 0);
    assert_eq!(previews_asked(&proxy, &ada).await, 2);
    // What it answered is kept; the user who tries again has it asked anew.
    ada.link_preview(&secret, &sealed, None, true)
        .await
        .unwrap();
    assert_eq!(previews_asked(&proxy, &ada).await, 2);
    ada.link_preview_again(&secret, &sealed, None, true)
        .await
        .unwrap();
    assert_eq!(previews_asked(&proxy, &ada).await, 3);
}

/// The rule that has the proxy say what the homeserver says of previews (`m.preview_url` in
/// its capabilities, Matrix 1.20) for one device, or for every one: `Some(enabled)`, or
/// `None` for nothing at all, as a server from before 1.20 does. The lab Synapse says it
/// makes none; the lab asaroton, that it does.
fn previews_said(token: Option<String>, enabled: Option<bool>) -> serde_json::Value {
    let mut rule = match enabled {
        Some(enabled) => json!({ "action": "set", "json": { "enabled": enabled } }),
        None => json!({ "action": "strip" }),
    };
    rule["path"] = json!("/capabilities");
    rule["member"] = json!(["capabilities", "m.preview_url"]);
    if let Some(token) = token {
        rule["token"] = json!(token);
    }
    rule
}

/// A homeserver that says it makes no previews of links (`m.preview_url`, Matrix 1.20) is
/// asked for none: not for a link in a message received, nor in one sent, nor in one being
/// written, and the apps are told so, to offer none. What it says is read once. A preview
/// that came along with someone else's message is still shown. Where the server says
/// nothing of previews, it is asked as before.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_server_that_makes_no_previews_is_asked_for_none() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (rune_name, sami_name) = (format!("rune{run}"), format!("sami{run}"));
    register(&lab, &rune_name, "rune-secret-1").await;
    register(&lab, &sami_name, "sami-secret-1").await;
    let (rune, _rune_sub, mut rune_rooms) =
        syncing(&store, proxy.url(), &rune_name, "rune-secret-1").await;
    let (sami, _sami_sub, mut sami_rooms) =
        syncing(&store, proxy.url(), &sami_name, "sami-secret-1").await;
    // Rune's server makes no previews; Sami's says nothing of them. (One lab server, told
    // apart by the device that asks: the first rule that fits is applied.)
    proxy
        .add(&previews_said(Some(token(&rune)), Some(false)))
        .await;
    proxy.add(&previews_said(None, None)).await;
    proxy
        .add(&json!({
            "action": "answer", "path": format!("/media/preview_url.*unmade{run}"),
            "json": { "og:title": "Smaltino, unmade", "og:site_name": "Glass Notes" },
        }))
        .await;
    let capabilities_asked = || async {
        proxy
            .log(&json!({ "path": "/capabilities", "token": token(&rune) }))
            .await
            .len()
    };

    let open = sami
        .create_room(Some("Unmade"), &[rune.user_id().to_owned()], false, None)
        .await
        .unwrap();
    wait_for(
        &mut rune_rooms,
        "the invitation to the open room",
        |rooms| {
            find(rooms, &open)
                .filter(|r| r.membership == Membership::Invited)
                .map(|_| ())
        },
    )
    .await;
    rune.join_room(&open).await.unwrap();
    let secret = shared_room(&lab, (&sami, &mut sami_rooms), (&rune, &mut rune_rooms)).await;
    let (on_items, mut rune_items) = channel::<Vec<TimelineItem>>();
    let rune_open = rune.open_timeline(&open, on_items).await.unwrap();
    let (on_items, _sami_items) = channel::<Vec<TimelineItem>>();
    let sami_open = sami.open_timeline(&open, on_items).await.unwrap();

    // A link in a message received, in a room the server can read: not asked about, not
    // even again, nor with the user's word for encrypted rooms; nor one in an encrypted room.
    let page = format!("https://glass.example.org/unmade{run}");
    let received = format!("received: {page}");
    sami_open.send_message(&received, &[]).await.unwrap();
    wait_for(
        &mut rune_items,
        "the message with a link at rune",
        |items| has_text(items, &received),
    )
    .await;
    assert_eq!(
        rune.link_preview(&open, &received, None, false)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        rune.link_preview_again(&open, &received, None, true)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        rune.link_preview(&secret, &format!("sealed: {page}/sealed"), None, true)
            .await
            .unwrap(),
        None
    );
    // Nor in one being written or sent, formatted or not.
    let sent = format!("sent: {page}/sent");
    assert_eq!(
        rune.link_preview(&open, &sent, None, false).await.unwrap(),
        None
    );
    rune_open.send_message(&sent, &[]).await.unwrap();
    assert_eq!(
        rune.link_preview(
            &open,
            &sent,
            Some(&format!("sent: <a href=\"{page}/sent\">{page}/sent</a>")),
            false
        )
        .await
        .unwrap(),
        None
    );
    assert_eq!(previews_asked(&proxy, &rune).await, 0);
    // The apps offer none.
    assert!(!rune.previews_available().await);
    // What the server says is read once, not again for each link.
    let read = capabilities_asked().await;
    for n in 0..3 {
        rune.link_preview(&open, &format!("{page}/{n}"), None, true)
            .await
            .unwrap();
        assert!(!rune.previews_available().await);
    }
    assert_eq!(capabilities_asked().await, read);
    assert_eq!(previews_asked(&proxy, &rune).await, 0);

    // Sami's server says nothing of previews: asked as before, and the apps offer them.
    assert!(sami.previews_available().await);
    let bundled = format!("along: {page}/along");
    let preview = sami
        .link_preview(&open, &bundled, None, false)
        .await
        .unwrap()
        .expect("a preview from sami's server");
    assert_eq!(previews_asked(&proxy, &sami).await, 1);
    // What came along with Sami's message is shown to Rune all the same.
    sami_open
        .send_message_with_preview(
            &bundled,
            &[],
            Some(&OutgoingPreview::Bundle {
                preview: preview.clone(),
            }),
        )
        .await
        .unwrap();
    let given = wait_for(
        &mut rune_items,
        "the message with its preview at rune",
        |items| preview_of(items, &bundled),
    )
    .await;
    assert!(
        matches!(&given, BundledPreview::Given { preview: shown } if shown.title.as_deref() == Some("Smaltino, unmade")),
        "{given:?}"
    );
    assert_eq!(previews_asked(&proxy, &rune).await, 0);
}

/// The server's capabilities, read for link previews (`m.preview_url`), that do not come:
/// the core waits a while, then takes previews as made, as it does where the request failed,
/// and keeps nothing of it, so the next call asks again. Without that wait a request that
/// never got an answer held back every preview of the session, and the apps' box offered
/// none: on the web for good, as the SDK sets no time limit on a request there. (Natively the
/// request runs out after half a minute, and is tried again: this test shows that path.)
#[tokio::test(flavor = "multi_thread")]
async fn previews_are_taken_as_made_while_the_capabilities_do_not_come_and_asked_again() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let name = format!("tilda{}", common::run());
    register(&lab, &name, "tilda-secret-1").await;
    let (tilda, _tilda_sub, _tilda_rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "tilda-secret-1").await;
    let asked = json!({ "method": "GET", "path": "/capabilities", "token": token(&tilda) });
    let capabilities_asked = || async { proxy.log(&asked).await.len() };

    // The request waits at the proxy, and the server never hears of it.
    let mut rule = asked.clone();
    rule["action"] = json!("stall");
    let stalling = proxy.add(&rule).await;
    let before = capabilities_asked().await;
    let started = std::time::Instant::now();
    let available = tokio::time::timeout(Duration::from_secs(20), tilda.previews_available())
        .await
        .expect("an answer within the core's wait and a margin");
    let waited = started.elapsed();
    assert!(available, "previews taken as made without an answer");
    assert!(
        waited >= Duration::from_secs(5),
        "the core waited for the answer a while: {waited:?}"
    );
    let stalled = capabilities_asked().await;
    assert!(stalled > before, "the capabilities asked for");
    proxy.remove(stalling).await;

    // Not kept: the next call asks again, and goes by what the server says now.
    proxy
        .add(&previews_said(Some(token(&tilda)), Some(false)))
        .await;
    assert!(
        !tilda.previews_available().await,
        "asked again, the server says it makes none"
    );
    let answered = capabilities_asked().await;
    assert!(answered > stalled, "asked again");
    // An answer is kept.
    assert!(!tilda.previews_available().await);
    assert_eq!(capabilities_asked().await, answered);
}

/// The message with this text among these items, and how its sending stands.
fn sending_of(items: &[TimelineItem], wanted: &str) -> Option<(String, Option<SendState>)> {
    items.iter().find_map(|item| match item {
        TimelineItem::Event {
            id,
            body: EventBody::Text { text, .. },
            send_state,
            ..
        } if text == wanted => Some((id.clone(), send_state.clone())),
        _ => None,
    })
}

/// The homeserver answers a send with an error of its own, while everything else goes on
/// as before: nothing tells the client that a connection came back, because none was
/// lost. The message is marked as not sent, and goes out by itself once the server takes
/// it; one the user does not want to wait for goes out when they say so.
#[tokio::test(flavor = "multi_thread")]
async fn a_send_the_server_refused_for_a_while() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (bas_name, cato_name) = (format!("bas{run}"), format!("cato{run}"));
    register(&lab, &bas_name, "bas-secret-1").await;
    register(&lab, &cato_name, "cato-secret-1").await;
    let (bas, _bas_sub, mut bas_rooms) =
        syncing(&store, proxy.url(), &bas_name, "bas-secret-1").await;
    let (cato, _cato_sub, mut cato_rooms) =
        syncing(&store, &lab, &cato_name, "cato-secret-1").await;
    let room = shared_room(&lab, (&bas, &mut bas_rooms), (&cato, &mut cato_rooms)).await;
    let (on_items, mut bas_items) = channel::<Vec<TimelineItem>>();
    let bas_timeline = bas.open_timeline(&room, on_items).await.unwrap();
    let (on_items, mut cato_items) = channel::<Vec<TimelineItem>>();
    let cato_timeline = cato.open_timeline(&room, on_items).await.unwrap();

    let refused = json!({
        "method": "PUT", "path": "/send/", "token": token(&bas), "action": "fail", "status": 500,
    });
    let rule = proxy.add(&refused).await;
    bas_timeline.send_text("is the kiln on?").await.unwrap();
    wait_for(&mut bas_items, "the message marked as not sent", |items| {
        matches!(
            sending_of(items, "is the kiln on?")?.1,
            Some(SendState::Failed { .. })
        )
        .then_some(())
    })
    .await;
    // The connection is as good as ever: what Cato says arrives.
    cato_timeline.send_text("still here").await.unwrap();
    wait_for(&mut bas_items, "cato's message at bas", |items| {
        has_text(items, "still here")
    })
    .await;

    // The server takes sends again. Nobody does anything, and the message goes out.
    proxy.remove(rule).await;
    wait_for(&mut bas_items, "the message sent after all", |items| {
        is_sent(items, "is the kiln on?")
    })
    .await;
    wait_for(&mut cato_items, "the message at cato", |items| {
        has_text(items, "is the kiln on?")
    })
    .await;

    // Refused again, and again, so that the next try by itself is a while off; the user
    // asks for it to be tried now, and it is.
    let rule = proxy.add(&refused).await;
    bas_timeline.send_text("and the door shut?").await.unwrap();
    let stuck = wait_for(
        &mut bas_items,
        "the second message marked as not sent",
        |items| {
            let (id, state) = sending_of(items, "and the door shut?")?;
            matches!(state, Some(SendState::Failed { .. })).then_some(id)
        },
    )
    .await;
    let sends = json!({ "method": "PUT", "path": "/send/", "token": token(&bas) });
    proxy
        .wait_for("two more refusals", &sends, |attempts| {
            (attempts.iter().filter(|a| a.status == Some(500)).count() >= 4).then_some(())
        })
        .await;
    proxy.remove(rule).await;
    let asked = std::time::Instant::now();
    bas_timeline.retry(&stuck).await.unwrap();
    wait_for(&mut cato_items, "the second message at cato", |items| {
        has_text(items, "and the door shut?")
    })
    .await;
    assert!(
        asked.elapsed() < Duration::from_secs(15),
        "the message went out by itself, {:?} after it was asked for",
        asked.elapsed()
    );
}

/// The homeserver refuses a message for good (a refusal that trying again cannot mend).
/// The user deletes it, and writes on: what they write next goes out at once, not only
/// after the app was started anew. (Found by the helper that built iOS's actions on a
/// message: the SDK stops a room's sending at such a refusal, and deleting the message
/// left it stopped.)
#[tokio::test(flavor = "multi_thread")]
async fn after_a_message_refused_for_good_is_deleted_the_next_goes_out() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (bas_name, cato_name) = (format!("goodbas{run}"), format!("goodcato{run}"));
    register(&lab, &bas_name, "bas-secret-1").await;
    register(&lab, &cato_name, "cato-secret-1").await;
    let (bas, _bas_sub, mut bas_rooms) =
        syncing(&store, proxy.url(), &bas_name, "bas-secret-1").await;
    let (cato, _cato_sub, mut cato_rooms) =
        syncing(&store, &lab, &cato_name, "cato-secret-1").await;
    let room = shared_room(&lab, (&bas, &mut bas_rooms), (&cato, &mut cato_rooms)).await;
    let (on_items, mut bas_items) = channel::<Vec<TimelineItem>>();
    let bas_timeline = bas.open_timeline(&room, on_items).await.unwrap();
    let (on_items, mut cato_items) = channel::<Vec<TimelineItem>>();
    let _cato_timeline = cato.open_timeline(&room, on_items).await.unwrap();

    // A refusal the SDK takes as final (too large), once.
    let refused = json!({
        "method": "PUT", "path": "/send/", "token": token(&bas), "action": "fail", "status": 413,
        "times": 1,
    });
    proxy.add(&refused).await;
    bas_timeline
        .send_text("a message the server will not take")
        .await
        .unwrap();
    let stuck = wait_for(&mut bas_items, "the message marked as not sent", |items| {
        let (id, state) = sending_of(items, "a message the server will not take")?;
        matches!(state, Some(SendState::Failed { .. })).then_some(id)
    })
    .await;
    bas_timeline.delete(&stuck).await.unwrap();
    wait_for(&mut bas_items, "the refused message gone", |items| {
        (!has_text_now(items, "a message the server will not take")).then_some(())
    })
    .await;

    // Written on: it goes out, by itself.
    let asked = std::time::Instant::now();
    bas_timeline.send_text("written after it").await.unwrap();
    wait_for(&mut cato_items, "the next message at cato", |items| {
        has_text(items, "written after it")
    })
    .await;
    assert!(
        asked.elapsed() < Duration::from_secs(15),
        "the next message went out only {:?} after it was written",
        asked.elapsed()
    );
}

/// Whether a message with this text is among the items now.
fn has_text_now(items: &[TimelineItem], wanted: &str) -> bool {
    items.iter().any(|item| text_of(item) == Some(wanted))
}

/// Where two messages stand among these items: `Some(true)` with the first above the
/// second, `None` unless both are there.
fn in_order(items: &[TimelineItem], first: &str, second: &str) -> Option<bool> {
    let at = |wanted| items.iter().position(|i| text_of(i) == Some(wanted));
    Some(at(first)? < at(second)?)
}

/// Whether the message with this text is there as one the server has, no longer as the
/// copy that was shown while it was being sent.
fn there_as_sent(items: &[TimelineItem], wanted: &str) -> Option<()> {
    sending_of(items, wanted)?.1.is_none().then_some(())
}

/// The ID that the server gave the message with this text.
fn event_id_of(items: &[TimelineItem], wanted: &str) -> Option<String> {
    items.iter().find_map(|item| match item {
        TimelineItem::Event { event_id, .. } if text_of(item) == Some(wanted) => event_id.clone(),
        _ => None,
    })
}

/// Waits until the SDK has added this event to the timeline for the second time: once
/// when the server took it, and once more when it came back through sync. Returns the
/// SDK's changes up to there.
async fn added_again(timeline: &TimelineHandle, event_id: &str, what: &str) -> Vec<String> {
    let started = std::time::Instant::now();
    loop {
        let changes = timeline.recent_changes();
        let added = |change: &&String| {
            (change.starts_with("push back") || change.starts_with("insert at"))
                && change.ends_with(event_id)
        };
        if changes.iter().filter(added).count() >= 2 {
            eprintln!("{:>6} ms  {what}", started.elapsed().as_millis());
            return changes;
        }
        assert!(
            started.elapsed() < TIMEOUT,
            "timed out waiting for {what}; the changes: {changes:#?}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Two messages written right after each other, and the word of the first comes back
/// through sync only after the server has taken the second. The SDK has both as sent by
/// then, and took the first out to add it again at the end, under the second, where it
/// stayed until the second came back through sync as well. Our change to matrix-sdk
/// (vendor/README.md) adds the second again after it. Whoever wrote them never sees them
/// the wrong way round.
#[tokio::test(flavor = "multi_thread")]
async fn two_messages_in_a_row_when_sync_is_late() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("dora{}", common::run());
    register(&lab, &name, "dora-secret-1").await;
    let (dora, _sub, mut rooms) = syncing(&store, proxy.url(), &name, "dora-secret-1").await;
    // Not encrypted: the proxy has to tell which sync answer carries which message.
    let room = dora
        .create_room(Some("Pairs"), &[], false, None)
        .await
        .unwrap();
    wait_for(&mut rooms, "the room", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Joined)
            .map(|_| ())
    })
    .await;
    // Every list of items that the timeline hands out is kept, to be looked through.
    let (on_items, mut shown) = collecting::<Vec<TimelineItem>>();
    let timeline = dora.open_timeline(&room, on_items).await.unwrap();
    timeline.send_text("before the pair").await.unwrap();
    wait_for(&mut shown, "a first message, back through sync", |all| {
        there_as_sent(all.last()?, "before the pair")
    })
    .await;

    let (one, two) = ("one of a pair", "two of a pair");
    let syncs = json!({ "path": SYNC, "body": ROOM_LIST, "token": token(&dora) });
    let (with_one, with_two) = (
        with(&syncs, json!({ "response": one })),
        with(&syncs, json!({ "response": two })),
    );
    let held = |answers: &[Passed]| answers.iter().any(|a| a.state == "held").then_some(());
    let hold_one = proxy
        .add(&with(&with_one, json!({ "action": "hold", "times": 1 })))
        .await;
    let hold_two = proxy
        .add(&with(&with_two, json!({ "action": "hold", "times": 1 })))
        .await;

    timeline.send_text(one).await.unwrap();
    let first = wait_for(
        &mut shown,
        "the first of the pair taken by the server",
        |all| {
            there_as_sent(all.last()?, one)?;
            event_id_of(all.last()?, one)
        },
    )
    .await;
    proxy
        .wait_for("the sync answer with the first held", &with_one, held)
        .await;
    timeline.send_text(two).await.unwrap();
    let second = wait_for(
        &mut shown,
        "the second of the pair taken by the server",
        |all| {
            there_as_sent(all.last()?, two)?;
            event_id_of(all.last()?, two)
        },
    )
    .await;

    // Now the device hears of the first, and the answer with the second is kept from it:
    // without our change the SDK had the pair the wrong way round here, for as long as the
    // test liked.
    proxy.release(hold_one).await;
    proxy
        .wait_for("the sync answer with the second held", &with_two, held)
        .await;
    let changes = added_again(&timeline, &first, "the first added again by the SDK").await;
    let last_added = |event_id: &str| changes.iter().rposition(|c| c.ends_with(event_id));
    assert!(
        last_added(&second) > last_added(&first),
        "the SDK was to keep the second after the first: {changes:#?}"
    );
    assert_eq!(
        in_order(shown.borrow().last().unwrap(), one, two),
        Some(true),
        "the pair with the first moved by the SDK; its changes: {changes:#?}"
    );

    // The second comes back as well.
    proxy.release(hold_two).await;
    added_again(&timeline, &second, "the second added again by the SDK").await;
    wait_for(&mut shown, "the pair in order at the end", |all| {
        in_order(all.last()?, one, two)?.then_some(())
    })
    .await;
    let orders: Vec<_> = shown
        .borrow()
        .iter()
        .filter_map(|items| in_order(items, one, two))
        .collect();
    assert!(
        orders.iter().all(|right| *right),
        "the pair was shown the wrong way round at some point: {orders:?}; the SDK's \
         changes: {:#?}",
        timeline.recent_changes()
    );
}

/// Whether `room` stands in `rooms` with `text` as its latest message.
fn latest_is(rooms: &[RoomSummary], room: &str, text: &str) -> Option<()> {
    find(rooms, room)?
        .latest
        .as_ref()
        .filter(|latest| latest.text == text)
        .map(|_| ())
}

/// Wait for the homeserver's explicit receipt in the local store and the updated
/// room count. An own event can already count as read without an explicit receipt.
async fn notification_receipt_at(
    room: &matrix_sdk::Room,
    kind: matrix_sdk::ruma::events::receipt::ReceiptType,
    event: &str,
) {
    use matrix_sdk::ruma::events::receipt::ReceiptThread;
    tokio::time::timeout(TIMEOUT, async {
        loop {
            let receipt = room
                .load_user_receipt(kind.clone(), &ReceiptThread::Unthreaded, room.own_user_id())
                .await
                .unwrap();
            if receipt.is_some_and(|(id, _)| id.as_str() == event)
                && room
                    .read_receipts()
                    .latest_active
                    .is_some_and(|r| r.event_id.as_str() == event)
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the explicit receipt and read position on this device");
}

/// A second message reaches the device after its reply was accepted, while the
/// HTTP response confirming the reply is still on its way.
#[tokio::test(flavor = "multi_thread")]
async fn a_notification_reply_leaves_the_following_message_unread() {
    if let Some(lab) = lab_url() {
        Box::pin(notification_reply(&lab, false)).await;
    }
}

/// A later notification is explicitly read while the earlier reply is still
/// waiting for its HTTP response. That receipt must keep its position and privacy.
#[tokio::test(flavor = "multi_thread")]
async fn a_notification_reply_preserves_a_later_private_receipt() {
    if let Some(lab) = lab_url() {
        Box::pin(notification_reply(&lab, true)).await;
    }
}

async fn notification_reply(lab: &str, read_later_while_sending: bool) {
    use matrix_sdk::ruma::events::receipt::ReceiptType;
    let proxy = Proxy::start(lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let order = if read_later_while_sending {
        "read"
    } else {
        "unread"
    };
    let run = common::run();
    let (ina_name, leo_name) = (format!("ina{order}{run}"), format!("leo{order}{run}"));
    register(lab, &ina_name, "ina-secret-1").await;
    register(lab, &leo_name, "leo-secret-1").await;
    let (ina, _ina_sub, mut ina_rooms) =
        syncing(&store, proxy.url(), &ina_name, "ina-secret-1").await;
    let (leo, _leo_sub, mut leo_rooms) = syncing(&store, lab, &leo_name, "leo-secret-1").await;
    let room = shared_room(lab, (&leo, &mut leo_rooms), (&ina, &mut ina_rooms)).await;
    let sdk_room = ina
        .client()
        .get_room(room.as_str().try_into().unwrap())
        .unwrap();
    let (on_items, mut leo_items) = channel::<Vec<TimelineItem>>();
    let _timeline = leo.open_timeline(&room, on_items).await.unwrap();
    let kind = if read_later_while_sending {
        ina.set_privacy(smaltino_core::Privacy {
            read_receipts: false,
            ..Default::default()
        })
        .await
        .unwrap();
        ReceiptType::ReadPrivate
    } else {
        ReceiptType::Read
    };
    say(&leo, &room, "bread?").await;
    let bread = wait_for(&mut leo_items, "the first message sent", |items| {
        event_id_of(items, "bread?")
    })
    .await;
    wait_for(&mut ina_rooms, "the first message at Ina", |r| {
        latest_is(r, &room, "bread?")
    })
    .await;

    let receipts = json!({ "method": "POST", "path": "/receipt/", "token": token(&ina) });
    let sends = json!({ "method": "PUT", "path": "/send/m.room.encrypted/", "token": token(&ina) });
    let held = proxy
        .add(&with(&sends, json!({ "action": "hold", "times": 1 })))
        .await;
    let (answered, (reply, milk, before_release)) = tokio::join!(ina.answer(&room, "yes"), async {
        proxy
            .wait_for("the reply accepted and its response held", &sends, one_held)
            .await;
        let reply = wait_for(&mut leo_items, "the reply at Leo", |items| {
            event_id_of(items, "yes")
        })
        .await;
        say(&leo, &room, "milk?").await;
        let milk = wait_for(&mut leo_items, "the next message sent", |items| {
            event_id_of(items, "milk?")
        })
        .await;
        wait_for(&mut ina_rooms, "the next message already at Ina", |r| {
            latest_is(r, &room, "milk?")
        })
        .await;
        if read_later_while_sending {
            ina.mark_notification_read(&room, &milk).await.unwrap();
            notification_receipt_at(&sdk_room, kind.clone(), &milk).await;
        }
        let count = proxy.log(&receipts).await.len();
        proxy.remove(held).await;
        (reply, milk, count)
    });
    answered.unwrap();

    if read_later_while_sending {
        assert_eq!(
            proxy.log(&receipts).await.len(),
            before_release,
            "no backward receipt for the delayed reply"
        );
    } else {
        notification_receipt_at(&sdk_room, kind.clone(), &reply).await;
        wait_for(&mut ina_rooms, "only milk remains unread", |rooms| {
            find(rooms, &room)
                .filter(|r| r.unread_messages == 1)
                .map(|_| ())
        })
        .await;
        ina.mark_notification_read(&room, &milk).await.unwrap();
        notification_receipt_at(&sdk_room, kind.clone(), &milk).await;
    }

    check_stale_notification_actions(&ina, &room, &bread, &proxy, &receipts, &kind).await;
    notification_receipt_at(&sdk_room, kind, &milk).await;
}

async fn check_stale_notification_actions(
    ina: &App,
    room: &str,
    bread: &str,
    proxy: &Proxy,
    receipts: &serde_json::Value,
    kind: &matrix_sdk::ruma::events::receipt::ReceiptType,
) {
    // A saved older action cannot move the receipt backwards, including one
    // whose event is no longer in the local timeline.
    let requests = proxy.log(receipts).await;
    assert!(!requests.is_empty());
    assert!(
        requests
            .iter()
            .all(|r| r.path.contains(&format!("/receipt/{kind}/")))
    );
    ina.mark_notification_read(room, bread).await.unwrap();
    ina.mark_notification_read(room, "$outside-the-retained-timeline")
        .await
        .unwrap();
    assert_eq!(
        proxy.log(receipts).await.len(),
        requests.len(),
        "a stale action sent a receipt"
    );
}

/// The list shows a room's latest message also while the room is not open: before it was
/// ever opened, and after it was open and was left.
#[tokio::test(flavor = "multi_thread")]
async fn the_list_shows_the_latest_message_of_a_room_that_is_not_open() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (ida_name, ivo_name) = (format!("ida{run}"), format!("ivo{run}"));
    register(&lab, &ida_name, "ida-secret-1").await;
    register(&lab, &ivo_name, "ivo-secret-1").await;
    let (ida, _ida_sub, mut ida_rooms) = syncing(&store, &lab, &ida_name, "ida-secret-1").await;
    let (ivo, _ivo_sub, mut ivo_rooms) = syncing(&store, &lab, &ivo_name, "ivo-secret-1").await;
    let room = shared_room(&lab, (&ida, &mut ida_rooms), (&ivo, &mut ivo_rooms)).await;
    let (on_items, _ivo_items) = channel::<Vec<TimelineItem>>();
    let ivo_timeline = ivo.open_timeline(&room, on_items).await.unwrap();

    // Never opened at Ida.
    ivo_timeline.send_text("the kiln is lit").await.unwrap();
    wait_for(&mut ida_rooms, "the first in ida's list", |rooms| {
        latest_is(rooms, &room, "the kiln is lit")
    })
    .await;

    // Opened at Ida, and left again.
    let (on_items, mut ida_items) = channel::<Vec<TimelineItem>>();
    let ida_timeline = ida.open_timeline(&room, on_items).await.unwrap();
    wait_for(&mut ida_items, "the first at ida", |i| {
        has_text(i, "the kiln is lit")
    })
    .await;
    drop(ida_timeline);
    for text in ["it is at 600", "it is at 900"] {
        ivo_timeline.send_text(text).await.unwrap();
        wait_for(
            &mut ida_rooms,
            &format!("\"{text}\" in ida's list"),
            |rooms| latest_is(rooms, &room, text),
        )
        .await;
    }
}

/// A small picture, for a file that is fetched.
const PICTURE: &[u8] = include_bytes!("../../../tests/fixtures/picture.png");

/// How long a pause waits at least for a message that does not get out (eight seconds in
/// `pause.rs`), give or take what a busy machine adds.
const WAITED_FOR_A_SEND: Duration = Duration::from_secs(7);

/// A timeline's snapshots on a channel, and beside them everything that timeline ever
/// showed as failed to send: what a user would have seen as an error.
#[allow(clippy::type_complexity)] // a callback, a channel and a list
fn noting_failures() -> (
    Box<dyn Fn(Vec<TimelineItem>) + Send + Sync>,
    watch::Receiver<Vec<TimelineItem>>,
    std::sync::Arc<std::sync::Mutex<Vec<String>>>,
) {
    let (on_items, items) = channel::<Vec<TimelineItem>>();
    let failed = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let noted = failed.clone();
    let on_items = Box::new(move |snapshot: Vec<TimelineItem>| {
        for item in &snapshot {
            if let TimelineItem::Event {
                send_state: Some(SendState::Failed { message, .. }),
                ..
            } = item
            {
                noted
                    .lock()
                    .unwrap()
                    .push(format!("{:?}: {message}", text_of(item)));
            }
        }
        on_items(snapshot);
    });
    (on_items, items, failed)
}

/// Whether the proxy keeps a request waiting among those it was asked about.
#[allow(clippy::unnecessary_wraps)] // the shape `Proxy::wait_for` gives its check
fn one_held(passed: &[Passed]) -> Option<()> {
    passed.iter().any(|p| p.state == "held").then_some(())
}

/// Pauses `app` while a message of its own cannot get out, and says how long that took:
/// the pause waits for the message, and closes the stores under it when it has waited
/// long enough.
async fn pause_over_a_send(app: &App) {
    let started = std::time::Instant::now();
    app.pause().await.unwrap();
    let took = started.elapsed();
    eprintln!(
        "{:>6} ms  paused, over a message on its way",
        took.as_millis()
    );
    assert!(app.is_paused());
    assert!(
        took >= WAITED_FOR_A_SEND,
        "the pause did not wait for the message: {took:?}"
    );
}

/// The app pauses in the middle of sending: the message is with the server and the answer
/// does not come; the message's key is on its way to the other device and that answer does
/// not come. The pause waits a while and then closes the stores under what is under way.
/// Nothing shows as failed, then or after; resumed, each message goes out once and is read.
/// A resume that comes while the pause still waits calls it off. And a picture that was
/// being fetched when the app paused is there after the resume.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_pause_in_the_middle_of_a_send() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (yara_name, zeno_name) = (format!("pauseyara{run}"), format!("pausezeno{run}"));
    register(&lab, &yara_name, "yara-secret-1").await;
    register(&lab, &zeno_name, "zeno-secret-1").await;
    let (yara, _yara_sub, mut yara_rooms) =
        syncing(&store, proxy.url(), &yara_name, "yara-secret-1").await;
    let (zeno, _zeno_sub, mut zeno_rooms) =
        syncing(&store, &lab, &zeno_name, "zeno-secret-1").await;
    let room = shared_room(&lab, (&yara, &mut yara_rooms), (&zeno, &mut zeno_rooms)).await;
    let (on_items, mut yara_items, failed) = noting_failures();
    let yara_timeline = yara.open_timeline(&room, on_items).await.unwrap();
    let (on_items, mut zeno_items) = channel::<Vec<TimelineItem>>();
    let zeno_timeline = zeno.open_timeline(&room, on_items).await.unwrap();
    yara_timeline.send_text("before any pause").await.unwrap();
    wait_for(&mut zeno_items, "a first message at zeno", |i| {
        has_text(i, "before any pause")
    })
    .await;

    // The server takes the message, and its answer does not come back. The pause gives
    // it its time and closes the stores; then the answer comes, to stores that are closed.
    let sends = json!({ "method": "PUT", "path": "/send/", "token": token(&yara) });
    let held = proxy
        .add(&with(&sends, json!({ "action": "hold", "times": 1 })))
        .await;
    yara_timeline
        .send_text("sent as the app left")
        .await
        .unwrap();
    proxy
        .wait_for("the answer to the send held back", &sends, one_held)
        .await;
    pause_over_a_send(&yara).await;
    proxy.remove(held).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    yara.resume().await.unwrap();
    wait_for(&mut yara_items, "the message sent, after the resume", |i| {
        is_sent(i, "sent as the app left")
    })
    .await;
    wait_for(&mut zeno_items, "the message at zeno", |i| {
        has_text(i, "sent as the app left")
    })
    .await;

    // The same, and the app comes back while the pause still waits for the message: the
    // pause is called off at once, with nothing closed.
    let held = proxy
        .add(&with(&sends, json!({ "action": "hold", "times": 1 })))
        .await;
    yara_timeline
        .send_text("sent as the app left for a moment")
        .await
        .unwrap();
    proxy
        .wait_for("the answer to the send held back", &sends, one_held)
        .await;
    let (paused, resumed) = tokio::join!(yara.pause(), async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let started = std::time::Instant::now();
        (yara.resume().await, started.elapsed())
    });
    paused.unwrap();
    resumed.0.unwrap();
    assert!(!yara.is_paused());
    assert!(
        resumed.1 < Duration::from_secs(2),
        "a resume waited {:?} for a pause that only waited",
        resumed.1
    );
    proxy.remove(held).await;
    wait_for(&mut yara_items, "the message sent, never paused", |i| {
        is_sent(i, "sent as the app left for a moment")
    })
    .await;
    wait_for(&mut zeno_items, "that message at zeno", |i| {
        has_text(i, "sent as the app left for a moment")
    })
    .await;

    // A message with a key of its own: the key goes to zeno's device first, and the
    // answer to that does not come back. Closed under it, the sending fails inside the
    // SDK, on a store that is closed; it is not shown as failed, and goes out after.
    let room_id = matrix_sdk::ruma::RoomId::parse(&room).expect("a room ID");
    let sdk_room = yara.client().get_room(&room_id).expect("yara's room");
    sdk_room.discard_room_key().await.unwrap();
    let keys = json!({ "method": "PUT", "path": "/sendToDevice/", "token": token(&yara) });
    let held = proxy
        .add(&with(&keys, json!({ "action": "hold", "times": 1 })))
        .await;
    yara_timeline
        .send_text("its key was on its way")
        .await
        .unwrap();
    proxy
        .wait_for("the answer to the key held back", &keys, one_held)
        .await;
    pause_over_a_send(&yara).await;
    proxy.remove(held).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    yara.resume().await.unwrap();
    wait_for(&mut yara_items, "the message sent, after the resume", |i| {
        is_sent(i, "its key was on its way")
    })
    .await;
    wait_for(&mut zeno_items, "the message read at zeno", |i| {
        has_text(i, "its key was on its way")
    })
    .await;

    // A message each way marks the point up to which the other's timeline is complete:
    // every message is there once.
    zeno_timeline
        .send_text("all three, once each")
        .await
        .unwrap();
    wait_for(&mut yara_items, "zeno's answer at yara", |i| {
        has_text(i, "all three, once each")
    })
    .await;
    yara_timeline.send_text("good").await.unwrap();
    wait_for(&mut zeno_items, "yara's last at zeno", |i| {
        has_text(i, "good")
    })
    .await;
    for text in [
        "sent as the app left",
        "sent as the app left for a moment",
        "its key was on its way",
    ] {
        assert_there_once(&zeno_items.borrow(), text, "zeno", &zeno_timeline);
        assert_there_once_or_doubled_by_the_sdk(&yara_items.borrow(), text, "yara", &yara_timeline);
    }
    assert_eq!(
        *failed.lock().unwrap(),
        Vec::<String>::new(),
        "a message showed as failed"
    );

    // A picture that is being fetched when the app pauses is there after the resume:
    // what was cut off is fetched again.
    zeno_timeline
        .send_file(Attachment {
            filename: "slip.png".to_owned(),
            mime: "image/png".to_owned(),
            bytes: PICTURE.to_vec(),
            width: None,
            height: None,
            duration: None,
            caption: None,
            thumbnail: None,
            voice: None,
        })
        .await
        .unwrap();
    let source = wait_for(&mut yara_items, "the picture at yara", |i| {
        i.iter().find_map(|item| match item {
            TimelineItem::Event {
                body: EventBody::Media { source, .. },
                ..
            } => Some(source.clone()),
            _ => None,
        })
    })
    .await;
    let downloads = json!({ "method": "GET", "path": "/media/.*download", "token": token(&yara) });
    let held = proxy
        .add(&with(&downloads, json!({ "action": "hold", "times": 1 })))
        .await;
    let (picture, ()) = tokio::join!(yara.media(&source), async {
        proxy
            .wait_for("the picture held back", &downloads, one_held)
            .await;
        yara.pause().await.unwrap();
        proxy.remove(held).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        yara.resume().await.unwrap();
    });
    assert_eq!(picture.unwrap(), PICTURE);
}

/// The app pauses while a sync answer is on its way to it: the server has given the
/// answer, the app has not got it. First an answer with a message, then one with the key
/// of a message. Neither is lost: after the resume the server gives them again, and the
/// message is there, the one with the new key readable.
#[tokio::test(flavor = "multi_thread")]
async fn a_pause_while_a_sync_answer_is_on_its_way() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (yara_name, zeno_name) = (format!("pauseyule{run}"), format!("pausezita{run}"));
    register(&lab, &yara_name, "yule-secret-1").await;
    register(&lab, &zeno_name, "zita-secret-1").await;
    let (yule, _yule_sub, mut yule_rooms) =
        syncing(&store, proxy.url(), &yara_name, "yule-secret-1").await;
    let (zita, _zita_sub, mut zita_rooms) =
        syncing(&store, &lab, &zeno_name, "zita-secret-1").await;
    let room = shared_room(&lab, (&yule, &mut yule_rooms), (&zita, &mut zita_rooms)).await;
    let (on_items, mut yule_items) = channel::<Vec<TimelineItem>>();
    let yule_timeline = yule.open_timeline(&room, on_items).await.unwrap();
    let (on_items, mut zita_items) = channel::<Vec<TimelineItem>>();
    let zita_timeline = zita.open_timeline(&room, on_items).await.unwrap();
    zita_timeline.send_text("first tide").await.unwrap();
    wait_for(&mut yule_items, "a first message at yule", |i| {
        has_text(i, "first tide")
    })
    .await;

    // The answer of the sync for rooms that brings the next message stays with the
    // proxy. The app pauses, which gives that request up; the answer is let go, to nobody.
    let rooms_sync = json!({ "path": SYNC, "body": ROOM_LIST, "token": token(&yule) });
    let with_a_message = json!({ "action": "hold", "response": r#""type":"m\.room\.encrypted""# });
    let held = proxy.add(&with(&rooms_sync, with_a_message)).await;
    zita_timeline.send_text("high water at six").await.unwrap();
    wait_for(&mut zita_items, "the message on the server", |i| {
        is_sent(i, "high water at six")
    })
    .await;
    proxy
        .wait_for(
            "the answer with the message held back",
            &rooms_sync,
            one_held,
        )
        .await;
    yule.pause().await.unwrap();
    proxy.remove(held).await;
    assert!(
        has_text(&yule_items.borrow(), "high water at six").is_none(),
        "the answer that was held back arrived"
    );
    yule.resume().await.unwrap();
    wait_for(&mut yule_items, "the message that was on its way", |i| {
        has_text(i, "high water at six")
    })
    .await;

    // The same for the sync for keys: the answer that brings the key of the next message.
    let zita_room = matrix_sdk::ruma::RoomId::parse(&room).expect("a room ID");
    let zita_room = zita.client().get_room(&zita_room).expect("zita's room");
    zita_room.discard_room_key().await.unwrap();
    let keys_sync = json!({ "path": SYNC, "body": ENCRYPTION, "token": token(&yule) });
    let with_a_key = json!({ "action": "hold", "response": r"to_device.*m\.room\.encrypted" });
    let held = proxy.add(&with(&keys_sync, with_a_key)).await;
    zita_timeline.send_text("low water at noon").await.unwrap();
    proxy
        .wait_for("the answer with the key held back", &keys_sync, one_held)
        .await;
    yule.pause().await.unwrap();
    proxy.remove(held).await;
    yule.resume().await.unwrap();
    wait_for(
        &mut yule_items,
        "the message whose key was on its way",
        |i| has_text(i, "low water at noon"),
    )
    .await;

    // And on: both still read each other, each message once.
    yule_timeline.send_text("the boat is in").await.unwrap();
    wait_for(&mut zita_items, "yule's words at zita", |i| {
        has_text(i, "the boat is in")
    })
    .await;
    zita_timeline.send_text("moor it well").await.unwrap();
    wait_for(&mut yule_items, "zita's last at yule", |i| {
        has_text(i, "moor it well")
    })
    .await;
    for text in ["first tide", "high water at six", "low water at noon"] {
        assert_there_once(&yule_items.borrow(), text, "yule", &yule_timeline);
    }
}

/// A new Olm session is stored together with the message key that came in it. The SDK
/// (0.21.0, matrix-org/matrix-rust-sdk#7653) wrote the session to the key store on its own,
/// and the key with the rest of the sync answer a moment later: a process that ended in
/// between (a notification extension stopped by the system, a woken process killed) kept
/// the session without the key. The server sent the key again, that session could not
/// decrypt the same message twice, and every message written with the key stayed unreadable
/// for good. Here the key store is closed right after the session was made, as such an end
/// leaves it, and an app made anew on the same store reads the message.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_store_ended_right_after_a_new_olm_session_still_gets_its_key() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (olga_name, pim_name) = (format!("olmolga{run}"), format!("olmpim{run}"));
    register(&lab, &olga_name, "olga-secret-1").await;
    register(&lab, &pim_name, "pim-secret-1").await;
    let (pim, _pim_sub, mut pim_rooms) = syncing(&store, &lab, &pim_name, "pim-secret-1").await;
    let (olga, olga_sub, mut olga_rooms) = syncing(&store, &lab, &olga_name, "olga-secret-1").await;
    let room = shared_room(&lab, (&pim, &mut pim_rooms), (&olga, &mut olga_rooms)).await;

    // Pim's first message sends its key to Olga's device in the first Olm message between
    // the two devices, from which Olga's device makes a new Olm session.
    let olga_id = UserId::parse(olga.user_id()).expect("a user ID");
    let closed = matrix_sdk_crypto::Account::close_the_store_after_the_next_new_session(&olga_id);
    let (on_items, mut pim_items) = channel::<Vec<TimelineItem>>();
    let pim_timeline = pim.open_timeline(&room, on_items).await.unwrap();
    pim_timeline
        .send_text("the ferry leaves at nine")
        .await
        .unwrap();
    wait_for(&mut pim_items, "the message on the server", |i| {
        is_sent(i, "the ferry leaves at nine")
    })
    .await;
    tokio::time::timeout(TIMEOUT, closed)
        .await
        .expect("Olga's key store closed after a new Olm session, in time")
        .expect("Olga's key store closed after a new Olm session");

    // Olga's process ends there; the next one starts on the same store, and the server
    // sends what that sync answer brought again.
    let session = olga.session().clone();
    drop((olga_sub, olga_rooms));
    olga.put_away().await.unwrap();
    drop(olga);
    let olga = App::restore(session, None).await.unwrap();
    olga.start_sync().await;
    let (on_items, mut olga_items) = channel::<Vec<TimelineItem>>();
    let olga_timeline = olga.open_timeline(&room, on_items).await.unwrap();
    wait_for(
        &mut olga_items,
        "the message whose key came in the new Olm session",
        |i| has_text(i, "the ferry leaves at nine"),
    )
    .await;

    // And on: both read each other, over the session made then.
    olga_timeline.send_text("I will be on it").await.unwrap();
    wait_for(&mut pim_items, "Olga's answer at Pim", |i| {
        has_text(i, "I will be on it")
    })
    .await;
    pim_timeline.send_text("see you aboard").await.unwrap();
    wait_for(&mut olga_items, "Pim's next message at Olga", |i| {
        has_text(i, "see you aboard")
    })
    .await;
    assert_there_once(
        &olga_items.borrow(),
        "the ferry leaves at nine",
        "olga",
        &olga_timeline,
    );
}

/// Ada and Bob in a room where Bob wrote a log of 25 lines, and Ada has the conversation
/// open, paged back to its first line; Ada's requests go through the proxy.
struct LogOpenAtAda {
    ada: App,
    bob_timeline: TimelineHandle,
    bob_items: watch::Receiver<Vec<TimelineItem>>,
    /// Every state of Ada's conversation, in order.
    ada_items: watch::Receiver<Vec<Vec<TimelineItem>>>,
    // Kept for as long as the test runs.
    _ada_timeline: TimelineHandle,
    _bob: App,
    _rooms: (RoomListHandle, RoomListHandle),
    _store: tempfile::TempDir,
}

/// The newest state of a conversation of which [`collecting`] keeps every state.
fn latest(all: &[Vec<TimelineItem>]) -> Vec<TimelineItem> {
    all.last().cloned().unwrap_or_default()
}

/// Each caller supplies its own names so check-test-names.py can check them
/// against the other accounts registered in this test program.
async fn a_log_open_at_ada(
    lab: &str,
    proxy: &Proxy,
    ada_name: &str,
    bob_name: &str,
) -> LogOpenAtAda {
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    register(lab, ada_name, "ada-secret-1").await;
    register(lab, bob_name, "bob-secret-1").await;
    let (ada, ada_sub, mut ada_rooms) =
        syncing(&store, proxy.url(), ada_name, "ada-secret-1").await;
    let (bob, bob_sub, mut bob_rooms) = syncing(&store, lab, bob_name, "bob-secret-1").await;
    let room = shared_room(lab, (&bob, &mut bob_rooms), (&ada, &mut ada_rooms)).await;
    // Bob's log: more lines than a conversation is first given (twenty), so that Ada pages
    // back for its start. The send queue sends them one at a time, each once the server has
    // the one before, so the wait is for as long as they keep reaching it. In the whole
    // faults program, run beside the one on asaroton, a line took over a second on the lab
    // Synapse (half of it the server's answer, half the device's work between two), and the
    // 25 more than the half minute of one step: in 3 of 5 runs on 2 December 2026, with no
    // line refused or sent again.
    let (on_items, mut bob_items) = channel::<Vec<TimelineItem>>();
    let bob_timeline = bob.open_timeline(&room, on_items).await.unwrap();
    for line in 1..=25 {
        bob_timeline
            .send_text(&format!("line {line} of the log"))
            .await
            .unwrap();
    }
    wait_while_sending(&mut bob_items, "bob's lines, sent", |i| {
        is_sent(i, "line 25 of the log")
    })
    .await;

    // Ada has the conversation open, all of it, from its first line.
    let (on_items, mut ada_items) = collecting::<Vec<TimelineItem>>();
    let ada_timeline = ada.open_timeline(&room, on_items).await.unwrap();
    wait_for(&mut ada_items, "the last line at ada", |all| {
        has_text(&latest(all), "line 25 of the log")
    })
    .await;
    let started = std::time::Instant::now();
    while has_text(&latest(&ada_items.borrow()), "line 1 of the log").is_none() {
        assert!(
            started.elapsed() < TIMEOUT,
            "ada never paged back to the first line"
        );
        ada_timeline.paginate_backwards(30).await.unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    LogOpenAtAda {
        ada,
        bob_timeline,
        bob_items,
        ada_items,
        _ada_timeline: ada_timeline,
        _bob: bob,
        _rooms: (ada_sub, bob_sub),
        _store: dir,
    }
}

/// A rule for the lab proxy: the next request of the room list's sync is told that the
/// server no longer knows where it stood, as for a session that expired.
fn forgotten() -> serde_json::Value {
    json!({
        "path": SYNC, "body": ROOM_LIST,
        "action": "answer", "status": 400, "times": 1,
        "json": { "errcode": "M_UNKNOWN_POS", "error": "Unknown or expired sliding sync position." },
    })
}

/// Waits for the room list's sync to be told that its session expired, and for the first
/// answer of a new one. The number of states of Ada's conversation before that answer.
async fn a_new_session(
    proxy: &Proxy,
    ada_items: &watch::Receiver<Vec<Vec<TimelineItem>>>,
) -> usize {
    let rooms_sync = json!({ "path": SYNC, "body": ROOM_LIST });
    let expired = proxy
        .wait_for("the session, expired", &rooms_sync, |passed| {
            passed.iter().find(|p| p.status == Some(400)).map(|p| p.id)
        })
        .await;
    let since = ada_items.borrow().len();
    proxy
        .wait_for("a new session, answered", &rooms_sync, |passed| {
            passed
                .iter()
                .any(|p| p.id > expired && p.status == Some(200))
                .then_some(())
        })
        .await;
    since
}

/// Asserts that each state of Ada's conversation from the `since`th on still has the log's
/// first line.
fn assert_whole_since(ada_items: &watch::Receiver<Vec<Vec<TimelineItem>>>, since: usize) {
    let all = ada_items.borrow();
    for (n, items) in all.iter().enumerate().skip(since) {
        assert!(
            has_text(items, "line 1 of the log").is_some(),
            "ada's conversation lost its start in update {n} after the expiry: {:?}",
            items.iter().filter_map(text_of).collect::<Vec<_>>()
        );
    }
}

/// The sync's session expires: the server no longer knows where the app stood (a server
/// restarted overnight, or an app away for long). The SDK then forgets the rooms it was
/// asked to bring in full, the conversation that is open among them, and the core asks for
/// them again (`full_rooms.rs`). So the open conversation goes on whole: three messages that
/// come in one answer are added to it, and nothing it held is let go of. Without that, the
/// room came as one of the list, with its latest event alone and "limited"; the SDK's event
/// cache took that for a gap and let go of all it held of the room but that event (seen on
/// iOS after a night away, 2026-11-23: a blank conversation).
#[tokio::test(flavor = "multi_thread")]
async fn an_expired_sync_session_leaves_the_open_conversation_whole() {
    let Some(lab) = lab_url() else { return };
    let run = common::run();
    // Only Ada is behind the proxy: it is her session that expires.
    let proxy = Proxy::start(&lab);
    // (Each bound, so that none is dropped here: `..` would drop the rest at once.)
    let LogOpenAtAda {
        ada,
        bob_timeline,
        mut bob_items,
        mut ada_items,
        _ada_timeline,
        _bob,
        _rooms,
        _store,
    } = Box::pin(a_log_open_at_ada(
        &lab,
        &proxy,
        &format!("adaexpired{run}"),
        &format!("bobexpired{run}"),
    ))
    .await;

    // The server forgets where Ada's sync of the rooms stood: her next request is told
    // so. (A message from Bob ends the request that waits, which brings it on.)
    proxy.add(&forgotten()).await;
    bob_timeline.send_text("still there?").await.unwrap();
    let since = a_new_session(&proxy, &ada_items).await;
    wait_for(&mut ada_items, "bob's question at ada", |all| {
        has_text(&latest(all), "still there?")
    })
    .await;

    // Three messages while Ada's sync stands still: they come to her in one answer.
    ada.stop_sync().await;
    for n in 1..=3 {
        bob_timeline
            .send_text(&format!("after the restart {n}"))
            .await
            .unwrap();
    }
    wait_for(&mut bob_items, "bob's three, sent", |i| {
        is_sent(i, "after the restart 3")
    })
    .await;
    ada.start_sync().await;
    wait_for(&mut ada_items, "the three at ada", |all| {
        let items = latest(all);
        (1..=3)
            .all(|n| has_text(&items, &format!("after the restart {n}")).is_some())
            .then_some(())
    })
    .await;

    // Nothing the conversation held was let go of meanwhile.
    assert_whole_since(&ada_items, since);
}

/// A message that comes with the first answer of a new sync session: Bob writes while Ada's
/// sync stands still, and the first request when it goes on is told that the session
/// expired. The new session's first answer has the room's latest twenty events, all but
/// Bob's message known to Ada already, and is "limited". The SDK's event cache took that for
/// a gap before those twenty and let go of all it held of the room but them, the
/// conversation on screen with it: Ada saw the last nineteen lines and the question until
/// she scrolled back up (`an_expired_sync_session_leaves_the_open_conversation_whole` met
/// this whenever Bob's message reached Ada only after the expiry). The answer goes on from
/// what the device holds, and our copy of the SDK takes it as one that is not limited
/// (vendor/README.md).
#[tokio::test(flavor = "multi_thread")]
async fn a_message_in_a_new_sync_sessions_first_answer_leaves_the_open_conversation_whole() {
    let Some(lab) = lab_url() else { return };
    let run = common::run();
    // Only Ada is behind the proxy: it is her session that expires.
    let proxy = Proxy::start(&lab);
    // (Each bound, so that none is dropped here: `..` would drop the rest at once.)
    let LogOpenAtAda {
        ada,
        bob_timeline,
        mut bob_items,
        mut ada_items,
        _ada_timeline,
        _bob,
        _rooms,
        _store,
    } = Box::pin(a_log_open_at_ada(
        &lab,
        &proxy,
        &format!("adanew{run}"),
        &format!("bobnew{run}"),
    ))
    .await;

    // While Ada's sync stands still, Bob asks; and the server forgets where her sync of the
    // rooms stood.
    ada.stop_sync().await;
    proxy.add(&forgotten()).await;
    bob_timeline.send_text("still there?").await.unwrap();
    wait_for(&mut bob_items, "bob's question, sent", |i| {
        is_sent(i, "still there?")
    })
    .await;
    ada.start_sync().await;
    let since = a_new_session(&proxy, &ada_items).await;
    wait_for(&mut ada_items, "bob's question at ada", |all| {
        has_text(&latest(all), "still there?")
    })
    .await;

    assert_whole_since(&ada_items, since);
}

/// Waits for the sync of `connection` ([`ROOM_LIST`] or [`ENCRYPTION`]) to be told that its
/// session expired, and for the first answer of a new one. The number of the request that
/// was told so.
async fn a_new_session_of(proxy: &Proxy, connection: &str) -> u64 {
    let syncs = json!({ "path": SYNC, "body": connection });
    let expired = proxy
        .wait_for("the session, expired", &syncs, |passed| {
            passed.iter().find(|p| p.status == Some(400)).map(|p| p.id)
        })
        .await;
    proxy
        .wait_for("a new session, answered", &syncs, |passed| {
            passed
                .iter()
                .any(|p| p.id > expired && p.status == Some(200))
                .then_some(())
        })
        .await;
    expired
}

/// The server forgets where the app's syncs stood and says so (`M_UNKNOWN_POS`): it was
/// restarted, or it let go of a connection after some minutes. That is no outage: the SDK
/// begins a new session at once, with the rooms it was asked to bring in full, and the app is
/// never told that it is offline or that its sync failed. Our copy of the SDK took an expiry
/// for a failure until it had upstream's #7650 (vendor/README.md): the sync state was Offline
/// until `/versions` answered, the apps said "Offline. Reconnecting…" meanwhile, and a call
/// counted it as an outage. Here `/versions` answers two seconds late, so that such an
/// Offline is seen. The room list's session expires first, then the encryption sync's (which
/// begins both anew); the conversation goes on after each.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn an_expired_sync_session_is_no_outage() {
    let Some(lab) = lab_url() else { return };
    let run = common::run();
    // Only Ada is behind the proxy: it is her sessions that expire.
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let (ada_name, bob_name) = (format!("adanooutage{run}"), format!("bobnooutage{run}"));
    register(&lab, &ada_name, "ada-secret-1").await;
    register(&lab, &bob_name, "bob-secret-1").await;
    let (ada, _ada_sub, mut ada_rooms) =
        syncing(&store, proxy.url(), &ada_name, "ada-secret-1").await;
    let (on_state, ada_states) = collecting::<SyncState>();
    let _ada_state_sub = ada.subscribe_sync_state(on_state);
    let (bob, _bob_sub, mut bob_rooms) = syncing(&store, &lab, &bob_name, "bob-secret-1").await;
    let room = shared_room(&lab, (&bob, &mut bob_rooms), (&ada, &mut ada_rooms)).await;
    let (on_items, mut ada_items) = channel::<Vec<TimelineItem>>();
    let _ada_timeline = ada.open_timeline(&room, on_items).await.unwrap();
    let (on_items, _bob_items) = channel::<Vec<TimelineItem>>();
    let bob_timeline = bob.open_timeline(&room, on_items).await.unwrap();
    bob_timeline.send_text("hello ada").await.unwrap();
    wait_for(&mut ada_items, "bob's hello at ada", |i| {
        has_text(i, "hello ada")
    })
    .await;
    assert_eq!(
        ada_states.borrow().last(),
        Some(&SyncState::Running),
        "ada's sync state before her sessions expire"
    );

    // Coming back from offline, the SDK asks `/versions` whether the server is there: each
    // answer comes two seconds late.
    proxy
        .add(&json!({ "action": "delay", "path": VERSIONS, "seconds": 2 }))
        .await;

    // The room list's session expires: its next request is told so. (A message from Bob ends
    // the request that waits, which brings it on.)
    let before_room_list = ada_states.borrow().len();
    proxy.add(&forgotten()).await;
    bob_timeline.send_text("still there?").await.unwrap();
    let room_list_expired = a_new_session_of(&proxy, ROOM_LIST).await;
    wait_for(&mut ada_items, "bob's question at ada", |i| {
        has_text(i, "still there?")
    })
    .await;

    // The encryption sync's session expires: its next request is told so. (Something sent to
    // Ada's device ends the request that waits.)
    let before_encryption = ada_states.borrow().len();
    proxy
        .add(&json!({
            "path": SYNC, "body": ENCRYPTION,
            "action": "answer", "status": 400, "times": 1,
            "json": { "errcode": "M_UNKNOWN_POS", "error": "Unknown or expired sliding sync position." },
        }))
        .await;
    let poke = json!({ "messages": { ada.user_id(): { ada.device_id(): { "run": run } } } });
    let response = reqwest::Client::new()
        .put(format!(
            "{lab}/_matrix/client/v3/sendToDevice/net.oele.smaltino.test.poke/poke-{run}"
        ))
        .bearer_auth(token(&bob))
        .json(&poke)
        .send()
        .await
        .expect("lab server reachable");
    assert!(response.status().is_success(), "the poke: {response:?}");
    let encryption_expired = a_new_session_of(&proxy, ENCRYPTION).await;
    bob_timeline.send_text("and now?").await.unwrap();
    wait_for(&mut ada_items, "bob's second question at ada", |i| {
        has_text(i, "and now?")
    })
    .await;

    // Each new session of the room list asked for the open conversation in full from its
    // first request on (one without a `pos`).
    let room_list = json!({ "path": SYNC, "body": ROOM_LIST, "bodies": true });
    let requests = proxy.log(&room_list).await;
    for (whose, expired) in [
        ("the room list's", room_list_expired),
        ("the encryption sync's", encryption_expired),
    ] {
        let first = requests
            .iter()
            .find(|r| r.id > expired && !r.path.contains("pos="))
            .unwrap_or_else(|| panic!("no new session of the room list after {whose} expired"));
        let asked: serde_json::Value =
            serde_json::from_str(first.body.as_deref().unwrap_or_default()).unwrap();
        assert!(
            asked["room_subscriptions"].get(&room).is_some(),
            "after {whose} session expired, the room list's new session first asked in full \
             for {}",
            asked["room_subscriptions"]
        );
    }

    // And Ada's app was told nothing of it all.
    let states = ada_states.borrow();
    let (after_room_list, after_encryption) = (
        &states[before_room_list..before_encryption],
        &states[before_encryption..],
    );
    assert!(
        after_room_list
            .iter()
            .chain(after_encryption)
            .all(|state| *state == SyncState::Running),
        "ada's sync state when her room list's session expired: {after_room_list:?}; when her \
         encryption sync's did: {after_encryption:?}"
    );
}

/// A server that says that the session expired to every request of the room list's sync,
/// also to the first of a new session, which has no `pos` to be unknown: none should, but
/// one that is being worked on can. Upstream's #7650 begins an expired session anew at once,
/// so the sync asked again the moment it was answered, a loop that hammered the server (and
/// the encryption sync, begun anew with it each time, reached the server too). Our copy of
/// the SDK begins two expiries in a row anew at once, and takes a third with no answer of
/// that sync in between for a failure: it waits before starting again, longer each time,
/// and asks `/versions` (vendor/README.md). Here the room list is told so for ten seconds:
/// a few requests go out meanwhile, and the sync goes on once it is answered again.
#[tokio::test(flavor = "multi_thread")]
async fn a_session_that_keeps_expiring_is_not_begun_anew_in_a_loop() {
    /// How long the room list's session keeps expiring.
    const EXPIRING_FOR: Duration = Duration::from_secs(10);
    /// Fewer requests than this in that time: seven go out (three at once, then after waits
    /// of none, one, two and four seconds; the next would after eight).
    const AT_MOST: usize = 20;
    let Some(lab) = lab_url() else { return };
    let run = common::run();
    // Only Ada is behind the proxy: it is her session that expires.
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let (ada_name, bob_name) = (format!("adaloop{run}"), format!("bobloop{run}"));
    register(&lab, &ada_name, "ada-secret-1").await;
    register(&lab, &bob_name, "bob-secret-1").await;
    let (ada, _ada_sub, mut ada_rooms) =
        syncing(&store, proxy.url(), &ada_name, "ada-secret-1").await;
    let (on_state, mut ada_state) = channel::<Option<SyncState>>();
    let _ada_state_sub = ada.subscribe_sync_state(Box::new(move |s| on_state(Some(s))));
    let (bob, _bob_sub, mut bob_rooms) = syncing(&store, &lab, &bob_name, "bob-secret-1").await;
    let room = shared_room(&lab, (&bob, &mut bob_rooms), (&ada, &mut ada_rooms)).await;
    let (on_items, mut ada_items) = channel::<Vec<TimelineItem>>();
    let _ada_timeline = ada.open_timeline(&room, on_items).await.unwrap();
    let (on_items, _bob_items) = channel::<Vec<TimelineItem>>();
    let bob_timeline = bob.open_timeline(&room, on_items).await.unwrap();

    // Every request of the room list's sync is told that its session expired. (A message
    // from Bob ends the request that waits, which brings on the first.)
    let expiring = proxy
        .add(&json!({
            "path": SYNC, "body": ROOM_LIST,
            "action": "answer", "status": 400,
            "json": { "errcode": "M_UNKNOWN_POS", "error": "Unknown or expired sliding sync position." },
        }))
        .await;
    bob_timeline.send_text("still there?").await.unwrap();
    let rooms_sync = json!({ "path": SYNC, "body": ROOM_LIST });
    let first = proxy
        .wait_for("the first expiry", &rooms_sync, |passed| {
            passed
                .iter()
                .find(|p| p.rule == Some(expiring))
                .map(|p| p.id)
        })
        .await;

    // For ten seconds; a loop is ended at once, so as not to hammer the lab server.
    let started = std::time::Instant::now();
    let asked = loop {
        let passed = proxy.log(&rooms_sync).await;
        let asked = passed.iter().filter(|p| p.id >= first).count();
        if asked >= AT_MOST || started.elapsed() >= EXPIRING_FOR {
            break asked;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    let took = started.elapsed();
    proxy.remove(expiring).await;
    eprintln!("{asked} requests of the room list's sync in {took:?} of expiries");
    assert!(
        asked < AT_MOST,
        "the room list's sync asked {asked} times in {took:?} of a session that kept expiring"
    );

    // Answered again, the sync goes on: it brings Bob's question, and what he says next.
    wait_for(&mut ada_state, "ada syncing again", |state| {
        (*state == Some(SyncState::Running)).then_some(())
    })
    .await;
    wait_for(&mut ada_items, "bob's question at ada", |i| {
        has_text(i, "still there?")
    })
    .await;
    bob_timeline.send_text("there you are").await.unwrap();
    wait_for(&mut ada_items, "bob's answer at ada", |i| {
        has_text(i, "there you are")
    })
    .await;
}

/// A conversation left for another is delivered in full for a while yet (`full_rooms.rs`):
/// what comes to it meanwhile in one answer of the sync comes whole, and opened again it
/// shows all of it at once. As a room of the list alone, it got the newest event of such an
/// answer, marked "limited", and the SDK's event cache let go of all it held of the room but
/// that one: back in the conversation, the user saw that message alone until they scrolled
/// up and the rest was fetched again (asaroton puts what comes close together in one answer;
/// seen with one's own messages sent just before going elsewhere, 2 December 2026).
///
/// Here the room list's sync waits at the proxy while three messages come. The last is the
/// user's own, sent from elsewhere, as from another device: her read receipt comes with it,
/// and nothing pages back to an older one, which would fill the gap (`unread_gaps.rs`).
#[tokio::test(flavor = "multi_thread")]
async fn a_conversation_left_for_another_comes_back_whole() {
    let Some(lab) = lab_url() else { return };
    // Only Maren is behind the proxy: it is her sync that waits.
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (maren_name, joost_name) = (format!("maren{run}"), format!("joost{run}"));
    let maren_id = register(&lab, &maren_name, "maren-secret-1").await;
    register(&lab, &joost_name, "joost-secret-1").await;
    let (maren, _maren_sub, mut maren_rooms) =
        syncing(&store, proxy.url(), &maren_name, "maren-secret-1").await;
    let (joost, _joost_sub, _joost_rooms) =
        syncing(&store, &lab, &joost_name, "joost-secret-1").await;
    let room = joost
        .create_room(Some("Harbour"), &[maren_id.to_string()], false, None)
        .await
        .unwrap();
    wait_for(&mut maren_rooms, "the invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    maren.join_room(&room).await.unwrap();
    let elsewhere = maren
        .create_room(Some("Elsewhere"), &[], false, None)
        .await
        .unwrap();
    wait_for(&mut maren_rooms, "both rooms at maren", |rooms| {
        let joined = find(rooms, &room)?.membership == Membership::Joined;
        (joined && find(rooms, &elsewhere).is_some()).then_some(())
    })
    .await;
    say(&joost, &room, "the tide turns at four").await;

    // Maren reads the conversation, and goes to another.
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = maren.open_timeline(&room, on_items).await.unwrap();
    wait_for(&mut items, "joost's words at maren", |i| {
        has_text(i, "the tide turns at four")
    })
    .await;
    let (on_elsewhere, _elsewhere_items) = channel::<Vec<TimelineItem>>();
    let _elsewhere = maren.open_timeline(&elsewhere, on_elsewhere).await.unwrap();
    drop(timeline);

    // Three messages come to the conversation in one answer: two of Joost's, and Maren's
    // answer, from elsewhere.
    let waiting =
        one_answer_for(&proxy, &maren, &elsewhere, invite_elsewhere(&joost, &maren)).await;
    let burst = ["the boat is ready", "are you coming?", "on my way"];
    say(&joost, &room, burst[0]).await;
    say(&joost, &room, burst[1]).await;
    say(&maren, &room, burst[2]).await;
    proxy.remove(waiting).await;
    wait_for(&mut maren_rooms, "her answer in maren's list", |rooms| {
        latest_is(rooms, &room, burst[2])
    })
    .await;

    // Opened again: all three are there at once, without paging back.
    let (on_items, mut items) = collecting::<Vec<TimelineItem>>();
    let _timeline = maren.open_timeline(&room, on_items).await.unwrap();
    let shown = wait_for(&mut items, "the conversation, opened again", |all| {
        all.iter()
            .find(|items| has_text(items, burst[2]).is_some())
            .cloned()
    })
    .await;
    let missing: Vec<_> = burst
        .iter()
        .filter(|said| has_text(&shown, said).is_none())
        .collect();
    assert!(
        missing.is_empty(),
        "opened again, the conversation lacked {missing:?}: {:?}",
        shown.iter().filter_map(text_of).collect::<Vec<_>>()
    );
}

/// A conversation that is opened shows what the device kept at once, and does not wait
/// for the server to say where its reader left it, which a device just woken may take
/// seconds to hear (the line above what is new moves there when it does). It waited up to
/// three seconds, with nothing to show meanwhile (seen on iOS, 2026-11-23).
#[tokio::test(flavor = "multi_thread")]
async fn a_conversation_shows_what_is_kept_before_the_server_says_where_it_was_left() {
    let Some(lab) = lab_url() else { return };
    // Only Tess is behind the proxy: it is her server that is slow.
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (tess_name, wout_name) = (format!("tess{run}"), format!("wout{run}"));
    register(&lab, &tess_name, "tess-secret-1").await;
    register(&lab, &wout_name, "wout-secret-1").await;
    let (tess, _tess_sub, mut tess_rooms) =
        syncing(&store, proxy.url(), &tess_name, "tess-secret-1").await;
    let (wout, _wout_sub, mut wout_rooms) =
        syncing(&store, &lab, &wout_name, "wout-secret-1").await;
    let room = shared_room(&lab, (&wout, &mut wout_rooms), (&tess, &mut tess_rooms)).await;
    let (on_items, mut wout_items) = channel::<Vec<TimelineItem>>();
    let wout_timeline = wout.open_timeline(&room, on_items).await.unwrap();
    wout_timeline
        .send_text("the kiln is cooling")
        .await
        .unwrap();
    wait_for(&mut wout_items, "wout's words, sent", |i| {
        is_sent(i, "the kiln is cooling")
    })
    .await;
    let (on_items, mut tess_items) = channel::<Vec<TimelineItem>>();
    let tess_timeline = tess.open_timeline(&room, on_items).await.unwrap();
    wait_for(&mut tess_items, "wout's words at tess", |i| {
        has_text(i, "the kiln is cooling")
    })
    .await;
    drop(tess_timeline);

    // Opened again, with the server slow to say where Tess left the room.
    let slow = json!({ "action": "delay", "seconds": 5, "path": r"account_data/m\.fully_read" });
    proxy.add(&slow).await;
    let started = std::time::Instant::now();
    let (on_items, mut tess_items) = channel::<Vec<TimelineItem>>();
    let (opened, shown_after) = tokio::join!(tess.open_timeline(&room, on_items), async {
        wait_for(&mut tess_items, "what tess kept, shown again", |i| {
            has_text(i, "the kiln is cooling")
        })
        .await;
        started.elapsed()
    });
    opened.unwrap();
    eprintln!(
        "{:>6} ms  shown, the server still asked",
        shown_after.as_millis()
    );
    assert!(
        shown_after < Duration::from_secs(2),
        "what the device kept was shown only after {shown_after:?}"
    );
    proxy
        .wait_for(
            "the server asked where tess left the room",
            &json!({ "path": r"account_data/m\.fully_read" }),
            |asked| (!asked.is_empty()).then_some(()),
        )
        .await;
}

/// A room that could not be opened at a message (its part around the message refused) opens
/// there when asked again, once the server answers: the try after asks the server anew. The
/// SDK 0.19.1 as published kept the state of the event-focused cache whose start failed, and
/// refused every later try at once, unasked ("The state of a cache is not found"): the apps'
/// "Try again" did nothing (vendor/README.md).
#[tokio::test(flavor = "multi_thread")]
async fn a_room_that_did_not_open_at_a_message_opens_there_when_asked_again() {
    const SAID: &str = "The kiln was fired first in May";
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let name = format!("olga{}", common::run());
    register(&lab, &name, "olga-secret-1").await;
    let proxy = Proxy::start(&lab);
    let (olga, _olga_sub, _olga_rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "olga-secret-1").await;
    let room = olga
        .create_room(Some("Kiln log"), &[], false, None)
        .await
        .unwrap();
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let live = olga.open_timeline(&room, on_items).await.unwrap();
    live.send_text(SAID).await.unwrap();
    let said = wait_for(&mut items, "the message sent", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                event_id: Some(event_id),
                ..
            } if text_of(item) == Some(SAID) => Some(event_id.clone()),
            _ => None,
        })
    })
    .await;
    drop(live);

    // The part around the message refused: the room does not open there.
    let context = json!({ "path": "/context/", "token": token(&olga) });
    let refused = proxy
        .add(&with(
            &context,
            json!({
                "action": "answer",
                "status": 404,
                "json": { "errcode": "M_NOT_FOUND", "error": "Event not found." },
            }),
        ))
        .await;
    let (on_at, _at_items) = channel::<Vec<TimelineItem>>();
    assert!(
        olga.open_timeline_at(&room, &said, on_at).await.is_err(),
        "the room opened at the message with its part refused"
    );
    let asked = proxy.log(&context).await.len();
    assert!(asked > 0, "the part around the message never asked for");

    // The server well again: asked again, the room opens at the message.
    proxy.remove(refused).await;
    let (on_at, mut at_items) = channel::<Vec<TimelineItem>>();
    let there = olga
        .open_timeline_at(&room, &said, on_at)
        .await
        .expect("the room opens at the message when asked again");
    assert!(
        proxy.log(&context).await.len() > asked,
        "the part around the message not asked for again"
    );
    wait_for(
        &mut at_items,
        "the message, in its part of the room",
        |items| has_text(items, SAID),
    )
    .await;
    drop(there);
}

/// While older or newer messages around a message are on their way, from a server that takes
/// its time, the other conversations open as ever, and so does the latest of the same room. The
/// SDK asked for them holding the one lock on what is kept of every room (vendor/README.md).
#[tokio::test(flavor = "multi_thread")]
async fn a_page_around_a_message_on_its_way_holds_no_conversation_up() {
    const IN_TIME: Duration = Duration::from_secs(3);
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let name = format!("piet{}", common::run());
    register(&lab, &name, "piet-secret-1").await;
    let proxy = Proxy::start(&lab);
    let (piet, _piet_sub, mut rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "piet-secret-1").await;
    let kiln = piet
        .create_room(Some("Kiln log"), &[], false, None)
        .await
        .unwrap();
    let yard = piet
        .create_room(Some("Yard"), &[], false, None)
        .await
        .unwrap();
    wait_for(&mut rooms, "both rooms", |rooms| {
        find(rooms, &kiln)?;
        find(rooms, &yard).map(|_| ())
    })
    .await;
    let mut said = Vec::new();
    for n in 0..60 {
        said.push(say(&piet, &kiln, &format!("firing {n}")).await);
    }
    say(&piet, &yard, "the yard is swept").await;

    let (on_there, mut items) = channel::<Vec<TimelineItem>>();
    let there = piet
        .open_timeline_at(&kiln, &said[30], on_there)
        .await
        .unwrap();
    wait_for(&mut items, "the part around the message", |items| {
        has_text(items, "firing 30")
    })
    .await;
    assert_eq!(has_text(&items.borrow(), "firing 0"), None);
    assert_eq!(has_text(&items.borrow(), "firing 59"), None);

    // (The kiln's own pages only: another room may ask for one of its own as it opens.)
    let of_kiln = kiln.trim_start_matches('!').split(':').next().unwrap();
    for (dir, wanted) in [("b", "firing 0"), ("f", "firing 59")] {
        let page = json!({
            "path": format!("/rooms/[^/]*{of_kiln}[^/]*/messages[?](.*&)?dir={dir}(&|$)"),
            "token": token(&piet),
        });
        let slow = proxy.add(&with(&page, json!({ "action": "hold" }))).await;
        let paging = async {
            if dir == "b" {
                there.paginate_backwards(50).await
            } else {
                there.paginate_forwards(50).await
            }
        };
        let meanwhile = async {
            proxy
                .wait_for("the page, held", &page, |asked| {
                    asked.iter().any(|r| r.state == "held").then_some(())
                })
                .await;
            let (on_yard, mut in_yard) = channel::<Vec<TimelineItem>>();
            let opened = tokio::time::timeout(IN_TIME, async {
                let yard = piet.open_timeline(&yard, on_yard).await.unwrap();
                wait_for(&mut in_yard, "what was said in the yard", |items| {
                    has_text(items, "the yard is swept")
                })
                .await;
                yard
            })
            .await;
            proxy.remove(slow).await;
            assert!(
                opened.is_ok(),
                "the yard did not open while a page of the kiln ({dir}) was on its way"
            );
        };
        let (paged, ()) = tokio::join!(paging, meanwhile);
        paged.unwrap();
        wait_for(&mut items, "the page, once it came", |items| {
            has_text(items, wanted)
        })
        .await;
    }
    // Each of them once, in the order they were said in.
    let all: Vec<String> = items
        .borrow()
        .iter()
        .filter_map(|item| text_of(item).map(ToOwned::to_owned))
        .collect();
    let expected: Vec<String> = (0..60).map(|n| format!("firing {n}")).collect();
    assert_eq!(all, expected);
}

/// A pinned message that this device holds from before a gap in what sync brought is listed as
/// the server has it: one deleted in the gap is not listed any more, and one corrected in it
/// says its new words. What the device stored of them is as they were, and no answer of the
/// sync will tell it better. The server is asked once for it, not at each look.
#[tokio::test(flavor = "multi_thread")]
async fn a_pin_deleted_or_corrected_in_a_gap_of_the_sync_is_listed_as_it_is() {
    use reqwest::Method;
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let name = format!("gwen{}", common::run());
    register(&lab, &name, "gwen-secret-1").await;
    let proxy = Proxy::start(&lab);
    let (gwen, _gwen_sub, mut rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "gwen-secret-1").await;
    let access = token(&gwen);
    let room = gwen
        .create_room(Some("Kiln codes"), &[], false, None)
        .await
        .unwrap();
    let mut ids = Vec::new();
    for text in ["the code is 4711", "firing on Monday", "the lid stays shut"] {
        ids.push(say(&gwen, &room, text).await);
        // (Each for itself: the list's sync brings one event of a room at a time.)
        wait_for(&mut rooms, text, |rooms| latest_is(rooms, &room, text)).await;
    }
    let pins = format!("rooms/{room}/state/m.room.pinned_events/");
    api(&lab, &access, Method::PUT, &pins, json!({ "pinned": ids })).await;
    let said = async || -> Vec<Option<String>> {
        let listed = gwen.pins(&room).await.unwrap().messages;
        listed.into_iter().map(|pin| pin.text).collect()
    };
    let words = |all: &[&str]| {
        all.iter()
            .map(|t| Some((*t).to_owned()))
            .collect::<Vec<_>>()
    };
    let before = words(&["the lid stays shut", "firing on Monday", "the code is 4711"]);
    let deadline = std::time::Instant::now() + common::TIMEOUT;
    while said().await != before {
        assert!(std::time::Instant::now() < deadline, "{:?}", said().await);
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    // The sync waits, and meanwhile more happens than its next answer brings.
    let nudge = async {
        say(&gwen, &room, "the kiln warms up").await;
    };
    let waiting = hold_the_list(&proxy, &gwen, nudge).await;
    let gone = format!("rooms/{room}/redact/{}/gone", ids[0]);
    api(&lab, &access, Method::PUT, &gone, json!({})).await;
    let correction = json!({
        "msgtype": "m.text", "body": "* firing on Tuesday",
        "m.new_content": { "msgtype": "m.text", "body": "firing on Tuesday" },
        "m.relates_to": { "rel_type": "m.replace", "event_id": ids[1] },
    });
    let corrected = format!("rooms/{room}/send/m.room.message/corrected");
    api(&lab, &access, Method::PUT, &corrected, correction).await;
    for n in 0..30 {
        let path = format!("rooms/{room}/send/m.room.message/since{n}");
        let body = json!({ "msgtype": "m.text", "body": format!("shelf {n}") });
        api(&lab, &access, Method::PUT, &path, body).await;
    }
    proxy.remove(waiting).await;
    wait_for(&mut rooms, "the latest, after the gap", |rooms| {
        latest_is(rooms, &room, "shelf 29")
    })
    .await;

    let after = words(&["the lid stays shut", "firing on Tuesday"]);
    assert_eq!(said().await, after);
    // Asked once: the next look goes by that, with what sync brings.
    let events = json!({ "method": "GET", "path": "/rooms/[^/]+/event/", "token": access });
    let asked = proxy.log(&events).await.len();
    assert_eq!(said().await, after);
    assert_eq!(proxy.log(&events).await.len(), asked);
    let gone = format!("rooms/{room}/redact/{}/gone-too", ids[2]);
    api(&lab, &access, Method::PUT, &gone, json!({})).await;
    let after = words(&["firing on Tuesday"]);
    let deadline = std::time::Instant::now() + common::TIMEOUT;
    while said().await != after {
        assert!(std::time::Instant::now() < deadline, "{:?}", said().await);
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(proxy.log(&events).await.len(), asked);
}

/// Two people verify each other in a conversation without encryption, and share no other room.
/// Each is then verified in the other's view of it: the SDK asks for the keys of those one
/// shares an encrypted room with, and nobody else's, so that for these two nothing changed. And
/// what the conversation, the list and a notification say of the request is that it is one.
#[tokio::test(flavor = "multi_thread")]
async fn two_who_share_no_encrypted_room_see_each_other_verified() {
    use reqwest::Method;
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (ursa_name, vito_name) = (format!("ursa{run}"), format!("vito{run}"));
    let ursa_id = register(&lab, &ursa_name, "ursa-secret-1").await;
    let vito_id = register(&lab, &vito_name, "vito-secret-1").await;
    let (ursa, _ursa_sub, mut ursa_rooms) =
        syncing(&store, &lab, &ursa_name, "ursa-secret-1").await;
    let (vito, _vito_sub, mut vito_rooms) =
        syncing(&store, &lab, &vito_name, "vito-secret-1").await;
    for app in [&ursa, &vito] {
        let (_sub, mut state) = security(app);
        wait_for(&mut state, "the device trusted", is_trusted).await;
    }
    let (_ursa_stage_sub, mut ursa_stage) = verification(&ursa);
    let (_vito_stage_sub, mut vito_stage) = verification(&vito);

    let access = token(&ursa);
    let made = json!({ "preset": "trusted_private_chat", "is_direct": true, "invite": [vito_id] });
    let room = api(&lab, &access, Method::POST, "createRoom", made).await["room_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let direct = format!("user/{ursa_id}/account_data/m.direct");
    let these = json!({ vito_id.as_str(): [room] });
    api(&lab, &access, Method::PUT, &direct, these).await;
    wait_for(&mut vito_rooms, "the invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    vito.join_room(&room).await.unwrap();
    wait_for(&mut ursa_rooms, "the conversation of two", |rooms| {
        find(rooms, &room).filter(|room| room.is_direct).map(|_| ())
    })
    .await;
    let (on_ursa, mut at_ursa) = channel::<Option<smaltino_core::RoomDetails>>();
    let _ursa_details = ursa
        .subscribe_room_details(&room, Box::new(move |d| on_ursa(Some(d))))
        .unwrap();
    let (on_vito, mut at_vito) = channel::<Option<smaltino_core::RoomDetails>>();
    let _vito_details = vito
        .subscribe_room_details(&room, Box::new(move |d| on_vito(Some(d))))
        .unwrap();
    let is = |details: &Option<smaltino_core::RoomDetails>, who: &UserId, verified: bool| {
        let member = details
            .as_ref()?
            .members
            .iter()
            .find(|m| m.user_id == who.as_str())?;
        (member.verified == Some(verified)).then_some(())
    };
    wait_for(&mut at_ursa, "vito, not verified", |d| {
        is(d, &vito_id, false)
    })
    .await;
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let _timeline = vito.open_timeline(&room, on_items).await.unwrap();

    ursa.request_verification_of_person(vito_id.as_str())
        .await
        .unwrap();
    let asked_by = wait_for(&mut items, "the request in the conversation", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                body: EventBody::VerificationRequest,
                sender,
                ..
            } => Some(sender.clone()),
            _ => None,
        })
    })
    .await;
    assert_eq!(asked_by, ursa_id.as_str());
    wait_for(&mut vito_rooms, "the request in the list", |rooms| {
        latest_is(rooms, &room, "Verification request")
    })
    .await;
    accept_until_comparing(&vito, &mut vito_stage, &mut ursa_stage).await;
    ursa.confirm_verification().await.unwrap();
    vito.confirm_verification().await.unwrap();
    for stage in [&mut ursa_stage, &mut vito_stage] {
        wait_for(stage, "done", |stage| {
            (*stage == Verification::Done).then_some(())
        })
        .await;
    }
    wait_for(&mut at_ursa, "vito, verified", |d| is(d, &vito_id, true)).await;
    wait_for(&mut at_vito, "ursa, verified", |d| is(d, &ursa_id, true)).await;
}

/// Sends `text` to a room as an answer to a message, without the app's own way of sending, and
/// what its quote says in the conversation is told by [`quoted`].
async fn answer(lab: &str, access: &str, room: &str, to: &str, text: &str) {
    let path = format!(
        "rooms/{room}/send/m.room.message/{}",
        text.replace(' ', "-")
    );
    let body = json!({
        "msgtype": "m.text", "body": text,
        "m.relates_to": { "m.in_reply_to": { "event_id": to } },
    });
    api(lab, access, reqwest::Method::PUT, &path, body).await;
}

/// Corrects a message of the user's own, without the app: what the app does with it is seen.
async fn correct(lab: &str, access: &str, room: &str, id: &str, text: &str) {
    let path = format!(
        "rooms/{room}/send/m.room.message/{}",
        text.replace(' ', "-")
    );
    let body = json!({
        "msgtype": "m.text", "body": format!("* {text}"),
        "m.new_content": { "msgtype": "m.text", "body": text },
        "m.relates_to": { "rel_type": "m.replace", "event_id": id },
    });
    api(lab, access, reqwest::Method::PUT, &path, body).await;
}

/// The words of the message that the answer `text` quotes; `None` until that is there.
fn quoted(items: &[TimelineItem], text: &str) -> Option<String> {
    items.iter().find_map(|item| match item {
        TimelineItem::Event {
            reply_to: Some(quoted),
            ..
        } if text_of(item) == Some(text) => quoted.text.clone(),
        _ => None,
    })
}

/// A message whose formatting is without end is shown in its plain words, in the list and in the
/// conversation, also where it comes as a correction, and what comes after it is shown too. (To
/// take fifteen thousand elements inside each other apart, the app ran out of stack; to hold
/// formatting that every paragraph repeats, out of memory.)
#[tokio::test(flavor = "multi_thread")]
async fn a_message_formatted_without_end_is_shown_in_plain_words() {
    use reqwest::Method;
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let name = format!("deep{}", common::run());
    register(&lab, &name, "deep-secret-1").await;
    let (deep, _sub, mut rooms) = syncing(&store_in(&dir), &lab, &name, "deep-secret-1").await;
    let access = token(&deep);
    let room = deep
        .create_room(Some("Kiln depths"), &[], false, None)
        .await
        .unwrap();
    let first = say(&deep, &room, "a crack in the lid").await;
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let _timeline = deep.open_timeline(&room, on_items).await.unwrap();

    let nested = "<b>".repeat(15_000);
    let formatting: Vec<_> = (0..400).map(|n| format!("<i a={n}>")).collect();
    let repeated = format!("<p>{}{}", formatting.concat(), "<p>x".repeat(5_000));
    let said = |text: &str, html: &str| {
        json!({
            "msgtype": "m.text", "body": text,
            "format": "org.matrix.custom.html", "formatted_body": html,
        })
    };
    let mut corrected = said("* a crack in the wall", "");
    corrected["m.new_content"] = said("a crack in the wall", &nested);
    corrected["m.relates_to"] = json!({ "rel_type": "m.replace", "event_id": first });
    for (n, (text, content)) in [
        ("so deep a kiln", said("so deep a kiln", &nested)),
        ("so wide a kiln", said("so wide a kiln", &repeated)),
        ("a crack in the wall", corrected),
        ("a kiln", said("a kiln", "a <b>kiln</b>")),
    ]
    .into_iter()
    .enumerate()
    {
        let path = format!("rooms/{room}/send/m.room.message/depth{n}");
        api(&lab, &access, Method::PUT, &path, content).await;
        let formatted = (text == "a kiln").then_some("a <b>kiln</b>");
        wait_for(&mut items, text, |items| {
            items.iter().find_map(|item| match item {
                TimelineItem::Event {
                    body:
                        EventBody::Text {
                            text: said, html, ..
                        },
                    ..
                } if said == text => (html.as_deref() == formatted).then_some(()),
                _ => None,
            })
        })
        .await;
        if n != 2 {
            wait_for(&mut rooms, text, |rooms| latest_is(rooms, &room, text)).await;
        }
    }
}

/// An answer quotes the message as it is now, where the conversation does not show that message
/// itself: with the words of its last correction, and none of one that was deleted, also when
/// either was done in a gap of what sync brought, which this device knows nothing of. And it
/// goes along with a correction made while the conversation is open. (It quoted what was first
/// written, for as long as nobody scrolled up to the message.)
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_quotes_what_the_message_says_now() {
    use reqwest::Method;
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let name = format!("quin{}", common::run());
    register(&lab, &name, "quin-secret-1").await;
    let proxy = Proxy::start(&lab);
    let (quin, _quin_sub, mut rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "quin-secret-1").await;
    let access = token(&quin);
    let room = quin
        .create_room(Some("Kiln codes"), &[], false, None)
        .await
        .unwrap();
    let mut ids = Vec::new();
    for text in [
        "the code is 4711",
        "firing on Monday",
        "the lid stays shut",
        "plain clay",
    ] {
        ids.push(say(&quin, &room, text).await);
        // (Each for itself: the list's sync brings one event of a room at a time.)
        wait_for(&mut rooms, text, |rooms| latest_is(rooms, &room, text)).await;
    }

    // The sync waits, and meanwhile more happens than its next answer brings.
    let nudge = async {
        say(&quin, &room, "the kiln warms up").await;
    };
    let waiting = hold_the_list(&proxy, &quin, nudge).await;
    let gone = format!("rooms/{room}/redact/{}/gone", ids[0]);
    api(&lab, &access, Method::PUT, &gone, json!({})).await;
    correct(&lab, &access, &room, &ids[1], "firing on Tuesday").await;
    for n in 0..30 {
        let path = format!("rooms/{room}/send/m.room.message/since{n}");
        let body = json!({ "msgtype": "m.text", "body": format!("shelf {n}") });
        api(&lab, &access, Method::PUT, &path, body).await;
    }
    let answers = ["to the code", "to the day", "to the lid", "to the clay"];
    for (id, text) in ids.iter().zip(answers) {
        answer(&lab, &access, &room, id, text).await;
    }
    proxy.remove(waiting).await;
    wait_for(&mut rooms, "the latest, after the gap", |rooms| {
        latest_is(rooms, &room, "to the clay")
    })
    .await;

    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let _timeline = quin.open_timeline(&room, on_items).await.unwrap();
    let said = wait_for(&mut items, "what each answers", |items| {
        answers
            .iter()
            .map(|text| quoted(items, text))
            .collect::<Option<Vec<_>>>()
    })
    .await;
    assert_eq!(has_text(&items.borrow(), "plain clay"), None);
    assert_eq!(
        said,
        [
            "Message deleted",
            "firing on Tuesday",
            "the lid stays shut",
            "plain clay"
        ]
    );

    // Changed while the conversation is open, without that message in it.
    correct(&lab, &access, &room, &ids[3], "porcelain").await;
    wait_for(&mut items, "the correction, in the quote", |items| {
        (quoted(items, "to the clay")? == "porcelain").then_some(())
    })
    .await;
    let gone = format!("rooms/{room}/redact/{}/gone-too", ids[2]);
    api(&lab, &access, Method::PUT, &gone, json!({})).await;
    wait_for(&mut items, "the deletion, in the quote", |items| {
        (quoted(items, "to the lid")? == "Message deleted").then_some(())
    })
    .await;
    assert_eq!(has_text(&items.borrow(), "plain clay"), None);
}

/// Where this device holds all that was said since the message, an answer quotes the message
/// as it is now without asking the server for it.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_quotes_a_corrected_message_that_this_device_holds_without_asking() {
    use reqwest::Method;
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let name = format!("rozemarijn{}", common::run());
    register(&lab, &name, "rosa-secret-1").await;
    let proxy = Proxy::start(&lab);
    let (rosa, _rosa_sub, mut rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "rosa-secret-1").await;
    let access = token(&rosa);
    let room = rosa
        .create_room(Some("Kiln log"), &[], false, None)
        .await
        .unwrap();
    wait_for(&mut rooms, "the room", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    // Open, all that is said is brought, a few at a time. More than the SDK keeps in one part.
    let (on_items, mut items) = collecting::<Vec<TimelineItem>>();
    let open = rosa.open_timeline(&room, on_items).await.unwrap();
    let id = say(&rosa, &room, "firing on Monday").await;
    correct(&lab, &access, &room, &id, "firing on Tuesday").await;
    for n in 0..150 {
        let path = format!("rooms/{room}/send/m.room.message/since{n}");
        let text = format!("shelf {n}");
        let body = json!({ "msgtype": "m.text", "body": text });
        api(&lab, &access, Method::PUT, &path, body).await;
        if n % 10 == 9 {
            wait_for(&mut items, &text, |all| has_text(&latest(all), &text)).await;
        }
    }
    drop(open);
    answer(&lab, &access, &room, &id, "to the day").await;
    wait_for(&mut rooms, "the answer", |rooms| {
        latest_is(rooms, &room, "to the day")
    })
    .await;

    // Opened again, it begins with the last part. (The SDK lets go of the others once nobody
    // looks at the room any more: a moment later.)
    let started = std::time::Instant::now();
    let (_timeline, mut items) = loop {
        let (on_items, mut items) = channel::<Vec<TimelineItem>>();
        let timeline = rosa.open_timeline(&room, on_items).await.unwrap();
        wait_for(&mut items, "the answer", |items| {
            has_text(items, "to the day")
        })
        .await;
        if has_text(&items.borrow(), "shelf 0").is_none() {
            break (timeline, items);
        }
        assert!(
            started.elapsed() < TIMEOUT,
            "all of it stays in the conversation"
        );
        drop(timeline);
        tokio::time::sleep(Duration::from_millis(500)).await;
    };
    let said = wait_for(&mut items, "what it answers", |items| {
        quoted(items, "to the day")
    })
    .await;
    assert_eq!(has_text(&items.borrow(), "shelf 0"), None);
    assert_eq!(said, "firing on Tuesday");
    let events = json!({ "method": "GET", "path": "/rooms/[^/]+/event/", "token": access });
    assert_eq!(proxy.log(&events).await.len(), 0, "the server was asked");
}

/// A new encrypted room of `app`'s, called `name`, with its conversation open.
async fn open_new_encrypted_room(
    app: &App,
    rooms: &mut watch::Receiver<Vec<RoomSummary>>,
    name: &str,
) -> (
    String,
    Arc<TimelineHandle>,
    watch::Receiver<Vec<TimelineItem>>,
) {
    let room = app.create_room(Some(name), &[], true, None).await.unwrap();
    wait_for(rooms, "the room, encrypted", |rooms| {
        find(rooms, &room).filter(|r| r.is_encrypted).map(|_| ())
    })
    .await;
    let (on_items, items) = channel::<Vec<TimelineItem>>();
    let timeline = Arc::new(app.open_timeline(&room, on_items).await.unwrap());
    (room, timeline, items)
}

/// The messages `written` in `room` in the order in which the server holds them, once all
/// of them are sent: their event IDs as the timeline (`items`) has them, their order as
/// `/messages` gives it, asked until all are there (Synapse may leave one just sent out of
/// it for a moment).
async fn in_the_servers_order<'a>(
    lab: &str,
    token: &str,
    room: &str,
    items: &mut watch::Receiver<Vec<TimelineItem>>,
    written: &[&'a str],
) -> Vec<&'a str> {
    let ids = wait_for(items, "all of them sent", |items| {
        written
            .iter()
            .map(|said| sent_as(items, said))
            .collect::<Option<Vec<_>>>()
    })
    .await;
    let http = reqwest::Client::new();
    let started = std::time::Instant::now();
    let held = loop {
        let history: serde_json::Value = http
            .get(format!(
                "{lab}/_matrix/client/v3/rooms/{room}/messages?dir=f&limit=100"
            ))
            .bearer_auth(token)
            .send()
            .await
            .expect("lab server reachable")
            .json()
            .await
            .expect("a JSON response");
        let held: Vec<String> = history["chunk"]
            .as_array()
            .expect("events")
            .iter()
            .filter(|event| event["type"] == "m.room.encrypted")
            .filter_map(|event| event["event_id"].as_str().map(str::to_owned))
            .collect();
        if ids.iter().all(|id| held.contains(id)) {
            break held;
        }
        assert!(
            started.elapsed() < TIMEOUT,
            "the server never held all of {ids:?}, only {held:?}"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    held.iter()
        .filter_map(|id| ids.iter().position(|sent| sent == id).map(|n| written[n]))
        .collect()
}

/// The event ID of the message with this text, once it is sent.
fn sent_as(items: &[TimelineItem], wanted: &str) -> Option<String> {
    items.iter().find_map(|item| match item {
        TimelineItem::Event {
            event_id: Some(event_id),
            ..
        } if text_of(item) == Some(wanted) => Some(event_id.clone()),
        _ => None,
    })
}

/// Messages sent one right after another go out in the order in which they were sent,
/// though the first has more to do before it is queued: right after a room was made it
/// asks the server who is in it (who is to have the room's keys), and the others need
/// not. The apps send each message on its own, without waiting for the one before; in
/// Google's Chrome on the Mac two sent 8 ms apart reached the room the other way round.
/// Here the server's answer about the members is held back until the others were sent,
/// which makes that certain. A message in another room meanwhile waits for nothing of
/// this room's.
#[tokio::test(flavor = "multi_thread")]
async fn messages_sent_one_right_after_another_go_out_in_that_order() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let name = format!("ola{}", common::run());
    register(&lab, &name, "ola-secret-1").await;
    let (ola, _ola_sub, mut ola_rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "ola-secret-1").await;

    // A room where Ola has written before: who is in it is known.
    let (_, studio_timeline, mut studio_items) =
        open_new_encrypted_room(&ola, &mut ola_rooms, "Studio").await;
    studio_timeline.send_text("the kiln is free").await.unwrap();
    wait_for(
        &mut studio_items,
        "the first words in the studio sent",
        |i| is_sent(i, "the kiln is free"),
    )
    .await;

    // From here on the server's answer about who is in a room is held back until the test
    // lets go of it.
    let members = json!({ "method": "GET", "path": "/rooms/[^/]+/members", "token": token(&ola) });
    let held = proxy
        .add(&with(&members, json!({ "action": "hold", "seconds": 60 })))
        .await;
    let (room, timeline, mut items) =
        open_new_encrypted_room(&ola, &mut ola_rooms, "Throwing").await;

    // Each sent on its own, as the apps do, and the studio's after them. (Started in the
    // order in which they were made, as on an app's main thread: tokio's own threads would
    // start them in any order.)
    let written = [
        "wedge the clay",
        "centre it",
        "open it up",
        "pull the walls",
        "trim the foot",
    ];
    let elsewhere = "glaze day on friday";
    let queued = Rc::new(RefCell::new(Vec::new()));
    let sending = tokio::task::LocalSet::new();
    let before_the_answer = sending
        .run_until(async {
            let mut calls = Vec::new();
            for (said, to) in written
                .iter()
                .map(|said| (*said, &timeline))
                .chain([(elsewhere, &studio_timeline)])
            {
                let (to, queued) = (to.clone(), queued.clone());
                calls.push(tokio::task::spawn_local(async move {
                    to.send_text(said).await.unwrap();
                    queued.borrow_mut().push(said);
                }));
            }
            // The members asked for and held, and the studio's queued meanwhile.
            proxy
                .wait_for("the members asked for, and held", &members, |asked| {
                    asked
                        .iter()
                        .any(|passed| passed.rule == Some(held) && passed.state == "held")
                        .then_some(())
                })
                .await;
            let started = std::time::Instant::now();
            while !queued.borrow().contains(&elsewhere) {
                assert!(started.elapsed() < TIMEOUT, "the studio's never queued");
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            // What could go ahead of the new room's first message has had its moment.
            tokio::time::sleep(Duration::from_millis(500)).await;
            let before_the_answer = queued.borrow().clone();
            proxy.remove(held).await;
            for call in calls {
                call.await.unwrap();
            }
            before_the_answer
        })
        .await;
    let queued = queued.borrow().clone();
    eprintln!("queued before the answer about the members: {before_the_answer:?}");
    eprintln!("queued: {queued:?}");

    wait_for(&mut studio_items, "the studio's sent", |i| {
        is_sent(i, elsewhere)
    })
    .await;
    let at_server = in_the_servers_order(&lab, &token(&ola), &room, &mut items, &written).await;
    eprintln!("the server holds: {at_server:?}");
    assert_eq!(at_server, written, "the server's order");
    // The studio's waited for nothing of the other room's; nothing of the new room's went
    // ahead of its first message.
    assert_eq!(
        before_the_answer,
        [elsewhere],
        "queued before the answer about the members"
    );
    assert_eq!(
        queued,
        [&[elsewhere][..], &written[..]].concat(),
        "the order in which they were queued"
    );
}

/// What `items` shows of `written`, in the order in which it shows it (a picture by its
/// caption, else by its file's name), once it shows each of them once. (For a moment a
/// message can be there both as sent and as being sent.)
fn all_shown_of(items: &[TimelineItem], written: &[&str]) -> Option<Vec<String>> {
    let shown = shown_of(items, written);
    let mut each = shown.clone();
    each.sort();
    each.dedup();
    (shown.len() == written.len() && each.len() == written.len()).then_some(shown)
}

/// What `items` shows of `written`, in the order in which it shows it (a picture by its
/// caption, else by its file's name).
fn shown_of(items: &[TimelineItem], written: &[&str]) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| match item {
            TimelineItem::Event {
                body: EventBody::Media { text, filename, .. },
                ..
            } => Some(if text.is_empty() { filename } else { text }.as_str()),
            _ => text_of(item),
        })
        .filter(|said| written.contains(said))
        .map(str::to_owned)
        .collect()
}

/// A message written right after two pictures stays after them when the sync brings the
/// pictures back before the message. The SDK puts each message it sent at the end of the
/// room at once, and once more where the sync brings it; a picture is uploaded first and
/// sent after, so the sync's answer with the pictures can come after the message was put
/// in. The message then stood above the pictures until the sync brought it as well, and for
/// good when the sync never did but in a limited answer, as for a room no longer on screen:
/// opened again, the conversation showed the message above the pictures, on asaroton often
/// (2 December 2026). Our change to matrix-sdk keeps what the send queue put in and the
/// sync has not brought behind what it brings (vendor/README.md).
///
/// Here the message waits at the proxy until the sync's answer with the pictures is made,
/// and that answer waits until the message is in; the answers that would bring the message
/// are held while the conversation is opened again.
#[allow(clippy::too_many_lines)] // one story, told in order
#[tokio::test(flavor = "multi_thread")]
async fn a_message_sent_after_pictures_stays_after_them_before_the_sync_brings_it() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let name = format!("griet{}", common::run());
    register(&lab, &name, "griet-secret-1").await;
    let (griet, _griet_sub, mut griet_rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "griet-secret-1").await;
    let room = griet
        .create_room(Some("Darkroom"), &[], false, None)
        .await
        .unwrap();
    wait_for(&mut griet_rooms, "the room", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = Arc::new(griet.open_timeline(&room, on_items).await.unwrap());
    timeline.send_text("the enlarger is free").await.unwrap();
    wait_for(&mut items, "the first words sent", |i| {
        is_sent(i, "the enlarger is free")
    })
    .await;

    let griet_sync = json!({ "path": SYNC, "body": ROOM_LIST, "token": token(&griet) });
    let message = json!({
        "method": "PUT", "path": r"/send/m\.room\.message/", "token": token(&griet),
        "body": "dry by noon",
    });
    let stalled = proxy
        .add(&with(&message, json!({ "action": "stall" })))
        .await;
    let brings_pictures = with(&griet_sync, json!({ "response": r"print\.png" }));
    let pictures_held = proxy
        .add(&with(
            &brings_pictures,
            json!({ "action": "hold", "times": 1 }),
        ))
        .await;
    let written = ["the negative", "print.png", "dry by noon"];
    let picture = |filename: &str, caption: Option<&str>| Attachment {
        filename: filename.to_owned(),
        mime: "image/png".to_owned(),
        bytes: PICTURE.to_vec(),
        width: Some(64),
        height: Some(48),
        duration: None,
        caption: caption.map(str::to_owned),
        thumbnail: None,
        voice: None,
    };
    // Each sent on its own, as the apps do, in the order in which they were made.
    let sending = tokio::task::LocalSet::new();
    sending
        .run_until(async {
            let calls = [
                tokio::task::spawn_local({
                    let timeline = timeline.clone();
                    let first = picture("negative.png", Some("the negative"));
                    async move { timeline.send_file(first).await }
                }),
                tokio::task::spawn_local({
                    let timeline = timeline.clone();
                    let second = picture("print.png", None);
                    async move { timeline.send_file(second).await }
                }),
                tokio::task::spawn_local({
                    let timeline = timeline.clone();
                    async move { timeline.send_text("dry by noon").await }
                }),
            ];
            for call in calls {
                call.await.unwrap().unwrap();
            }
        })
        .await;
    let queued = wait_for(&mut items, "all three shown", |items| {
        all_shown_of(items, &written)
    })
    .await;
    assert_eq!(queued, written, "as they were queued");

    // The sync's answer with the pictures is made while the message waits, and is kept
    // until the message is sent and put in.
    proxy
        .wait_for(
            "the answer with the pictures, held",
            &brings_pictures,
            |answers| answers.iter().any(|a| a.state == "held").then_some(()),
        )
        .await;
    let brings_message = with(&griet_sync, json!({ "response": "dry by noon" }));
    let message_held = proxy
        .add(&with(&brings_message, json!({ "action": "hold" })))
        .await;
    proxy.remove(stalled).await;
    let sent = wait_for(&mut items, "the message sent", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                event_id: Some(id), ..
            } if text_of(item) == Some("dry by noon") => Some(id.clone()),
            _ => None,
        })
    })
    .await;
    let room_id = <&matrix_sdk::ruma::RoomId>::try_from(room.as_str()).unwrap();
    let (cache, _handles) = griet
        .client()
        .event_cache()
        .unwrap()
        .room(room_id)
        .await
        .unwrap();
    let started = std::time::Instant::now();
    while !cache
        .events()
        .await
        .unwrap()
        .iter()
        .any(|event| event.event_id().is_some_and(|id| id.as_str() == sent))
    {
        assert!(started.elapsed() < TIMEOUT, "the message never put in");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // The pictures come back now, and the answer that brings the message after them is
    // held: the sync has brought the pictures, and not the message.
    proxy.remove(pictures_held).await;
    proxy
        .wait_for(
            "the answer with the message, held",
            &brings_message,
            |answers| answers.iter().any(|a| a.state == "held").then_some(()),
        )
        .await;

    // Opened again, as the device holds the room.
    drop(timeline);
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let _timeline = griet.open_timeline(&room, on_items).await.unwrap();
    let shown = wait_for(&mut items, "all three, opened again", |items| {
        all_shown_of(items, &written)
    })
    .await;
    assert_eq!(
        shown, written,
        "opened again before the sync brought the message"
    );

    // And as the device holds them once the sync has brought it.
    proxy.remove(message_held).await;
    let brought = proxy
        .wait_for("the message brought", &brings_message, |answers| {
            answers.iter().find(|a| a.state == "done").map(|a| a.id)
        })
        .await;
    proxy
        .wait_for(
            "the device done with that answer",
            &with(&griet_sync, json!({ "since": brought })),
            |next| (!next.is_empty()).then_some(()),
        )
        .await;
    let in_the_cache: Vec<String> = cache
        .events()
        .await
        .unwrap()
        .iter()
        .filter_map(|event| {
            let content = event
                .raw()
                .get_field::<serde_json::Value>("content")
                .ok()??;
            let said = content["body"].as_str()?.to_owned();
            written.contains(&said.as_str()).then_some(said)
        })
        .collect();
    assert_eq!(in_the_cache, written, "as the device holds them");
}

/// A message sent from here is never in the conversation twice, sent and still being sent.
/// Once the server has taken it, the SDK's send queue tells the timeline so, and puts the
/// message into the room's cache without waiting for the sync; the timeline hears the two on
/// ways of their own. When the cache's copy came first, the timeline could not tell it for the
/// copy of what it was sending (it carried no transaction ID) and showed both until the other
/// word came: the message twice for a moment in `WebKit`, one run of 84 of a web test, with
/// "Message echo got duplicated, removing the local one" (4 December 2026). Our change to
/// matrix-sdk puts the transaction ID into that copy, as the server puts it into its own for
/// the device that sent it (vendor/README.md). Here the sync's answers that would bring the
/// message are held, so what the cache has of it is the send queue's.
#[tokio::test(flavor = "multi_thread")]
async fn what_the_send_queue_puts_in_the_cache_knows_the_copy_being_sent() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let name = format!("hedda{}", common::run());
    register(&lab, &name, "hedda-secret-1").await;
    let (hedda, _hedda_sub, mut hedda_rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "hedda-secret-1").await;
    let room = hedda
        .create_room(Some("Loom"), &[], false, None)
        .await
        .unwrap();
    wait_for(&mut hedda_rooms, "the room", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = hedda.open_timeline(&room, on_items).await.unwrap();
    let room_id = <&matrix_sdk::ruma::RoomId>::try_from(room.as_str()).unwrap();
    let (cache, _handles) = hedda
        .client()
        .event_cache()
        .unwrap()
        .room(room_id)
        .await
        .unwrap();
    // The send queue puts nothing into a room's cache that holds nothing yet, so the cache
    // holds these first words before the message goes. That the server has taken them says
    // nothing of the cache: with the machine busy the sync's first answer for the room came
    // after both were sent, the send queue put in neither, and the message never came, its
    // answer held (6 runs in 6, 2026-12-12).
    timeline.send_text("the warp is on").await.unwrap();
    wait_for(&mut items, "the first words sent", |i| {
        is_sent(i, "the warp is on")
    })
    .await;
    let started = std::time::Instant::now();
    loop {
        let events = cache.events().await.unwrap();
        let held = events.iter().any(|event| {
            event
                .raw()
                .get_field::<serde_json::Value>("content")
                .ok()
                .flatten()
                .is_some_and(|content| content["body"] == "the warp is on")
        });
        if held {
            break;
        }
        assert!(
            started.elapsed() < TIMEOUT,
            "the first words never in the cache"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let held = proxy
        .add(&json!({
            "path": SYNC, "body": ROOM_LIST, "token": token(&hedda),
            "response": "the weft is blue", "action": "hold",
        }))
        .await;
    timeline.send_text("the weft is blue").await.unwrap();
    let sent = wait_for(&mut items, "the message sent", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                event_id: Some(id), ..
            } if text_of(item) == Some("the weft is blue") => Some(id.clone()),
            _ => None,
        })
    })
    .await;
    let started = std::time::Instant::now();
    let in_the_cache = loop {
        let events = cache.events().await.unwrap();
        if let Some(event) = events
            .iter()
            .find(|event| event.event_id().is_some_and(|id| id.as_str() == sent))
        {
            break event.raw().json().get().to_owned();
        }
        assert!(started.elapsed() < TIMEOUT, "the message never put in");
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    let in_the_cache: serde_json::Value = serde_json::from_str(&in_the_cache).unwrap();
    assert!(
        in_the_cache["unsigned"]["transaction_id"].is_string(),
        "the send queue's copy says which transaction it was sent under: {in_the_cache}"
    );
    proxy.remove(held).await;
}

/// Set in the process of its own that [`a_connection_that_goes_dead_is_left_within_seconds`]
/// runs in: the folder with the certificate of its front.
const FRONT: &str = "SMALTINO_TEST_FRONT";

/// A connection over HTTP/2 goes dead without a word, as one does when a device's network
/// goes (from Wi-Fi to mobile data, airplane mode), and the network is back at once: what
/// is written after, and what someone else writes, gets through within seconds, over a new
/// connection. Everything goes over that one connection, the sync and the sending too.
/// Before the client asked for signs of life on it (`src/http.rs`), each request waited
/// there until its half minute was up, its retries did the same, and so did everything
/// after, until the system gave up on the connection: minutes later
/// (matrix-org/matrix-rust-sdk#7542), and here never.
///
/// The lab server has a front of the test's own before it that speaks HTTP/2
/// (`dead_connection/mod.rs`). The client takes the front's certificate because
/// `SSL_CERT_FILE` names it, which it reads from its environment; so the test runs itself
/// once more, in a process of its own that has that set.
#[tokio::test(flavor = "multi_thread")]
async fn a_connection_that_goes_dead_is_left_within_seconds() {
    let Some(lab) = lab_url() else { return };
    let Some(certificate) = std::env::var_os(FRONT) else {
        let dir = tempfile::tempdir().unwrap();
        let certificate = dead_connection::make_certificate(dir.path());
        let name = "a_connection_that_goes_dead_is_left_within_seconds";
        let ran = std::process::Command::new(std::env::current_exe().unwrap())
            .args([name, "--exact", "--nocapture"])
            .env(FRONT, dir.path())
            .env("SSL_CERT_FILE", certificate)
            .output()
            .expect("the test program to run once more");
        let out = String::from_utf8_lossy(&ran.stdout);
        eprint!("{}", String::from_utf8_lossy(&ran.stderr));
        assert!(
            ran.status.success() && out.contains("1 passed"),
            "in a process of its own: {out}"
        );
        return;
    };
    let front = dead_connection::Front::start(&lab, std::path::Path::new(&certificate)).await;
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    // check-test-names: made in a process of its own (above), with letters of its own.
    let (yara_name, zoe_name) = (format!("yara{run}"), format!("zoe{run}"));
    register(&lab, &yara_name, "yara-secret-1").await;
    let zoe = register(&lab, &zoe_name, "zoe-secret-1").await;
    // Only Yara is behind the front: it is her connection that goes dead. Zoe writes
    // through the plain API.
    let zoe_token = api_login(&lab, &zoe_name, "zoe-secret-1").await;
    let (yara, _yara_sub, mut yara_rooms) =
        syncing(&store, front.url(), &yara_name, "yara-secret-1").await;
    let room = yara
        .create_room(Some("Dead connection"), &[zoe.to_string()], false, None)
        .await
        .unwrap();
    wait_for(&mut yara_rooms, "the room", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    let http = reqwest::Client::new();
    let joined = http
        .post(format!("{lab}/_matrix/client/v3/join/{room}"))
        .bearer_auth(&zoe_token)
        .json(&json!({}))
        .send()
        .await
        .expect("lab server reachable");
    assert!(
        joined.status().is_success(),
        "zoe joins: {}",
        joined.status()
    );
    let (on_items, mut yara_items) = channel::<Vec<TimelineItem>>();
    let yara_timeline = yara.open_timeline(&room, on_items).await.unwrap();
    yara_timeline.send_text("before the change").await.unwrap();
    wait_for(&mut yara_items, "a first message sent", |items| {
        is_sent(items, "before the change")
    })
    .await;

    let connections = front.connections();
    front.network_changes();
    let changed = std::time::Instant::now();
    yara_timeline.send_text("after the change").await.unwrap();
    let said = http
        .put(format!(
            "{lab}/_matrix/client/v3/rooms/{room}/send/m.room.message/after-{run}"
        ))
        .bearer_auth(&zoe_token)
        .json(&json!({ "msgtype": "m.text", "body": "seen after the change" }))
        .send()
        .await
        .expect("lab server reachable");
    assert!(said.status().is_success(), "zoe writes: {}", said.status());
    // Within the half minute a request waits for its answer: one that waited on the dead
    // connection would have taken all of that, and its retry as long again.
    wait_for(
        &mut yara_items,
        "both messages through, after the connection went dead",
        |items| {
            (is_sent(items, "after the change").is_some()
                && has_text(items, "seen after the change").is_some())
            .then_some(())
        },
    )
    .await;
    eprintln!(
        "{:>6} ms  through after the connection went dead, over {} new connection(s)",
        changed.elapsed().as_millis(),
        front.connections() - connections
    );
    assert!(
        front.connections() > connections,
        "the dead connection was not left for a new one"
    );
}

/// How much is heard of `room` at `app`, asked until `check` holds of it: the rules come
/// with sync, in their own time.
async fn until_heard(
    app: &App,
    room: &str,
    what: &str,
    check: impl Fn(Option<Notifying>) -> bool,
) -> Option<Notifying> {
    let started = std::time::Instant::now();
    loop {
        let now = app.tending(room).await.unwrap().notifying;
        if check(now) {
            eprintln!("{:>6} ms  {what}", started.elapsed().as_millis());
            return now;
        }
        assert!(
            started.elapsed() < TIMEOUT,
            "timed out waiting for {what}: {now:?}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// A device that does not know the account's rules for what is heard yet does not say how
/// much is heard of a room: it says that it does not know, and says it once sync has brought
/// them. It said "All messages" for a room muted on another device: until the rules come
/// the SDK reads those a server gives every new account, which hear of everything.
#[tokio::test(flavor = "multi_thread")]
async fn how_much_is_heard_of_a_room_is_not_known_before_the_rules_come() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("rhea{}", common::run());
    register(&lab, &name, "rhea-secret-1").await;
    // Muted on one device, which goes to the server itself.
    let (desk, _desk_sub, mut desk_rooms) = syncing(&store, &lab, &name, "rhea-secret-1").await;
    let room = desk
        .create_room(Some("Glaze tests"), &[], false, None)
        .await
        .unwrap();
    wait_for(&mut desk_rooms, "the room on the desk", |list| {
        find(list, &room).map(|_| ())
    })
    .await;
    desk.set_notifying(&room, Notifying::Mute).await.unwrap();
    until_heard(&desk, &room, "the room muted on the desk", |now| {
        now == Some(Notifying::Mute)
    })
    .await;

    // Another device signs in through the proxy, which keeps the account's rules from it.
    let proxy = Proxy::start(&lab);
    let untold = json!({ "action": "strip", "path": SYNC, "response": BRINGS_RULES, "member": ACCOUNT_DATA });
    let stripping = proxy.add(&untold).await;
    let (tablet, _tablet_sub, mut tablet_rooms) =
        syncing(&store, proxy.url(), &name, "rhea-secret-1").await;
    wait_for(&mut tablet_rooms, "the room on the tablet", |list| {
        find(list, &room).map(|_| ())
    })
    .await;
    proxy
        .wait_for(
            "the account's rules kept from the tablet",
            &json!({ "path": SYNC, "response": BRINGS_RULES, "token": token(&tablet) }),
            |passed| {
                passed
                    .iter()
                    .any(|p| p.fault.as_deref() == Some("strip"))
                    .then_some(())
            },
        )
        .await;
    let (on_hearing, mut hearing) = collecting::<Hearing>();
    let _hearing_sub = tablet.subscribe_hearing(on_hearing).await;
    let kept = tablet.tending(&room).await.unwrap();
    assert_eq!(kept.default_notifying, None);
    assert_eq!(kept.room_notifying, None);
    assert!(tablet.reset_notifying(&room).await.is_err());
    assert_eq!(
        kept.notifying, None,
        "how much is heard of the muted room, said by a device that has not had the account's rules: {kept:?}"
    );

    // The rules let through, and changed on the desk, so that sync brings them anew: the
    // tablet hears of them, and knows then.
    proxy.remove(stripping).await;
    desk.add_keyword("celadon").await.unwrap();
    wait_for(&mut hearing, "the account's rules at the tablet", |all| {
        all.iter()
            .any(|heard| heard.keywords.iter().any(|word| word == "celadon"))
            .then_some(())
    })
    .await;
    let kept = tablet.tending(&room).await.unwrap();
    assert_eq!(kept.default_notifying, Some(Notifying::All));
    assert_eq!(kept.room_notifying, Some(Notifying::Mute));
    assert_eq!(
        kept.notifying,
        Some(Notifying::Mute),
        "how much is heard of the room, once the tablet has the account's rules"
    );
}

/// A choice of how much to hear of a room is made once this device has it back: until sync
/// brings the account's rules with the choice in them, the SDK still goes by the old one
/// (and so do the notifications it lets through). With those rules held back, the choice
/// said it was made all the same, after five seconds, while this device still heard of the
/// room in full; now it says that it has not come back, and the device shows it once it has.
#[tokio::test(flavor = "multi_thread")]
async fn a_choice_of_how_much_to_hear_is_made_once_it_has_come_back() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let name = format!("nell{}", common::run());
    register(&lab, &name, "nell-secret-1").await;
    let (nell, _nell_sub, mut nell_rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "nell-secret-1").await;
    let room = nell
        .create_room(Some("Slip trials"), &[], false, None)
        .await
        .unwrap();
    wait_for(&mut nell_rooms, "the room in the list", |list| {
        find(list, &room).map(|_| ())
    })
    .await;
    until_heard(
        &nell,
        &room,
        "every message heard, as the room came",
        |now| now == Some(Notifying::All),
    )
    .await;
    let (on_hearing, mut hearing) = collecting::<Hearing>();
    let _hearing_sub = nell.subscribe_hearing(on_hearing).await;

    // The sync answers that bring the account's rules are held back from here on.
    let rules_back = json!({ "path": SYNC, "response": BRINGS_RULES, "token": token(&nell) });
    let holding = proxy
        .add(&with(&rules_back, json!({ "action": "hold" })))
        .await;
    let started = std::time::Instant::now();
    let chosen = nell.set_notifying(&room, Notifying::Mute).await;
    eprintln!(
        "{:>6} ms  the choice answered: {chosen:?}",
        started.elapsed().as_millis()
    );
    let now = nell.tending(&room).await.unwrap().notifying;
    assert!(
        proxy
            .log(&rules_back)
            .await
            .iter()
            .any(|p| p.state == "held"),
        "no sync answer with the account's rules was held back"
    );
    assert!(
        chosen.is_err(),
        "the choice said to be made, while this device says {now:?}"
    );
    assert_eq!(
        now,
        Some(Notifying::All),
        "how much is heard, the choice not back"
    );
    // Reset straight after the timeout, before the mute has arrived. Locally
    // the room still follows the default, but the server has a mute to remove.
    let reset = nell.reset_notifying(&room).await;
    assert!(
        matches!(reset, Err(smaltino_core::Error::NotificationsUnknown)),
        "reset with the mute still on its way: {reset:?}"
    );

    // Let through: the choice comes back, and is heard of here.
    let before = hearing.borrow().len();
    proxy.remove(holding).await;
    wait_for(&mut hearing, "the account's rules, come back", |all| {
        (all.len() > before).then_some(())
    })
    .await;
    until_heard(
        &nell,
        &room,
        "the room muted, once the choice is back",
        |now| now == Some(Notifying::Mute),
    )
    .await;

    // A reset must come back through sync too. It must not be reported
    // as complete merely because the server accepted the deletion.
    let holding = proxy
        .add(&with(&rules_back, json!({ "action": "hold" })))
        .await;
    let reset = nell.reset_notifying(&room).await;
    assert!(
        proxy
            .log(&rules_back)
            .await
            .iter()
            .any(|p| p.state == "held")
    );
    assert!(reset.is_err(), "reset answered before sync: {reset:?}");
    let kept = nell.tending(&room).await.unwrap();
    assert_eq!(kept.room_notifying, Some(Notifying::Mute));
    assert_eq!(kept.default_notifying, Some(Notifying::All));
    proxy.remove(holding).await;
    until_heard(&nell, &room, "the default back after reset", |now| {
        now == Some(Notifying::All)
    })
    .await;
    assert_eq!(nell.tending(&room).await.unwrap().room_notifying, None);
}

/// The lookup of one message key in the account's backup,
/// `GET /room_keys/keys/{roomId}/{sessionId}`, as the `path` of a proxy query.
const KEY_LOOKUP: &str = "/room_keys/keys/[^/?]+/[^/?]+";

/// A Megolm session of a device that shares its keys with no one: the account's devices get
/// no key for what it writes, and the backup has none until a test puts it there. What was
/// written before a device was let in, by someone who never shared the history, is like that.
struct Unshared {
    session: GroupSession,
    /// The key from the session's first message on.
    first: SessionKey,
    sender_key: Curve25519PublicKey,
    signing_key: Ed25519PublicKey,
}

impl Unshared {
    fn new() -> Self {
        let session = GroupSession::new(SessionConfig::version_1());
        Self {
            first: session.session_key(),
            session,
            sender_key: Curve25519PublicKey::from(&Curve25519SecretKey::new()),
            signing_key: Ed25519SecretKey::new().public_key(),
        }
    }

    fn id(&self) -> String {
        self.session.session_id()
    }

    /// The content of an `m.room.encrypted` event in `room` that holds `body` as a text.
    fn encrypt(&mut self, room: &str, body: &str) -> serde_json::Value {
        let plain = json!({
            "type": "m.room.message", "room_id": room,
            "content": { "msgtype": "m.text", "body": body },
        });
        json!({
            "algorithm": "m.megolm.v1.aes-sha2",
            "ciphertext": self.session.encrypt(plain.to_string()).to_base64(),
            "sender_key": self.sender_key.to_base64(),
            "device_id": "UNSHARED",
            "session_id": self.id(),
        })
    }

    /// The key, as it goes into the backup whose public key is `backup_key`.
    async fn backed_up(&self, room: &str, backup_key: &str) -> serde_json::Value {
        let exported =
            vodozemac::megolm::InboundGroupSession::new(&self.first, SessionConfig::version_1())
                .export_at_first_known_index();
        let key: ExportedRoomKey = serde_json::from_value(json!({
            "algorithm": "m.megolm.v1.aes-sha2", "room_id": room,
            "sender_key": self.sender_key.to_base64(), "session_id": self.id(),
            "session_key": exported.to_base64(),
            "sender_claimed_keys": { "ed25519": self.signing_key.to_base64() },
        }))
        .unwrap();
        let session = InboundGroupSession::from_export(&key).unwrap();
        let backup_key = MegolmV1BackupKey::from_base64(backup_key).unwrap();
        serde_json::to_value(backup_key.encrypt(session).await.unwrap()).unwrap()
    }

    /// The key as another app may put it into the backup whose public key is `backup_key`,
    /// written out by hand rather than by the SDK: with `chain` as its forwarding chain, or
    /// without one where `chain` is `None`.
    fn backed_up_with_chain(
        &self,
        backup_key: &str,
        chain: Option<serde_json::Value>,
    ) -> serde_json::Value {
        let exported =
            vodozemac::megolm::InboundGroupSession::new(&self.first, SessionConfig::version_1())
                .export_at_first_known_index();
        let mut key = json!({
            "algorithm": "m.megolm.v1.aes-sha2",
            "sender_key": self.sender_key.to_base64(),
            "session_key": exported.to_base64(),
            "sender_claimed_keys": { "ed25519": self.signing_key.to_base64() },
        });
        if let Some(chain) = chain {
            key["forwarding_curve25519_key_chain"] = chain;
        }
        let backup_key = Curve25519PublicKey::from_base64(backup_key).unwrap();
        let sealed = PkEncryption::from_key(backup_key)
            .encrypt(key.to_string().as_bytes())
            .unwrap();
        json!({
            "first_message_index": 0,
            "forwarded_count": 0,
            "is_verified": false,
            "session_data": {
                "ephemeral": sealed.ephemeral_key.to_base64(),
                "ciphertext": vodozemac::base64_encode(&sealed.ciphertext),
                "mac": vodozemac::base64_encode(&sealed.mac),
            },
        })
    }
}

/// Writes `content` into `room` as an encrypted event, through the raw API.
async fn send_encrypted(
    lab: &str,
    token: &str,
    room: &str,
    txn: &str,
    content: &serde_json::Value,
) {
    let sent = reqwest::Client::new()
        .put(format!(
            "{lab}/_matrix/client/v3/rooms/{room}/send/m.room.encrypted/{txn}"
        ))
        .bearer_auth(token)
        .json(content)
        .send()
        .await
        .expect("lab server reachable");
    assert!(
        sent.status().is_success(),
        "an encrypted event: {}",
        sent.status()
    );
}

/// How often each session was looked up in the backup, in the requests `passed`.
fn lookups(passed: &[Passed]) -> std::collections::BTreeMap<String, usize> {
    let mut counted = std::collections::BTreeMap::new();
    for lookup in passed {
        let path = lookup.path.split('?').next().unwrap_or_default();
        let session = path
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .replace("%2B", "+")
            .replace("%2F", "/");
        *counted.entry(session).or_insert(0) += 1;
    }
    counted
}

fn unreadable(items: &[TimelineItem]) -> usize {
    items
        .iter()
        .filter(|i| {
            matches!(
                i,
                TimelineItem::Event {
                    body: EventBody::UnableToDecrypt,
                    ..
                }
            )
        })
        .count()
}

/// Opens `room`, pages back to its start, and waits until `count` messages show that
/// cannot be read.
async fn open_to_the_start(
    app: &App,
    room: &str,
    count: usize,
) -> (TimelineHandle, watch::Receiver<Vec<TimelineItem>>) {
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = app.open_timeline(room, on_items).await.unwrap();
    while !timeline.paginate_backwards(20).await.unwrap() {}
    wait_for(
        &mut items,
        &format!("{count} messages that cannot be read"),
        |items| (unreadable(items) == count).then_some(()),
    )
    .await;
    (timeline, items)
}

/// `reader`, behind `proxy`, signed in with a device that backs up its keys, in an encrypted
/// room with `writer`, who writes there through the raw API with keys shared with no one.
/// Returns the reader's app, what keeps it syncing, the room and the writer's access token.
async fn reader_and_writer(
    lab: &str,
    proxy: &Proxy,
    store: &StoreConfig,
    reader: &str,
    writer: &str,
) -> (App, impl Sized, String, String) {
    let run = common::run();
    let (reader_name, writer_name) = (format!("{reader}{run}"), format!("{writer}{run}"));
    let password = "unshared-secret-1";
    register(lab, &reader_name, password).await;
    let writer_id = register(lab, &writer_name, password).await;
    let writer_token = api_login(lab, &writer_name, password).await;
    let (app, rooms_sub, mut rooms) = syncing(store, proxy.url(), &reader_name, password).await;
    let (security_sub, mut security) = security(&app);
    wait_for(&mut security, "the reader's device backing up", is_trusted).await;
    let room = app
        .create_room(Some("Unshared"), &[writer_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut rooms, "the room, encrypted", |rooms| {
        find(rooms, &room).filter(|r| r.is_encrypted).map(|_| ())
    })
    .await;
    let joined = reqwest::Client::new()
        .post(format!("{lab}/_matrix/client/v3/join/{room}"))
        .bearer_auth(&writer_token)
        .json(&json!({}))
        .send()
        .await
        .expect("lab server reachable");
    assert!(
        joined.status().is_success(),
        "the writer joins: {}",
        joined.status()
    );
    (app, (rooms_sub, rooms, security_sub), room, writer_token)
}

/// A message whose key the device never got, and the backup lacks too, is looked up in the
/// backup when it cannot be read, and the server answers 404. The SDK remembered that answer
/// for a minute, and only while the app ran: every start of the app, and every opening of the
/// conversation a minute later, asked for every such key again, in bursts of a hundred and
/// more a minute at the production server (2 December 2026). Each key is asked for once:
/// opening the conversation again, or starting the app again, asks for none of them again.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_key_the_backup_lacks_is_asked_for_once() {
    const SESSIONS: usize = 6;
    const EACH: usize = 3;
    // An answer to a lookup comes a tenth of a second after the message showed, at least
    // (the SDK waits that long for the key to come by itself).
    const QUIET: Duration = Duration::from_secs(3);
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let (lies, lies_subs, room, kees_token) =
        reader_and_writer(&lab, &proxy, &store, "lies", "kees").await;
    let mut sessions: Vec<Unshared> = (0..SESSIONS).map(|_| Unshared::new()).collect();
    for (n, session) in sessions.iter_mut().enumerate() {
        for m in 0..EACH {
            let content = session.encrypt(&room, &format!("unshared {n}.{m}"));
            send_encrypted(&lab, &kees_token, &room, &format!("u{n}-{m}"), &content).await;
        }
    }
    let ours = json!({ "method": "GET", "path": KEY_LOOKUP, "token": token(&lies) });

    // The conversation opened: each key is looked up, and the backup does not have it.
    let (timeline, _items) = open_to_the_start(&lies, &room, SESSIONS * EACH).await;
    proxy
        .wait_for("a lookup of each key", &ours, |passed| {
            (lookups(passed).len() >= SESSIONS).then_some(())
        })
        .await;
    let asked = std::time::Instant::now();
    tokio::time::sleep(QUIET).await;
    // (Once the proxy has noted each answer: one that came at the end of the quiet time
    // would show no status yet.)
    let passed = proxy.log_settled(&ours).await;
    assert!(
        passed.iter().all(|p| p.status == Some(404)),
        "the backup had a key it was not given: {passed:#?}"
    );
    let first = lookups(&passed);
    eprintln!("          opened: {} lookups, {first:?}", passed.len());
    for session in &sessions {
        assert_eq!(
            first.get(&session.id()),
            Some(&1),
            "a key looked up other than once, on opening: {first:?}"
        );
    }

    // Opened again, and paged back again.
    drop(timeline);
    let (timeline, _items) = open_to_the_start(&lies, &room, SESSIONS * EACH).await;
    tokio::time::sleep(QUIET).await;
    let passed = proxy.log(&ours).await;
    eprintln!(
        "   opened again: {} lookups, {:?}",
        passed.len(),
        lookups(&passed)
    );
    assert_eq!(
        lookups(&passed),
        first,
        "opened again, the conversation asked the backup again"
    );

    // Kees writes with a new key, and the app starts again: the new key is looked up, the
    // old ones are not.
    let mut new = Unshared::new();
    let content = new.encrypt(&room, "unshared, after the start");
    send_encrypted(&lab, &kees_token, &room, "u-new", &content).await;
    let session = lies.session().clone();
    drop(timeline);
    drop(lies_subs);
    // (Put away, so that nothing of it writes to the store once the app restored on it has
    // loaded from there: one app on a store at a time, docs/ARCHITECTURE.md.)
    lies.put_away().await.unwrap();
    drop(lies);
    let lies = App::restore(session, None).await.unwrap();
    lies.start_sync().await;
    let (_timeline, _items) = open_to_the_start(&lies, &room, SESSIONS * EACH + 1).await;
    proxy
        .wait_for("a lookup of the new key", &ours, |passed| {
            lookups(passed).contains_key(&new.id()).then_some(())
        })
        .await;
    tokio::time::sleep(QUIET).await;
    let passed = proxy.log(&ours).await;
    let all = lookups(&passed);
    eprintln!("after the start: {} lookups, {all:?}", passed.len());
    assert_eq!(
        all.get(&new.id()),
        Some(&1),
        "the new key, looked up: {all:?}"
    );
    // (A key that is not in the backup is asked for again a minute later at the soonest:
    // later, the older the message.)
    if asked.elapsed() < Duration::from_secs(60) {
        for session in &sessions {
            assert_eq!(
                all.get(&session.id()),
                Some(&1),
                "after a new start, a key the backup lacked was asked for again: {all:?}"
            );
        }
    } else {
        eprintln!("(slow: more than a minute since the first lookups; not counted again)");
    }
}

/// A key the backup did not have when the device asked may come there later: from another
/// device of the account that had not uploaded it yet. It is not asked for again at once, and
/// is found when the conversation is opened once the wait is over (a minute, for a message
/// as new as this one).
#[tokio::test(flavor = "multi_thread")]
async fn a_key_put_in_the_backup_later_is_still_found() {
    const QUIET: Duration = Duration::from_secs(3);
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let (noor, _noor_subs, room, sjef_token) =
        reader_and_writer(&lab, &proxy, &store, "noor", "sjef").await;
    let mut unshared = Unshared::new();
    for n in 0..2 {
        let content = unshared.encrypt(&room, &format!("unshared {n}"));
        send_encrypted(&lab, &sjef_token, &room, &format!("u{n}"), &content).await;
    }
    let ours = json!({ "method": "GET", "path": KEY_LOOKUP, "token": token(&noor) });
    let (timeline, _items) = open_to_the_start(&noor, &room, 2).await;
    proxy
        .wait_for("the key looked up, and not there", &ours, |passed| {
            passed
                .iter()
                .any(|p| p.state == "done" && p.status == Some(404))
                .then_some(())
        })
        .await;
    let missing = std::time::Instant::now();

    // The key goes into the backup, as another device of Noor's would put it there.
    let http = reqwest::Client::new();
    let backup: serde_json::Value = http
        .get(format!("{lab}/_matrix/client/v3/room_keys/version"))
        .bearer_auth(token(&noor))
        .send()
        .await
        .expect("lab server reachable")
        .json()
        .await
        .expect("a JSON response");
    let version = backup["version"].as_str().expect("a backup version");
    let public_key = backup["auth_data"]["public_key"]
        .as_str()
        .expect("the backup's public key");
    let put = http
        .put(format!(
            "{lab}/_matrix/client/v3/room_keys/keys/{room}/{}?version={version}",
            unshared.id().replace('+', "%2B").replace('/', "%2F")
        ))
        .bearer_auth(token(&noor))
        .json(&unshared.backed_up(&room, public_key).await)
        .send()
        .await
        .expect("lab server reachable");
    assert!(
        put.status().is_success(),
        "the key put in the backup: {}",
        put.status()
    );

    // Opened again at once: the backup is not asked again yet.
    drop(timeline);
    let (timeline, _items) = open_to_the_start(&noor, &room, 2).await;
    tokio::time::sleep(QUIET).await;
    let passed = proxy.log(&ours).await;
    if missing.elapsed() < Duration::from_secs(60) {
        assert_eq!(passed.len(), 1, "asked again at once: {passed:#?}");
    }

    // Opened once the wait is over: the key is found, and the messages read.
    drop(timeline);
    let wait = Duration::from_secs(62).saturating_sub(missing.elapsed());
    eprintln!("waiting {} s", wait.as_secs());
    tokio::time::sleep(wait).await;
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = noor.open_timeline(&room, on_items).await.unwrap();
    while !timeline.paginate_backwards(20).await.unwrap() {}
    wait_for(&mut items, "the messages read", |items| {
        has_text(items, "unshared 0").and(has_text(items, "unshared 1"))
    })
    .await;
    // (The last lookup's answer brought the key the messages were read with: read once the
    // proxy has noted it, which it does after the app has it.)
    let passed = proxy.log_settled(&ours).await;
    eprintln!(
        "lookups: {:?}",
        passed.iter().map(|p| p.status).collect::<Vec<_>>()
    );
    assert_eq!(
        passed.last().and_then(|p| p.status),
        Some(200),
        "the key, found: {passed:#?}"
    );
}

/// Backups hold keys that other apps wrote, not always as the spec has them: mautrix-go
/// (Beeper, gomuks) wrote `null` for the forwarding chain of a key that was never forwarded,
/// and the SDK refused such a key, so that what it opened stayed unreadable on a device that
/// recovered (matrix-org/matrix-rust-sdk#7629; our change to the SDK is in vendor/README.md).
/// A new device recovers from a backup with a key of each kind of chain, left out, null,
/// empty and with a key, and reads each message; a key whose chain holds something that is
/// not a key is still refused.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn keys_that_other_apps_backed_up_are_read_after_recovery() {
    // The kinds of chain, and whether a key with it is taken.
    let a_key = Curve25519PublicKey::from(&Curve25519SecretKey::new()).to_base64();
    let chains = [
        ("left out", None, true),
        ("null", Some(serde_json::Value::Null), true),
        ("empty", Some(json!([])), true),
        ("with a key", Some(json!([a_key])), true),
        ("with a word", Some(json!(["not a key"])), false),
    ];
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (name, writer_name) = (format!("roos{run}"), format!("bram{run}"));
    let password = "backup-forms-1";
    register(&lab, &name, password).await;
    let writer_id = register(&lab, &writer_name, password).await;
    let writer_token = api_login(&lab, &writer_name, password).await;

    // Roos's first device, with recovery on, in an encrypted room where Bram writes through
    // the raw API with keys shared with no one.
    let (first, _first_sub, mut first_rooms) = syncing(&store, &lab, &name, password).await;
    let (_first_security_sub, mut first_security) = security(&first);
    wait_for(&mut first_security, "the first device verified", |s| {
        s.as_ref()
            .filter(|s| s.device == DeviceTrust::Verified)
            .map(|_| ())
    })
    .await;
    let recovery_key = first.new_recovery_key().await.unwrap();
    wait_for(
        &mut first_security,
        "recovery on and keys being backed up",
        |s| {
            s.as_ref()
                .filter(|s| s.recovery == RecoveryStatus::Enabled && s.backing_up)
                .map(|_| ())
        },
    )
    .await;
    let room = first
        .create_room(Some("Elsewhere"), &[writer_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut first_rooms, "the room, encrypted", |rooms| {
        find(rooms, &room).filter(|r| r.is_encrypted).map(|_| ())
    })
    .await;
    let http = reqwest::Client::new();
    let joined = http
        .post(format!("{lab}/_matrix/client/v3/join/{room}"))
        .bearer_auth(&writer_token)
        .json(&json!({}))
        .send()
        .await
        .expect("lab server reachable");
    assert!(
        joined.status().is_success(),
        "the writer joins: {}",
        joined.status()
    );

    // A message for each kind of chain, its key put in the backup as another app wrote it.
    let backup: serde_json::Value = http
        .get(format!("{lab}/_matrix/client/v3/room_keys/version"))
        .bearer_auth(token(&first))
        .send()
        .await
        .expect("lab server reachable")
        .json()
        .await
        .expect("a JSON response");
    let version = backup["version"].as_str().expect("a backup version");
    let public_key = backup["auth_data"]["public_key"]
        .as_str()
        .expect("the backup's public key");
    for (n, (kind, chain, _)) in chains.iter().enumerate() {
        let mut unshared = Unshared::new();
        let content = unshared.encrypt(&room, &format!("chain {kind}"));
        send_encrypted(&lab, &writer_token, &room, &format!("chain{n}"), &content).await;
        let put = http
            .put(format!(
                "{lab}/_matrix/client/v3/room_keys/keys/{room}/{}?version={version}",
                unshared.id().replace('+', "%2B").replace('/', "%2F")
            ))
            .bearer_auth(token(&first))
            .json(&unshared.backed_up_with_chain(public_key, chain.clone()))
            .send()
            .await
            .expect("lab server reachable");
        assert!(
            put.status().is_success(),
            "the key with a chain {kind}, put in the backup: {}",
            put.status()
        );
    }

    // A new device of Roos's recovers with the key, and opens the room.
    let (second, _second_sub, mut second_rooms) = syncing(&store, &lab, &name, password).await;
    let (_second_security_sub, mut second_security) = security(&second);
    wait_for(
        &mut second_security,
        "the new device unverified, recovery incomplete",
        |s| {
            s.as_ref()
                .filter(|s| {
                    s.device == DeviceTrust::Unverified && s.recovery == RecoveryStatus::Incomplete
                })
                .map(|_| ())
        },
    )
    .await;
    second.recover(&recovery_key).await.unwrap();
    wait_for(
        &mut second_security,
        "the new device verified and backing up",
        |s| {
            s.as_ref()
                .filter(|s| {
                    s.device == DeviceTrust::Verified
                        && s.recovery == RecoveryStatus::Enabled
                        && s.backing_up
                })
                .map(|_| ())
        },
    )
    .await;
    wait_for(&mut second_rooms, "the room on the new device", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = second.open_timeline(&room, on_items).await.unwrap();
    while !timeline.paginate_backwards(20).await.unwrap() {}
    let taken: Vec<String> = chains
        .iter()
        .filter(|(_, _, taken)| *taken)
        .map(|(kind, _, _)| format!("chain {kind}"))
        .collect();
    wait_for(
        &mut items,
        "each message whose key the backup holds with a chain the SDK takes",
        |items| {
            taken
                .iter()
                .all(|text| has_text(items, text).is_some())
                .then_some(())
        },
    )
    .await;
    // The key with a word in its chain is refused: its message stays unreadable. (It was
    // asked for with the others, at the same moment; a little longer for its answer.)
    tokio::time::sleep(Duration::from_secs(3)).await;
    let items = items.borrow().clone();
    for (kind, _, taken) in &chains {
        let text = format!("chain {kind}");
        assert_eq!(
            has_text(&items, &text).is_some(),
            *taken,
            "the message whose key has a chain {kind}, readable"
        );
    }
    assert_eq!(
        unreadable(&items),
        chains.iter().filter(|(_, _, taken)| !taken).count(),
        "messages that cannot be read"
    );
}

/// Every request of the core names the app, not the SDK it is built on (`http.rs`): a
/// server's log then tells this app from the other apps on matrix-rust-sdk. Here, where no
/// app said its build and system, `smaltino/dev (desktop)`: for the look at the server
/// before a sign-in, the sign-in, the sync and the keys, and a room made.
#[tokio::test(flavor = "multi_thread")]
async fn every_request_names_the_app() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let named = smaltino_core::user_agent();
    assert_eq!(named, "smaltino/dev (desktop)");
    // (Whatever the lab server offers for a sign-in: only the asking counts.)
    let _ = smaltino_core::sign_in_ways(proxy.url()).await;
    let dir = tempfile::tempdir().unwrap();
    let name = format!("ugo{}", common::run());
    register(&lab, &name, "ugo-secret-1").await;
    let (ugo, _ugo_sub, mut ugo_rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "ugo-secret-1").await;
    let room = ugo
        .create_room(Some("Names"), &[], false, None)
        .await
        .unwrap();
    wait_for(&mut ugo_rooms, "the room", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    let ugo_sync = json!({ "path": SYNC, "token": token(&ugo) });
    proxy
        .wait_for("a sync answered", &ugo_sync, |answers| {
            answers.iter().any(|a| a.state == "done").then_some(())
        })
        .await;

    let passed = proxy.log(&json!({})).await;
    for asked in [
        "/versions",
        "/login",
        "/keys/upload",
        "/createRoom",
        "/sync",
    ] {
        assert!(
            passed.iter().any(|p| p.path.contains(asked)),
            "no request to {asked}"
        );
    }
    for request in &passed {
        assert_eq!(
            request.agent.as_deref(),
            Some(named.as_str()),
            "{} {}",
            request.method,
            request.path
        );
    }
}

// A session the server no longer takes (a tester, 7 December 2026: the web app went on asking
// with it, and showed errors, until the browser's storage was cleared by hand). Signed out,
// the device gone: `SignedOut`. A "soft logout", the device kept: `SignInAgain`, and the user
// signs in again as that device (`App::login_again`). Either way nothing more is asked with
// the refused tokens; a server out of reach, or failing for a while, is neither.
// (`session_end.rs`; the apps' sides in web/e2e/chat.spec.ts, SignInAgainTest on Android and
// SignInAgainTests on iOS.)

/// The answer of a server that ended a sign-in but kept the device.
fn soft_logout() -> serde_json::Value {
    json!({
        "action": "answer",
        "status": 401,
        "json": { "errcode": "M_UNKNOWN_TOKEN", "error": "Token expired", "soft_logout": true },
    })
}

/// How many requests went through the proxy with `token`.
async fn asked_with(proxy: &Proxy, token: &str) -> usize {
    proxy.log(&json!({ "token": token })).await.len()
}

/// Waits a while, and fails if a request with `token` went out in that time: what an app does
/// once its session ended is to ask nothing more with it.
async fn asks_nothing_more(proxy: &Proxy, token: &str, what: &str) {
    // (What was on its way when the answer came has a moment to come back.)
    tokio::time::sleep(Duration::from_millis(500)).await;
    let before = asked_with(proxy, token).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    let since: Vec<String> = proxy
        .log(&json!({ "token": token }))
        .await
        .iter()
        .skip(before)
        .map(|p| format!("{} {}", p.method, p.path))
        .collect();
    assert!(
        since.is_empty(),
        "{what}: asked with the refused token: {since:#?}"
    );
}

/// Something new for the device of `session` from another sign-in of the same account
/// (`token`), for both of its syncs: an entry of the account's data, which the sync of the
/// rooms brings, and a message to the device, which the sync of encryption brings. Each ends
/// a long poll that is under way.
async fn something_new(lab: &str, token: &str, session: &smaltino_core::Session) {
    let (user, device) = (&session.matrix.meta.user_id, &session.matrix.meta.device_id);
    let http = reqwest::Client::new();
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis()
        .to_string();
    for (url, body) in [
        (
            format!("{lab}/_matrix/client/v3/user/{user}/account_data/org.example.news"),
            json!({ "at": at }),
        ),
        (
            format!("{lab}/_matrix/client/v3/sendToDevice/org.example.news/news{at}"),
            json!({ "messages": { user.as_str(): { device.as_str(): { "at": at } } } }),
        ),
    ] {
        let answer = http
            .put(&url)
            .bearer_auth(token)
            .json(&body)
            .send()
            .await
            .unwrap();
        assert!(answer.status().is_success(), "{url}: {}", answer.status());
    }
}

/// Deletes `user`'s device `device_id` from another sign-in of theirs, with the password.
async fn delete_device(lab: &str, name: &str, password: &str, device_id: &str) {
    let token = api_login(lab, name, password).await;
    let http = reqwest::Client::new();
    let url = format!("{lab}/_matrix/client/v3/devices/{device_id}");
    let first = http
        .delete(&url)
        .bearer_auth(&token)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    if first.status().is_success() {
        return;
    }
    assert_eq!(first.status(), 401, "deleting the device");
    let session = first.json::<serde_json::Value>().await.unwrap()["session"].clone();
    let auth = json!({
        "auth": {
            "type": "m.login.password",
            "identifier": { "type": "m.id.user", "user": name },
            "password": password,
            "session": session,
        }
    });
    let done = http
        .delete(&url)
        .bearer_auth(&token)
        .json(&auth)
        .send()
        .await
        .unwrap();
    assert!(
        done.status().is_success(),
        "deleting the device: {}",
        done.status()
    );
}

/// A server that is gone, behind a proxy that still answers for it (502): what is asked on the
/// way out ends within a quarter of a minute each, for the app to let go of the account here.
/// (Left to itself, the SDK goes on asking for a quarter of an hour.)
#[tokio::test(flavor = "multi_thread")]
async fn signing_out_does_not_wait_long_for_a_server_that_is_gone() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let name = format!("odile{}", common::run());
    register(&lab, &name, "odile-secret-1").await;
    let (odile, _list, _rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "odile-secret-1").await;
    proxy
        .add(&json!({ "token": token(&odile), "action": "answer", "status": 502, "json": {} }))
        .await;

    let asked = std::time::Instant::now();
    let pusher = odile.remove_pusher("net.oele.smaltino.test", "a key").await;
    assert!(
        matches!(pusher, Err(smaltino_core::Error::NoAnswer)),
        "the pusher: {pusher:?}"
    );
    let took = asked.elapsed();
    assert!(took < Duration::from_secs(20), "the pusher took {took:?}");

    let asked = std::time::Instant::now();
    let signed_out = odile.logout().await;
    assert!(
        matches!(signed_out, Err(smaltino_core::Error::NoAnswer)),
        "signing out: {signed_out:?}"
    );
    // (With what is left of the messages' keys, which has a wait of its own before it.)
    let took = asked.elapsed();
    assert!(took < Duration::from_secs(45), "signing out took {took:?}");
}

/// What signing out would cost is asked first, and that has an answer soon as well where the
/// server went away while the encryption was still being set up. (That is waited for, and the
/// SDK tries it for a quarter of an hour: "Sign out" stood there, grey, and nothing came.)
#[tokio::test(flavor = "multi_thread")]
async fn what_signing_out_costs_is_soon_known_when_the_server_goes_while_encryption_is_set_up() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let name = format!("odette{}", common::run());
    register(&lab, &name, "odette-secret-1").await;
    // From the start: what the setting up asks about the backup meets a server that is gone.
    proxy
        .add(&json!({ "path": "/room_keys/", "action": "answer", "status": 502, "json": {} }))
        .await;
    let (odette, _list, mut rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "odette-secret-1").await;

    // Nothing is encrypted, so nothing would be lost, whatever the server says.
    let risk = tokio::time::timeout(Duration::from_secs(5), odette.sign_out_risk()).await;
    assert_eq!(risk, Ok(SignOutRisk::NothingEncrypted), "with no room");

    let room = odette
        .create_room(Some("Glaze notes"), &[], true, None)
        .await
        .unwrap();
    wait_for(&mut rooms, "the room, encrypted", |rooms| {
        find(rooms, &room).filter(|r| r.is_encrypted).map(|_| ())
    })
    .await;
    proxy
        .add(&json!({ "token": token(&odette), "action": "answer", "status": 502, "json": {} }))
        .await;
    // (Nobody can say that another device has the messages: the careful answer.)
    let risk = tokio::time::timeout(Duration::from_secs(40), odette.sign_out_risk()).await;
    assert_eq!(risk, Ok(SignOutRisk::LastDevice), "with a room");
}

#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn session_end_soft_logout_asks_nothing_more_and_signs_in_again_as_the_device() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let name = format!("sora{}", common::run());
    register(&lab, &name, "sora-secret-1").await;
    let (sora, sora_list, mut sora_rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "sora-secret-1").await;
    let (on_state, mut states) = collecting::<SyncState>();
    let state_sub = sora.subscribe_sync_state(on_state);
    let room = sora
        .create_room(Some("Glaze notes"), &[], true, None)
        .await
        .unwrap();
    wait_for(&mut sora_rooms, "the room, encrypted", |rooms| {
        find(rooms, &room).filter(|r| r.is_encrypted).map(|_| ())
    })
    .await;
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = sora.open_timeline(&room, on_items).await.unwrap();
    timeline.send_text("fired at cone six").await.unwrap();
    wait_for(&mut items, "the message sent", |i| {
        is_sent(i, "fired at cone six")
    })
    .await;
    let before = sora.session().clone();
    let refused = token(&sora);
    let looker = api_login(&lab, &name, "sora-secret-1").await;
    let key = device_key(&lab, &looker, &before).await;
    assert!(key.is_some(), "the device's keys at the server");

    // The server ends the sign-in, and keeps the device. And it has something new for the
    // device at once, which ends the sync's long polls: their next requests meet the
    // refusal. (Without it the refusal waited for a long poll to end by itself, after 30
    // seconds, as long as the wait below: in a busy run it came too late, 18 December 2026.)
    proxy
        .add(&with(&json!({ "token": refused }), soft_logout()))
        .await;
    something_new(&lab, &looker, &before).await;
    wait_for(&mut states, "sign in again", |seen| {
        seen.iter()
            .any(|s| matches!(s, SyncState::SignInAgain))
            .then_some(())
    })
    .await;
    assert!(
        !states
            .borrow()
            .iter()
            .any(|s| matches!(s, SyncState::SignedOut)),
        "not signed out: {:?}",
        *states.borrow()
    );
    asks_nothing_more(&proxy, &refused, "after the soft logout").await;
    // Nor when the app is told to sync, or comes back to the foreground, or sends.
    sora.start_sync().await;
    timeline.send_text("written after the end").await.unwrap();
    asks_nothing_more(&proxy, &refused, "told to sync and to send").await;
    // One that listens from now on hears of it at once (an app that starts after it).
    let (on_late, mut late) = collecting::<SyncState>();
    let late_sub = sora.subscribe_sync_state(on_late);
    assert!(
        matches!(
            late.borrow_and_update().as_slice(),
            [SyncState::SignInAgain]
        ),
        "{:?}",
        *late.borrow()
    );
    drop((timeline, state_sub, sora_list, late_sub));
    drop(sora);

    // Again as the device: a wrong password fails, and changes nothing.
    assert!(
        App::login_again(before.clone(), None, "not the password")
            .await
            .is_err()
    );
    let again = App::login_again(before.clone(), None, "sora-secret-1")
        .await
        .unwrap();
    assert_eq!(
        again.session().matrix.meta.device_id,
        before.matrix.meta.device_id
    );
    assert_eq!(again.session().store, before.store);
    assert_ne!(token(&again), refused);
    let (on_state, mut states) = collecting::<SyncState>();
    let _state_sub = again.subscribe_sync_state(on_state);
    let (on_rooms, mut rooms) = channel::<Vec<RoomSummary>>();
    let _rooms_sub = again.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    again.start_sync().await;
    wait_for(&mut states, "syncing again", |seen| {
        seen.iter()
            .any(|s| matches!(s, SyncState::Running))
            .then_some(())
    })
    .await;
    wait_for(&mut rooms, "the room, as it was", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    // What the store held, and the keys it held: the message, as it was written.
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = again.open_timeline(&room, on_items).await.unwrap();
    wait_for(&mut items, "the message from before", |i| {
        has_text(i, "fired at cone six")
    })
    .await;
    timeline.send_text("and again at cone five").await.unwrap();
    wait_for(&mut items, "a message after", |i| {
        is_sent(i, "and again at cone five")
    })
    .await;
    // The device's keys are what they were, as everyone else is given them.
    let looker = api_login(&lab, &name, "sora-secret-1").await;
    assert_eq!(
        device_key(&lab, &looker, &before).await,
        key,
        "the device's signing key"
    );
}

/// The signing key of the device of `session`, as the server gives it to `token`'s holder.
async fn device_key(lab: &str, token: &str, session: &smaltino_core::Session) -> Option<String> {
    let (user, device) = (&session.matrix.meta.user_id, &session.matrix.meta.device_id);
    let answer: serde_json::Value = reqwest::Client::new()
        .post(format!("{lab}/_matrix/client/v3/keys/query"))
        .bearer_auth(token)
        .json(&json!({ "device_keys": { user.as_str(): [device.as_str()] } }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    answer["device_keys"][user.as_str()][device.as_str()]["keys"][format!("ed25519:{device}")]
        .as_str()
        .map(ToOwned::to_owned)
}

#[tokio::test(flavor = "multi_thread")]
async fn session_end_device_deleted_is_signed_out_and_asks_nothing_more() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let name = format!("wren{}", common::run());
    register(&lab, &name, "wren-secret-1").await;
    let (wren, _wren_list, _wren_rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "wren-secret-1").await;
    let (on_state, mut states) = collecting::<SyncState>();
    let _state_sub = wren.subscribe_sync_state(on_state);
    wait_for(&mut states, "syncing", |seen| {
        seen.iter()
            .any(|s| matches!(s, SyncState::Running))
            .then_some(())
    })
    .await;
    let refused = token(&wren);

    delete_device(
        &lab,
        &name,
        "wren-secret-1",
        wren.session().matrix.meta.device_id.as_str(),
    )
    .await;
    wait_for(&mut states, "signed out", |seen| {
        seen.iter()
            .any(|s| matches!(s, SyncState::SignedOut))
            .then_some(())
    })
    .await;
    asks_nothing_more(&proxy, &refused, "after the device was deleted").await;
    wren.start_sync().await;
    asks_nothing_more(&proxy, &refused, "told to sync").await;
    let (on_late, late) = collecting::<SyncState>();
    let _late_sub = wren.subscribe_sync_state(on_late);
    assert!(
        matches!(late.borrow().as_slice(), [SyncState::SignedOut]),
        "{:?}",
        *late.borrow()
    );
}

/// Right after a sign-in the SDK sets up encryption by itself, one request after another:
/// cross-signing, then the backup and the recovery. A device deleted meanwhile went on with it
/// after the server had refused the session, each next request refused again: two more on a
/// slow network (`session_end_device_deleted_is_signed_out_and_asks_nothing_more` with every
/// answer of the lab proxy slowed, `LAB_PROXY_SLOW_MS=300`, 2026-12-21). Now the core gives
/// the refused token up at the SDK (`Client::give_up_access_token`, our change to matrix-sdk,
/// vendor/README.md), and what was still under way asks nothing more with it.
///
/// Here the upload of the cross-signing keys stays at the proxy until the session has ended.
#[tokio::test(flavor = "multi_thread")]
async fn session_end_while_encryption_is_set_up_asks_nothing_more() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let signing_keys = json!({ "method": "POST", "path": r"/keys/device_signing/upload$" });
    let kept = proxy
        .add(&with(&signing_keys, json!({ "action": "stall" })))
        .await;
    let dir = tempfile::tempdir().unwrap();
    let name = format!("kira{}", common::run());
    register(&lab, &name, "kira-secret-1").await;
    let (kira, _kira_list, _kira_rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "kira-secret-1").await;
    let (on_state, mut states) = collecting::<SyncState>();
    let _state_sub = kira.subscribe_sync_state(on_state);
    proxy
        .wait_for("the cross-signing keys kept", &signing_keys, |sent| {
            sent.iter().any(|s| s.state == "held").then_some(())
        })
        .await;
    let refused = token(&kira);
    let session = kira.session().clone();
    let looker = api_login(&lab, &name, "kira-secret-1").await;

    delete_device(
        &lab,
        &name,
        "kira-secret-1",
        session.matrix.meta.device_id.as_str(),
    )
    .await;
    // Something new for the device ends the long polls of its syncs, so that their next
    // requests meet the refusal now. (A long poll under way when the device was deleted met
    // it only when it ended by itself, on Synapse after 30 seconds: longer than the client
    // waits for the upload kept at the proxy.)
    something_new(&lab, &looker, &session).await;
    wait_for(&mut states, "signed out", |seen| {
        seen.iter()
            .any(|s| matches!(s, SyncState::SignedOut))
            .then_some(())
    })
    .await;
    // (What was on its way when the answer came has a moment to come back.)
    tokio::time::sleep(Duration::from_millis(500)).await;
    let before = proxy.log(&json!({})).await.last().map_or(0, |p| p.id);
    // The upload goes on to the server, which refuses it; the SDK takes up what comes after.
    proxy.remove(kept).await;
    proxy
        .wait_for("the cross-signing keys refused", &signing_keys, |sent| {
            sent.iter()
                .any(|s| s.state == "done" && s.status == Some(401))
                .then_some(())
        })
        .await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    let since: Vec<String> = proxy
        .log(&json!({ "token": refused, "since": before }))
        .await
        .iter()
        .map(|p| format!("{} {}", p.method, p.path))
        .collect();
    assert!(
        since.is_empty(),
        "after the session ended: asked with the refused token: {since:#?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn session_end_a_server_out_of_reach_or_failing_signs_nobody_out() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let name = format!("otis{}", common::run());
    let user = register(&lab, &name, "otis-secret-1").await;
    let (otis, _otis_list, mut otis_rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "otis-secret-1").await;
    let (on_state, mut states) = collecting::<SyncState>();
    let _state_sub = otis.subscribe_sync_state(on_state);
    wait_for(&mut states, "syncing", |seen| {
        seen.iter()
            .any(|s| matches!(s, SyncState::Running))
            .then_some(())
    })
    .await;
    let kept = token(&otis);

    // Her requests answered 503, 502 and 500, then too busy (429), then not at all (out of
    // reach): one fault at a time, for her next request, and each time a sync answered again
    // before the next fault. (All in a row, with no answer between, the client waits longer
    // before every start, up to a minute: on Synapse the last of six came after more than
    // 150 s.) Meanwhile another sign-in of hers changes her account data now and then, so that
    // a sync waiting at the server answers at once.
    let elsewhere = api_login(&lab, &name, "otis-secret-1").await;
    let http = reqwest::Client::new();
    let nudge_url =
        format!("{lab}/_matrix/client/v3/user/{user}/account_data/net.oele.smaltino.test.nudge");
    let mut nudges = 0u32;
    for (what, fault) in [
        ("503", json!({ "action": "fail", "status": 503 })),
        ("502", json!({ "action": "fail", "status": 502 })),
        ("500", json!({ "action": "fail", "status": 500 })),
        (
            "429",
            json!({
                "action": "answer",
                "status": 429,
                "json": { "errcode": "M_LIMIT_EXCEEDED", "error": "Too many requests", "retry_after_ms": 500 },
            }),
        ),
        ("out of reach", json!({ "action": "fail" })),
    ] {
        let since = proxy
            .log(&json!({ "token": kept }))
            .await
            .last()
            .map_or(0, |p| p.id);
        let rule = proxy
            .add(&with(&fault, json!({ "token": kept, "times": 1 })))
            .await;
        let started = std::time::Instant::now();
        // Met by her next request, or by one that was already under way when its answer
        // comes (the proxy decides a failure then as well): so looked for in the whole log.
        // From the moment it is seen, a sync of hers that asks anew is to be answered.
        let mut after = None;
        loop {
            let seen = proxy.log(&json!({ "token": kept })).await;
            if after.is_none() && seen.iter().any(|p| p.rule == Some(rule)) {
                after = seen.last().map(|p| p.id);
            }
            if let Some(after) = after {
                let answered = seen.iter().any(|p| {
                    p.id > after
                        && p.path.contains("/sync")
                        && p.state == "done"
                        && p.status == Some(200)
                });
                if answered {
                    break;
                }
            }
            if started.elapsed() >= Duration::from_secs(60) {
                // What did pass meanwhile (without the tokens): whose, where, how it ended.
                for p in proxy
                    .log(&json!({ "since": since.saturating_sub(10) }))
                    .await
                {
                    let path = p.path.split('?').next().unwrap_or_default().to_owned();
                    let whose = if p.token.as_deref() == Some(kept.as_str()) {
                        "hers"
                    } else {
                        "other"
                    };
                    eprintln!(
                        "  #{} {} {} {path} {} {:?} rule {:?} at {}",
                        p.id, whose, p.method, p.state, p.status, p.rule, p.at
                    );
                }
                eprintln!("  rule {rule}; states {:?}", *states.borrow());
            }
            assert!(
                started.elapsed() < Duration::from_secs(60),
                "{what}: {}",
                if after.is_some() {
                    "no sync answered after it"
                } else {
                    "never met"
                }
            );
            nudges += 1;
            let answer = http
                .put(&nudge_url)
                .bearer_auth(&elsewhere)
                .json(&json!({ "n": nudges }))
                .send()
                .await
                .expect("lab server reachable");
            assert!(answer.status().is_success(), "nudge: {}", answer.status());
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        eprintln!(
            "{:>6} ms  {what}, and answered again",
            started.elapsed().as_millis()
        );
        assert!(
            !states
                .borrow()
                .iter()
                .any(|s| matches!(s, SyncState::SignedOut | SyncState::SignInAgain)),
            "{what}: {:?}",
            *states.borrow()
        );
    }

    // Back: what happens meanwhile comes in, with the same session.
    let since = states.borrow().len();
    let room = otis
        .create_room(Some("Back online"), &[], false, None)
        .await
        .unwrap();
    // (After the wait the client set itself, which grew with every failure.)
    wait_within(
        Duration::from_secs(90),
        &mut otis_rooms,
        "a room made after the outage",
        |rooms| find(rooms, &room).map(|_| ()),
    )
    .await;
    assert_eq!(token(&otis), kept);
    let after: Vec<SyncState> = states.borrow().iter().skip(since).cloned().collect();
    assert!(
        !after
            .iter()
            .any(|s| matches!(s, SyncState::SignedOut | SyncState::SignInAgain)),
        "{after:?}"
    );
}

/// A server older than Matrix 1.14 does not know the request that reports a person
/// (`M_UNRECOGNIZED`, as the specification has a server say of an endpoint it lacks): the
/// report is not taken, which the apps say, pointing to reporting one of their messages; not
/// an error. Something else that goes wrong is one. (Both lab servers take such reports, so
/// the proxy answers for an older one.)
#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_takes_no_reports_of_people_says_so() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let run = common::run();
    // (Names no other test of this program takes: a second "vera" of the same run is refused.)
    let (name, other) = (format!("vala{run}"), format!("wynn{run}"));
    register(&lab, &name, "vala-secret-1").await;
    let wynn = register(&lab, &other, "wynn-secret-1").await;
    let (vala, _vala_sub, _vala_rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "vala-secret-1").await;
    let unknown = proxy
        .add(&json!({
            "action": "answer", "method": "POST", "path": "/users/[^/]+/report$", "status": 404,
            "json": { "errcode": "M_UNRECOGNIZED", "error": "Unrecognized request" },
        }))
        .await;
    assert!(
        !vala
            .report_person(wynn.as_str(), "shouts at everyone")
            .await
            .unwrap(),
        "not taken"
    );
    proxy.remove(unknown).await;
    let refused = proxy
        .add(&json!({
            "action": "answer", "method": "POST", "path": "/users/[^/]+/report$", "status": 403,
            "json": { "errcode": "M_FORBIDDEN", "error": "Not now" },
        }))
        .await;
    assert!(
        vala.report_person(wynn.as_str(), "shouts at everyone")
            .await
            .is_err(),
        "another refusal is an error"
    );
    proxy.remove(refused).await;
    assert!(
        vala.report_person(wynn.as_str(), "shouts at everyone")
            .await
            .unwrap(),
        "taken by the server itself"
    );
}

/// An agreement to the community rules made while the account's data could not be written
/// (offline) is kept on the device at once, without holding the user up, and reaches the
/// account later by itself: not while the server cannot be reached, also not after a new
/// start; as soon as it can be, without anything asked of the user.
#[tokio::test(flavor = "multi_thread")]
async fn an_agreement_made_offline_reaches_the_account_later() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    // (A name no other test of this program takes: a second one of the same run is refused.)
    let name = format!("oriel{}", common::run());
    let oriel = register(&lab, &name, "oriel-secret-1").await;
    let app = App::login(
        &store_in(&dir),
        proxy.url(),
        &name,
        "oriel-secret-1",
        "core test",
    )
    .await
    .unwrap();
    let token = token(&app);
    // What the account's data says, asked of the server itself (not through the proxy).
    let kept = || async {
        let answer = reqwest::Client::new()
            .get(format!(
                "{lab}/_matrix/client/v3/user/{oriel}/account_data/net.oele.smaltino.rules"
            ))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        if answer.status() == reqwest::StatusCode::NOT_FOUND {
            None
        } else {
            Some(answer.json::<serde_json::Value>().await.unwrap())
        }
    };
    let offline = proxy
        .add(&json!({
            "action": "fail", "method": "PUT", "path": "/account_data/net\\.oele\\.smaltino\\.rules$",
        }))
        .await;

    let began = std::time::Instant::now();
    app.agree_to_rules().await.unwrap();
    assert!(
        began.elapsed() < Duration::from_secs(8),
        "agreeing waited {:?}",
        began.elapsed()
    );
    assert!(app.rules_agreed().await, "agreed, on this device");
    assert_eq!(kept().await, None, "not in the account's data yet");

    // A new start, the server still out of reach: agreed all the same, not written yet.
    // (Put away, as a new start leaves nothing of the old app running: it is the new one
    // that brings the agreement to the account. One app on a store at a time,
    // docs/ARCHITECTURE.md.)
    let session = app.session().clone();
    app.put_away().await.unwrap();
    drop(app);
    let again = App::restore(session, None).await.unwrap();
    assert!(again.rules_agreed().await, "agreed, after a new start");
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(kept().await, None);

    // Reachable again: it gets there by itself.
    proxy.remove(offline).await;
    let mut there = None;
    for _ in 0..80 {
        there = kept().await;
        if there.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert_eq!(
        there.expect("the agreement, in the account's data")["version"],
        1
    );
}

/// The account data the SDK asks for of the account itself, one event at a time
/// (`GET /user/{userId}/account_data/{type}`), as the `path` of a proxy query.
const GLOBAL_ACCOUNT_DATA: &str = r"/user/[^/]+/account_data/";

/// How the recovery stands, on its own channel, and every state it reported.
fn recovery_states(app: &App) -> (smaltino_core::Subscription, watch::Receiver<Vec<Security>>) {
    let (on_change, states) = common::collecting::<Security>();
    (app.subscribe_security(on_change), states)
}

/// The first device of a new account NAME, through `proxy`, up to where it has heard of the
/// identity it made but not of its own signature by it, which `signature` keeps from the server
/// (the rest of a rule on the request that brings it). Its keys are with the server before it
/// makes the identity, as they most often are: else they go there with the signature on them.
async fn first_device_unsigned(
    proxy: &Proxy,
    store: &StoreConfig,
    lab: &str,
    name: &str,
    signature: serde_json::Value,
) -> (App, u64) {
    let password = format!("{name}-secret");
    register(lab, name, &password).await;
    // (Whether the account has an identity is asked by the sign-in; the sync asks as much.)
    let first_look = proxy
        .add(&json!({ "action": "hold", "path": "/keys/query$" }))
        .await;
    let rule = proxy
        .add(&with(
            &json!({ "path": "/keys/signatures/upload$" }),
            signature,
        ))
        .await;
    let app = sign_in(store, proxy.url(), name, &password).await;
    app.start_sync().await;
    let done = |answers: &[Passed]| answers.iter().any(|a| a.state == "done").then_some(());
    proxy
        .wait_for(
            "the device's keys at the server",
            &json!({ "path": "/keys/upload$" }),
            done,
        )
        .await;
    proxy.remove(first_look).await;
    proxy
        .wait_for(
            "the identity heard of, without the signature",
            &json!({ "path": "/keys/query$", "response": r#""master_keys":\s*\{\s*"@"# }),
            done,
        )
        .await;
    (app, rule)
}

/// An account's first device makes the account's identity and signs itself with it. Its user
/// is never told that the device is not verified, nor asked to confirm it, while the signature
/// is on its way: the step after signing in showed on a first device for seconds, on a loaded
/// machine (24 December 2026), once it had heard of its new identity and not of its signature.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_device_is_not_called_unverified_while_it_is_being_signed() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let name = format!("fien{}", common::run());
    let (fien, waiting) = first_device_unsigned(
        &proxy,
        &store_in(&dir),
        &lab,
        &name,
        json!({ "action": "stall" }),
    )
    .await;
    let (_security, mut states) = recovery_states(&fien);
    // (A moment for the client to have read the answer.)
    tokio::time::sleep(Duration::from_secs(2)).await;
    // One who asks only now is not told so either.
    let (_later, late) = recovery_states(&fien);
    let told = |states: &watch::Receiver<Vec<Security>>| -> Vec<DeviceTrust> {
        states.borrow().iter().map(|s| s.device).collect()
    };
    assert_eq!(told(&late), [DeviceTrust::Unknown]);
    proxy.remove(waiting).await;
    wait_for(&mut states, "the first device verified", |all| {
        all.iter()
            .any(|s| s.device == DeviceTrust::Verified)
            .then_some(())
    })
    .await;
    assert!(
        !told(&states).contains(&DeviceTrust::Unverified),
        "called unverified on the way: {:?}",
        told(&states)
    );
}

/// And where the signature never gets there, that is said after a while: the device is not
/// verified, and other people see so.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_device_whose_signature_is_refused_is_called_unverified_after_a_while() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let name = format!("gijs{}", common::run());
    let (gijs, _refusing) = first_device_unsigned(
        &proxy,
        &store_in(&dir),
        &lab,
        &name,
        json!({ "action": "fail", "status": 400 }),
    )
    .await;
    let (_security, mut states) = recovery_states(&gijs);
    wait_for(&mut states, "the device called unverified", |all| {
        all.iter()
            .any(|s| s.device == DeviceTrust::Unverified)
            .then_some(())
    })
    .await;
}

/// The account data of an account without recovery: whether recovery is set up (its
/// default key, `m.secret_storage.default_key`), which the SDK asked the server for at
/// every start and after every query of the account's own keys. The server answered each
/// time that there is none (a 404): 53 of them in a day at the production server
/// (December 2026). Now the SDK does not ask where sync or the server showed that there is
/// none, except before the first sync of a new sign-in; recovery set up elsewhere is seen
/// through sync; and taken away elsewhere (deleted by writing it empty, which sync brings
/// but the store does not keep), it is seen as gone at the next start, asked for once.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn recovery_that_is_not_there_is_not_asked_for_again() {
    const QUIET: Duration = Duration::from_secs(5);
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("rena{}", common::run());
    let password = "rena-secret-1";
    let user = register(&lab, &name, password).await;
    let (rena, rooms_sub, _rooms) = syncing(&store, proxy.url(), &name, password).await;
    let (security_sub, mut security_now) = security(&rena);
    wait_for(
        &mut security_now,
        "a new account: no recovery, backing up",
        |s| {
            s.as_ref()
                .filter(|s| s.recovery == RecoveryStatus::Disabled && s.backing_up)
                .map(|_| ())
        },
    )
    .await;
    tokio::time::sleep(QUIET).await;
    let ours = json!({ "method": "GET", "path": GLOBAL_ACCOUNT_DATA, "token": token(&rena) });
    let signed_in = proxy.log(&ours).await;
    let not_there = |passed: &[Passed]| -> Vec<String> {
        passed
            .iter()
            .filter(|p| p.status == Some(404))
            .map(|p| p.path.rsplit('/').next().unwrap_or_default().to_owned())
            .collect()
    };
    eprintln!("signed in: {:?}", not_there(&signed_in));
    // Before the first sync of a sign-in the store knows nothing: asked then (and after a
    // query of the keys that came before that sync was in).
    let default_keys = |passed: &[Passed]| {
        passed
            .iter()
            .filter(|p| p.path.ends_with("/m.secret_storage.default_key"))
            .count()
    };
    assert!(
        default_keys(&signed_in) <= 2,
        "signed in: the default key asked for again and again: {signed_in:#?}"
    );

    // Started again from what it keeps: nothing asked, and the same state.
    let session = rena.session().clone();
    drop((security_sub, rooms_sub));
    // (Put away, so that nothing of it writes to the store once the app restored on it has
    // loaded from there: one app on a store at a time, docs/ARCHITECTURE.md.)
    rena.put_away().await.unwrap();
    drop(rena);
    let rena = App::restore(session, None).await.unwrap();
    rena.start_sync().await;
    let (states_sub, mut states) = recovery_states(&rena);
    wait_for(&mut states, "the state after the start", |all| {
        all.last()
            .filter(|s| s.recovery == RecoveryStatus::Disabled && s.backing_up)
            .map(|_| ())
    })
    .await;
    // A query of the account's own keys, which had the SDK work the state out anew: another
    // device of the account signs in, and puts its keys up with its first sync.
    let queried = proxy.log(&json!({})).await.last().map_or(0, |p| p.id);
    let other_dir = tempfile::tempdir().unwrap();
    let other = App::login(&store_in(&other_dir), &lab, &name, password, "core test")
        .await
        .unwrap();
    other.start_sync().await;
    proxy
        .wait_for(
            "a query of the account's keys",
            &json!({ "method": "POST", "path": "/keys/query", "token": token(&rena), "since": queried }),
            |passed| (!passed.is_empty()).then_some(()),
        )
        .await;
    tokio::time::sleep(QUIET).await;
    other.stop_sync().await;
    let other_device = api_login(&lab, &name, password).await;
    // (Once the proxy has noted each answer: one still without its status would slip past
    // the check for "not found".)
    let started_again = proxy
        .log_settled(&json!({
            "method": "GET", "path": GLOBAL_ACCOUNT_DATA, "token": token(&rena),
            "since": signed_in.last().map_or(0, |p| p.id),
        }))
        .await;
    eprintln!("started again: {started_again:#?}");
    assert_eq!(
        not_there(&started_again),
        Vec::<String>::new(),
        "after the start, account data that is not there was asked for"
    );

    // Recovery set up elsewhere: its default key comes with sync, and the state follows.
    let elsewhere = reqwest::Client::new()
        .put(format!(
            "{lab}/_matrix/client/v3/user/{user}/account_data/m.secret_storage.default_key"
        ))
        .bearer_auth(&other_device)
        .json(&json!({ "key": "elsewhere" }))
        .send()
        .await
        .expect("lab server reachable");
    assert!(
        elsewhere.status().is_success(),
        "default key: {}",
        elsewhere.status()
    );
    wait_for(&mut states, "recovery set up elsewhere, seen here", |all| {
        all.last()
            .filter(|s| s.recovery != RecoveryStatus::Disabled)
            .map(|_| ())
    })
    .await;

    // Taken away elsewhere, as a reset of the identity does: written empty (deleted; some
    // servers then say it is not found). The store keeps the key before (the SDK keeps no
    // event it cannot read): after a new start the server is asked, once, and recovery is
    // off; a later query of the account's keys asks nothing.
    let gone = reqwest::Client::new()
        .put(format!(
            "{lab}/_matrix/client/v3/user/{user}/account_data/m.secret_storage.default_key"
        ))
        .bearer_auth(&other_device)
        .json(&json!({}))
        .send()
        .await
        .expect("lab server reachable");
    assert!(gone.status().is_success(), "default key: {}", gone.status());
    tokio::time::sleep(QUIET).await;
    let session = rena.session().clone();
    drop(states_sub);
    // (Put away, so that nothing of it writes to the store once the app restored on it has
    // loaded from there: one app on a store at a time, docs/ARCHITECTURE.md.)
    rena.put_away().await.unwrap();
    drop(rena);
    let restarted = proxy.log(&json!({})).await.last().map_or(0, |p| p.id);
    let rena = App::restore(session, None).await.unwrap();
    rena.start_sync().await;
    let (_states_sub, mut states) = recovery_states(&rena);
    wait_for(&mut states, "recovery taken away, seen as gone", |all| {
        all.last()
            .filter(|s| s.recovery == RecoveryStatus::Disabled)
            .map(|_| ())
    })
    .await;
    let queried = proxy.log(&json!({})).await.last().map_or(0, |p| p.id);
    let third_dir = tempfile::tempdir().unwrap();
    let third = App::login(&store_in(&third_dir), &lab, &name, password, "core test")
        .await
        .unwrap();
    third.start_sync().await;
    proxy
        .wait_for(
            "a query of the account's keys after the start",
            &json!({ "method": "POST", "path": "/keys/query", "token": token(&rena), "since": queried }),
            |passed| (!passed.is_empty()).then_some(()),
        )
        .await;
    tokio::time::sleep(QUIET).await;
    third.stop_sync().await;
    assert_eq!(
        states.borrow().last().map(|s| s.recovery),
        Some(RecoveryStatus::Disabled),
        "recovery came back after the start"
    );
    let after = proxy
        .log(&json!({
            "method": "GET", "path": "account_data/m\\.secret_storage\\.default_key",
            "token": token(&rena), "since": restarted,
        }))
        .await;
    assert!(
        after.len() <= 1,
        "the default key that is not there asked for again: {after:#?}"
    );
}

/// Recovery set up on this device: the state says so at once and keeps saying so, also
/// before sync brings back the default key that this device wrote (which the store does
/// not have yet, so that sync seems to say there is none), and after a new start.
#[tokio::test(flavor = "multi_thread")]
async fn recovery_set_up_here_stays_set_up_until_sync_brings_it_back() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("ruud{}", common::run());
    let password = "ruud-secret-1";
    register(&lab, &name, password).await;
    let (ruud, rooms_sub, _rooms) = syncing(&store, proxy.url(), &name, password).await;
    let (states_sub, mut states) = recovery_states(&ruud);
    wait_for(&mut states, "no recovery yet, backing up", |all| {
        all.last()
            .filter(|s| s.recovery == RecoveryStatus::Disabled && s.backing_up)
            .map(|_| ())
    })
    .await;
    // Sync brings the default key back only after a while; meanwhile another device of the
    // account signs in, and the query of the account's keys that follows has the SDK work
    // the state out anew. It must not go back.
    let late = proxy
        .add(&json!({
            "action": "delay", "seconds": 20, "path": SYNC, "body": ROOM_LIST,
            "response": "m\\.secret_storage\\.default_key", "token": token(&ruud),
        }))
        .await;
    let from = states.borrow().len();
    ruud.new_recovery_key().await.unwrap();
    wait_for(&mut states, "recovery on", |all| {
        all.last()
            .filter(|s| s.recovery == RecoveryStatus::Enabled)
            .map(|_| ())
    })
    .await;
    let queried = proxy.log(&json!({})).await.last().map_or(0, |p| p.id);
    let other_dir = tempfile::tempdir().unwrap();
    let other = App::login(&store_in(&other_dir), &lab, &name, password, "core test")
        .await
        .unwrap();
    // (Its keys go up with its first sync: then the account's devices have changed.)
    other.start_sync().await;
    proxy
        .wait_for(
            "a query of the account's keys",
            &json!({ "method": "POST", "path": "/keys/query", "token": token(&ruud), "since": queried }),
            |passed| (!passed.is_empty()).then_some(()),
        )
        .await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    other.stop_sync().await;
    let since: Vec<RecoveryStatus> = states.borrow()[from..].iter().map(|s| s.recovery).collect();
    let on = since
        .iter()
        .position(|r| *r == RecoveryStatus::Enabled)
        .expect("on");
    assert!(
        since[on..].iter().all(|r| *r == RecoveryStatus::Enabled),
        "recovery seemed to go off again: {since:?}"
    );
    proxy.remove(late).await;
    drop(other);

    // Brought back by sync, then started again: on, and nothing asked for that is not there.
    wait_until_brought(&ruud, "m.secret_storage.default_key").await;
    let session = ruud.session().clone();
    drop((states_sub, rooms_sub));
    // (Put away, so that nothing of it writes to the store once the app restored on it has
    // loaded from there: one app on a store at a time, docs/ARCHITECTURE.md.)
    ruud.put_away().await.unwrap();
    drop(ruud);
    let before = proxy.log(&json!({})).await.last().map_or(0, |p| p.id);
    let ruud = App::restore(session, None).await.unwrap();
    ruud.start_sync().await;
    let (_states_sub, mut states) = recovery_states(&ruud);
    wait_for(&mut states, "on after the start", |all| {
        all.last()
            .filter(|s| s.recovery == RecoveryStatus::Enabled)
            .map(|_| ())
    })
    .await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    // (Once the proxy has noted each answer: one still without its status would slip past
    // the check for "not found".)
    let asked = proxy
        .log_settled(&json!({
            "method": "GET", "path": GLOBAL_ACCOUNT_DATA, "token": token(&ruud), "since": before,
        }))
        .await;
    assert!(
        asked.iter().all(|p| p.status != Some(404)),
        "asked after the start for what is not there: {asked:#?}"
    );
}

/// Waits until the store holds the account's `event_type`, as sync brought it.
async fn wait_until_brought(app: &App, event_type: &str) {
    let started = std::time::Instant::now();
    while app
        .client()
        .account()
        .account_data_raw(event_type.into())
        .await
        .unwrap()
        .is_none()
    {
        assert!(
            started.elapsed() < TIMEOUT,
            "sync never brought {event_type}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// A status that someone does not have: the server answers "not found" for both its names.
/// The screens that show it ask every minute, and the server answered each time with two
/// 404s (26 in a day at the production server, December 2026). Asked once: then again
/// when sync says their profile changed, where the server sends profiles along (asaroton);
/// elsewhere after a while (stood in for here). One's own, after setting it here.
#[tokio::test(flavor = "multi_thread")]
async fn a_status_that_is_not_there_is_asked_for_once() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    // (Names no other test of this program takes: a second "tess" of the same run is refused.)
    let (sem_name, toon_name) = (format!("sem{run}"), format!("toon{run}"));
    let sem_id = register(&lab, &sem_name, "sem-secret-1").await;
    let toon_id = register(&lab, &toon_name, "toon-secret-1").await;
    let (sem, _sem_sub, _sem_rooms) = syncing(&store, proxy.url(), &sem_name, "sem-secret-1").await;
    let (toon, _toon_sub, mut toon_rooms) =
        syncing(&store, &lab, &toon_name, "toon-secret-1").await;
    let room = toon
        .create_room(Some("Atelier"), &[sem_id.to_string()], false, None)
        .await
        .unwrap();
    sem.join_room(&room).await.unwrap();
    wait_for(&mut toon_rooms, "sem in the room", |rooms| {
        find(rooms, &room)
            .filter(|r| r.member_count == 2)
            .map(|_| ())
    })
    .await;
    // Whether the server sends her profile along with his sync (MSC4262), which says when it
    // changes: asaroton does, the lab's Synapse does not.
    let mut told = false;
    let looking = std::time::Instant::now();
    while !told && looking.elapsed() < Duration::from_secs(10) {
        told = sem
            .client()
            .state_store()
            .get_global_profile(&toon_id)
            .await
            .unwrap()
            .is_some();
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    eprintln!("her profile sent along with sync: {told}");
    let fields = |whose: &matrix_sdk::ruma::OwnedUserId| json!({ "method": "GET", "path": format!("/profile/{whose}/"), "token": token(&sem) });

    // Toon has none: asked once, under both names.
    for _ in 0..3 {
        assert_eq!(sem.status_of(toon_id.as_str()).await.unwrap(), None);
    }
    // (Read once the proxy has noted both answers: it does so after the app has them, and
    // the app is done with the second the moment `status_of` returns.)
    let asked = proxy.log_settled(&fields(&toon_id)).await;
    assert_eq!(
        asked.iter().map(|p| p.status).collect::<Vec<_>>(),
        [Some(404), Some(404)],
        "{asked:#?}"
    );

    // She sets one: seen where sync tells of it, else once the while is over.
    let holiday = Status {
        emoji: "🌴".to_owned(),
        text: "On holiday".to_owned(),
    };
    toon.set_status(Some(holiday.clone())).await.unwrap();
    if told {
        let started = std::time::Instant::now();
        while sem.status_of(toon_id.as_str()).await.unwrap() != Some(holiday.clone()) {
            assert!(started.elapsed() < TIMEOUT, "her status never came");
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    } else {
        assert_eq!(sem.status_of(toon_id.as_str()).await.unwrap(), None);
        assert_eq!(proxy.log(&fields(&toon_id)).await.len(), 2, "asked again");
        sem.ask_statuses_again();
        assert_eq!(
            sem.status_of(toon_id.as_str()).await.unwrap(),
            Some(holiday)
        );
    }

    // His own: none, asked once; set here, it is asked for anew and found.
    for _ in 0..3 {
        assert_eq!(sem.status_of(sem_id.as_str()).await.unwrap(), None);
    }
    let own = proxy.log(&fields(&sem_id)).await;
    assert_eq!(own.len(), 2, "his own, asked: {own:#?}");
    let meeting = Status {
        emoji: String::new(),
        text: "In a meeting".to_owned(),
    };
    sem.set_status(Some(meeting.clone())).await.unwrap();
    assert_eq!(sem.status_of(sem_id.as_str()).await.unwrap(), Some(meeting));
    sem.set_status(None).await.unwrap();
    assert_eq!(sem.status_of(sem_id.as_str()).await.unwrap(), None);
}

/// Read receipts switched off are private from that moment on: while the change is on its
/// way to the server, and after, for as long as sync has not brought it back (the device
/// keeps the account's data as sync brings it; here that is held back). Before, a receipt
/// sent in between went out by the old choice, for everyone in the room to see. A change
/// the server refuses goes back to what it has from this device; once sync has brought the
/// change, one made on another device is taken up.
#[tokio::test(flavor = "multi_thread")]
async fn read_receipts_switched_off_are_private_at_once() {
    use smaltino_core::Privacy;
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (lotte_name, stijn_name) = (format!("lotte{run}"), format!("stijn{run}"));
    let lotte_id = register(&lab, &lotte_name, "lotte-secret-1").await;
    register(&lab, &stijn_name, "stijn-secret-1").await;
    let (lotte, _lotte_sub, mut lotte_rooms) =
        syncing(&store, proxy.url(), &lotte_name, "lotte-secret-1").await;
    let (stijn, _stijn_sub, mut stijn_rooms) =
        syncing(&store, &lab, &stijn_name, "stijn-secret-1").await;
    let room = shared_room(&lab, (&stijn, &mut stijn_rooms), (&lotte, &mut lotte_rooms)).await;
    let (on_items, mut lotte_items) = channel::<Vec<TimelineItem>>();
    let timeline = lotte.open_timeline(&room, on_items).await.unwrap();
    // Three messages at Lotte, none of them read: one is read at each step below. (Her sync
    // brings nothing new while the change is held back.)
    let one = say(&stijn, &room, "one").await;
    let two = say(&stijn, &room, "two").await;
    say(&stijn, &room, "three").await;
    wait_for(&mut lotte_items, "the three messages at Lotte", |items| {
        has_text(items, "three")
    })
    .await;

    let receipts = json!({ "method": "POST", "path": "/receipt/", "token": token(&lotte) });
    // What Lotte's sync brings of her privacy waits until the test lets it go.
    let brought = json!({
        "path": SYNC, "token": token(&lotte),
        "response": r#""type":"net\.oele\.smaltino\.privacy""#,
    });
    let echo = proxy
        .add(&with(&brought, json!({ "action": "hold" })))
        .await;
    let writes = json!({
        "method": "PUT", "path": r"/account_data/net\.oele\.smaltino\.privacy",
        "token": token(&lotte),
    });
    let off = Privacy {
        read_receipts: false,
        ..Privacy::default()
    };

    // Switched off, and read while the server's answer to the change is on its way.
    let held = proxy
        .add(&with(&writes, json!({ "action": "hold", "times": 1 })))
        .await;
    let (switched, ()) = tokio::join!(lotte.set_privacy(off), async {
        proxy
            .wait_for(
                "the change at the server, its answer held",
                &writes,
                one_held,
            )
            .await;
        lotte.mark_notification_read(&room, &one).await.unwrap();
        all_private(&proxy.log(&receipts).await, 1, "read while switching off");
        assert_eq!(lotte.privacy().await, off, "the choice, at once");
        proxy.remove(held).await;
    });
    switched.unwrap();

    // Switched off, and read before sync has brought that back.
    proxy
        .wait_for("sync bringing the change back, held", &brought, one_held)
        .await;
    lotte.mark_notification_read(&room, &two).await.unwrap();
    all_private(
        &proxy.log(&receipts).await,
        2,
        "read before sync brought it back",
    );
    assert_eq!(
        lotte.privacy().await,
        off,
        "the choice, before sync brought it back"
    );

    // Switched on again, which the server refuses: still off, as the server has it from her.
    reject_public_receipts(&proxy, &writes, &lotte, off).await;
    timeline.mark_as_read().await.unwrap();
    all_private(
        &proxy.log(&receipts).await,
        3,
        "read after a change refused",
    );

    // Sync brings it back; then her other device switches read receipts on, and that is
    // taken up here: what she reads next, everyone sees.
    proxy.remove(echo).await;
    wait_until_brought(&lotte, "net.oele.smaltino.privacy").await;
    assert_eq!(lotte.privacy().await, off, "the change, brought back");
    let other = api_login(&lab, &lotte_name, "lotte-secret-1").await;
    set_privacy_elsewhere(&lab, lotte_id.as_str(), &other, &lotte, Privacy::default()).await;
    say(&stijn, &room, "four").await;
    wait_for(&mut lotte_items, "the fourth message at Lotte", |items| {
        has_text(items, "four")
    })
    .await;
    timeline.mark_as_read().await.unwrap();
    let sent = proxy.log(&receipts).await;
    assert_eq!(sent.len(), 4);
    assert!(
        sent[3].path.contains("/receipt/m.read/"),
        "read receipts on again, from the other device"
    );
}

/// The first message of a thread stands at its head, but is read in the conversation: no read
/// receipt of the thread names it. Synapse refuses one that does (400), and the SDK sent one
/// for a thread that nobody had answered in, and for one whose only answers were the reader's
/// own.
#[tokio::test(flavor = "multi_thread")]
async fn a_threads_first_message_gets_no_receipt_of_the_thread() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (reader_name, asker_name) = (format!("firstreader{run}"), format!("firstasker{run}"));
    register(&lab, &reader_name, "first-secret-1").await;
    register(&lab, &asker_name, "first-secret-1").await;
    let (reader, _reader_sub, mut reader_rooms) =
        syncing(&store, proxy.url(), &reader_name, "first-secret-1").await;
    let (asker, _asker_sub, mut asker_rooms) =
        syncing(&store, &lab, &asker_name, "first-secret-1").await;
    let room = shared_room(
        &lab,
        (&asker, &mut asker_rooms),
        (&reader, &mut reader_rooms),
    )
    .await;
    let first = say(&asker, &room, "who has the big kiln?").await;
    let (on_items, mut reader_items) = channel::<Vec<TimelineItem>>();
    let thread = reader.open_thread(&room, &first, on_items).await.unwrap();
    wait_for(
        &mut reader_items,
        "the first message at the reader's",
        |items| has_text(items, "who has the big kiln?"),
    )
    .await;
    let receipts = json!({
        "method": "POST", "path": "/receipt/m.read", "token": token(&reader), "bodies": true,
    });

    // No answers yet; then only one of the reader's own.
    thread
        .mark_as_read()
        .await
        .expect("a thread without answers");
    thread.send_text("I do").await.unwrap();
    wait_for(&mut reader_items, "their own answer, sent", |items| {
        event_id_of(items, "I do").filter(|id| id.starts_with('$'))
    })
    .await;
    thread.mark_as_read().await.expect("only an own answer");

    // An answer of someone else is read in the thread, as ever.
    let (on_items, _asker_items) = channel::<Vec<TimelineItem>>();
    let at_asker = asker.open_thread(&room, &first, on_items).await.unwrap();
    at_asker.send_text("until Friday?").await.unwrap();
    let answer = wait_for(&mut reader_items, "the answer at the reader's", |items| {
        event_id_of(items, "until Friday?")
    })
    .await;
    thread
        .mark_as_read()
        .await
        .expect("an answer of someone else");
    let sent = proxy.log_settled(&receipts).await;
    let named = |event: &str| {
        let ends = format!("/{}", event.trim_start_matches('$'));
        move |p: &&Passed| p.path.replace("%24", "$").replace('$', "").ends_with(&ends)
    };
    assert_eq!(sent.iter().filter(named(&first)).count(), 0, "{sent:#?}");
    let read = sent.iter().find(named(&answer)).expect("the answer read");
    assert_eq!(read.status, Some(200), "{read:?}");
    assert!(
        read.body.as_ref().is_some_and(|body| body.contains(&first)),
        "read in its thread: {read:?}"
    );
}

fn all_private(sent: &[Passed], count: usize, what: &str) {
    assert_eq!(sent.len(), count, "{what}");
    assert!(
        sent.iter()
            .all(|p| p.path.contains("/receipt/m.read.private/")),
        "{what}: a receipt for everyone to see"
    );
}

async fn reject_public_receipts(
    proxy: &Proxy,
    writes: &serde_json::Value,
    app: &App,
    off: smaltino_core::Privacy,
) {
    let reject = proxy
        .add(&with(
            writes,
            json!({ "action": "fail", "status": 400, "times": 1, "wait": true }),
        ))
        .await;
    let (result, ()) = tokio::join!(app.set_privacy(smaltino_core::Privacy::default()), async {
        proxy
            .wait_for("a rejected opt-in, its answer held", writes, one_held)
            .await;
        assert_eq!(app.privacy().await, off, "still private while waiting");
        proxy.remove(reject).await;
    });
    result.expect_err("the change refused");
    assert_eq!(app.privacy().await, off, "back to what the server has");
}

/// Change privacy from another device using the older format (without a change ID).
async fn set_privacy_elsewhere(
    lab: &str,
    user: &str,
    other: &str,
    app: &App,
    setting: smaltino_core::Privacy,
) {
    let answer = reqwest::Client::new()
        .put(format!(
            "{lab}/_matrix/client/v3/user/{user}/account_data/net.oele.smaltino.privacy"
        ))
        .bearer_auth(other)
        .json(&setting)
        .send()
        .await
        .expect("lab server reachable");
    assert!(answer.status().is_success(), "{answer:?}");
    let started = std::time::Instant::now();
    while app.privacy().await != setting {
        assert!(
            started.elapsed() < TIMEOUT,
            "the other device's change never taken up"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// If the server only sends the last change between syncs, another device can
/// supersede the local choice without this device ever receiving its own echo.
#[tokio::test(flavor = "multi_thread")]
async fn a_privacy_change_elsewhere_can_replace_a_skipped_echo() {
    use smaltino_core::Privacy;
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("pleun{}", common::run());
    let id = register(&lab, &name, "pleun-secret-1").await;
    let (app, _sub, _rooms) = syncing(&store, proxy.url(), &name, "pleun-secret-1").await;
    let other = api_login(&lab, &name, "pleun-secret-1").await;
    let brought = json!({
        "path": SYNC, "token": token(&app),
        "response": r#""type":"net\.oele\.smaltino\.privacy""#,
    });
    proxy
        .add(&with(
            &brought,
            json!({ "action": "strip", "member": ACCOUNT_DATA, "times": 1 }),
        ))
        .await;
    let off = Privacy {
        read_receipts: false,
        ..Privacy::default()
    };
    app.set_privacy(off).await.unwrap();
    proxy
        .wait_for("sync without the echo", &brought, |passed| {
            passed
                .iter()
                .any(|p| p.fault.as_deref() == Some("strip") && p.status == Some(200))
                .then_some(())
        })
        .await;
    assert_eq!(app.privacy().await, off);
    set_privacy_elsewhere(&lab, id.as_str(), &other, &app, Privacy::default()).await;
}

/// Several themes chosen quickly, on a server that is slow with the first: the account keeps
/// the one chosen last. They were sent side by side once, and the first arrived last.
#[tokio::test(flavor = "multi_thread")]
async fn the_theme_chosen_last_is_kept_when_the_first_is_slow() {
    use smaltino_core::ThemeChoice;
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("tesse{}", common::run());
    register(&lab, &name, "tesse-secret-1").await;
    let (app, _sub, _rooms) = syncing(&store, proxy.url(), &name, "tesse-secret-1").await;
    let choice = |theme: &str, accent: &str| ThemeChoice {
        theme: theme.to_owned(),
        accent: accent.to_owned(),
    };
    let (nord, dracula, teal) = (
        choice("nord", "gold"),
        choice("dracula", "gold"),
        choice("smaltino", "teal"),
    );
    let told = Arc::new(std::sync::Mutex::new(Vec::new()));
    let _choices = {
        let told = told.clone();
        app.subscribe_theme_choice(Box::new(move |now| told.lock().unwrap().push(now)))
            .await
            .unwrap()
    };
    let writes = json!({
        "method": "PUT", "path": r"/account_data/net\.oele\.smaltino\.theme",
        "token": token(&app), "bodies": true,
    });
    let slow = proxy
        .add(&with(&writes, json!({ "action": "stall", "times": 1 })))
        .await;
    let (first, (second, third, ())) = tokio::join!(app.set_theme_choice(nord.clone()), async {
        proxy
            .wait_for("the first choice, held up", &writes, one_held)
            .await;
        tokio::join!(
            app.set_theme_choice(dracula),
            app.set_theme_choice(teal.clone()),
            async {
                // Time for these to overtake the first, if they are sent.
                tokio::time::sleep(Duration::from_millis(500)).await;
                assert_eq!(app.theme_choice().await, teal, "the latest, at once");
                proxy.remove(slow).await;
            }
        )
    });
    first.unwrap();
    second.unwrap();
    third.unwrap();
    // The one before the last was never sent: another had followed it by then.
    let sent: Vec<ThemeChoice> = proxy
        .log_settled(&writes)
        .await
        .iter()
        .map(|p| serde_json::from_str(p.body.as_deref().expect("a body")).unwrap())
        .collect();
    assert_eq!(sent, [nord.clone(), teal.clone()]);
    let there = api_login(&lab, &name, "tesse-secret-1").await;
    let kept: ThemeChoice = reqwest::Client::new()
        .get(format!(
            "{lab}/_matrix/client/v3/user/{}/account_data/net.oele.smaltino.theme",
            app.user_id()
        ))
        .bearer_auth(there)
        .send()
        .await
        .expect("lab server reachable")
        .json()
        .await
        .unwrap();
    assert_eq!(kept, teal, "what the account keeps");
    assert_eq!(app.theme_choice().await, teal);
    // The apps draw what they are told: never back to the first while the last was under way.
    assert!(
        !told.lock().unwrap().contains(&nord),
        "told of a choice that was over: {told:?}"
    );
}

/// Two settings about pictures changed at the same moment, which are kept in one piece of
/// the account's data: neither undoes the other.
#[tokio::test(flavor = "multi_thread")]
async fn two_picture_settings_changed_at_once_are_both_kept() {
    use smaltino_core::ShowMedia;
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("tonko{}", common::run());
    register(&lab, &name, "tonko-secret-1").await;
    let (app, _sub, _rooms) = syncing(&store, &lab, &name, "tonko-secret-1").await;
    let before = app.picture_rules().await.unwrap();
    assert!(before.invite_pictures && before.media != ShowMedia::Never);
    let (media, invites) = tokio::join!(
        app.set_media_shown(ShowMedia::Never),
        app.set_invite_pictures(false)
    );
    media.unwrap();
    invites.unwrap();
    let after = app.picture_rules().await.unwrap();
    assert_eq!(
        (after.media, after.invite_pictures),
        (ShowMedia::Never, false)
    );
}

/// The ways homeservers have had of naming the SFU of calls (`MatrixRTC`, MSC4143), newest
/// first: what the proxy makes the lab server look like in the tests below. A call finds
/// its SFU through vermiculatum, which asks the specified route first, then the proposal's,
/// and reads the well-known last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SfuNamed {
    /// As Matrix 1.20 specifies it: `GET /_matrix/client/v1/rtc/transports`, the list
    /// under `transports`, the SFU as an `m.livekit` transport with its `url` alone; no
    /// route of the proposal's, nothing in the well-known, and no `org.matrix.msc4143` (the
    /// unstable flag) in `/versions`.
    AsSpecified,
    /// A homeserver of Matrix 1.20 that has dropped the flags of what it now has under the
    /// specified names: `v1.20` among its versions, and none of `org.matrix.msc4143`,
    /// `org.matrix.msc4143.stable`, `org.matrix.msc4354` or `org.matrix.msc4354.stable` in
    /// `/versions`, nor `org.matrix.msc4195.stable` (the homeserver's `LiveKit` tokens, not in
    /// 1.20: its `get_token` still answers, unnamed); its SFU as [`Self::AsSpecified`] has it.
    /// Sticky events are specified in 1.20 too, so the call of the test is in sticky
    /// memberships (`m.rtc.member`, [`Self::sticky`]), sent with the stable
    /// `sticky_duration_ms`.
    OfMatrix120Alone,
    /// As the proposal had it before it was merged: only
    /// `/_matrix/client/unstable/org.matrix.msc4143/rtc/transports`, the list under
    /// `rtc_transports`; nothing in the well-known, and no `org.matrix.msc4143.stable`.
    AsProposed,
    /// As [`Self::AsProposed`], but the specified route answers 404 with `M_NOT_FOUND`, as
    /// some homeservers do for a route they do not have (others say `M_UNRECOGNIZED`).
    /// Vermiculatum took that for "gone" and gave up the call; since aa1a746 it asks the next
    /// route.
    NotFoundAtTheSpecifiedRoute,
    /// From before there was a route: neither one, the SFU in the well-known
    /// (`org.matrix.msc4143.rtc_foci`) as a standalone token service (a `livekit`
    /// transport with its `livekit_service_url` and no `url`), no `get_token` at the
    /// homeserver, and no `org.matrix.msc4143.stable`.
    InTheWellKnown,
    /// None: the specified route answers an empty list, the proposal's is not there, and the
    /// well-known names no SFU, as the lab Synapse has it. Not one to call through
    /// ([`a_call_at_a_homeserver_without_an_sfu_ends_at_once_and_asks_for_one_once`]).
    Nowhere,
}

const STABLE_TRANSPORTS: &str = r"^/_matrix/client/v1/rtc/transports";
const UNSTABLE_TRANSPORTS: &str = r"^/_matrix/client/unstable/org\.matrix\.msc4143/rtc/transports";
const WELL_KNOWN: &str = r"^/\.well-known/matrix/client";
const VERSIONS: &str = r"^/_matrix/client/versions";
/// The homeserver's tokens for an SFU (MSC4195), at either of its routes.
const GET_TOKEN: &str = r"/rtc/livekit/get_token";
/// The `OpenID` token that a standalone token service takes in return for one.
const OPENID: &str = r"/openid/request_token";

/// The SFU of the lab server, as its well-known names it: where it is, and the token service
/// in front of it. Where the lab has none (Synapse), one that is not there: the tests below
/// then see how it is found, and leave out the call.
struct LabSfu {
    url: String,
    service_url: String,
    there: bool,
}

async fn lab_sfu(lab: &str) -> LabSfu {
    let known: serde_json::Value = reqwest::get(format!("{lab}/.well-known/matrix/client"))
        .await
        .expect("lab server reachable")
        .json()
        .await
        .unwrap_or_default();
    let focus = known["org.matrix.msc4143.rtc_foci"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|focus| {
            Some((
                focus["url"].as_str()?,
                focus["livekit_service_url"].as_str()?,
            ))
        });
    match focus {
        Some((url, service_url)) => LabSfu {
            url: url.to_owned(),
            service_url: service_url.to_owned(),
            there: true,
        },
        None => LabSfu {
            url: "wss://sfu.invalid/livekit/sfu".to_owned(),
            service_url: "https://sfu.invalid/livekit/jwt".to_owned(),
            there: false,
        },
    }
}

impl SfuNamed {
    /// The transports that such a homeserver offers, as vermiculatum gives them.
    fn offered(self, sfu: &LabSfu) -> serde_json::Value {
        match self {
            Self::AsSpecified
            | Self::OfMatrix120Alone
            | Self::AsProposed
            | Self::NotFoundAtTheSpecifiedRoute => {
                json!([{ "type": "m.livekit", "url": sfu.url }])
            }
            Self::InTheWellKnown => {
                json!([{ "type": "livekit", "livekit_service_url": sfu.service_url }])
            }
            Self::Nowhere => json!([]),
        }
    }

    /// The routes, and their answers, that finding the SFU takes at such a homeserver: the
    /// newest first, the next only where the one before is not there.
    fn routes(self) -> &'static [(&'static str, Option<u16>)] {
        match self {
            Self::AsSpecified | Self::OfMatrix120Alone | Self::Nowhere => &[("v1", Some(200))],
            Self::AsProposed | Self::NotFoundAtTheSpecifiedRoute => {
                &[("v1", Some(404)), ("unstable", Some(200))]
            }
            Self::InTheWellKnown => &[("v1", Some(404)), ("unstable", Some(404))],
        }
    }

    /// How many times `app` looked for the SFU through the proxy, each time asking the
    /// routes in the order of [`Self::routes`] and nothing else; fails the test otherwise.
    /// (Read once the proxy has noted each answer: right after the app found its SFU, the
    /// last one can still be without its status.)
    async fn asked(self, proxy: &Proxy, app: &App) -> usize {
        let asked = proxy
            .log_settled(&json!({ "path": "/rtc/transports", "token": token(app) }))
            .await;
        let routes: Vec<(&str, Option<u16>)> = asked
            .iter()
            .map(|a| {
                let route = if a.path.starts_with("/_matrix/client/v1/") {
                    "v1"
                } else {
                    "unstable"
                };
                (route, a.status)
            })
            .collect();
        let expected = self.routes();
        assert!(
            !routes.is_empty() && routes.chunks(expected.len()).all(|each| each == expected),
            "the routes asked, {self:?}: {routes:?}, each time {expected:?}"
        );
        routes.len() / expected.len()
    }

    /// Whether the call of the test is in sticky memberships (`m.rtc.member`, MSC4143), in a
    /// room where neither may write call.member state: where that is what tells this kind of
    /// homeserver from another.
    fn sticky(self) -> bool {
        self == Self::OfMatrix120Alone
    }

    /// Has the proxy make the lab server such a homeserver for everyone who signs in through
    /// it. Before anyone does: a client keeps what `/versions` and the well-known said.
    #[allow(clippy::too_many_lines)] // one homeserver after the other
    async fn rules(self, proxy: &Proxy, sfu: &LabSfu) {
        let unknown = json!({
            "action": "answer", "status": 404,
            "json": { "errcode": "M_UNRECOGNIZED", "error": "Unrecognized request" },
        });
        let path = |path: &str| json!({ "path": path });
        let strip = |member: serde_json::Value| json!({ "action": "strip", "member": member });
        let answer = |body: serde_json::Value| json!({ "action": "answer", "json": body });
        let offered = self.offered(sfu);
        let rules = match self {
            Self::AsSpecified | Self::Nowhere => vec![
                with(
                    &path(STABLE_TRANSPORTS),
                    answer(json!({ "transports": offered })),
                ),
                with(&path(UNSTABLE_TRANSPORTS), unknown),
                with(
                    &path(WELL_KNOWN),
                    strip(json!(["org.matrix.msc4143.rtc_foci"])),
                ),
                with(
                    &path(VERSIONS),
                    strip(json!(["unstable_features", "org.matrix.msc4143"])),
                ),
            ],
            Self::OfMatrix120Alone => vec![
                with(
                    &path(STABLE_TRANSPORTS),
                    answer(json!({ "transports": offered })),
                ),
                with(&path(UNSTABLE_TRANSPORTS), unknown),
                with(
                    &path(WELL_KNOWN),
                    strip(json!(["org.matrix.msc4143.rtc_foci"])),
                ),
                with(&path(VERSIONS), answer(of_matrix_1_20(proxy).await)),
            ],
            Self::AsProposed => vec![
                with(&path(STABLE_TRANSPORTS), unknown),
                with(
                    &path(UNSTABLE_TRANSPORTS),
                    answer(json!({ "rtc_transports": offered })),
                ),
                with(
                    &path(WELL_KNOWN),
                    strip(json!(["org.matrix.msc4143.rtc_foci"])),
                ),
                with(
                    &path(VERSIONS),
                    strip(json!(["unstable_features", "org.matrix.msc4143.stable"])),
                ),
            ],
            Self::NotFoundAtTheSpecifiedRoute => vec![
                with(
                    &path(STABLE_TRANSPORTS),
                    json!({
                        "action": "answer", "status": 404,
                        "json": { "errcode": "M_NOT_FOUND", "error": "Not found" },
                    }),
                ),
                with(
                    &path(UNSTABLE_TRANSPORTS),
                    answer(json!({ "rtc_transports": offered })),
                ),
                with(
                    &path(WELL_KNOWN),
                    strip(json!(["org.matrix.msc4143.rtc_foci"])),
                ),
                with(
                    &path(VERSIONS),
                    strip(json!(["unstable_features", "org.matrix.msc4143.stable"])),
                ),
            ],
            Self::InTheWellKnown => vec![
                with(&path(STABLE_TRANSPORTS), unknown.clone()),
                with(&path(UNSTABLE_TRANSPORTS), unknown.clone()),
                with(&path(GET_TOKEN), unknown),
                with(
                    &path(WELL_KNOWN),
                    answer(json!({
                        "m.homeserver": { "base_url": proxy.url() },
                        "org.matrix.msc4143.rtc_foci": offered,
                    })),
                ),
                with(
                    &path(VERSIONS),
                    strip(json!(["unstable_features", "org.matrix.msc4143.stable"])),
                ),
            ],
        };
        for rule in &rules {
            proxy.add(rule).await;
        }
    }
}

/// What the lab server answers to `/versions` as a homeserver of Matrix 1.20 would that no
/// longer names the flags of what it has under the specified names
/// ([`SfuNamed::OfMatrix120Alone`]). Asked through `proxy` before it has rules.
async fn of_matrix_1_20(proxy: &Proxy) -> serde_json::Value {
    let mut said: serde_json::Value =
        reqwest::get(format!("{}/_matrix/client/versions", proxy.url()))
            .await
            .expect("lab server reachable")
            .json()
            .await
            .expect("a JSON answer");
    let versions = said["versions"].as_array_mut().expect("versions");
    if !versions.contains(&json!("v1.20")) {
        versions.push(json!("v1.20"));
    }
    let features = said["unstable_features"]
        .as_object_mut()
        .expect("unstable features");
    for flag in [
        "org.matrix.msc4143",
        "org.matrix.msc4143.stable",
        "org.matrix.msc4354",
        "org.matrix.msc4354.stable",
        "org.matrix.msc4195.stable",
    ] {
        features.remove(flag);
    }
    said
}

/// Has a third person (`admin`) create a room that is not encrypted, with `host` and `guest`
/// in it, where neither may write call.member state (50) but both may send `m.rtc.member`
/// (0), and whose call slot is open (MSC4143), and leave it to the two of them; returns its
/// ID once both see each other alone in it. A call there is in sticky memberships, where the
/// homeserver keeps sticky events, or not at all.
async fn restricted_call_room(
    (lab, admin): (&str, &str),
    proxy: &Proxy,
    store: &StoreConfig,
    (host, host_rooms): (&App, &mut watch::Receiver<Vec<RoomSummary>>),
    (guest, guest_rooms): (&App, &mut watch::Receiver<Vec<RoomSummary>>),
) -> String {
    register(lab, admin, "admin-secret-1").await;
    let (admin, _admin_sub, _admin_rooms) =
        syncing(store, proxy.url(), admin, "admin-secret-1").await;
    let room = admin
        .create_room(
            Some("Restricted calls"),
            &[host.user_id().to_owned(), guest.user_id().to_owned()],
            false,
            None,
        )
        .await
        .unwrap();
    for (app, rooms, who) in [
        (host, &mut *host_rooms, "host"),
        (guest, &mut *guest_rooms, "guest"),
    ] {
        wait_for(rooms, &format!("the {who}'s invitation"), |rooms| {
            find(rooms, &room)
                .filter(|r| r.membership == Membership::Invited)
                .map(|_| ())
        })
        .await;
        app.join_room(&room).await.unwrap();
    }
    let state = format!("{}/_matrix/client/v3/rooms/{room}/state", proxy.url());
    let http = reqwest::Client::new();
    let levels_at = format!("{state}/m.room.power_levels/");
    let mut levels: serde_json::Value = http
        .get(&levels_at)
        .bearer_auth(token(&admin))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    levels["events"][vermiculatum::room_state::EVENT_TYPE] = 50.into();
    levels["events"][vermiculatum::sticky::STABLE_EVENT_TYPE] = 0.into();
    for (path, content) in [
        (levels_at.clone(), levels),
        (
            format!("{state}/m.rtc.slot/m.call%23room"),
            json!({ "status": "open", "application": { "type": "m.call" } }),
        ),
    ] {
        http.put(&path)
            .bearer_auth(token(&admin))
            .json(&content)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
    }
    admin.leave_room(&room).await.unwrap();
    for (rooms, whose) in [(host_rooms, "host"), (guest_rooms, "guest")] {
        wait_for(
            rooms,
            &format!("the {whose} alone with the other"),
            |rooms| {
                find(rooms, &room)
                    .filter(|r| r.membership == Membership::Joined && r.member_count == 2)
                    .map(|_| ())
            },
        )
        .await;
    }
    room
}

/// Two people on a homeserver that names its SFU `named`: what a call there is set up with
/// is that SFU, found where that homeserver has it, and on a lab server with an SFU (not
/// Synapse's) they call each other through it: the host calls, the guest joins, or, where
/// the call is in sticky memberships ([`SfuNamed::sticky`]), is rung and answers.
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_call_through_the_sfu(named: SfuNamed, host_name: &str, guest_name: &str) {
    use vermiculatum::MatrixClient as _;
    let Some(lab) = lab_url() else { return };
    let sfu = lab_sfu(&lab).await;
    let proxy = Proxy::start(&lab);
    named.rules(&proxy, &sfu).await;
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    register(&lab, host_name, "host-secret-1").await;
    register(&lab, guest_name, "guest-secret-1").await;
    let (host, _host_sub, mut host_rooms) =
        syncing(&store, proxy.url(), host_name, "host-secret-1").await;
    let (guest, _guest_sub, mut guest_rooms) =
        syncing(&store, proxy.url(), guest_name, "guest-secret-1").await;

    // What a call is set up with (vermiculatum's `join` asks the same, when it is told of
    // no transports): the homeserver's SFU, asked for at the newest route it has.
    let client = vermiculatum_matrix_sdk::SdkClient::new(host.client().clone()).unwrap();
    let found = client
        .rtc_transports()
        .await
        .expect("the transports, found");
    assert_eq!(
        serde_json::to_value(&found).unwrap(),
        named.offered(&sfu),
        "{named:?}"
    );
    assert_eq!(
        named.asked(&proxy, &host).await,
        1,
        "the routes asked, {named:?}"
    );
    if !sfu.there {
        eprintln!("SKIPPED the call: this homeserver has no SFU to call through");
        return;
    }

    // The call: both in it, each into the SFU, the guest also into the host's (for the
    // host's media).
    let room = if named.sticky() {
        restricted_call_room(
            (&lab, &format!("{host_name}admin")),
            &proxy,
            &store,
            (&host, &mut host_rooms),
            (&guest, &mut guest_rooms),
        )
        .await
    } else {
        call_room((&host, &mut host_rooms), (&guest, &mut guest_rooms)).await
    };
    let (to_rings, mut guest_rings) = collecting::<Vec<Ring>>();
    let _ringing = named.sticky().then(|| guest.subscribe_rings(to_rings));
    let (host_call, mut host_heard) = in_a_call(&host, &room).await.expect("the host in the call");
    let own = host_call.own_sfu().await.expect("the host into its SFU");
    assert!(own.url.starts_with("ws"), "{}", own.url);
    assert_eq!(
        own.token.split('.').count(),
        3,
        "not a token: {}",
        own.token
    );
    if named.sticky() {
        // (Answering: with nothing that rings, a member who may not write call.member state
        // has no way into the call.)
        let ring = wait_for(&mut guest_rings, "the guest rung", |all| {
            all.last()?
                .iter()
                .find(|r| r.rings && r.room_id == room && r.caller.user_id == host.user_id())
                .cloned()
        })
        .await;
        guest.dismiss_ring_event(&room, &ring.event_id).unwrap();
    }
    let (guest_call, mut guest_heard) = in_a_call(&guest, &room)
        .await
        .expect("the guest in the call");
    let both = |all: &Vec<CallUpdate>| {
        all.iter()
            .rev()
            .find_map(|u| match u {
                CallUpdate::Members { members, .. } => Some(members.clone()),
                _ => None,
            })
            .filter(|members| members.len() == 2)
    };
    let at_guest = wait_for(&mut guest_heard, "both in the call, at the guest", both).await;
    wait_for(&mut host_heard, "both in the call, at the host", both).await;
    let hosts = at_guest
        .iter()
        .find(|m| !m.own)
        .expect("the host, at the guest");
    assert_eq!(hosts.user_id, host.user_id());
    let theirs = guest_call
        .sfu_of(&hosts.member_id)
        .await
        .expect("the host's SFU, at the guest")
        .expect("an SFU the guest can get into");
    assert_eq!(theirs.url, own.url, "{named:?}");
    assert_eq!(
        theirs.token.split('.').count(),
        3,
        "not a token: {}",
        theirs.token
    );

    if named.sticky() {
        sticky_memberships_of_both(&proxy, &host, &guest, &room).await;
    }

    // The tokens came from the homeserver, or, from before it gave them, from the token
    // service the well-known names, for an OpenID token of the homeserver's. (The guest's
    // for the host's SFU came a moment ago: read once the proxy has noted the answers.)
    for (who, app) in [("host", &host), ("guest", &guest)] {
        let tokens = proxy
            .log_settled(&json!({ "path": GET_TOKEN, "token": token(app) }))
            .await;
        let openid = proxy
            .log_settled(&json!({ "method": "POST", "path": OPENID, "token": token(app) }))
            .await;
        let from_the_homeserver = tokens.iter().any(|t| t.status == Some(200));
        let from_the_service = openid.iter().any(|t| t.status == Some(200));
        if named == SfuNamed::InTheWellKnown {
            assert!(
                from_the_service && !from_the_homeserver,
                "the {who}'s tokens, {named:?}: {tokens:?} {openid:?}"
            );
        } else {
            assert!(
                from_the_homeserver && !from_the_service,
                "the {who}'s tokens, {named:?}: {tokens:?} {openid:?}"
            );
        }
    }

    // Each call asked for the SFU as above: the newest route first, an older one only where
    // the newer one is not there.
    assert!(
        named.asked(&proxy, &host).await >= 2,
        "the host's call, {named:?}"
    );
    assert!(
        named.asked(&proxy, &guest).await >= 1,
        "the guest's call, {named:?}"
    );

    guest_call.leave();
    wait_for(
        &mut guest_heard,
        "the end of the call, at the guest",
        |all| {
            all.iter()
                .any(|u| matches!(u, CallUpdate::Ended { problem: None }))
                .then_some(())
        },
    )
    .await;
    host_call.leave();
    wait_for(&mut host_heard, "the end of the call, at the host", |all| {
        all.iter()
            .any(|u| matches!(u, CallUpdate::Ended { problem: None }))
            .then_some(())
    })
    .await;
}

/// Both are in the call of `room` in sticky memberships of the accepted format
/// (`m.rtc.member`), neither in call.member state, and each sent its own with the stable
/// `sticky_duration_ms`, as on a homeserver of Matrix 1.20 that names no flag of MSC4354.
async fn sticky_memberships_of_both(proxy: &Proxy, host: &App, guest: &App, room: &str) {
    let sdk_room = host
        .client()
        .get_room(<&matrix_sdk::ruma::RoomId>::try_from(room).unwrap())
        .unwrap();
    for app in [host, guest] {
        let who = app.user_id();
        // (A membership comes back with sync, a moment after its sender is in the call.)
        let mut sticky = false;
        for _ in 0..100 {
            sticky = sdk_room.sticky_events().live().iter().any(|e| {
                e.key.sender.as_str() == who
                    && e.key.event_type.to_string() == vermiculatum::sticky::STABLE_EVENT_TYPE
            });
            if sticky {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(sticky, "{who} in the call in a sticky m.rtc.member");
        // (Back with sync, the membership can be ahead of the proxy's note of its answer.)
        let sent = proxy
            .log_settled(&json!({
                "method": "PUT", "token": token(app),
                "path": r"/send/m\.rtc\.member/[^?]*\?(.*&)?sticky_duration_ms=",
            }))
            .await;
        assert!(
            sent.iter().any(|s| s.status == Some(200)),
            "{who}'s membership sent with the stable sticky_duration_ms: {sent:?}"
        );
        let prefixed_in_path = proxy
            .log(&json!({ "path": r"msc4354", "token": token(app) }))
            .await;
        let prefixed_in_body = proxy
            .log(&json!({ "body": r"msc4354\.sticky_duration_ms", "token": token(app) }))
            .await;
        assert!(
            prefixed_in_path.is_empty() && prefixed_in_body.is_empty(),
            "{who} sent nothing with MSC4354's prefix: {prefixed_in_path:?} {prefixed_in_body:?}"
        );
    }
    let in_state = vermiculatum_matrix_sdk::member_events(&sdk_room)
        .await
        .unwrap()
        .iter()
        .any(|e| e.content["application"] == "m.call");
    assert!(!in_state, "nobody in the call by room state");
}

/// A homeserver of Matrix 1.20, which names its SFU at the specified route alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_finds_its_sfu_at_the_route_matrix_specifies() {
    let run = common::run();
    let (host, guest) = (format!("rtcspechost{run}"), format!("rtcspecguest{run}"));
    Box::pin(a_call_through_the_sfu(SfuNamed::AsSpecified, &host, &guest)).await;
}

/// A homeserver of Matrix 1.20 that names none of the flags of MSC4143 and MSC4354 any more:
/// it has sticky events, and two who may not write call.member state call each other in
/// sticky memberships, sent with the stable `sticky_duration_ms`.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_finds_its_sfu_and_sticky_events_at_a_homeserver_of_matrix_1_20_alone() {
    let run = common::run();
    let (host, guest) = (format!("rtc120host{run}"), format!("rtc120guest{run}"));
    Box::pin(a_call_through_the_sfu(
        SfuNamed::OfMatrix120Alone,
        &host,
        &guest,
    ))
    .await;
}

/// A homeserver from before MSC4143 was merged, with only the proposal's route.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_finds_its_sfu_at_the_route_of_the_proposal() {
    let run = common::run();
    let (host, guest) = (format!("rtcprophost{run}"), format!("rtcpropguest{run}"));
    Box::pin(a_call_through_the_sfu(SfuNamed::AsProposed, &host, &guest)).await;
}

/// A homeserver with only the proposal's route, which answers `M_NOT_FOUND` at the specified
/// one: the call asks the proposal's route next, and works.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_finds_its_sfu_past_a_route_not_found() {
    let run = common::run();
    let (host, guest) = (format!("rtcnfhost{run}"), format!("rtcnfguest{run}"));
    Box::pin(a_call_through_the_sfu(
        SfuNamed::NotFoundAtTheSpecifiedRoute,
        &host,
        &guest,
    ))
    .await;
}

/// A homeserver from before either route, which names a token service in its well-known.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_finds_its_sfu_in_the_well_known_of_a_homeserver_without_a_route() {
    let run = common::run();
    let (host, guest) = (format!("rtcwellhost{run}"), format!("rtcwellguest{run}"));
    Box::pin(a_call_through_the_sfu(
        SfuNamed::InTheWellKnown,
        &host,
        &guest,
    ))
    .await;
}

/// A homeserver that offers no SFU ([`SfuNamed::Nowhere`], as the lab Synapse): a call
/// there ends at once, as it always did, with why in plain words, which the apps show as why
/// it ended (in vermiculatum's, "no `LiveKit` transport to publish on", until 23 December
/// 2026). The homeserver is asked for its SFU once, as the call is joined, and not again:
/// vermiculatum's `join`, told of no transports, asked twice more (its own call once more),
/// past what the app had refused of them (`transport.rs`). Nothing of the call goes out: no
/// membership, no ring, no token asked for.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_at_a_homeserver_without_an_sfu_ends_at_once_and_asks_for_one_once() {
    let Some(lab) = lab_url() else { return };
    let named = SfuNamed::Nowhere;
    let proxy = Proxy::start(&lab);
    named.rules(&proxy, &lab_sfu(&lab).await).await;
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("rtcnonehost{}", common::run());
    register(&lab, &name, "host-secret-1").await;
    let (host, _host_sub, _host_rooms) = syncing(&store, proxy.url(), &name, "host-secret-1").await;
    let room = host
        .create_room(Some("Calls"), &[], false, None)
        .await
        .unwrap();

    let (on_update, mut heard) = collecting::<CallUpdate>();
    let call = host
        .join_call(&room, on_update)
        .await
        .expect("the call, which ends at once");
    let told = wait_for(&mut heard, "the end of the call", |all| {
        all.iter()
            .any(|u| matches!(u, CallUpdate::Ended { .. }))
            .then(|| all.clone())
    })
    .await;
    let [CallUpdate::Ended { problem: Some(why) }] = told.as_slice() else {
        panic!("told otherwise: {told:?}")
    };
    assert_eq!(
        why,
        "This homeserver has no call server, so calls can't be made here."
    );
    // (An app may get to this answer before it gets to what its listener was told.)
    let refused = call.own_sfu().await.err().map(|e| e.to_string());
    assert_eq!(refused.as_ref(), Some(why), "an SFU of a call that is over");

    assert_eq!(named.asked(&proxy, &host).await, 1, "the routes asked");
    let of_the_call =
        format!(r"call\.member|rtc\.member|delayed_event|/send/|{GET_TOKEN}|{OPENID}");
    let sent = proxy
        .log(&json!({ "path": of_the_call, "token": token(&host) }))
        .await;
    assert!(sent.is_empty(), "sent for the call: {sent:?}");
}

/// Whether the server takes `password` for `name` now.
async fn takes(lab: &str, name: &str, password: &str) -> bool {
    let body = json!({
        "type": "m.login.password", "password": password,
        "identifier": { "type": "m.id.user", "user": name },
    });
    reqwest::Client::new()
        .post(format!("{lab}/_matrix/client/v3/login"))
        .json(&body)
        .send()
        .await
        .expect("lab server reachable")
        .status()
        .is_success()
}

/// The account's password changed, its recovery key checked and used, and the account
/// deleted, where the connection breaks off under the request (a lab server restarted under
/// it, in the iOS nightly of 22 December 2026) or the server refuses it: the failure is told
/// apart (`Failure`), for the apps to say it in plain words rather than the core's ("error
/// sending request for url (…/account/deactivate): … os error 54"), with the server's own
/// words of a refusal; also where the SDK passes it on inside its secret storage's errors, as
/// it does for the recovery key. The server had nothing of it, and asked again it goes through.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn an_account_change_cut_off_or_refused_is_told_apart_and_goes_through_again() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let name = format!("rhoda{}", common::run());
    register(&lab, &name, "rhoda-secret-1").await;
    let (rhoda, _rhoda_sub, _rhoda_rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "rhoda-secret-1").await;
    // Each cut once, where it goes with the password, after the server has asked for that:
    // it never reaches the server.
    let cut = |path: &str| json!({ "action": "fail", "method": "POST", "path": path, "body": "\"auth\"", "times": 1 });

    proxy.add(&cut("/account/password$")).await;
    let cut_off = rhoda
        .change_password("rhoda-secret-1", "rhoda-secret-2")
        .await;
    let Err(failed) = cut_off else {
        panic!("the password changed through a broken connection")
    };
    assert_eq!(failed.failure(), Failure::NoConnection, "{failed:?}");
    assert!(
        takes(&lab, &name, "rhoda-secret-1").await,
        "the old password still"
    );
    // A refusal the core has no words for: the server's own words with it.
    let weak = json!({
        "action": "answer", "method": "POST", "path": "/account/password$", "times": 1,
        "status": 400, "json": { "errcode": "M_WEAK_PASSWORD", "error": "Password is too short." },
    });
    proxy.add(&weak).await;
    let refused = rhoda.change_password("rhoda-secret-1", "r").await;
    let Err(refused) = refused else {
        panic!("the password changed though refused")
    };
    assert_eq!(
        refused.failure(),
        Failure::Refused(Some("Password is too short.".to_owned())),
        "{refused:?}"
    );
    // The wrong password is the core's own words, as before.
    let wrong = rhoda
        .change_password("not the password", "rhoda-secret-2")
        .await;
    assert!(
        matches!(&wrong, Err(e) if matches!(e, smaltino_core::Error::WrongPassword) && e.failure() == Failure::Other),
        "{wrong:?}"
    );
    rhoda
        .change_password("rhoda-secret-1", "rhoda-secret-2")
        .await
        .unwrap();
    assert!(
        takes(&lab, &name, "rhoda-secret-2").await,
        "the new password"
    );

    // The recovery key's steps first read the key's description from the server (the SDK's
    // secret storage, which passes a failure on inside an error of its own). Every such read
    // is cut while the rule stands: the SDK reads it by itself too, after the key is made.
    let key = rhoda.new_recovery_key().await.unwrap();
    let described =
        json!({ "method": "GET", "path": "/account_data/m\\.secret_storage\\.default_key$" });
    let mut rule = described.clone();
    rule["action"] = json!("fail");
    let cutting = proxy.add(&rule).await;
    for (step, cut_off) in [
        ("checked", rhoda.check_recovery_key(&key).await.map(|_| ())),
        ("used", rhoda.recover(&key).await),
    ] {
        let Err(failed) = cut_off else {
            panic!("the recovery key {step} through a broken connection")
        };
        assert_eq!(
            failed.failure(),
            Failure::NoConnection,
            "{step}: {failed:?}"
        );
        assert!(
            failed.message().contains("error sending request"),
            "what the core says of it, for the log: {failed:?}"
        );
    }
    proxy.remove(cutting).await;
    let mut rule = described.clone();
    rule["action"] = json!("answer");
    rule["status"] = json!(403);
    rule["json"] = json!({ "errcode": "M_FORBIDDEN", "error": "Not now" });
    let refusing = proxy.add(&rule).await;
    let refused = rhoda.check_recovery_key(&key).await;
    let Err(refused) = refused else {
        panic!("the recovery key checked though refused: {refused:?}")
    };
    assert_eq!(
        refused.failure(),
        Failure::Refused(Some("Not now".to_owned())),
        "{refused:?}"
    );
    proxy.remove(refusing).await;
    assert!(
        rhoda.check_recovery_key(&key).await.unwrap(),
        "the key checked, asked again"
    );
    let reads = proxy.log_settled(&described).await;
    assert!(
        reads.iter().any(|p| p.fault.as_deref() == Some("fail")),
        "the request cut off at the proxy: {reads:#?}"
    );

    proxy.add(&cut("/account/deactivate$")).await;
    let cut_off = rhoda.delete_account("rhoda-secret-2", false).await;
    let Err(failed) = cut_off else {
        panic!("the account deleted through a broken connection")
    };
    assert_eq!(failed.failure(), Failure::NoConnection, "{failed:?}");
    assert!(
        failed.message().contains("error sending request"),
        "what the core says of it, for the log: {failed:?}"
    );
    assert!(
        takes(&lab, &name, "rhoda-secret-2").await,
        "the account still there"
    );
    let cut = proxy
        .log_settled(&json!({ "method": "POST", "path": "/account/deactivate$" }))
        .await;
    assert!(
        cut.iter().any(|p| p.fault.as_deref() == Some("fail")),
        "the request cut off at the proxy: {cut:#?}"
    );
    rhoda.delete_account("rhoda-secret-2", false).await.unwrap();
    assert!(
        !takes(&lab, &name, "rhoda-secret-2").await,
        "nobody signs in to it again"
    );
}

/// A device woken for a ring (`ring_end`: iOS's extension for notifications, the web's service
/// worker) on a poor network. Its first question, for the ring itself, fails for a moment:
/// once a server in trouble (502), once a connection that breaks. It asks again a second
/// later, as it asks again at each look after that, and reads what became of the ring: given
/// up, once the one who called has left. It ended at once as "Unknown" instead, and the ring's
/// notification stood until the ring's own time was up (23 December 2026). What the
/// homeserver refuses, as it would every time, still ends it at once, asked once: a ring that
/// is not there (404), one not to be read (403).
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_woken_device_asks_again_for_a_ring_it_could_not_get() {
    use smaltino_core::{RingEnd, ring_end};
    let Some(lab) = lab_url() else { return };
    let run = common::run();
    let (caller_name, reader_name) = (format!("woecall{run}"), format!("woeread{run}"));
    let caller_id = register(&lab, &caller_name, "caller-secret-1").await;
    let reader_id = register(&lab, &reader_name, "reader-secret-1").await;
    let caller = api_login(&lab, &caller_name, "caller-secret-1").await;
    let dir = tempfile::tempdir().unwrap();
    let reader = common::sign_in(&store_in(&dir), &lab, &reader_name, "reader-secret-1").await;
    let made = json!({ "name": "Dial tone", "preset": "private_chat", "invite": [reader_id] });
    let room = api(&lab, &caller, reqwest::Method::POST, "createRoom", made).await["room_id"]
        .as_str()
        .expect("a room ID")
        .to_owned();
    let joining = format!("rooms/{room}/join");
    api(
        &lab,
        &token(&reader),
        reqwest::Method::POST,
        &joining,
        json!({}),
    )
    .await;
    // The one who calls in the room's call by a membership in its state (MSC3401), and out
    // of it again: no SFU, so on any homeserver.
    let membership = format!("rooms/{room}/state/org.matrix.msc3401.call.member/_{caller_id}_WOE");
    let in_call = json!({
        "application": "m.call", "call_id": "", "scope": "m.room", "device_id": "WOE",
        "expires": 3_600_000,
        "focus_active": { "type": "livekit", "focus_selection": "oldest_membership" },
        "foci_preferred": [{
            "type": "livekit", "livekit_service_url": "https://sfu.example", "livekit_alias": room,
        }],
    });
    api(&lab, &caller, reqwest::Method::PUT, &membership, in_call).await;
    let sent = u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap();
    let word = json!({
        "m.mentions": { "room": true }, "notification_type": "ring", "m.call.intent": "audio",
        "sender_ts": sent, "lifetime": 90_000,
    });
    let path = format!("rooms/{room}/send/org.matrix.msc4075.rtc.notification/woering");
    let rung = api(&lab, &caller, reqwest::Method::PUT, &path, word).await["event_id"]
        .as_str()
        .expect("the ring's event ID")
        .to_owned();

    // The woken device asks through the proxy.
    let proxy = Proxy::start(&lab);
    let mut session = reader.session().clone();
    session.homeserver = proxy.url().to_owned();
    let look = |event_id: &str, seconds: u64| {
        let (session, room, event_id) = (session.clone(), room.clone(), event_id.to_owned());
        tokio::spawn(async move {
            let began = std::time::Instant::now();
            let end = ring_end(&session, &room, &event_id, Duration::from_secs(seconds)).await;
            (end, began.elapsed())
        })
    };
    let the_ring = json!({ "method": "GET", "path": "/event/" });
    let the_room = json!({ "method": "GET", "path": "/state$" });

    // Its first question fails twice for a moment, then is answered.
    proxy
        .add(&with(
            &the_ring,
            json!({ "action": "fail", "status": 502, "times": 1 }),
        ))
        .await;
    proxy
        .add(&with(&the_ring, json!({ "action": "fail", "times": 1 })))
        .await;
    let looking = look(&rung, 30);
    proxy
        .wait_for("the ring had, or the look over", &the_ring, |asked| {
            (looking.is_finished() || asked.iter().any(|p| p.status == Some(200))).then_some(())
        })
        .await;
    if looking.is_finished() {
        let (end, took) = looking.await.unwrap();
        panic!(
            "over as {end:?} after {took:?}, its first question having failed: {:#?}",
            proxy.log_settled(&the_ring).await
        );
    }
    let asked = proxy.log_settled(&the_ring).await;
    let faults: Vec<_> = asked
        .iter()
        .map(|p| (p.fault.as_deref(), p.status))
        .collect();
    assert_eq!(
        faults,
        [
            (Some("fail"), Some(502)),
            (Some("fail"), Some(0)),
            (None, Some(200))
        ],
        "the ring asked for three times: {asked:#?}"
    );
    // Asked again as each look is: a second after the question before it failed.
    for pair in asked.windows(2) {
        let failed = pair[0].at + pair[0].ms.expect("the failed question over");
        assert!(
            pair[1].at >= failed + 900,
            "asked again {} ms after it failed: {asked:#?}",
            pair[1].at.saturating_sub(failed)
        );
    }
    api(&lab, &caller, reqwest::Method::PUT, &membership, json!({})).await;
    let (end, took) = looking.await.unwrap();
    eprintln!(
        "{:>6} ms  given up, read after the ring was had",
        took.as_millis()
    );
    assert_eq!(end, RingEnd::GivenUp, "the ring, once had");

    // A ring that is not there: the homeserver says so, and it is not asked again.
    let since = proxy.log(&json!({})).await.last().map_or(0, |p| p.id);
    let missing = format!("$woenothere{run}");
    let (end, took) = look(&missing, 30).await.unwrap();
    let asked = proxy
        .log_settled(&with(&the_ring, json!({ "since": since })))
        .await;
    eprintln!("{:>6} ms  {end:?}, for a ring not there", took.as_millis());
    assert_eq!(end, RingEnd::Unknown, "a ring not there");
    assert_eq!(
        asked.iter().map(|p| p.status).collect::<Vec<_>>(),
        [Some(404)],
        "a ring not there, asked for once: {asked:#?}"
    );
    assert!(took < Duration::from_secs(15), "over only after {took:?}");
    let looks = proxy.log(&with(&the_room, json!({ "since": since }))).await;
    assert!(
        looks.is_empty(),
        "looked at the room all the same: {looks:#?}"
    );

    // One not to be read: the same.
    proxy
        .add(&with(
            &the_ring,
            json!({
                "action": "answer", "status": 403, "times": 1,
                "json": { "errcode": "M_FORBIDDEN", "error": "not to be read" },
            }),
        ))
        .await;
    let since = proxy.log(&json!({})).await.last().map_or(0, |p| p.id);
    let (end, took) = look(&rung, 30).await.unwrap();
    let asked = proxy
        .log_settled(&with(&the_ring, json!({ "since": since })))
        .await;
    eprintln!(
        "{:>6} ms  {end:?}, for a ring not to be read",
        took.as_millis()
    );
    assert_eq!(end, RingEnd::Unknown, "a ring not to be read");
    assert_eq!(
        asked.iter().map(|p| p.status).collect::<Vec<_>>(),
        [Some(403)],
        "a ring not to be read, asked for once: {asked:#?}"
    );
    assert!(took < Duration::from_secs(15), "over only after {took:?}");
    let looks = proxy.log(&with(&the_room, json!({ "since": since }))).await;
    assert!(
        looks.is_empty(),
        "looked at the room all the same: {looks:#?}"
    );
}

/// Without an answer from the server about who voted, a poll is not changed, and nothing waits
/// to change it later, when somebody can have voted: the failure is told as one of the
/// connection, for the apps to say so in their own words. With the connection back the same
/// change goes through, at one question to the server.
#[tokio::test(flavor = "multi_thread")]
async fn a_poll_is_not_changed_while_the_server_cannot_say_who_voted() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let name = format!("pollcut{}", common::run());
    register(&lab, &name, "poll-secret-1").await;
    let (asker, _asker_sub, _asker_rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "poll-secret-1").await;
    let room = asker
        .create_room(Some("Clays"), &[], false, None)
        .await
        .unwrap();
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = asker.open_timeline(&room, on_items).await.unwrap();
    let clays = ["Stoneware", "Porcelain"].map(str::to_owned);
    timeline
        .send_poll("Which clay?", &clays, false, false)
        .await
        .unwrap();
    let asks = |items: &[TimelineItem]| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                id,
                event_id: Some(_),
                body: EventBody::Poll { question, .. },
                editable: true,
                ..
            } => Some((id.clone(), question.clone())),
            _ => None,
        })
    };
    let (id, _) = wait_for(&mut items, "the poll on the server", |items| asks(items)).await;

    let about_it = json!({ "method": "GET", "path": "/relations/" });
    let mut cut = about_it.clone();
    cut["action"] = json!("fail");
    let cutting = proxy.add(&cut).await;
    let failed = timeline
        .edit_poll(&id, "Which glaze?", &clays, false, false)
        .await
        .expect_err("a poll changed without knowing who voted");
    assert_eq!(failed.failure(), Failure::NoConnection, "{failed:?}");
    proxy.remove(cutting).await;
    let since = proxy.log(&json!({})).await.last().map_or(0, |p| p.id);
    timeline.send_text("said after it").await.unwrap();
    wait_for(&mut items, "what was said after it", |items| {
        is_sent(items, "said after it")
    })
    .await;
    assert_eq!(asks(&items.borrow()).unwrap().1, "Which clay?");
    let sent = proxy
        .log_settled(&json!({ "method": "PUT", "path": "/send/", "since": since }))
        .await;
    assert_eq!(sent.len(), 1, "the change went out later: {sent:#?}");

    let since = proxy.log(&json!({})).await.last().map_or(0, |p| p.id);
    timeline
        .edit_poll(&id, "Which glaze?", &clays, false, false)
        .await
        .unwrap();
    wait_for(&mut items, "the change", |items| {
        (asks(items)?.1 == "Which glaze?").then_some(())
    })
    .await;
    let questions = proxy
        .log_settled(&with(&about_it, json!({ "since": since })))
        .await;
    assert_eq!(questions.len(), 1, "{questions:#?}");
}

/// A server that will not make so many link previews at once says nothing of the page: the link is
/// asked about again the next time it is shown, and its preview is there then. One that has no
/// preview is not asked about again meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_preview_refused_as_too_many_at_once_is_asked_for_again() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    // (The lab Synapse says that it makes none.)
    proxy.add(&previews_said(None, Some(true))).await;
    let dir = tempfile::tempdir().unwrap();
    let name = format!("manylinks{}", common::run());
    register(&lab, &name, "links-secret-1").await;
    let (reader, _reader_sub, _reader_rooms) =
        syncing(&store_in(&dir), proxy.url(), &name, "links-secret-1").await;
    let room = reader
        .create_room(Some("Links"), &[], false, None)
        .await
        .unwrap();
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = reader.open_timeline(&room, on_items).await.unwrap();
    timeline.send_text("see here").await.unwrap();
    wait_for(&mut items, "the room, as the server has it", |items| {
        is_sent(items, "see here")
    })
    .await;

    let about_links = json!({ "method": "GET", "path": "/preview_url" });
    let refusing = proxy
        .add(&with(
            &about_links,
            json!({
                "action": "answer", "status": 429,
                "json": { "errcode": "M_LIMIT_EXCEEDED", "error": "Too many", "retry_after_ms": 50 },
            }),
        ))
        .await;
    let text = "https://glass.example.org/";
    let preview = reader.link_preview(&room, text, None, false).await.unwrap();
    assert_eq!(preview, None);
    let refused = proxy.log_settled(&about_links).await;
    assert!(
        !refused.is_empty() && refused.iter().all(|p| p.status == Some(429)),
        "{refused:#?}"
    );
    proxy.remove(refusing).await;

    let answering = proxy
        .add(&with(
            &about_links,
            json!({ "action": "answer", "json": { "og:title": "Glass" } }),
        ))
        .await;
    let preview = reader.link_preview(&room, text, None, false).await.unwrap();
    assert_eq!(
        preview.and_then(|preview| preview.title).as_deref(),
        Some("Glass")
    );
    proxy.remove(answering).await;

    let since = proxy.log(&json!({})).await.last().map_or(0, |p| p.id);
    proxy
        .add(&with(
            &about_links,
            json!({
                "action": "answer", "status": 404,
                "json": { "errcode": "M_NOT_FOUND", "error": "No such page" },
            }),
        ))
        .await;
    for _ in 0..2 {
        let text = "https://kiln.example.net/";
        let preview = reader.link_preview(&room, text, None, false).await.unwrap();
        assert_eq!(preview, None);
    }
    let asked = proxy
        .log_settled(&with(&about_links, json!({ "since": since })))
        .await;
    assert_eq!(asked.len(), 1, "{asked:#?}");
}
