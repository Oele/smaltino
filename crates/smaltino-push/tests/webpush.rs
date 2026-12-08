//! Web Push: the gateway against a stand-in for a browser's push service, and a browser
//! that reads what arrives with code of its own (that of `RustCrypto`, not the `ring` the gateway
//! encrypts with), checked against the example of RFC 8291 first.

use std::{
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use aes_gcm::{Aes128Gcm, KeyInit, Nonce, aead::Aead};
use axum::{
    Router,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::post,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hkdf::Hkdf;
use p256::{
    SecretKey,
    ecdsa::{Signature, VerifyingKey, signature::Verifier},
    elliptic_curve::sec1::ToEncodedPoint,
};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{Value, json};
use sha2::Sha256;
use smaltino_push::{Gateway, ServiceAccount, Settings, WebSettings, webpush};

fn decoded(text: &str) -> Vec<u8> {
    URL_SAFE_NO_PAD.decode(text).unwrap()
}

fn encoded(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// A browser's subscription: its key and its secret.
struct Browser {
    key: SecretKey,
    public: Vec<u8>,
    auth: Vec<u8>,
}

impl Browser {
    fn new() -> Self {
        let rng = SystemRandom::new();
        let key = loop {
            let mut bytes = [0u8; 32];
            rng.fill(&mut bytes).unwrap();
            if let Ok(key) = SecretKey::from_slice(&bytes) {
                break key;
            }
        };
        let mut auth = vec![0u8; 16];
        rng.fill(&mut auth).unwrap();
        Self::with(key, auth)
    }

    fn with(key: SecretKey, auth: Vec<u8>) -> Self {
        let public = key.public_key().to_encoded_point(false).as_bytes().to_vec();
        Self { key, public, auth }
    }

    /// What a message says, read as RFC 8291 and RFC 8188 tell a browser to.
    fn read(&self, body: &[u8]) -> Vec<u8> {
        let salt = &body[..16];
        let record_size = u32::from_be_bytes(body[16..20].try_into().unwrap());
        let key_length = usize::from(body[20]);
        let theirs = &body[21..21 + key_length];
        let record = &body[21 + key_length..];
        assert_eq!(record_size, 4096);
        assert!(record.len() <= 4096, "one record, the last");
        let shared = p256::ecdh::diffie_hellman(
            self.key.to_nonzero_scalar(),
            p256::PublicKey::from_sec1_bytes(theirs)
                .unwrap()
                .as_affine(),
        );
        let mut info = b"WebPush: info\0".to_vec();
        info.extend_from_slice(&self.public);
        info.extend_from_slice(theirs);
        let mut ikm = [0u8; 32];
        Hkdf::<Sha256>::new(Some(&self.auth), shared.raw_secret_bytes())
            .expand(&info, &mut ikm)
            .unwrap();
        let prk = Hkdf::<Sha256>::new(Some(salt), &ikm);
        let mut cek = [0u8; 16];
        prk.expand(b"Content-Encoding: aes128gcm\0", &mut cek)
            .unwrap();
        let mut nonce = [0u8; 12];
        prk.expand(b"Content-Encoding: nonce\0", &mut nonce)
            .unwrap();
        let plain = Aes128Gcm::new_from_slice(&cek)
            .unwrap()
            .decrypt(Nonce::from_slice(&nonce), record)
            .expect("only this browser can read it");
        // The text, the delimiter of the last record, and padding, if any.
        let end = plain.iter().rposition(|&byte| byte != 0).unwrap();
        assert_eq!(plain[end], 2);
        plain[..end].to_vec()
    }
}

#[test]
fn the_browser_reads_the_example_of_rfc_8291() {
    let browser = Browser::with(
        SecretKey::from_slice(&decoded("q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94")).unwrap(),
        decoded("BTBZMqHH6r4Tts7J_aSIgg"),
    );
    assert_eq!(
        encoded(&browser.public),
        "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4"
    );
    let body = decoded(concat!(
        "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27ml",
        "mlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPT",
        "pK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN",
    ));
    assert_eq!(
        browser.read(&body),
        b"When I grow up, I want to be a watermelon"
    );
}

#[test]
fn what_the_gateway_encrypts_the_browser_reads() {
    let browser = Browser::new();
    let body = webpush::encrypt(&browser.public, &browser.auth, b"a watermelon").unwrap();
    assert_eq!(browser.read(&body), b"a watermelon");
    // Another browser cannot.
    let other = Browser::with(Browser::new().key, browser.auth.clone());
    assert!(std::panic::catch_unwind(|| other.read(&body)).is_err());
    // Not what a browser gives, and too much for one message.
    assert!(webpush::encrypt(&browser.public[1..], &browser.auth, b"x").is_err());
    assert!(webpush::encrypt(&browser.public, &browser.auth, &[b'x'; 4096]).is_err());
}

/// What the push service was handed: its headers and body.
type Pushed = Arc<Mutex<Vec<(HeaderMap, Vec<u8>)>>>;

/// Takes a message as a browser's push service does, but for the subscriptions it names.
async fn push(
    State(pushed): State<Pushed>,
    Path(subscription): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> StatusCode {
    match subscription.as_str() {
        "gone" => StatusCode::GONE,
        "unknown" => StatusCode::NOT_FOUND,
        "refused" => StatusCode::FORBIDDEN,
        "busy" => StatusCode::SERVICE_UNAVAILABLE,
        _ => {
            pushed.lock().unwrap().push((headers, body.to_vec()));
            StatusCode::CREATED
        }
    }
}

async fn serve(router: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    address
}

/// A gateway, with Web Push or not; its address and the push service's. The push service
/// is a stand-in on this machine, which a gateway posts to only when told that a push
/// service may be anywhere (`WebSettings::anywhere`).
async fn started(web: bool) -> (String, String, Pushed) {
    started_with(web, true).await
}

async fn started_with(web: bool, anywhere: bool) -> (String, String, Pushed) {
    let pushed = Pushed::default();
    let service = serve(
        Router::new()
            .route("/push/{subscription}", post(push))
            .with_state(Arc::clone(&pushed)),
    )
    .await;
    let vapid =
        webpush::Vapid::from_pkcs8(&webpush::Vapid::generate().unwrap(), "https://chat.example")
            .unwrap();
    let gateway = Gateway::new(Settings {
        account: ServiceAccount {
            project_id: "test-project".into(),
            client_email: "gateway@test-project.example".into(),
            private_key: include_str!("test-key.pem").into(),
            token_uri: format!("{service}/token"),
        },
        app_ids: vec!["net.oele.smaltino".into()],
        fcm: service.clone(),
        web: web.then(|| WebSettings {
            vapid,
            app_ids: vec!["net.oele.smaltino.web".into()],
            anywhere,
        }),
        apple: None,
    })
    .unwrap();
    (serve(gateway.router()).await, service, pushed)
}

/// The pusher of a browser subscribed at `subscription`, as the homeserver passes it on:
/// its data without the gateway's address.
fn device(browser: &Browser, service: &str, subscription: &str) -> Value {
    json!({
        "app_id": "net.oele.smaltino.web", "pushkey": encoded(&browser.public), "pushkey_ts": 1,
        "data": { "endpoint": format!("{service}/push/{subscription}"), "auth": encoded(&browser.auth) },
    })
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

async fn vapid_key(gateway: &str) -> (StatusCode, HeaderMap, Value) {
    let answer = reqwest::get(format!("{gateway}/_smaltino/push/vapid"))
        .await
        .unwrap();
    let status = StatusCode::from_u16(answer.status().as_u16()).unwrap();
    let headers = answer.headers().clone();
    (status, headers, answer.json().await.unwrap_or(Value::Null))
}

/// The claims of a VAPID `Authorization` header, once its signature is found to be by `key`.
fn verified(authorization: &str, key: &str) -> Value {
    let (token, shown) = authorization
        .strip_prefix("vapid t=")
        .and_then(|rest| rest.split_once(", k="))
        .unwrap();
    assert_eq!(shown, key);
    let parts: Vec<&str> = token.split('.').collect();
    assert_eq!(parts.len(), 3);
    let header: Value = serde_json::from_slice(&decoded(parts[0])).unwrap();
    assert_eq!(header, json!({ "typ": "JWT", "alg": "ES256" }));
    VerifyingKey::from_sec1_bytes(&decoded(key))
        .unwrap()
        .verify(
            format!("{}.{}", parts[0], parts[1]).as_bytes(),
            &Signature::from_slice(&decoded(parts[2])).unwrap(),
        )
        .expect("signed with the gateway's key");
    serde_json::from_slice(&decoded(parts[1])).unwrap()
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
}

#[tokio::test]
async fn a_browser_is_told_who_wrote_where_for_it_alone_and_signed_by_the_gateway() {
    let (gateway, service, pushed) = started(true).await;
    let browser = Browser::new();
    let (status, said) = notify(
        &gateway,
        json!({
            "event_id": "$event", "room_id": "!room:example.org", "prio": "high",
            "room_name": "Garden", "sender_display_name": "Ann", "sender": "@ann:example.org",
            "counts": { "unread": 2 }, "devices": [device(&browser, &service, "one")],
            // What was said is not passed on.
            "content": { "msgtype": "m.text", "body": "hello" }, "type": "m.room.message",
        }),
    )
    .await;
    assert_eq!((status, said), (StatusCode::OK, json!({ "rejected": [] })));
    let (status, headers, key) = vapid_key(&gateway).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(header(&headers, "access-control-allow-origin"), "*");
    let key = key["key"].as_str().unwrap().to_owned();
    assert_eq!(decoded(&key).len(), 65);
    let pushed = pushed.lock().unwrap();
    assert_eq!(pushed.len(), 1);
    let (headers, body) = &pushed[0];
    assert_eq!(header(headers, "content-encoding"), "aes128gcm");
    assert_eq!(header(headers, "ttl"), "86400");
    assert_eq!(header(headers, "urgency"), "high");
    // Signed for the push service's origin, as the app, for no more than a day.
    let claims = verified(header(headers, "authorization"), &key);
    assert_eq!(claims["aud"], service);
    assert_eq!(claims["sub"], "https://chat.example");
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let lasts = claims["exp"].as_u64().unwrap() - now;
    assert!((11 * 3600..=24 * 3600).contains(&lasts), "{lasts}");
    let told: Value = serde_json::from_slice(&browser.read(body)).unwrap();
    assert_eq!(
        told,
        json!({ "room_id": "!room:example.org", "event_id": "$event", "room_name": "Garden", "sender": "Ann", "kind": "message", "unread": 2 })
    );
}

#[tokio::test]
async fn a_browser_is_told_an_invitation_and_a_call_from_a_message() {
    let (gateway, service, pushed) = started(true).await;
    let browser = Browser::new();
    let cases = [
        (
            json!({ "type": "m.room.member", "user_is_target": true, "content": { "membership": "invite" } }),
            "invitation",
        ),
        (
            json!({ "type": "m.room.member", "user_is_target": false, "content": { "membership": "invite" } }),
            "message",
        ),
        (
            json!({ "type": "m.room.member", "user_is_target": true, "content": { "membership": "ban" } }),
            "message",
        ),
        (json!({ "type": "m.call.invite" }), "call"),
        (
            json!({ "type": "org.matrix.msc4075.rtc.notification" }),
            "call",
        ),
        (json!({ "type": "m.rtc.invite" }), "call"),
        // Declining is no call.
        (json!({ "type": "m.rtc.decline" }), "message"),
        (json!({ "type": "m.room.encrypted" }), "message"),
        (json!({}), "message"),
    ];
    for (event, _) in &cases {
        let mut notification = json!({ "event_id": "$event", "room_id": "!room:example.org", "devices": [device(&browser, &service, "one")] });
        for (key, value) in event.as_object().unwrap() {
            notification[key] = value.clone();
        }
        assert_eq!(notify(&gateway, notification).await.0, StatusCode::OK);
    }
    let pushed = pushed.lock().unwrap();
    let kinds: Vec<Value> = pushed
        .iter()
        .map(|(_, body)| {
            serde_json::from_slice::<Value>(&browser.read(body)).unwrap()["kind"].clone()
        })
        .collect();
    assert_eq!(
        kinds,
        cases
            .iter()
            .map(|(_, kind)| json!(kind))
            .collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn a_browser_that_gave_up_is_rejected_and_one_refused_is_not_tried_again() {
    let (gateway, service, pushed) = started(true).await;
    let (gone, unknown, refused, here) = (
        Browser::new(),
        Browser::new(),
        Browser::new(),
        Browser::new(),
    );
    // A pusher made without the browser's push service: of no use.
    let nowhere = Browser::new();
    let mut without = device(&nowhere, &service, "x");
    without["data"] = json!({});
    let (status, said) = notify(
        &gateway,
        json!({
            "event_id": "$event", "room_id": "!room:example.org", "prio": "low",
            "devices": [
                device(&gone, &service, "gone"), device(&unknown, &service, "unknown"),
                device(&refused, &service, "refused"), without, device(&here, &service, "here"),
            ],
        }),
    )
    .await;
    assert_eq!(
        (status, said),
        (
            StatusCode::OK,
            json!({ "rejected": [encoded(&gone.public), encoded(&unknown.public), encoded(&nowhere.public)] })
        )
    );
    // The one that is there got it, without hurry, as was asked.
    let pushed = pushed.lock().unwrap();
    assert_eq!(pushed.len(), 1);
    assert_eq!(header(&pushed[0].0, "urgency"), "normal");
}

#[tokio::test]
async fn a_busy_push_service_asks_the_homeserver_to_try_again() {
    let (gateway, service, _pushed) = started(true).await;
    let (status, _) = notify(
        &gateway,
        json!({ "event_id": "$event", "room_id": "!room:example.org", "devices": [device(&Browser::new(), &service, "busy")] }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
}

#[tokio::test]
async fn without_a_key_a_gateway_serves_no_browsers() {
    let (gateway, service, pushed) = started(false).await;
    let browser = Browser::new();
    let (status, said) = notify(
        &gateway,
        json!({ "event_id": "$event", "room_id": "!room:example.org", "devices": [device(&browser, &service, "one")] }),
    )
    .await;
    assert_eq!(
        (status, said),
        (
            StatusCode::OK,
            json!({ "rejected": [encoded(&browser.public)] })
        )
    );
    assert!(pushed.lock().unwrap().is_empty());
    assert_eq!(vapid_key(&gateway).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_browser_hears_that_all_was_read_and_not_of_counts_alone() {
    let (gateway, service, pushed) = started(true).await;
    let browser = Browser::new();
    for unread in [3, 0] {
        let (status, said) = notify(
            &gateway,
            json!({ "counts": { "unread": unread }, "devices": [device(&browser, &service, "one")] }),
        )
        .await;
        assert_eq!((status, said), (StatusCode::OK, json!({ "rejected": [] })));
    }
    let pushed = pushed.lock().unwrap();
    assert_eq!(pushed.len(), 1);
    let told: Value = serde_json::from_slice(&browser.read(&pushed[0].1)).unwrap();
    assert_eq!(
        told,
        json!({ "room_id": null, "event_id": null, "room_name": null, "sender": null, "kind": "message", "unread": 0 })
    );
}

#[tokio::test]
async fn one_without_a_name_is_named_by_their_id() {
    let (gateway, service, pushed) = started(true).await;
    let browser = Browser::new();
    notify(
        &gateway,
        json!({ "event_id": "$event", "room_id": "!room:example.org", "sender": "@bo:example.org", "devices": [device(&browser, &service, "one")] }),
    )
    .await;
    let pushed = pushed.lock().unwrap();
    let told: Value = serde_json::from_slice(&browser.read(&pushed[0].1)).unwrap();
    assert_eq!(told["sender"], "bo");
}

/// smaltino in a browser sends itself a test notification from its own site, as the apps on
/// Android and iOS do: the browser first asks whether it may post there, and lets the page
/// read the answer only where the gateway says any site may. The browser is then told what a
/// homeserver's notification without a room tells it, under the test's own event ID.
#[tokio::test]
async fn a_browser_may_send_itself_a_test_notification_from_its_own_site() {
    let (gateway, service, pushed) = started(true).await;
    let address = format!("{gateway}/_matrix/push/v1/notify");
    let asked = reqwest::Client::new()
        .request(reqwest::Method::OPTIONS, &address)
        .header("origin", "https://chat.example")
        .header("access-control-request-method", "POST")
        .header("access-control-request-headers", "content-type")
        .send()
        .await
        .unwrap();
    assert!(asked.status().is_success(), "{}", asked.status());
    let headers = asked.headers();
    assert_eq!(header(headers, "access-control-allow-origin"), "*");
    assert_eq!(header(headers, "access-control-allow-methods"), "POST");
    assert_eq!(
        header(headers, "access-control-allow-headers"),
        "content-type"
    );

    let browser = Browser::new();
    let answer = reqwest::Client::new()
        .post(&address)
        .header("origin", "https://chat.example")
        .json(&json!({ "notification": {
            "event_id": "$smaltino-push-test-1", "prio": "high", "counts": { "unread": 0 },
            "devices": [device(&browser, &service, "one")],
        }}))
        .send()
        .await
        .unwrap();
    assert_eq!(answer.status().as_u16(), 200);
    assert_eq!(header(answer.headers(), "access-control-allow-origin"), "*");
    assert_eq!(
        answer.json::<Value>().await.unwrap(),
        json!({ "rejected": [] })
    );
    let pushed = pushed.lock().unwrap();
    assert_eq!(pushed.len(), 1);
    let told: Value = serde_json::from_slice(&browser.read(&pushed[0].1)).unwrap();
    assert_eq!(
        told,
        json!({ "room_id": null, "event_id": "$smaltino-push-test-1", "room_name": null, "sender": null, "kind": "message", "unread": 0 })
    );
}

/// A browser's push service is on the internet, and spoken to over HTTPS. Anyone can post
/// the gateway a notification for a "browser" of their own making, as a homeserver does: one
/// whose push service is on the gateway's machine, or on a network behind it, would have the
/// gateway post there on their behalf. Such a pusher never works, and nothing is posted.
#[tokio::test]
async fn a_push_service_on_this_machine_or_a_private_network_is_not_posted_to() {
    let (gateway, service, pushed) = started_with(true, false).await;
    let port = service.rsplit(':').next().unwrap();
    let browser = Browser::new();
    let at = |endpoint: &str| {
        let mut device = device(&browser, &service, "x");
        device["data"]["endpoint"] = json!(endpoint);
        device
    };
    for endpoint in [
        // Over plain HTTP, here.
        format!("{service}/push/plain"),
        format!("http://localhost:{port}/push/plain"),
        // This machine, however it is written.
        format!("https://127.0.0.1:{port}/push/here"),
        format!("https://[::1]:{port}/push/here"),
        format!("https://[::ffff:127.0.0.1]:{port}/push/here"),
        format!("https://2130706433:{port}/push/here"),
        // A private network, and the address where a cloud's machine learns its secrets.
        "https://10.1.2.3/push/private".to_owned(),
        "https://192.168.1.1/push/private".to_owned(),
        "https://[fd00::1]/push/private".to_owned(),
        "https://169.254.169.254/latest/meta-data".to_owned(),
        "not an address".to_owned(),
    ] {
        let (status, said) = notify(
            &gateway,
            json!({ "event_id": "$event", "room_id": "!room:example.org", "devices": [at(&endpoint)] }),
        )
        .await;
        assert_eq!(
            (status, said),
            (
                StatusCode::OK,
                json!({ "rejected": [encoded(&browser.public)] })
            ),
            "{endpoint}"
        );
    }
    assert!(pushed.lock().unwrap().is_empty());
}

/// A homeserver sends a notification for one device at a time. Without a limit, one of 64
/// KiB (all that the gateway's site takes) had the gateway post some hundreds of times, to
/// wherever it was told.
#[tokio::test]
async fn a_notification_for_many_devices_is_refused() {
    let (gateway, service, pushed) = started(true).await;
    let browsers: Vec<Browser> = (0..21).map(|_| Browser::new()).collect();
    let devices = |count: usize| {
        browsers[..count]
            .iter()
            .map(|browser| device(browser, &service, "here"))
            .collect::<Vec<_>>()
    };
    let (status, _) = notify(
        &gateway,
        json!({ "event_id": "$event", "room_id": "!room:example.org", "devices": devices(21) }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(pushed.lock().unwrap().is_empty());
    // As many as a homeserver might send are passed on.
    let (status, _) = notify(
        &gateway,
        json!({ "event_id": "$event", "room_id": "!room:example.org", "devices": devices(2) }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(pushed.lock().unwrap().len(), 2);
}
