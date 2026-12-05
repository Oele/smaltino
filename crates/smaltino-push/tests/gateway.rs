//! The gateway against a stand-in for Google: one server that gives tokens and takes
//! messages as Google's two do, and keeps what it was sent. The key in this folder was
//! made for these tests and opens nothing.

use std::sync::{Arc, Mutex};

use axum::{
    Form, Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::post,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use smaltino_push::{Gateway, ServiceAccount, Settings};

/// What the stand-in was asked, in order.
#[derive(Default)]
struct Seen {
    tokens: Vec<Value>,
    messages: Vec<Value>,
}

type Shared = Arc<Mutex<Seen>>;

async fn serve(router: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    address
}

/// Gives a token to whoever shows a claim signed with the test key.
async fn token(
    State(seen): State<Shared>,
    Form(asked): Form<Vec<(String, String)>>,
) -> Result<Json<Value>, StatusCode> {
    let find = |name: &str| {
        asked
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
    };
    assert_eq!(
        find("grant_type").as_deref(),
        Some("urn:ietf:params:oauth:grant-type:jwt-bearer")
    );
    let assertion = find("assertion").ok_or(StatusCode::BAD_REQUEST)?;
    let parts: Vec<&str> = assertion.split('.').collect();
    assert_eq!(parts.len(), 3);
    let public = ring::signature::UnparsedPublicKey::new(
        &ring::signature::RSA_PKCS1_2048_8192_SHA256,
        include_bytes!("test-key.pub.der"),
    );
    let signed = format!("{}.{}", parts[0], parts[1]);
    public
        .verify(
            signed.as_bytes(),
            &URL_SAFE_NO_PAD.decode(parts[2]).unwrap(),
        )
        .map_err(|_| StatusCode::UNAUTHORIZED)?;
    let claims: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
    let mut seen = seen.lock().unwrap();
    seen.tokens.push(claims);
    Ok(Json(
        json!({ "access_token": format!("token-{}", seen.tokens.len()), "expires_in": 3600, "token_type": "Bearer" }),
    ))
}

/// Takes a message as Firebase does: not without the token, not for a phone that is gone.
async fn send(
    State(seen): State<Shared>,
    Path(project): Path<String>,
    headers: HeaderMap,
    Json(message): Json<Value>,
) -> (StatusCode, Json<Value>) {
    assert_eq!(project, "test-project");
    let bearer = headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    if !bearer.starts_with("Bearer token-") {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": { "status": "UNAUTHENTICATED" } })),
        );
    }
    match message["message"]["token"].as_str() {
        Some("gone") => (
            StatusCode::NOT_FOUND,
            Json(
                json!({ "error": { "status": "NOT_FOUND", "details": [{ "errorCode": "UNREGISTERED" }] } }),
            ),
        ),
        Some("nonsense") => (
            StatusCode::BAD_REQUEST,
            Json(
                json!({ "error": { "status": "INVALID_ARGUMENT", "message": "The registration token is not a valid FCM registration token" } }),
            ),
        ),
        Some("broken") => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": { "status": "INTERNAL" } })),
        ),
        _ => {
            seen.lock().unwrap().messages.push(message);
            (
                StatusCode::OK,
                Json(json!({ "name": "projects/test-project/messages/1" })),
            )
        }
    }
}

/// The stand-in and a gateway that talks to it; the address of the gateway.
async fn started() -> (String, Shared) {
    let seen = Shared::default();
    let google = serve(
        Router::new()
            .route("/token", post(token))
            .route("/v1/projects/{project}/messages:send", post(send))
            .with_state(Arc::clone(&seen)),
    )
    .await;
    let gateway = Gateway::new(Settings {
        account: ServiceAccount {
            project_id: "test-project".into(),
            client_email: "gateway@test-project.example".into(),
            private_key: include_str!("test-key.pem").into(),
            token_uri: format!("{google}/token"),
        },
        app_ids: vec!["net.oele.smaltino".into()],
        fcm: google,
        web: None,
        apple: None,
    })
    .unwrap();
    (serve(gateway.router()).await, seen)
}

async fn notify(gateway: &str, notification: Value) -> (StatusCode, Value) {
    let answer = reqwest::Client::new()
        .post(format!("{gateway}/_matrix/push/v1/notify"))
        .json(&json!({ "notification": notification }))
        .send()
        .await
        .unwrap();
    let status = StatusCode::from_u16(answer.status().as_u16()).unwrap();
    (status, answer.json().await.unwrap_or(Value::Null))
}

fn device(pushkey: &str) -> Value {
    json!({ "app_id": "net.oele.smaltino", "pushkey": pushkey, "pushkey_ts": 1, "data": { "format": "event_id_only" } })
}

#[tokio::test]
async fn a_notification_reaches_firebase_with_what_the_app_needs_and_no_more() {
    let (gateway, seen) = started().await;
    let (status, said) = notify(
        &gateway,
        json!({
            "event_id": "$event", "room_id": "!room:example.org", "prio": "high",
            "counts": { "unread": 3 }, "devices": [device("phone")],
            // What a homeserver might add is not passed on.
            "sender": "@ann:example.org", "content": { "body": "hello" },
        }),
    )
    .await;
    assert_eq!(
        (status, &said),
        (StatusCode::OK, &json!({ "rejected": [] }))
    );
    let seen = seen.lock().unwrap();
    assert_eq!(
        seen.messages,
        [json!({ "message": {
            "token": "phone",
            "data": { "event_id": "$event", "room_id": "!room:example.org", "unread": "3" },
            "android": { "priority": "HIGH" },
        } })]
    );
    // The claim asked for the right to send messages, of the service account's own server.
    assert_eq!(seen.tokens[0]["iss"], "gateway@test-project.example");
    assert_eq!(
        seen.tokens[0]["scope"],
        "https://www.googleapis.com/auth/firebase.messaging"
    );
    assert_eq!(
        seen.tokens[0]["exp"].as_u64().unwrap() - seen.tokens[0]["iat"].as_u64().unwrap(),
        3600
    );
}

/// A pusher the app made with a tag for its account (`data.account`, which the homeserver
/// passes back with every notification): the tag goes along, for the app to know whose the
/// notification is. One that is no tag the gateway would pass on (not a string, or too long
/// for a push) is left out, and the rest goes as ever.
#[tokio::test]
async fn the_tag_of_the_account_goes_along_where_the_pusher_has_one() {
    let (gateway, seen) = started().await;
    let tagged = |pushkey: &str, account: Value| {
        let mut one = device(pushkey);
        one["data"]["account"] = account;
        one
    };
    let (status, said) = notify(
        &gateway,
        json!({
            "event_id": "$event", "room_id": "!room:example.org",
            "devices": [
                tagged("phone", json!("3f9a0c2e")),
                tagged("other", json!({ "not": "a tag" })),
                tagged("long", json!("a".repeat(65))),
            ],
        }),
    )
    .await;
    assert_eq!((status, said), (StatusCode::OK, json!({ "rejected": [] })));
    let seen = seen.lock().unwrap();
    let data: Vec<&Value> = seen
        .messages
        .iter()
        .map(|message| &message["message"]["data"])
        .collect();
    assert_eq!(
        data,
        [
            &json!({ "event_id": "$event", "room_id": "!room:example.org", "account": "3f9a0c2e" }),
            &json!({ "event_id": "$event", "room_id": "!room:example.org" }),
            &json!({ "event_id": "$event", "room_id": "!room:example.org" }),
        ]
    );
}

#[tokio::test]
async fn one_token_serves_until_it_runs_out() {
    let (gateway, seen) = started().await;
    for _ in 0..3 {
        notify(&gateway, json!({ "event_id": "$event", "room_id": "!room:example.org", "devices": [device("phone")] })).await;
    }
    let seen = seen.lock().unwrap();
    assert_eq!((seen.tokens.len(), seen.messages.len()), (1, 3));
}

#[tokio::test]
async fn a_phone_that_is_gone_and_an_app_that_is_not_ours_are_rejected() {
    let (gateway, seen) = started().await;
    let (status, said) = notify(
        &gateway,
        json!({
            "event_id": "$event", "room_id": "!room:example.org", "prio": "low",
            "devices": [device("gone"), device("nonsense"), { "app_id": "org.example.other", "pushkey": "theirs" }, device("phone")],
        }),
    )
    .await;
    assert_eq!(
        (status, said),
        (
            StatusCode::OK,
            json!({ "rejected": ["gone", "nonsense", "theirs"] })
        )
    );
    // The one that is there still got it, and without hurry, as was asked.
    let seen = seen.lock().unwrap();
    assert_eq!(seen.messages.len(), 1);
    assert_eq!(seen.messages[0]["message"]["android"]["priority"], "NORMAL");
}

#[tokio::test]
async fn a_failure_that_may_pass_asks_the_homeserver_to_try_again() {
    let (gateway, _seen) = started().await;
    let (status, _) = notify(&gateway, json!({ "event_id": "$event", "room_id": "!room:example.org", "devices": [device("broken")] })).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
}
