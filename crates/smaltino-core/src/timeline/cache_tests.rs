//! Exercise the view cache with SDK items from a room. Several snapshots deliberately use
//! the very same items while a room membership or a person's name becomes known.

use std::{sync::Arc, time::Duration};

use matrix_sdk::{
    Client, Room, SessionMeta, SessionTokens,
    authentication::matrix::MatrixSession,
    config::SyncSettings,
    ruma::{api::MatrixVersion, owned_user_id, room_id},
};
use matrix_sdk_ui::{eyeball_im::Vector, timeline::RoomExt};
use serde_json::{Value, json};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path},
};

use super::{EventBody, SdkItem, TimelineItem, Views, view};
use crate::clock::{Learning, now_ms};

const ME: &str = "@me:example.org";
const FRIEND: &str = "@friend:example.org";
const ROOM: &str = "!talk:example.org";
const ORIGIN: &str = "!origin:example.org";

fn event(id: &str, kind: &str, sender: &str, content: Value) -> Value {
    let mut event =
        json!({ "event_id": id, "type": kind, "sender": sender, "origin_server_ts": 1000 });
    event["content"] = content;
    event
}

pub(crate) fn member(user: &str, name: &str) -> Value {
    let mut member = event(
        &format!("$member-{name}"),
        "m.room.member",
        user,
        json!({ "membership": "join", "displayname": name }),
    );
    member["state_key"] = json!(user);
    member
}

pub(crate) async fn sync(server: &MockServer, client: &Client, response: Value) {
    Mock::given(method("GET"))
        .and(path("/_matrix/client/v3/sync"))
        .respond_with(ResponseTemplate::new(200).set_body_json(response))
        .up_to_n_times(1)
        .mount(server)
        .await;
    client
        .sync_once(SyncSettings::default().timeout(Duration::ZERO))
        .await
        .unwrap();
}

async fn room_with(events: Vec<Value>) -> (MockServer, Room, Vector<Arc<SdkItem>>) {
    let (server, client) = signed_in("DEVICE").await;
    let room = first_sync(&server, &client, events).await;
    let items = room.timeline().await.unwrap().items().await;
    (server, room, items)
}

/// The user `@me:example.org` signed in on `device`, at a homeserver that answers as it is told.
pub(crate) async fn signed_in(device: &str) -> (MockServer, Client) {
    let server = MockServer::builder().start().await;
    let client = Client::builder()
        .homeserver_url(server.uri())
        .server_versions([MatrixVersion::V1_11])
        .build()
        .await
        .unwrap();
    client
        .restore_session(MatrixSession {
            meta: SessionMeta {
                user_id: owned_user_id!("@me:example.org"),
                device_id: device.into(),
            },
            tokens: SessionTokens {
                access_token: "token".into(),
                refresh_token: None,
            },
        })
        .await
        .unwrap();
    (server, client)
}

async fn first_sync(server: &MockServer, client: &Client, events: Vec<Value>) -> Room {
    sync(
        server,
        client,
        json!({
            "next_batch": "first",
            "rooms": { "join": {
                ROOM: { "state": { "events": [member(ME, "Me"), member(FRIEND, "Friend")] },
                    "timeline": { "events": events },
                    "ephemeral": { "events": [{ "type": "m.receipt", "content": {
                        "$forward": { "m.read": { FRIEND: { "ts": 1000 }, ME: { "ts": 1000 } } }
                    }}] }
                },
                ORIGIN: { "state": { "events": [member(ME, "Me")] } }
            }}
        }),
    )
    .await;
    client.get_room(room_id!("!talk:example.org")).unwrap()
}

fn item<'a>(items: &'a Vector<Arc<SdkItem>>, id: &str) -> &'a Arc<SdkItem> {
    items
        .iter()
        .find(|i| {
            i.as_event()
                .and_then(|e| e.event_id())
                .is_some_and(|e| e.as_str() == id)
        })
        .unwrap_or_else(|| panic!("missing {id} in {items:?}"))
}

#[tokio::test]
async fn unchanged_rows_are_shared_until_the_source_or_its_known_details_change() {
    let (server, room, items) = room_with(vec![
        event("$forward", "m.room.message", ME, json!({
            "msgtype": "m.text", "body": "forward",
            "m.forwarded": { "room_id": ORIGIN, "sender": FRIEND, "event_id": "$original", "origin_server_ts": 500 }
        })),
        event("$reaction", "m.reaction", FRIEND, json!({
            "m.relates_to": { "rel_type": "m.annotation", "event_id": "$forward", "key": "!" }
        })),
    ]).await;
    let me = room.own_user_id();
    let source = item(&items, "$forward");
    let mut views = Views::new(room.own_user_id().to_owned());
    // Resolve the forward first. The next learn then changes only reader/reactor profiles.
    assert!(views.known.origins.learn(&room, &items).await);
    let unknown = views.render(vec![source]);
    let TimelineItem::Event {
        reactions,
        read_by,
        forwarded_from: Some(from),
        ..
    } = unknown[0].as_ref()
    else {
        panic!("missing forward")
    };
    assert_eq!(reactions[0].by[0].display_name, None);
    assert_eq!(read_by.len(), 1);
    assert_eq!(read_by[0].person.user_id, FRIEND);
    assert_eq!(read_by[0].person.display_name, None);
    assert!(from.link.is_some());

    views.learn(&room, &items).await;
    let learned = views.render(vec![source]);
    let TimelineItem::Event {
        reactions,
        read_by,
        forwarded_from: Some(from),
        ..
    } = learned[0].as_ref()
    else {
        panic!("missing learned forward")
    };
    assert_eq!(reactions[0].by[0].display_name.as_deref(), Some("Friend"));
    assert_eq!(read_by[0].person.display_name.as_deref(), Some("Friend"));
    assert_eq!(from.sender_name.as_deref(), Some("Friend"));
    assert!(from.link.is_some());
    assert_eq!(*learned[0], view(source, me, &views.known));
    assert!(!Arc::ptr_eq(&unknown[0], &learned[0]));

    views.learn(&room, &items).await;
    let replaced = Arc::new((**source).clone()); // same SDK ID, different allocation
    let repeated = views.render(vec![&replaced, source, source]);
    assert!(!Arc::ptr_eq(&learned[0], &repeated[0]));
    assert!(Arc::ptr_eq(&learned[0], &repeated[1]));
    assert!(Arc::ptr_eq(&repeated[1], &repeated[2]));
    assert_eq!(views.rows.len(), 2);

    let mut friends_view = Views::new(owned_user_id!("@friend:example.org"));
    let other = friends_view.render(vec![source]);
    let TimelineItem::Event {
        reactions, read_by, ..
    } = other[0].as_ref()
    else {
        panic!("missing message")
    };
    assert!(reactions[0].own);
    assert!(read_by.iter().all(|reader| reader.person.user_id != FRIEND));

    // Keep every SDK item from before; only the source room's membership has changed.
    sync(
        &server,
        &room.client(),
        json!({
            "next_batch": "second", "rooms": { "leave": { ORIGIN: {} } }
        }),
    )
    .await;
    views.learn(&room, &items).await;
    let left = views.render(vec![source]);
    assert_eq!(*left[0], view(source, me, &views.known));
    assert!(
        matches!(left[0].as_ref(), TimelineItem::Event { forwarded_from: Some(from), .. } if from.link.is_none())
    );
    assert_eq!(views.rows.len(), 1);
    assert_eq!(views.render(vec![]), []);
    assert!(views.rows.is_empty());
    assert!(!Arc::ptr_eq(&left[0], &views.render(vec![source])[0]));
}

#[tokio::test]
async fn calls_and_live_locations_are_read_again_even_when_polls_can_be_reused() {
    let mut beacon = event(
        "$beacon",
        "org.matrix.msc3672.beacon_info",
        FRIEND,
        json!({
            "org.matrix.msc3488.ts": 1000, "timeout": 60000, "live": true
        }),
    );
    beacon["state_key"] = json!(FRIEND);
    let (_server, room, items) = room_with(vec![
        event(
            "$call",
            "m.rtc.notification",
            FRIEND,
            json!({
                "sender_ts": 1000, "lifetime": 30000, "notification_type": "ring"
            }),
        ),
        beacon,
        event(
            "$poll",
            "org.matrix.msc3381.poll.start",
            FRIEND,
            json!({
                "org.matrix.msc3381.poll.start": {
                    "question": { "org.matrix.msc1767.text": "Continue?" },
                    "answers": [{ "id": "yes", "org.matrix.msc1767.text": "Yes" }]
                }
            }),
        ),
    ])
    .await;
    let sources = vec![
        item(&items, "$call"),
        item(&items, "$beacon"),
        item(&items, "$poll"),
    ];
    let mut views = Views::new(room.own_user_id().to_owned());
    let first = views.render(sources.clone());
    let again = views.render(sources.clone());
    assert!(matches!(
        first[0].as_ref(),
        TimelineItem::Event {
            body: EventBody::Call { .. },
            ..
        }
    ));
    assert!(matches!(
        first[1].as_ref(),
        TimelineItem::Event {
            body: EventBody::LiveLocation { .. },
            ..
        }
    ));
    assert!(matches!(
        first[2].as_ref(),
        TimelineItem::Event {
            body: EventBody::Poll { ended: false, .. },
            ..
        }
    ));
    for ((old, new), sdk) in first.iter().zip(&again).zip(sources) {
        assert_eq!(
            Arc::ptr_eq(old, new),
            sdk.as_event().unwrap().event_id().unwrap().as_str() == "$poll"
        );
        assert_eq!(**new, view(sdk, room.own_user_id(), &views.known));
    }
}

/// A place that somebody shares for a quarter of an hour goes on for just that by the
/// homeserver's clock, on a device whose own is twenty minutes ahead of it or behind, and until
/// when is told by the device's. Stopped, it is over.
#[tokio::test]
async fn a_shared_place_goes_by_the_homeservers_clock() {
    const MINUTE: i64 = 60_000;
    // How far the homeserver's clock is ahead, for how long the place is shared by then, and
    // whether it goes on.
    for (n, (ahead, shared_for, stopped, on)) in [
        (-20, 1, false, true),
        (-20, 16, false, false),
        (-20, 1, true, false),
        (20, 1, false, true),
        (20, 16, false, false),
        (20, 1, true, false),
        (0, 1, false, true),
        (0, 16, false, false),
    ]
    .into_iter()
    .enumerate()
    {
        let (server, client) = signed_in(&format!("CLOCK{n}")).await;
        let learning = Learning::begin(&client);
        let here = i64::try_from(now_ms()).unwrap();
        let there = here + ahead * MINUTE;
        let started = there - shared_for * MINUTE;
        let info = |id: &str, live: bool| {
            let mut info = event(
                id,
                "org.matrix.msc3672.beacon_info",
                FRIEND,
                json!({ "org.matrix.msc3488.ts": started, "timeout": 15 * MINUTE, "live": live }),
            );
            info["state_key"] = json!(FRIEND);
            info
        };
        // What this device sent just now; and somebody of another homeserver, whose clock is
        // out by a day.
        let mut mine = event(
            "$mine",
            "m.room.message",
            ME,
            json!({ "msgtype": "m.text", "body": "look" }),
        );
        mine["origin_server_ts"] = json!(there - 100);
        mine["unsigned"] = json!({ "age": 100, "transaction_id": "t1" });
        let mut far = event(
            "$far",
            "m.room.message",
            "@far:away.example",
            json!({ "msgtype": "m.text", "body": "hm" }),
        );
        far["origin_server_ts"] = json!(there + 24 * 60 * MINUTE);
        far["unsigned"] = json!({ "age": 100, "transaction_id": "t2" });
        let mut events = vec![info("$beacon", true), mine, far];
        if stopped {
            events.push(info("$stopped", false));
        }
        let room = first_sync(&server, &client, events).await;
        // That this device's clock is ahead takes a second answer.
        let mut more = event(
            "$more",
            "m.room.message",
            ME,
            json!({ "msgtype": "m.text", "body": "here" }),
        );
        more["origin_server_ts"] = json!(there - 50);
        more["unsigned"] = json!({ "age": 50, "transaction_id": "t3" });
        sync(
            &server,
            &client,
            json!({ "next_batch": "second", "rooms": { "join": {
                ORIGIN: { "timeline": { "events": [more] } }
            }}}),
        )
        .await;
        let off = |learned: i64| (learned - ahead * MINUTE).abs() < 2_000;
        for _ in 0..200 {
            if off(i64::try_from(learning.clock().now()).unwrap() - here) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let items = room.timeline().await.unwrap().items().await;
        let mut views = Views::new(room.own_user_id().to_owned());
        views.learn(&room, &items).await;
        let shown = views.render(vec![item(&items, "$beacon")]);
        let TimelineItem::Event {
            body: EventBody::LiveLocation { live, until, .. },
            ..
        } = shown[0].as_ref()
        else {
            panic!("{shown:?}");
        };
        assert_eq!(
            *live, on,
            "{ahead} minutes ahead, for {shared_for}, {stopped}"
        );
        let left = i64::try_from(*until).unwrap() - here;
        let out = left - (15 - shared_for) * MINUTE;
        assert!(out.abs() < 2_000, "{out} ms out, {ahead} minutes ahead");
    }
}
