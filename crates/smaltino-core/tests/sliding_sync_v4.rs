//! Sliding sync as MSC4186 was accepted (`POST /_matrix/client/v4/sync`), which the
//! vendored SDK speaks to a server that does (`vendor/matrix-sdk/src/sliding_sync/v4.rs`).
//! Neither lab server speaks it, so these tests have a stand-in homeserver that answers
//! what each test says, and look at what the SDK asked of it and what it made of the
//! answers. They need no lab server.

use std::time::Duration;

use matrix_sdk::{
    Client, RoomState, SessionMeta, SessionTokens, SlidingSync, SlidingSyncList, SlidingSyncMode,
    authentication::matrix::MatrixSession,
    ruma::{
        MilliSecondsSinceUnixEpoch, OwnedRoomId,
        api::client::sync::sync_events::msc4186::request::{
            AccountData, E2EE, ExtensionRoomConfig, ListFilters, Receipts, RoomSubscription,
            StickyEvents, ToDevice, Typing,
        },
        assign,
        events::{
            StateEventType,
            receipt::{ReceiptThread, ReceiptType},
        },
        owned_room_id, owned_user_id,
        presence::PresenceState,
        uint,
    },
    sliding_sync::VersionBuilder,
};
use serde_json::{Value, json};
use wiremock::{
    Mock, MockServer, Request, ResponseTemplate,
    matchers::{method, path},
};

const ME: &str = "@me:example.org";
const FRIEND: &str = "@friend:example.org";
const V4: &str = "/_matrix/client/v4/sync";
const UNSTABLE: &str = "/_matrix/client/unstable/org.matrix.simplified_msc3575/sync";
const OLD_FLAG: &str = "org.matrix.simplified_msc3575";
const STABLE_FLAG: &str = "org.matrix.simplified_msc3575.stable";

fn joined_room() -> OwnedRoomId {
    owned_room_id!("!tea:example.org")
}

fn invited_room() -> OwnedRoomId {
    owned_room_id!("!invitation:example.org")
}

/// A homeserver whose `/versions` advertises `flags`.
async fn server(flags: &[&str]) -> MockServer {
    if std::env::var_os("RUST_LOG").is_some() {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
            .with_test_writer()
            .try_init();
    }
    let server = MockServer::start().await;
    let features: serde_json::Map<String, Value> = flags
        .iter()
        .map(|flag| ((*flag).to_owned(), Value::Bool(true)))
        .collect();
    Mock::given(method("GET"))
        .and(path("/_matrix/client/versions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "versions": ["v1.11"],
            "unstable_features": features,
        })))
        .mount(&server)
        .await;
    server
}

/// Answers sync requests at `at` with what `answers` gives for the request's `pos`, which is
/// in the body of the accepted form and in the query of the unstable one.
async fn answering(
    server: &MockServer,
    at: &str,
    answers: impl Fn(Option<&str>) -> Value + Send + Sync + 'static,
) {
    Mock::given(method("POST"))
        .and(path(at))
        .respond_with(move |request: &Request| {
            let body = request.body_json::<Value>().unwrap_or(Value::Null);
            let in_query = request
                .url
                .query_pairs()
                .find(|(name, _)| name == "pos")
                .map(|(_, pos)| pos.into_owned());
            let pos = body
                .get("pos")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or(in_query);
            ResponseTemplate::new(200).set_body_json(answers(pos.as_deref()))
        })
        .mount(server)
        .await;
}

/// Answers requests at `at` as a server that does not know the endpoint.
async fn unrecognized(server: &MockServer, at: &str) {
    Mock::given(method("POST"))
        .and(path(at))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({
            "errcode": "M_UNRECOGNIZED",
            "error": "Unrecognized request",
        })))
        .mount(server)
        .await;
}

/// A signed-in client of `server`, built as a resumed session of the app builds it.
async fn client(server: &MockServer) -> Client {
    let client = Client::builder()
        .homeserver_url(server.uri())
        .sliding_sync_version_builder(VersionBuilder::Unstable)
        .build()
        .await
        .unwrap();
    client
        .restore_session(MatrixSession {
            meta: SessionMeta {
                user_id: owned_user_id!("@me:example.org"),
                device_id: "SMALTINO".into(),
            },
            tokens: SessionTokens {
                access_token: "token".to_owned(),
                refresh_token: None,
            },
        })
        .await
        .unwrap();
    client
}

/// A sliding sync like the app's room list: a list, a room subscription and the
/// extensions for rooms.
async fn room_list_sync(client: &Client) -> SlidingSync {
    let sync = client
        .sliding_sync("room-list")
        .unwrap()
        .add_list(
            SlidingSyncList::builder("all")
                .sync_mode(SlidingSyncMode::new_selective().add_range(0..=19))
                .timeline_limit(10)
                .required_state(vec![
                    (StateEventType::RoomName, String::new()),
                    (StateEventType::RoomMember, "$LAZY".to_owned()),
                    (StateEventType::RoomMember, "$ME".to_owned()),
                    (StateEventType::CallMember, "*".to_owned()),
                ])
                .filters(Some(assign!(ListFilters::default(), {
                    is_invite: Some(false),
                }))),
        )
        .with_account_data_extension(assign!(AccountData::default(), { enabled: Some(true) }))
        .with_receipt_extension(assign!(Receipts::default(), {
            enabled: Some(true),
            rooms: Some(vec![ExtensionRoomConfig::AllSubscribed]),
        }))
        .with_typing_extension(assign!(Typing::default(), { enabled: Some(true) }))
        .build()
        .await
        .unwrap();
    sync.add_room_subscriptions(
        &[&joined_room()],
        Some(assign!(RoomSubscription::default(), {
            required_state: vec![(StateEventType::from("*"), "*".to_owned())],
            timeline_limit: uint!(20),
        })),
        false,
    );
    sync
}

/// The bodies of the requests that reached `at`, in order, with their query strings.
async fn asked(server: &MockServer, at: &str) -> Vec<(Option<String>, Value)> {
    server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .filter(|request| request.url.path() == at)
        .map(|request| {
            (
                request.url.query().map(str::to_owned),
                request.body_json::<Value>().unwrap(),
            )
        })
        .collect()
}

fn event(kind: &str, state_key: Option<&str>, sender: &str, id: &str, content: Value) -> Value {
    let mut event = json!({
        "type": kind,
        "sender": sender,
        "event_id": id,
        "origin_server_ts": 1_700_000_000_000_u64,
    });
    event["content"] = content;
    if let Some(state_key) = state_key {
        event["state_key"] = json!(state_key);
    }
    event
}

/// The first answer in the accepted form: a room the user is in, with two messages from
/// a friend and a state entry that was deleted; an invitation; a receipt, someone typing
/// and account data.
fn first_v4_answer() -> Value {
    json!({
        "pos": "1",
        "lists": { "all": { "count": 2 } },
        "rooms": {
            joined_room(): {
                "initial": true,
                "membership": "join",
                "lists": ["all"],
                "name": "Tea",
                "bump_stamp": 7,
                "joined_count": 2,
                "invited_count": 0,
                "num_live": 2,
                "prev_batch": "p1",
                "required_state": [
                    event("m.room.create", Some(""), FRIEND, "$create", json!({ "room_version": "11" })),
                    event("m.room.name", Some(""), FRIEND, "$name", json!({ "name": "Tea" })),
                    event("m.room.member", Some(ME), ME, "$me", json!({ "membership": "join" })),
                    event("m.room.member", Some(FRIEND), FRIEND, "$friend", json!({ "membership": "join" })),
                    { "type": "m.room.topic", "state_key": "" },
                ],
                "timeline": [
                    event("m.room.message", None, FRIEND, "$m1", json!({ "msgtype": "m.text", "body": "Tea?" })),
                    event("m.room.message", None, FRIEND, "$m2", json!({ "msgtype": "m.text", "body": "Now?" })),
                ],
            },
            invited_room(): {
                "membership": "invite",
                "bump_stamp": 3,
                "stripped_state": [
                    { "type": "m.room.name", "state_key": "", "sender": FRIEND, "content": { "name": "Invitation" } },
                    { "type": "m.room.member", "state_key": ME, "sender": FRIEND, "content": { "membership": "invite" } },
                ],
            },
        },
        "extensions": {
            "account_data": { "global": [{ "type": "org.example.seen", "content": { "seen": true } }] },
            "receipts": { "rooms": { joined_room(): { "$m1": { "m.read": { FRIEND: { "ts": 1 } } } } } },
            "typing": { "rooms": { joined_room(): { "user_ids": [FRIEND] } } },
        },
    })
}

/// The answer after that: the invitation was declined (on another device).
fn second_v4_answer() -> Value {
    json!({
        "pos": "2",
        "rooms": {
            invited_room(): {
                "membership": "leave",
                "stripped_state": [
                    { "type": "m.room.member", "state_key": ME, "sender": ME, "content": { "membership": "leave" } },
                ],
            },
        },
    })
}

/// An answer in the old, unstable form, which is what Synapse gives.
fn unstable_answer(pos: &str) -> Value {
    json!({
        "pos": pos,
        "lists": { "all": { "count": 1 } },
        "rooms": {
            joined_room(): {
                "initial": true,
                "name": "Tea",
                "notification_count": 2,
                "highlight_count": 0,
                "required_state": [
                    event("m.room.create", Some(""), FRIEND, "$create", json!({ "room_version": "11" })),
                    event("m.room.name", Some(""), FRIEND, "$name", json!({ "name": "Tea" })),
                    event("m.room.member", Some(ME), ME, "$me", json!({ "membership": "join" })),
                ],
                "timeline": [
                    event("m.room.message", None, FRIEND, &format!("$m{pos}"), json!({ "msgtype": "m.text", "body": "Tea?" })),
                ],
            },
        },
    })
}

/// Waits until `check` holds, for at most five seconds.
async fn eventually(what: &str, mut check: impl AsyncFnMut() -> bool) {
    for _ in 0..100 {
        if check().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{what} did not come about");
}

/// Against a server that speaks MSC4186 as it was accepted: the request goes to
/// `/v4/sync` with everything in its body, in the accepted shape, and the answer is taken
/// in: rooms, their state and events, the unread count, an invitation from stripped
/// state, and the extensions.
#[tokio::test]
async fn a_server_that_speaks_v4_gets_v4() {
    let server = server(&[OLD_FLAG, STABLE_FLAG]).await;
    answering(&server, V4, |pos| match pos {
        None => first_v4_answer(),
        Some("1") => second_v4_answer(),
        Some(_) => json!({ "pos": "3" }),
    })
    .await;
    unrecognized(&server, UNSTABLE).await;
    let client = client(&server).await;
    // Presence goes with each sync; "offline" is what is sent when the user hides it.
    client
        .set_presence(PresenceState::Offline, None, false)
        .await
        .unwrap();
    let sync = room_list_sync(&client).await;

    sync.sync_once().await.unwrap();
    sync.sync_once().await.unwrap();

    // What was asked: all at /v4/sync, nothing in the query, all in the body.
    assert!(
        asked(&server, UNSTABLE).await.is_empty(),
        "the unstable form was asked"
    );
    let requests = asked(&server, V4).await;
    assert_eq!(requests.len(), 2);
    assert_accepted_form(&requests);

    // What was taken in: the room, its state and its events.
    let room = client.get_room(&joined_room()).expect("the room is known");
    assert_eq!(room.state(), RoomState::Joined);
    assert_eq!(room.name().as_deref(), Some("Tea"));
    assert_eq!(room.joined_members_count(), 2);
    let (cache, _drop) = client
        .event_cache()
        .unwrap()
        .room(room.room_id())
        .await
        .unwrap();
    eventually("the two messages in the event cache", async || {
        cache.events().await.unwrap().len() == 2
    })
    .await;
    // The unread count is the SDK's own, from the events and receipts it has: the
    // accepted form has no notification_count, and none is needed.
    eventually("two unread messages", async || {
        room.num_unread_messages() == 2
    })
    .await;
    assert_eq!(room.unread_notification_counts().notification_count, 0);
    // The receipt came without the event around it, and was taken in.
    let receipt = room
        .load_user_receipt(
            ReceiptType::Read,
            &ReceiptThread::Unthreaded,
            FRIEND.try_into().unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        receipt.map(|(event_id, _)| event_id.to_string()).as_deref(),
        Some("$m1")
    );
    // Global account data.
    assert!(
        client
            .account()
            .account_data_raw("org.example.seen".into())
            .await
            .unwrap()
            .is_some()
    );

    // The invitation, from stripped state, and that it was declined.
    let invitation = client
        .get_room(&invited_room())
        .expect("the invitation is known");
    assert_eq!(
        invitation.state(),
        RoomState::Left,
        "the declined invitation is left"
    );
}

/// The invitation of the answer above, before it was declined.
#[tokio::test]
async fn an_invitation_comes_as_stripped_state() {
    let server = server(&[STABLE_FLAG]).await;
    answering(&server, V4, |_| first_v4_answer()).await;
    let client = client(&server).await;
    let sync = room_list_sync(&client).await;

    sync.sync_once().await.unwrap();

    let invitation = client
        .get_room(&invited_room())
        .expect("the invitation is known");
    assert_eq!(invitation.state(), RoomState::Invited);
    assert_eq!(invitation.name().as_deref(), Some("Invitation"));
}

/// The sticky events extension (MSC4480, for MSC4354's sticky events), which the room list
/// asks for: in either form it goes under its unstable key, the only one it has, with what
/// the SDK asked; and the sticky events it brings beside a room's timeline are taken in.
/// The accepted form had it left out, and a sticky event came in the timeline only: of a
/// room asked for with its latest event alone, one with more after it was never seen, such
/// as who joined a call (2026-12-01).
#[tokio::test]
async fn the_sticky_events_extension_goes_and_comes_in_either_form() {
    const STICKY: &str = "org.matrix.msc4354.sticky_events";
    let now = u64::from(MilliSecondsSinceUnixEpoch::now().get());
    let mut membership = event(
        "org.matrix.msc4143.rtc.member",
        None,
        FRIEND,
        "$sticky",
        json!({ "msc4354_sticky_key": "friend-device", "application": "m.call" }),
    );
    membership["origin_server_ts"] = json!(now);
    membership["msc4354_sticky"] = json!({ "duration_ms": 3_600_000 });
    let extension = json!({ "rooms": { joined_room(): { "events": [membership] } } });

    for (flag, at, asked_for) in [
        (
            STABLE_FLAG,
            V4,
            // `*` among the rooms is all room subscriptions, which no `rooms` is there.
            json!({ "enabled": true, "limit": 20, "lists": ["all"] }),
        ),
        (
            OLD_FLAG,
            UNSTABLE,
            json!({ "enabled": true, "limit": 20, "lists": ["all"], "rooms": ["*"] }),
        ),
    ] {
        let server = server(&[flag]).await;
        let extension = extension.clone();
        answering(&server, at, move |_| {
            let mut answer = if at == V4 {
                first_v4_answer()
            } else {
                unstable_answer("1")
            };
            // Lattice sends the stable event in the timeline. Its remaining duration
            // keeps the membership live even when the device's clock is ahead.
            let mut stable = event("m.rtc.member", None, FRIEND, "$stable-timeline", json!({
                "sticky_key": "handset", "slot_id": "m.call#room",
                "member": {"id": "handset", "membership": "join"}, "application": {"type":"m.call"}
            }));
            stable["sticky"] = json!({"duration_ms": 60_000});
            stable["unsigned"] = json!({"sticky_duration_remaining_ms": 30_000});
            answer["rooms"][joined_room().as_str()]["timeline"] = json!([stable]);
            answer["extensions"][STICKY] = extension.clone();
            answer
        })
        .await;
        let client = client(&server).await;
        let sync = client
            .sliding_sync("room-list")
            .unwrap()
            .add_list(
                SlidingSyncList::builder("all")
                    .sync_mode(SlidingSyncMode::new_selective().add_range(0..=19))
                    .timeline_limit(1)
                    .required_state(vec![(StateEventType::RoomMember, "$ME".to_owned())]),
            )
            .with_sticky_events_extension(assign!(StickyEvents::default(), {
                enabled: Some(true),
                limit: Some(uint!(20)),
                lists: Some(vec!["all".to_owned()]),
                rooms: Some(vec![ExtensionRoomConfig::AllSubscribed]),
            }))
            .build()
            .await
            .unwrap();

        sync.sync_once().await.unwrap();

        let requests = asked(&server, at).await;
        assert_eq!(requests.len(), 1, "{at}");
        assert_eq!(
            requests[0].1["extensions"],
            json!({ STICKY: asked_for }),
            "{at}"
        );
        let room = client.get_room(&joined_room()).expect("the room is known");
        assert_eq!(room.state(), RoomState::Joined, "{at}");
        eventually(
            &format!("the sticky event taken in, from {at}"),
            async || {
                let live = room.sticky_events().live();
                live.iter().any(|e| e.event_id == "$sticky")
                    && live.iter().any(|e| {
                        e.event_id == "$stable-timeline"
                            && e.key.event_type.to_string() == "m.rtc.member"
                            && e.key.sticky_key == "handset"
                    })
            },
        )
        .await;
    }
}

/// Against a server that advertises the accepted form but answers it with 404
/// `M_UNRECOGNIZED`: the same request goes out in the unstable form at once, and every
/// request after it too, without asking `/v4/sync` again.
#[tokio::test]
async fn a_server_without_v4_gets_the_unstable_form_and_keeps_it() {
    let server = server(&[OLD_FLAG, STABLE_FLAG]).await;
    unrecognized(&server, V4).await;
    answering(&server, UNSTABLE, |pos| {
        unstable_answer(match pos {
            None => "1",
            Some("1") => "2",
            Some(_) => "3",
        })
    })
    .await;
    let client = client(&server).await;
    let sync = room_list_sync(&client).await;

    sync.sync_once().await.unwrap();
    sync.sync_once().await.unwrap();
    sync.sync_once().await.unwrap();

    assert_eq!(asked(&server, V4).await.len(), 1, "/v4/sync was asked once");
    let requests = asked(&server, UNSTABLE).await;
    assert_eq!(requests.len(), 3);
    assert_unstable_form(&requests);
    let room = client.get_room(&joined_room()).expect("the room is known");
    assert_eq!(room.name().as_deref(), Some("Tea"));
}

/// Against a server like the lab's Synapse and asaroton, which advertise the unstable form
/// only: that form, and `/v4/sync` is never asked.
#[tokio::test]
async fn a_server_with_the_unstable_flag_only_gets_what_it_got_before() {
    let server = server(&[OLD_FLAG]).await;
    answering(&server, UNSTABLE, |pos| {
        unstable_answer(if pos.is_none() { "1" } else { "2" })
    })
    .await;
    let client = client(&server).await;
    let sync = room_list_sync(&client).await;

    sync.sync_once().await.unwrap();
    sync.sync_once().await.unwrap();

    assert!(asked(&server, V4).await.is_empty(), "/v4/sync was asked");
    let requests = asked(&server, UNSTABLE).await;
    assert_eq!(requests.len(), 2);
    assert_unstable_form(&requests);
    let room = client.get_room(&joined_room()).expect("the room is known");
    assert_eq!(room.unread_notification_counts().notification_count, 2);
}

/// Against a server that advertises the unstable form but answers it with 404
/// `M_UNRECOGNIZED`, and speaks the accepted one: that one, from then on.
#[tokio::test]
async fn a_server_that_only_speaks_v4_gets_it_whatever_it_advertises() {
    let server = server(&[OLD_FLAG]).await;
    unrecognized(&server, UNSTABLE).await;
    answering(&server, V4, |pos| match pos {
        None => first_v4_answer(),
        Some(_) => json!({ "pos": "3" }),
    })
    .await;
    let client = client(&server).await;
    let sync = room_list_sync(&client).await;

    sync.sync_once().await.unwrap();
    sync.sync_once().await.unwrap();

    assert_eq!(asked(&server, UNSTABLE).await.len(), 1);
    assert_eq!(asked(&server, V4).await.len(), 2);
    assert_eq!(
        client.get_room(&joined_room()).map(|room| room.state()),
        Some(RoomState::Joined)
    );
}

/// The requests of [`room_list_sync`] in the accepted form: nothing in the query, and the
/// body as MSC4186 has it.
fn assert_accepted_form(requests: &[(Option<String>, Value)]) {
    let (query, first) = &requests[0];
    assert_eq!(*query, None, "the query string is empty");
    assert_eq!(first.get("pos"), None, "a first request has no pos");
    assert_eq!(first["conn_id"], "room-list");
    assert_eq!(first["timeout"], 30_000);
    assert_eq!(first["set_presence"], "offline");
    let list = &first["lists"]["all"];
    assert_eq!(list["range"], json!([0, 19]));
    assert_eq!(list.get("ranges"), None);
    assert_eq!(list["timeline_limit"], 10);
    assert_eq!(list["filters"], json!({ "is_invited": false }));
    assert_eq!(
        list["required_state"],
        json!({
            "include": [
                { "type": "m.room.name", "state_key": "" },
                { "type": "m.room.member", "state_key": ME },
                { "type": "org.matrix.msc3401.call.member" },
            ],
            "lazy_members": true,
        })
    );
    assert_eq!(
        first["room_subscriptions"][joined_room().as_str()],
        json!({ "required_state": { "include": [{}] }, "timeline_limit": 20 })
    );
    assert_eq!(
        first["extensions"],
        json!({
            "account_data": { "enabled": true },
            "receipts": { "enabled": true },
            "typing": { "enabled": true },
        })
    );
    let (query, second) = &requests[1];
    assert_eq!(*query, None);
    assert_eq!(second["pos"], "1");
    assert_eq!(second["timeout"], 30_000);
    assert_eq!(second["set_presence"], "offline");
}

/// The unstable form: `pos` and `timeout` in the query, `ranges` and pairs of required
/// state in the body.
fn assert_unstable_form(requests: &[(Option<String>, Value)]) {
    for (number, (query, body)) in requests.iter().enumerate() {
        let query = query.as_deref().unwrap_or_default();
        assert!(query.contains("timeout=30000"), "query {query:?}");
        assert_eq!(query.contains("pos="), number > 0, "query {query:?}");
        assert_eq!(body.get("pos"), None);
        assert_eq!(body.get("timeout"), None);
        let list = &body["lists"]["all"];
        assert_eq!(list["ranges"], json!([[0, 19]]));
        assert_eq!(
            list["required_state"],
            json!([
                ["m.room.name", ""],
                ["m.room.member", "$LAZY"],
                ["m.room.member", "$ME"],
                ["org.matrix.msc3401.call.member", "*"],
            ])
        );
        assert_eq!(list["filters"], json!({ "is_invite": false }));
        assert_eq!(
            body["extensions"]["receipts"],
            json!({ "enabled": true, "rooms": ["*"] })
        );
    }
}

/// The encryption sync: to-device messages come under `messages`; an answer without an
/// `e2ee` section (nothing changed) leaves the one-time key count as it was, and does not
/// make the SDK upload a new batch of keys after every such answer; and a section that
/// leaves the count out says the server has no keys left, so the SDK uploads more.
#[tokio::test]
async fn the_key_counts_of_an_e2ee_section_and_of_none() {
    let server = server(&[STABLE_FLAG]).await;
    Mock::given(method("POST"))
        .and(path("/_matrix/client/v3/keys/upload"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "one_time_key_counts": { "signed_curve25519": 50 },
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/_matrix/client/v3/keys/query"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "device_keys": {}, "failures": {},
        })))
        .mount(&server)
        .await;
    let ping = |n: u32| {
        json!({
            "next_batch": format!("td{n}"),
            "messages": [{ "type": "org.example.ping", "sender": FRIEND, "content": { "n": n } }],
        })
    };
    let fifty = json!({
        "device_one_time_keys_count": { "signed_curve25519": 50 },
        "device_unused_fallback_key_types": ["signed_curve25519"],
    });
    let none_left = json!({
        "device_one_time_keys_count": {},
        "device_unused_fallback_key_types": ["signed_curve25519"],
    });
    answering(&server, V4, move |pos| match pos {
        None => json!({ "pos": "1", "extensions": { "e2ee": fifty, "to_device": ping(1) } }),
        // Nothing changed for the keys, so no e2ee section; a to-device message came.
        Some("1") => json!({ "pos": "2", "extensions": { "to_device": ping(2) } }),
        Some("2") => json!({ "pos": "3", "extensions": { "to_device": ping(3) } }),
        // Others took all the keys.
        Some("3") => json!({ "pos": "4", "extensions": { "e2ee": none_left } }),
        Some(_) => json!({ "pos": "5" }),
    })
    .await;
    let client = client(&server).await;
    let sync = client
        .sliding_sync("encryption")
        .unwrap()
        .with_to_device_extension(assign!(ToDevice::default(), { enabled: true }))
        .with_e2ee_extension(assign!(E2EE::default(), { enabled: true }))
        .build()
        .await
        .unwrap();
    // (The first upload, with the device's keys and its first one-time keys, goes with the
    // first request. A fallback key, the device's first, may follow on its own. What taking
    // in an answer makes due goes up right after it: matrix-sdk 0.20, #6753; before, with
    // the next request.)
    let one_time_key_uploads = async || {
        server
            .received_requests()
            .await
            .unwrap()
            .into_iter()
            .filter(|request| request.url.path() == "/_matrix/client/v3/keys/upload")
            .filter(|request| {
                request
                    .body_json::<Value>()
                    .is_ok_and(|body| body.get("one_time_keys").is_some())
            })
            .count()
    };

    for _ in 0..3 {
        sync.sync_once().await.unwrap();
    }
    assert_eq!(
        one_time_key_uploads().await,
        1,
        "one-time keys were uploaded again"
    );

    sync.sync_once().await.unwrap();
    assert_eq!(
        one_time_key_uploads().await,
        2,
        "no keys were uploaded when none were left"
    );

    sync.sync_once().await.unwrap();
    assert_eq!(
        one_time_key_uploads().await,
        2,
        "one-time keys were uploaded again after the new ones"
    );

    let requests = asked(&server, V4).await;
    assert_eq!(
        requests[0].1["extensions"],
        json!({ "to_device": { "enabled": true }, "e2ee": { "enabled": true } })
    );
    // Each to-device batch was taken in: the next request goes on from it.
    let since: Vec<_> = requests
        .iter()
        .map(|(_, body)| {
            body["extensions"]["to_device"]["since"]
                .as_str()
                .map(str::to_owned)
        })
        .collect();
    let td = |n: u32| Some(format!("td{n}"));
    assert_eq!(since, [None, td(1), td(2), td(3), td(3)]);
}

/// Answers sync requests at `at` with what `answers` gives for the request's `conn_id` and
/// `pos` (accepted form only), after `wait` when the request has a `pos` (a long poll).
async fn answering_by_connection(
    server: &MockServer,
    at: &str,
    wait: Duration,
    answers: impl Fn(&str, Option<&str>) -> Value + Send + Sync + 'static,
) {
    Mock::given(method("POST"))
        .and(path(at))
        .respond_with(move |request: &Request| {
            let body = request.body_json::<Value>().unwrap_or(Value::Null);
            let conn_id = body["conn_id"].as_str().unwrap_or_default();
            let pos = body.get("pos").and_then(Value::as_str);
            let answer = ResponseTemplate::new(200).set_body_json(answers(conn_id, pos));
            if pos.is_some() {
                answer.set_delay(wait)
            } else {
                answer
            }
        })
        .mount(server)
        .await;
}

/// The keys endpoints, answered as a server that keeps fifty one-time keys.
async fn keys(server: &MockServer) {
    Mock::given(method("POST"))
        .and(path("/_matrix/client/v3/keys/upload"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "one_time_key_counts": { "signed_curve25519": 50 },
        })))
        .mount(server)
        .await;
    Mock::given(method("POST"))
        .and(path("/_matrix/client/v3/keys/query"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "device_keys": {}, "failures": {},
        })))
        .mount(server)
        .await;
}

/// What a server gets wrong in a way that leaves no doubt about what it meant is mended,
/// and read: `null` for lists and maps (an empty slice or map in Go), and typing and
/// receipts as whole events (the unstable form's way), as Lattice 0.2.5 answered. Before,
/// any of these but the receipts failed the whole answer, and with it the sync; the
/// receipts were lost.
#[tokio::test]
async fn a_room_list_answer_with_null_lists_and_whole_events_is_mended() {
    let server = server(&[STABLE_FLAG]).await;
    answering(&server, V4, |pos| match pos {
        None => json!({
            "pos": "1",
            "lists": { "all": { "count": 2 } },
            "rooms": {
                joined_room(): {
                    "initial": true,
                    "membership": "join",
                    "lists": ["all"],
                    "name": "Tea",
                    "avatar": null,
                    "heroes": null,
                    "required_state": [
                        event("m.room.create", Some(""), FRIEND, "$create", json!({ "room_version": "11" })),
                        event("m.room.name", Some(""), FRIEND, "$name", json!({ "name": "Tea" })),
                        event("m.room.member", Some(ME), ME, "$me", json!({ "membership": "join" })),
                    ],
                    "timeline": [
                        event("m.room.message", None, FRIEND, "$m1", json!({ "msgtype": "m.text", "body": "Tea?" })),
                    ],
                },
                invited_room(): {
                    "membership": "invite",
                    "lists": null,
                    "stripped_state": null,
                },
            },
            "extensions": {
                "account_data": { "global": [{ "type": "org.example.seen", "content": { "seen": true } }], "rooms": null },
                "receipts": { "rooms": { joined_room(): {
                    "type": "m.receipt",
                    "content": { "$m1": { "m.read": { FRIEND: { "ts": 1 } } } },
                } } },
                "typing": { "rooms": null },
            },
        }),
        Some("1") => json!({
            "pos": "2",
            "rooms": { joined_room(): { "timeline": null, "required_state": null } },
            "extensions": {
                "typing": { "rooms": { joined_room(): {
                    "type": "m.typing",
                    "content": { "typing": true, "user_ids": [FRIEND] },
                } } },
            },
        }),
        Some(_) => json!({ "pos": "3" }),
    })
    .await;
    let client = client(&server).await;
    let sync = room_list_sync(&client).await;

    sync.sync_once().await.unwrap();

    let room = client.get_room(&joined_room()).expect("the room is known");
    assert_eq!(room.name().as_deref(), Some("Tea"));
    let invitation = client
        .get_room(&invited_room())
        .expect("the invitation is known");
    assert_eq!(invitation.state(), RoomState::Invited);
    let receipt = room
        .load_user_receipt(
            ReceiptType::Read,
            &ReceiptThread::Unthreaded,
            FRIEND.try_into().unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        receipt.map(|(event_id, _)| event_id.to_string()).as_deref(),
        Some("$m1"),
        "the receipt in a whole event was taken in"
    );
    assert!(
        client
            .account()
            .account_data_raw("org.example.seen".into())
            .await
            .unwrap()
            .is_some()
    );

    let (_guard, mut typing) = room.subscribe_to_typing_notifications();
    sync.sync_once().await.unwrap();
    assert_eq!(
        typing.try_recv().unwrap(),
        [FRIEND.to_owned()],
        "typing in a whole event was taken in"
    );
}

/// The encryption sync's part of the test above, as Lattice 0.2.5 answered it: no fallback
/// key said with `null`, and a to-device message under `events`.
#[tokio::test]
async fn an_encryption_answer_with_null_fallback_key_types_is_mended() {
    let server = server(&[STABLE_FLAG]).await;
    keys(&server).await;
    answering(&server, V4, |pos| match pos {
        None => json!({
            "pos": "1",
            "extensions": {
                "e2ee": {
                    "device_one_time_keys_count": { "curve25519": 0, "signed_curve25519": 50 },
                    "device_unused_fallback_key_types": null,
                },
                "to_device": {
                    "events": [{ "type": "org.example.ping", "sender": FRIEND, "content": { "n": 1 } }],
                    "next_batch": "td1",
                },
            },
        }),
        Some(_) => json!({ "pos": "2" }),
    })
    .await;
    let client = client(&server).await;
    let encryption = client
        .sliding_sync("encryption")
        .unwrap()
        .with_to_device_extension(assign!(ToDevice::default(), { enabled: true }))
        .with_e2ee_extension(assign!(E2EE::default(), { enabled: true }))
        .build()
        .await
        .unwrap();

    encryption.sync_once().await.unwrap();
    encryption.sync_once().await.unwrap();

    let requests = asked(&server, V4).await;
    assert_eq!(
        requests[1].1["extensions"]["to_device"]["since"], "td1",
        "the to-device messages under `events` were taken in"
    );
    // An empty list of fallback key types: the SDK uploads a fallback key.
    eventually("a fallback key uploaded", async || {
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .filter(|request| request.url.path() == "/_matrix/client/v3/keys/upload")
            .any(|request| {
                request
                    .body_json::<Value>()
                    .is_ok_and(|body| body.get("fallback_keys").is_some())
            })
    })
    .await;
}

/// A sync whose answers cannot be read, even mended, is not asked again and again at once:
/// the sync service started it again the moment `/versions` answered, with the same request,
/// hundreds of times a second (seen with Lattice 0.2.5). Now it waits longer each time. And
/// stopping it while it waits is not held up.
#[tokio::test]
async fn a_sync_whose_answers_cannot_be_read_backs_off() {
    let server = server(&[STABLE_FLAG]).await;
    keys(&server).await;
    answering_by_connection(&server, V4, Duration::from_millis(500), |conn_id, pos| {
        match (conn_id, pos) {
            // A count that is no number: nothing to mend.
            ("encryption", _) => json!({
                "pos": "e1",
                "extensions": { "e2ee": {
                    "device_one_time_keys_count": "many",
                    "device_unused_fallback_key_types": [],
                } },
            }),
            (_, None) => json!({ "pos": "r1", "lists": { "all_rooms": { "count": 0 } } }),
            (_, Some(_)) => json!({ "pos": "r2" }),
        }
    })
    .await;
    let client = client(&server).await;
    let sync = matrix_sdk_ui::sync_service::SyncService::builder(client.clone())
        .with_offline_mode()
        .build()
        .await
        .unwrap();

    sync.start().await;
    tokio::time::sleep(Duration::from_secs(5)).await;

    let encryption_requests = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|request| request.url.path() == V4)
        .filter(|request| {
            request
                .body_json::<Value>()
                .is_ok_and(|body| body["conn_id"] == "encryption")
        })
        .count();
    // At once, at once, after 1 s, after 2 s more: four in five seconds (a few more for
    // a slow machine). Without the wait it was hundreds.
    assert!(
        (2..=8).contains(&encryption_requests),
        "{encryption_requests} requests of the encryption sync in five seconds"
    );

    let stopping = std::time::Instant::now();
    sync.stop().await;
    assert!(
        stopping.elapsed() < Duration::from_secs(2),
        "stopping took {:?}",
        stopping.elapsed()
    );
}

/// Signing in, the SDK looks for sliding sync. It finds a server whose `/versions` has the
/// flag of the accepted form only (before, it found none there), and a server that
/// advertises no form but has `/v4/sync`, which it asks; not one that has neither.
#[tokio::test]
async fn sign_in_finds_a_server_with_v4() {
    let sign_in = async |server: &MockServer| {
        Client::builder()
            .homeserver_url(server.uri())
            .sliding_sync_version_builder(VersionBuilder::Discover)
            .build()
            .await
    };

    let flagged = server(&[STABLE_FLAG]).await;
    let client = sign_in(&flagged).await;
    assert!(client.is_ok(), "{:?}", client.err());
    assert!(
        asked(&flagged, V4).await.is_empty(),
        "/v4/sync was asked needlessly"
    );

    let unflagged = server(&[]).await;
    Mock::given(method("POST"))
        .and(path(V4))
        .respond_with(ResponseTemplate::new(401).set_body_json(json!({
            "errcode": "M_MISSING_TOKEN",
            "error": "Missing access token",
        })))
        .mount(&unflagged)
        .await;
    let client = sign_in(&unflagged).await;
    assert!(client.is_ok(), "{:?}", client.err());

    let without = server(&[]).await;
    unrecognized(&without, V4).await;
    assert!(
        sign_in(&without).await.is_err(),
        "a server without sliding sync was taken"
    );
}

/// A cold room list and a full room subscription must both fetch an existing
/// room-call slot, including a closed slot that is no longer in the timeline.
#[tokio::test]
async fn cold_room_list_and_subscription_request_room_call_slots() {
    use futures_util::StreamExt;
    use matrix_sdk_ui::room_list_service::RoomListService;

    let server = server(&[STABLE_FLAG]).await;
    answering(&server, V4, |_| {
        json!({
            "pos": "1",
            "lists": { "all_rooms": { "count": 1 } },
            "rooms": { joined_room(): {
                "initial": true,
                "membership": "join",
                "lists": ["all_rooms"],
                "required_state": [
                    event("m.room.create", Some(""), FRIEND, "$create", json!({ "room_version": "11" })),
                    event("m.room.member", Some(ME), ME, "$me", json!({ "membership": "join" })),
                    event("m.rtc.slot", Some("m.call#room"), FRIEND, "$closed", json!({})),
                ],
            } },
        })
    })
    .await;

    let client = client(&server).await;
    let service = RoomListService::new(client.clone()).await.unwrap();
    let room_id = joined_room();
    service.set_room_subscriptions(&[&room_id]).await;
    std::pin::pin!(service.sync())
        .next()
        .await
        .unwrap()
        .unwrap();

    let requests = asked(&server, V4).await;
    let first = &requests[0].1;
    for settings in [
        &first["lists"]["all_rooms"],
        &first["room_subscriptions"][room_id.as_str()],
    ] {
        let selectors = settings["required_state"]["include"].as_array().unwrap();
        for event_type in ["m.rtc.slot", "org.matrix.msc4143.rtc.slot"] {
            let matching: Vec<_> = selectors
                .iter()
                .filter(|s| s["type"] == event_type)
                .collect();
            assert_eq!(
                matching.len(),
                2,
                "expected two precise selectors for {event_type}"
            );
            for key in ["m.call#room", "m.call#ROOM"] {
                assert!(
                    matching.iter().any(|s| s["state_key"] == key),
                    "missing {event_type} {key}"
                );
            }
        }
    }

    let room = client.get_room(&room_id).unwrap();
    assert!(
        room.get_state_event(StateEventType::from("m.rtc.slot"), "m.call#room")
            .await
            .unwrap()
            .is_some()
    );
}
