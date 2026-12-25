//! A conversation of two that was just made is one at once: the SDK writes that down with the
//! server (`m.direct`), and knew of it itself only once sync brought it back. Until then an app
//! showed such a conversation as a room (its "Security & privacy" and "Roles & permissions"),
//! and asking for a conversation with the same person again made a second one. Our copy of the
//! SDK takes its own answer over at once (vendor/README.md). With a homeserver of the test's.

use matrix_sdk::{
    Client, SessionMeta, SessionTokens,
    authentication::matrix::MatrixSession,
    config::SyncSettings,
    ruma::{api::MatrixVersion, owned_user_id, room_id, user_id},
};
use serde_json::{Value, json};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path_regex},
};

const DIRECT: &str = "/user/.*/account_data/m[.]direct$";
const PEER: &str = "@peer:example.org";
const ROOM: &str = "!two:example.org";

async fn signed_in() -> (MockServer, Client) {
    let server = MockServer::start().await;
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
                device_id: "MINE".into(),
            },
            tokens: SessionTokens {
                access_token: "fixture".into(),
                refresh_token: None,
            },
        })
        .await
        .unwrap();
    (server, client)
}

async fn answers(server: &MockServer, how: &str, path: &str, status: u16, body: Value) {
    Mock::given(method(how))
        .and(path_regex(path))
        .respond_with(ResponseTemplate::new(status).set_body_json(body))
        .mount(server)
        .await;
}

/// A server that makes rooms, and knows of no conversation of two yet.
async fn makes_rooms(server: &MockServer) {
    answers(
        server,
        "POST",
        "/createRoom$",
        200,
        json!({ "room_id": ROOM }),
    )
    .await;
    let none = json!({ "errcode": "M_NOT_FOUND", "error": "Not there" });
    answers(server, "GET", DIRECT, 404, none).await;
}

/// The next answer to a sync, with this in it. (`batch`: one answered twice is passed over.)
async fn synced(server: &MockServer, client: &Client, batch: &str, mut said: Value) {
    said["next_batch"] = json!(batch);
    let sync = Mock::given(method("GET"))
        .and(path_regex("/sync$"))
        .respond_with(ResponseTemplate::new(200).set_body_json(said))
        .mount_as_scoped(server)
        .await;
    client.sync_once(SyncSettings::new()).await.unwrap();
    drop(sync);
}

#[tokio::test]
async fn a_conversation_of_two_is_one_from_the_start() {
    let (server, client) = signed_in().await;
    makes_rooms(&server).await;
    answers(&server, "PUT", DIRECT, 200, json!({})).await;
    let room = client
        .create_dm(user_id!("@peer:example.org"))
        .await
        .unwrap();
    let with = |room: &matrix_sdk::Room| -> Vec<String> {
        room.direct_targets()
            .iter()
            .map(ToString::to_string)
            .collect()
    };
    assert!(room.is_direct().await.unwrap(), "before any sync");
    assert_eq!(with(&room), [PEER]);
    let found = |client: &Client| {
        client
            .get_dm_room(user_id!("@peer:example.org"))
            .map(|room| room.room_id().to_string())
    };
    assert_eq!(found(&client).as_deref(), Some(ROOM));

    // A sync that brings the room and says nothing of what it is leaves it one.
    let joined = json!({ "rooms": { "join": { ROOM: {} } } });
    synced(&server, &client, "one", joined).await;
    assert!(room.is_direct().await.unwrap(), "after a sync without it");
    assert_eq!(found(&client).as_deref(), Some(ROOM));

    // What sync does say of it holds.
    let direct = |content: Value| json!({ "account_data": { "events": [{ "type": "m.direct", "content": content }] } });
    synced(&server, &client, "two", direct(json!({}))).await;
    assert!(!room.is_direct().await.unwrap(), "as another device had it");
    synced(&server, &client, "three", direct(json!({ PEER: [ROOM] }))).await;
    assert_eq!(with(&room), [PEER]);

    // Taken back by the user, it is none at once.
    let known = json!({ PEER: [ROOM] });
    server.reset().await;
    answers(&server, "GET", DIRECT, 200, known).await;
    answers(&server, "PUT", DIRECT, 200, json!({})).await;
    room.set_is_direct(false).await.unwrap();
    assert!(!room.is_direct().await.unwrap(), "taken back");
    assert!(client.get_room(room_id!("!two:example.org")).is_some());
}

/// Another room marked, or not any more, right after one was made, keeps that one: the SDK
/// starts from what it holds of the account's, and wrote it down without the new one.
#[tokio::test]
async fn a_change_of_another_room_keeps_the_one_just_made() {
    let (server, client) = signed_in().await;
    makes_rooms(&server).await;
    answers(&server, "PUT", DIRECT, 200, json!({})).await;
    let joined = json!({ "rooms": { "join": { "!other:example.org": {} } } });
    synced(&server, &client, "one", joined).await;
    client
        .create_dm(user_id!("@peer:example.org"))
        .await
        .unwrap();
    let other = client.get_room(room_id!("!other:example.org")).unwrap();
    other.set_is_direct(false).await.unwrap();
    let written: Vec<Value> = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|asked| asked.method.as_str() == "PUT" && asked.url.path().ends_with("m.direct"))
        .map(|asked| asked.body_json().unwrap())
        .collect();
    let made = json!({ PEER: [ROOM] });
    assert_eq!(written, [made.clone(), made]);
}

/// Where the server did not take it, nothing is said to be so.
#[tokio::test]
async fn what_the_server_refused_is_not_so() {
    let (server, client) = signed_in().await;
    makes_rooms(&server).await;
    let refused = json!({ "errcode": "M_FORBIDDEN", "error": "No" });
    answers(&server, "PUT", DIRECT, 403, refused).await;
    let room = client
        .create_dm(user_id!("@peer:example.org"))
        .await
        .unwrap();
    assert!(!room.is_direct().await.unwrap());
}
