//! The gateway against a stand-in for Apple: one server that takes notifications as Apple's
//! push service does, from whoever shows a token signed with the key of these tests, and
//! keeps what it was sent. It stands for both of Apple's, the service proper and the
//! sandbox, each under its own path.

use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::post,
};
use base64::{Engine, engine::general_purpose::STANDARD, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::{
    rand::SystemRandom,
    signature::{self, EcdsaKeyPair, KeyPair},
};
use serde_json::{Value, json};
use smaltino_push::{
    Gateway, ServiceAccount, Settings,
    apns::{AppleSettings, Key},
};

/// One notification as the stand-in took it.
#[derive(Clone, Debug)]
struct Taken {
    /// Which of Apple's two services it was sent to: `proper` or `sandbox`.
    service: String,
    device: String,
    /// The token it came with, and what that claims.
    token: String,
    key_id: String,
    claims: Value,
    topic: String,
    push_type: String,
    priority: String,
    expiration: u64,
    payload: Value,
}

#[derive(Default)]
struct Apple {
    /// The public half of the key that tokens must be signed with.
    public: Vec<u8>,
    taken: Vec<Taken>,
    /// Tokens the stand-in says have run out, and how often it said so.
    ran_out: Vec<String>,
    refusals: usize,
}

type Shared = Arc<Mutex<Apple>>;

fn refused(status: StatusCode, reason: &str) -> (StatusCode, Json<Value>) {
    (status, Json(json!({ "reason": reason })))
}

/// Takes a notification as Apple does: not without a token signed with the key, not for a
/// device that is gone.
async fn take(
    State(apple): State<Shared>,
    Path((service, device)): Path<(String, String)>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let header = |name: &str| {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned()
    };
    let authorization = header("authorization");
    let Some(token) = authorization.strip_prefix("bearer ") else {
        return refused(StatusCode::FORBIDDEN, "MissingProviderToken");
    };
    let parts: Vec<&str> = token.split('.').collect();
    assert_eq!(parts.len(), 3);
    let mut apple = apple.lock().unwrap();
    let signed = format!("{}.{}", parts[0], parts[1]);
    if signature::UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_FIXED, &apple.public)
        .verify(
            signed.as_bytes(),
            &URL_SAFE_NO_PAD.decode(parts[2]).unwrap(),
        )
        .is_err()
    {
        return refused(StatusCode::FORBIDDEN, "InvalidProviderToken");
    }
    if apple.ran_out.iter().any(|one| one == token) {
        apple.refusals += 1;
        return refused(StatusCode::FORBIDDEN, "ExpiredProviderToken");
    }
    let head: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[0]).unwrap()).unwrap();
    assert_eq!(head["alg"], "ES256");
    match device.as_str() {
        "dead" => return refused(StatusCode::GONE, "Unregistered"),
        "0bad" => return refused(StatusCode::BAD_REQUEST, "BadDeviceToken"),
        "b40c" => return refused(StatusCode::INTERNAL_SERVER_ERROR, "InternalServerError"),
        "f00d" => return refused(StatusCode::PAYLOAD_TOO_LARGE, "PayloadTooLarge"),
        _ => {}
    }
    apple.taken.push(Taken {
        service,
        device,
        token: token.to_owned(),
        key_id: head["kid"].as_str().unwrap_or_default().to_owned(),
        claims: serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap(),
        topic: header("apns-topic"),
        push_type: header("apns-push-type"),
        priority: header("apns-priority"),
        expiration: header("apns-expiration").parse().unwrap_or_default(),
        payload,
    });
    (StatusCode::OK, Json(Value::Null))
}

async fn serve(router: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    address
}

/// A key as Apple gives one to download: PKCS#8, in PEM. And its public half.
fn new_key() -> (String, Vec<u8>) {
    let random = SystemRandom::new();
    let der =
        EcdsaKeyPair::generate_pkcs8(&signature::ECDSA_P256_SHA256_FIXED_SIGNING, &random).unwrap();
    let pair = EcdsaKeyPair::from_pkcs8(
        &signature::ECDSA_P256_SHA256_FIXED_SIGNING,
        der.as_ref(),
        &random,
    )
    .unwrap();
    let base64 = STANDARD.encode(der.as_ref());
    let lines: Vec<&str> = base64
        .as_bytes()
        .chunks(64)
        .map(|line| std::str::from_utf8(line).unwrap())
        .collect();
    (
        format!(
            "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
            lines.join("\n")
        ),
        pair.public_key().as_ref().to_vec(),
    )
}

/// The stand-in and a gateway that talks to it; the address of the gateway. The gateway
/// signs with the key the stand-in knows, or with `other`: one it does not.
async fn started_with(other: bool) -> (String, Shared) {
    let (pem, public) = new_key();
    let apple = Shared::default();
    apple.lock().unwrap().public = public;
    let service = serve(
        Router::new()
            .route("/{service}/3/device/{device}", post(take))
            .with_state(Arc::clone(&apple)),
    )
    .await;
    let pem = if other { new_key().0 } else { pem };
    let gateway = Gateway::new(Settings {
        account: ServiceAccount {
            project_id: "test-project".into(),
            client_email: "gateway@test-project.example".into(),
            private_key: include_str!("test-key.pem").into(),
            token_uri: "http://localhost:1/token".into(),
        },
        app_ids: vec!["net.oele.smaltino".into()],
        fcm: "http://localhost:1".into(),
        web: None,
        apple: Some(AppleSettings {
            key: Key::from_pem(&pem, "KEY1234567", "TEAM123456").unwrap(),
            topic: "net.oele.smaltino".into(),
            apps: vec![
                ("net.oele.smaltino.ios".into(), format!("{service}/proper")),
                (
                    "net.oele.smaltino.ios.dev".into(),
                    format!("{service}/sandbox"),
                ),
            ],
        }),
    })
    .unwrap();
    (serve(gateway.router()).await, apple)
}

async fn started() -> (String, Shared) {
    started_with(false).await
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
    json!({ "app_id": "net.oele.smaltino.ios", "pushkey": pushkey, "pushkey_ts": 1, "data": { "format": "event_id_only" } })
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

#[tokio::test]
async fn a_notification_reaches_apple_with_what_the_app_needs_and_no_more() {
    let (gateway, apple) = started().await;
    let mut phone = device("a1b2c3");
    phone["tweaks"] = json!({ "sound": "default", "highlight": true });
    let (status, said) = notify(
        &gateway,
        json!({
            "event_id": "$event", "room_id": "!room:example.org", "prio": "high",
            "counts": { "unread": 3 }, "devices": [phone],
            // What a homeserver might add is not passed on.
            "sender": "@ann:example.org", "room_name": "Tea", "content": { "body": "hello" },
        }),
    )
    .await;
    assert_eq!(
        (status, &said),
        (StatusCode::OK, &json!({ "rejected": [] }))
    );
    let apple = apple.lock().unwrap();
    let [taken] = &apple.taken[..] else {
        panic!("not one notification: {:?}", apple.taken)
    };
    assert_eq!(
        taken.payload,
        json!({
            "aps": {
                "alert": { "loc-key": "New message" },
                "badge": 3,
                "mutable-content": 1,
                "sound": "default",
                "thread-id": "!room:example.org",
            },
            "event_id": "$event",
            "room_id": "!room:example.org",
        })
    );
    // To the service proper, for the app, as something to show, at once, kept for a day.
    assert_eq!(
        (
            taken.service.as_str(),
            taken.device.as_str(),
            taken.topic.as_str()
        ),
        ("proper", "a1b2c3", "net.oele.smaltino")
    );
    assert_eq!(
        (taken.push_type.as_str(), taken.priority.as_str()),
        ("alert", "10")
    );
    assert!((now() + 86000..=now() + 86400).contains(&taken.expiration));
    // Signed as the team, with the key Apple knows by its ID, just now.
    assert_eq!(taken.key_id, "KEY1234567");
    assert_eq!(taken.claims["iss"], "TEAM123456");
    assert!((now() - 60..=now()).contains(&taken.claims["iat"].as_u64().unwrap()));
}

/// A pusher the app made with a tag for its account (`data.account`, which the homeserver
/// passes back with every notification): Apple is told it beside the room and the event,
/// for the app's extension to know whose the notification is. Beside a number alone too, for
/// the app, which is woken to hear what that account read elsewhere.
#[tokio::test]
async fn the_tag_of_the_account_goes_along_where_the_pusher_has_one() {
    let (gateway, apple) = started().await;
    let mut phone = device("a1b2c3");
    phone["data"]["account"] = json!("3f9a0c2e");
    let (status, _) = notify(
        &gateway,
        json!({ "event_id": "$event", "room_id": "!room:example.org", "devices": [phone.clone()] }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    notify(
        &gateway,
        json!({ "counts": { "unread": 0 }, "devices": [phone] }),
    )
    .await;
    let apple = apple.lock().unwrap();
    let payloads: Vec<&Value> = apple.taken.iter().map(|taken| &taken.payload).collect();
    assert_eq!(
        payloads,
        [
            &json!({
                "aps": {
                    "alert": { "loc-key": "New message" },
                    "mutable-content": 1,
                    "thread-id": "!room:example.org",
                },
                "event_id": "$event",
                "room_id": "!room:example.org",
                "account": "3f9a0c2e",
            }),
            &json!({ "aps": { "badge": 0, "content-available": 1 }, "account": "3f9a0c2e" }),
        ]
    );
}

/// iOS puts a push's number on the icon itself, and at nothing takes away all of the app's
/// notifications: those of the device's other accounts too, which were not read.
#[tokio::test]
async fn one_of_several_accounts_does_not_say_the_number_on_the_icon() {
    let (gateway, apple) = started().await;
    let mut phone = device("a1b2c3");
    phone["data"]["account"] = json!("3f9a0c2e");
    for (several, payload) in [
        (
            json!(true),
            json!({ "aps": { "content-available": 1 }, "unread": 0, "account": "3f9a0c2e" }),
        ),
        // Anything else there is not that word.
        (
            json!("yes"),
            json!({ "aps": { "badge": 0, "content-available": 1 }, "account": "3f9a0c2e" }),
        ),
    ] {
        phone["data"]["several"] = several;
        notify(
            &gateway,
            json!({ "counts": { "unread": 0 }, "devices": [phone] }),
        )
        .await;
        let taken = apple.lock().unwrap().taken.pop().expect("a push");
        assert_eq!(taken.payload, payload);
    }
    // Something new: the extension adds the number up before iOS sees it.
    phone["data"]["several"] = json!(true);
    notify(
        &gateway,
        json!({ "event_id": "$event", "room_id": "!room:example.org", "counts": { "unread": 2 }, "devices": [phone] }),
    )
    .await;
    let taken = apple.lock().unwrap().taken.pop().expect("a push");
    assert_eq!(taken.payload["aps"]["badge"], 2);
    assert_eq!(taken.payload.get("unread"), None);
}

#[tokio::test]
async fn no_sound_where_the_rules_say_none_and_no_hurry_where_low_is_said() {
    let (gateway, apple) = started().await;
    notify(
        &gateway,
        json!({ "event_id": "$event", "room_id": "!room:example.org", "prio": "low", "devices": [device("a1b2c3")] }),
    )
    .await;
    let apple = apple.lock().unwrap();
    assert_eq!(
        apple.taken[0].payload["aps"],
        json!({ "alert": { "loc-key": "New message" }, "mutable-content": 1, "thread-id": "!room:example.org" })
    );
    assert_eq!(apple.taken[0].priority, "5");
}

/// The tweaks as a homeserver's rules hold them, a list of actions, rather than by name: a
/// notification that is to be heard is, and one that is not is not.
#[tokio::test]
async fn a_sound_said_in_a_list_of_actions_is_heard_too() {
    let (gateway, apple) = started().await;
    for (tweaks, sound) in [
        (
            json!([{ "set_tweak": "highlight" }, { "set_tweak": "sound", "value": "default" }]),
            Some("default"),
        ),
        (json!([{ "set_tweak": "highlight" }]), None),
        (json!([]), None),
        (json!(null), None),
    ] {
        let mut phone = device("a1b2c3");
        phone["tweaks"] = tweaks.clone();
        let (status, _) = notify(
            &gateway,
            json!({ "event_id": "$event", "room_id": "!room:example.org", "devices": [phone] }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{tweaks}");
        let taken = apple.lock().unwrap().taken.pop().expect("a notification");
        assert_eq!(taken.payload["aps"]["sound"].as_str(), sound, "{tweaks}");
    }
}

#[tokio::test]
async fn how_much_is_unread_alone_changes_the_number_and_announces_nothing() {
    let (gateway, apple) = started().await;
    // Read on another device: the homeserver says the number and no event. The app is woken
    // for it, to take away what it said of what was read.
    let (status, _) = notify(
        &gateway,
        json!({ "counts": { "unread": 0 }, "devices": [device("a1b2c3")] }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // And with nothing to say at all, nothing is sent.
    notify(&gateway, json!({ "devices": [device("a1b2c3")] })).await;
    let apple = apple.lock().unwrap();
    let [taken] = &apple.taken[..] else {
        panic!("not one notification: {:?}", apple.taken)
    };
    assert_eq!(
        taken.payload,
        json!({ "aps": { "badge": 0, "content-available": 1 } })
    );
    assert_eq!(
        (taken.push_type.as_str(), taken.priority.as_str()),
        ("alert", "5")
    );
}

#[tokio::test]
async fn one_token_serves_and_one_that_ran_out_is_made_anew() {
    let (gateway, apple) = started().await;
    let one = json!({ "event_id": "$event", "room_id": "!room:example.org", "devices": [device("a1b2c3")] });
    for _ in 0..3 {
        notify(&gateway, one.clone()).await;
    }
    let first = {
        let mut apple = apple.lock().unwrap();
        let tokens: Vec<String> = apple
            .taken
            .iter()
            .map(|taken| taken.token.clone())
            .collect();
        assert_eq!(tokens.len(), 3);
        assert!(tokens.iter().all(|token| *token == tokens[0]));
        // Apple says it ran out, before the gateway thought so.
        apple.ran_out.push(tokens[0].clone());
        tokens[0].clone()
    };
    let (status, said) = notify(&gateway, one).await;
    assert_eq!((status, said), (StatusCode::OK, json!({ "rejected": [] })));
    let apple = apple.lock().unwrap();
    assert_eq!((apple.refusals, apple.taken.len()), (1, 4));
    assert_ne!(apple.taken[3].token, first);
}

#[tokio::test]
async fn a_device_that_is_gone_is_rejected_and_each_app_has_its_own_service() {
    let (gateway, apple) = started().await;
    let mut sandbox = device("5a4d");
    sandbox["app_id"] = json!("net.oele.smaltino.ios.dev");
    let (status, said) = notify(
        &gateway,
        json!({
            "event_id": "$event", "room_id": "!room:example.org",
            "devices": [
                // Gone, never one of this app's, and nothing a token could be.
                device("dead"), device("0bad"), device("not/a token"),
                { "app_id": "org.example.other", "pushkey": "theirs" },
                // Refused for what was sent: not gone, and not to be tried again.
                device("f00d"),
                device("a1b2c3"), sandbox,
            ],
        }),
    )
    .await;
    assert_eq!(
        (status, said),
        (
            StatusCode::OK,
            json!({ "rejected": ["dead", "0bad", "not/a token", "theirs"] })
        )
    );
    let apple = apple.lock().unwrap();
    let went: Vec<(&str, &str)> = apple
        .taken
        .iter()
        .map(|taken| (taken.service.as_str(), taken.device.as_str()))
        .collect();
    assert_eq!(went, [("proper", "a1b2c3"), ("sandbox", "5a4d")]);
}

#[tokio::test]
async fn a_failure_that_may_pass_asks_the_homeserver_to_try_again() {
    let (gateway, _apple) = started().await;
    let (status, _) = notify(&gateway, json!({ "event_id": "$event", "room_id": "!room:example.org", "devices": [device("b40c")] })).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    // As does a key Apple does not know: nothing the device did, and it may be put right.
    let (gateway, apple) = started_with(true).await;
    let (status, _) = notify(&gateway, json!({ "event_id": "$event", "room_id": "!room:example.org", "devices": [device("a1b2c3")] })).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert!(apple.lock().unwrap().taken.is_empty());
}
