//! Verifying before a server that says just what the test has it say: for what a lab server cannot
//! be brought to, as an ID that somebody else uses on purpose, stores that close at the wrong
//! moment, and another process on the same store.

use std::{
    collections::{BTreeMap, VecDeque},
    path::Path,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use matrix_sdk::{
    Client, SessionMeta, SessionTokens,
    authentication::matrix::MatrixSession,
    config::SyncSettings,
    cross_process_lock::CrossProcessLockConfig,
    ruma::{
        MilliSecondsSinceUnixEpoch, OwnedDeviceId, RoomId, UserId, events::AnySyncMessageLikeEvent,
    },
    sliding_sync::VersionBuilder,
};
use matrix_sdk_crypto::{OlmMachine, types::requests::AnyOutgoingRequest};
use matrix_sdk_ui::sync_service::SyncService;
use serde_json::{Value, json};
use wiremock::{
    Mock, MockServer, Request, ResponseTemplate,
    matchers::{method, path_regex},
};

use super::{FullRooms, Nudges, Pausing, SessionEnd, Verification, Verifier};

const ADA: &str = "@ada:example.org";
const BEN: &str = "@ben:example.org";
const EVE: &str = "@eve:example.org";
const ROOM: &str = "!studio:example.org";

fn user(id: &str) -> &UserId {
    <&UserId>::try_from(id).unwrap()
}

fn room() -> &'static RoomId {
    <&RoomId>::try_from(ROOM).unwrap()
}

/// Each `/keys/query` that came: when, and for whom.
type Asked = Vec<(Instant, Vec<String>)>;

/// What the server says, and what it was told.
#[derive(Clone, Default)]
struct Says {
    /// The answers to come of `/sync`; after them nothing happens.
    syncs: Arc<Mutex<VecDeque<Value>>>,
    /// The devices of each user, as `/keys/query` has them.
    keys: Arc<Mutex<BTreeMap<String, Value>>>,
    asked: Arc<Mutex<Asked>>,
    /// How long it takes over the keys.
    slow: Arc<Mutex<Duration>>,
    /// The cancellations that Ben's device has sent, each with where to.
    called_off: Arc<Mutex<Vec<String>>>,
}

/// Ben's device, before the server.
struct Ben {
    server: MockServer,
    says: Says,
    client: Client,
}

fn held<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap()
}

async fn answers(server: &MockServer, to: &str, path: &str, body: Value) {
    Mock::given(method(to))
        .and(path_regex(path))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

async fn serve(server: &MockServer, says: &Says) {
    static ANSWERS: AtomicU32 = AtomicU32::new(0);
    let next = || format!("s{}", ANSWERS.fetch_add(1, Ordering::Relaxed));
    let versions = json!({
        "versions": ["v1.11"],
        "unstable_features": { "org.matrix.simplified_msc3575": true },
    });
    answers(server, "GET", "/_matrix/client/versions$", versions).await;
    let counts = json!({ "one_time_key_counts": { "signed_curve25519": 50 } });
    answers(server, "POST", "/keys/upload$", counts).await;
    answers(server, "POST", "/keys/device_signing/upload$", json!({})).await;
    let signed = json!({ "failures": {} });
    answers(server, "POST", "/keys/signatures/upload$", signed).await;
    let members = json!({ "chunk": [member(ADA), member(BEN)] });
    answers(server, "GET", "/members$", members).await;

    let said = says.clone();
    Mock::given(method("POST"))
        .and(path_regex("/keys/query$"))
        .respond_with(move |request: &Request| {
            let body = request.body_json::<Value>().unwrap();
            let users: Vec<_> = body["device_keys"].as_object().unwrap().keys().collect();
            let users: Vec<_> = users.into_iter().cloned().collect();
            let mut found = serde_json::Map::new();
            for user in &users {
                if let Some(keys) = held(&said.keys).get(user) {
                    found.insert(user.clone(), keys.clone());
                }
            }
            held(&said.asked).push((Instant::now(), users));
            ResponseTemplate::new(200)
                .set_body_json(json!({ "device_keys": found, "failures": {} }))
                .set_delay(*held(&said.slow))
        })
        .mount(server)
        .await;
    let said = says.clone();
    Mock::given(method("GET"))
        .and(path_regex("/v3/sync$"))
        .respond_with(move |_: &Request| {
            let mut answer = held(&said.syncs).pop_front().unwrap_or(json!({}));
            answer["next_batch"] = next().into();
            ResponseTemplate::new(200).set_body_json(answer)
        })
        .mount(server)
        .await;
    Mock::given(method("POST"))
        .and(path_regex("simplified_msc3575/sync$"))
        .respond_with(move |_: &Request| {
            ResponseTemplate::new(200)
                .set_body_json(json!({ "pos": next() }))
                .set_delay(Duration::from_millis(400))
        })
        .mount(server)
        .await;
    let said = says.clone();
    Mock::given(method("PUT"))
        .respond_with(move |request: &Request| {
            let path = request.url.path();
            if path.contains("m.key.verification.cancel") {
                held(&said.called_off).push(path.to_owned());
            }
            ResponseTemplate::new(200).set_body_json(json!({ "event_id": "$sent" }))
        })
        .mount(server)
        .await;
}

fn session() -> MatrixSession {
    MatrixSession {
        meta: SessionMeta {
            user_id: user(BEN).to_owned(),
            device_id: "NEW".into(),
        },
        tokens: SessionTokens {
            access_token: "token".to_owned(),
            refresh_token: None,
        },
    }
}

/// Ben's session on the store in `dir`; and, with a name, another process's on the same one, as
/// the extension that shows notifications on an iPhone has it.
async fn client(server: &str, dir: &Path, process: Option<&str>) -> Client {
    let mut builder = Client::builder()
        .homeserver_url(server)
        .sliding_sync_version_builder(VersionBuilder::Unstable)
        .sqlite_store(dir, None);
    if let Some(name) = process {
        let several = CrossProcessLockConfig::multi_process(name);
        builder = builder.cross_process_store_config(several);
    }
    let client = builder.build().await.unwrap();
    client.restore_session(session()).await.unwrap();
    client
}

impl Ben {
    async fn new(dir: &Path) -> Self {
        let (server, says) = (MockServer::start().await, Says::default());
        serve(&server, &says).await;
        let client = client(&server.uri(), dir, None).await;
        let encryption = client.encryption();
        encryption.wait_for_e2ee_initialization_tasks().await;
        encryption.bootstrap_cross_signing(None).await.unwrap();
        let ben = Self {
            server,
            says,
            client,
        };
        ben.syncs(in_the_room(&[])).await;
        ben
    }

    async fn verifier(
        &self,
    ) -> (
        Arc<Verifier>,
        tokio::sync::watch::Sender<Option<SessionEnd>>,
    ) {
        let ended = tokio::sync::watch::Sender::new(None);
        let (sync, pausing) = (self.sync_service().await, Pausing::new());
        let rooms = Arc::new(FullRooms::new(sync.room_list_service()));
        let nudges = Nudges::new(&self.client, &sync, &pausing);
        let verifier = Verifier::new(&self.client, &rooms, &pausing, &ended, &nudges);
        (verifier, ended)
    }

    async fn sync_service(&self) -> Arc<SyncService> {
        let service = SyncService::builder(self.client.clone());
        Arc::new(service.build().await.unwrap())
    }

    async fn full_rooms(&self) -> Arc<FullRooms> {
        Arc::new(FullRooms::new(
            self.sync_service().await.room_list_service(),
        ))
    }

    async fn syncs(&self, answer: Value) {
        held(&self.says.syncs).push_back(answer);
        let settings = SyncSettings::new().timeout(Duration::ZERO);
        self.client.sync_once(settings).await.unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
    }

    /// From now on the server has the keys of `device`.
    async fn has_keys_of(&self, device: &OlmMachine) {
        let published = device.outgoing_requests().await.unwrap();
        let keys = published
            .iter()
            .find_map(|request| match request.request() {
                AnyOutgoingRequest::KeysUpload(upload) => upload.device_keys.clone(),
                _ => None,
            });
        let keys = json!({ device.device_id().as_str(): keys.unwrap() });
        held(&self.says.keys).insert(device.user_id().to_string(), keys);
    }

    /// Ben's device learns of Eve's, who has something to do with him.
    async fn knows_eve(&self) {
        self.has_keys_of(&device(EVE, "ATTIC").await).await;
        let encryption = self.client.encryption();
        encryption.request_user_identity(user(EVE)).await.unwrap();
    }

    /// Ada's request, handed to the SDK alone.
    async fn is_asked(&self) {
        let event: AnySyncMessageLikeEvent =
            serde_json::from_str(&adas_request().to_string()).unwrap();
        let encryption = self.client.encryption();
        let handed = encryption.receive_late_verification_event(room(), event);
        handed.await.unwrap();
    }

    async fn is_waited_for(&self) -> bool {
        let encryption = self.client.encryption();
        let waits = encryption.is_verification_request_waiting(user(ADA), "$first");
        waits.await.unwrap()
    }

    /// When Ada's keys were asked for.
    fn asked_for_adas(&self) -> Vec<Instant> {
        let asked = held(&self.says.asked);
        let hers = asked.iter().filter(|(_, of)| of.iter().any(|of| of == ADA));
        hers.map(|(when, _)| *when).collect()
    }

    fn called_off(&self) -> Vec<String> {
        held(&self.says.called_off).clone()
    }
}

async fn device(of: &str, id: &str) -> OlmMachine {
    OlmMachine::new(user(of), &OwnedDeviceId::from(id)).await
}

fn now() -> u64 {
    MilliSecondsSinceUnixEpoch::now().0.into()
}

fn member(who: &str) -> Value {
    json!({
        "type": "m.room.member", "state_key": who, "sender": who, "event_id": format!("$of{who}"),
        "room_id": ROOM, "origin_server_ts": 1, "content": { "membership": "join" },
    })
}

/// What a sync brings of the conversation of Ada and Ben.
fn in_the_room(events: &[Value]) -> Value {
    let state = [
        json!({
            "type": "m.room.create", "state_key": "", "sender": ADA, "event_id": "$create",
            "origin_server_ts": 1, "content": { "creator": ADA, "room_version": "10" },
        }),
        member(ADA),
        member(BEN),
    ];
    let timeline = json!({ "events": events, "limited": false, "prev_batch": "before" });
    let joined = json!({ "timeline": timeline, "state": { "events": state } });
    json!({ "rooms": { "join": { ROOM: joined } } })
}

fn adas_request() -> Value {
    json!({
        "type": "m.room.message", "sender": ADA, "event_id": "$first", "origin_server_ts": now(),
        "content": {
            "msgtype": "m.key.verification.request", "body": "asks to verify",
            "from_device": "STUDIO", "to": BEN, "methods": ["m.sas.v1"],
        },
    })
}

fn ada_calls_it_off() -> Value {
    json!({
        "type": "m.key.verification.cancel", "sender": ADA, "event_id": "$off",
        "origin_server_ts": now(),
        "content": {
            "code": "m.user", "reason": "not now",
            "m.relates_to": { "rel_type": "m.reference", "event_id": "$first" },
        },
    })
}

/// Eve begins a comparison with Ben directly, under the ID of Ada's request.
fn eve_begins() -> Value {
    let begins = json!({
        "type": "m.key.verification.start", "sender": EVE,
        "content": {
            "from_device": "ATTIC", "transaction_id": "$first", "method": "m.sas.v1",
            "hashes": ["sha256"], "key_agreement_protocols": ["curve25519-hkdf-sha256"],
            "message_authentication_codes": ["hkdf-hmac-sha256.v2"],
            "short_authentication_string": ["emoji", "decimal"],
        },
    });
    json!({ "to_device": { "events": [begins] } })
}

/// Waits until `verifier` shows what `wanted` is after.
async fn shows(verifier: &Verifier, what: &str, wanted: impl Fn(&Verification) -> bool) {
    let mut stage = verifier.stage.subscribe();
    let shown = tokio::time::timeout(Duration::from_secs(15), stage.wait_for(&wanted));
    let found = shown.await.is_ok();
    assert!(found, "{what}: {:?}", verifier.stage.borrow());
}

fn is_adas(stage: &Verification) -> bool {
    matches!(stage, Verification::Requested { user_id, .. } if user_id == ADA)
}

/// Everybody in a room knows the ID of a request there. Somebody else who begins a comparison
/// under it does not have the request forgotten that waits for the keys of who asked.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_that_waits_is_not_ended_by_somebody_else_under_its_id() {
    let dir = tempfile::tempdir().unwrap();
    let ben = Ben::new(dir.path()).await;
    let (verifier, _ended) = ben.verifier().await;
    ben.syncs(in_the_room(&[adas_request()])).await;
    assert!(verifier.early().contains_key(user(ADA)), "it waits");
    ben.knows_eve().await;
    ben.syncs(eve_begins()).await;
    ben.has_keys_of(&device(ADA, "STUDIO").await).await;
    shows(&verifier, "Ada's request", is_adas).await;
    let called_off = ben.called_off();
    let to_ada = |path: &&String| path.contains("/rooms/");
    assert_eq!(called_off.iter().find(to_ada), None, "{called_off:?}");
}

/// Nor does it stop what follows from being heard, with the request on screen.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_on_screen_is_not_stalled_by_somebody_else_under_its_id() {
    let dir = tempfile::tempdir().unwrap();
    let ben = Ben::new(dir.path()).await;
    let (verifier, _ended) = ben.verifier().await;
    ben.knows_eve().await;
    ben.has_keys_of(&device(ADA, "STUDIO").await).await;
    ben.syncs(in_the_room(&[adas_request()])).await;
    shows(&verifier, "Ada's request", is_adas).await;
    ben.syncs(eve_begins()).await;
    ben.syncs(in_the_room(&[ada_calls_it_off()])).await;
    let called_off =
        |stage: &Verification| matches!(stage, Verification::Cancelled { by_us: false, .. });
    shows(&verifier, "called off by Ada", called_off).await;
}

/// However many comparisons somebody has end here, what ended with others is remembered; and of
/// theirs the latest.
#[tokio::test(flavor = "multi_thread")]
async fn what_ended_with_one_is_not_forgotten_for_what_ends_with_another() {
    let dir = tempfile::tempdir().unwrap();
    let ben = Ben::new(dir.path()).await;
    let (verifier, _ended) = ben.verifier().await;
    verifier.mark_over(user(ADA), "$first");
    for n in 0..100 {
        verifier.mark_over(user(EVE), &format!("stray{n}"));
    }
    assert!(verifier.is_over(user(ADA), "$first"));
    assert!(verifier.is_over(user(EVE), "stray99"));
    assert!(!verifier.is_over(user(EVE), "$first"));
}

/// The stores close as this looks whether a request waits, so that it cannot be told. It is
/// looked at again, and not lost.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_that_comes_as_the_stores_close_is_not_lost() {
    let dir = tempfile::tempdir().unwrap();
    let ben = Ben::new(dir.path()).await;
    let (verifier, _ended) = ben.verifier().await;
    ben.is_asked().await;
    ben.client.pause().await.unwrap();
    let from = OwnedDeviceId::from("STUDIO");
    verifier
        .incoming(user(ADA), &from, "$first", None, Some(room()))
        .await;
    ben.client.resume().await.unwrap();
    ben.has_keys_of(&device(ADA, "STUDIO").await).await;
    shows(&verifier, "Ada's request", is_adas).await;
}

/// What keeps a room delivered in full can be let go of where no task runs, as when the app
/// itself is.
#[tokio::test(flavor = "multi_thread")]
async fn a_held_room_can_be_let_go_of_anywhere() {
    let dir = tempfile::tempdir().unwrap();
    let ben = Ben::new(dir.path()).await;
    let room = ben.full_rooms().await.hold(room()).await;
    let outside = std::thread::spawn(move || drop(room));
    assert!(outside.join().is_ok());
}

/// The whole of the app, with Ada's request waiting in it.
async fn asked_in_the_app(ben: &Ben, dir: &Path) -> Arc<crate::App> {
    let session = crate::Session {
        homeserver: ben.client.homeserver().to_string(),
        store: dir.display().to_string(),
        matrix: session(),
        oauth_client: None,
        renewals: 0,
    };
    let app = crate::App::with_client(ben.client.clone(), session, None);
    let app = Arc::new(app.await.unwrap());
    app.start_sync().await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    ben.is_asked().await;
    let from = OwnedDeviceId::from("STUDIO");
    app.verifier
        .incoming(user(ADA), &from, "$first", None, Some(room()))
        .await;
    assert!(app.verifier.early().contains_key(user(ADA)), "it waits");
    app
}

/// The longer keys do not come, the longer it waits to ask for them again. Not across a pause:
/// who opens the app again finds the request there soon, if its keys have come meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn keys_are_asked_for_soon_after_a_pause() {
    let dir = tempfile::tempdir().unwrap();
    let ben = Ben::new(dir.path()).await;
    let app = asked_in_the_app(&ben, dir.path()).await;
    // (Asked for at once and after 1, 3 and 7 seconds; next after 15.)
    tokio::time::sleep(Duration::from_millis(8500)).await;
    let before = ben.asked_for_adas().len();
    app.pause().await.unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    app.resume().await.unwrap();
    let resumed = Instant::now();
    ben.has_keys_of(&device(ADA, "STUDIO").await).await;
    shows(&app.verifier, "Ada's request", is_adas).await;
    let asked = ben.asked_for_adas();
    let took = asked[before].saturating_duration_since(resumed);
    assert!(took < Duration::from_secs(3), "asked after {took:?}");
}

/// A request waits, the app is put in the background, and another process has the store
/// meanwhile, as the extension that shows notifications on an iPhone does. So the SDK makes its
/// machine anew when the app is back, in the very moment in which the keys are asked for again. The
/// encryption goes on, and the request still waits: it comes up once its keys are there.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_waits_on_after_another_process_had_the_store() {
    let dir = tempfile::tempdir().unwrap();
    let ben = Ben::new(dir.path()).await;
    let app = asked_in_the_app(&ben, dir.path()).await;
    *held(&ben.says.slow) = Duration::from_millis(200);
    tokio::time::sleep(Duration::from_secs(2)).await;
    app.pause().await.unwrap();
    let other = client(&ben.server.uri(), dir.path(), Some("other")).await;
    let encryption = other.encryption();
    let several = encryption.enable_cross_process_store_lock("other".to_owned());
    several.await.unwrap();
    let lock = encryption.spin_lock_store(Some(1000));
    let had = tokio::time::timeout(Duration::from_secs(20), lock).await;
    drop(had.expect("the lock in time").unwrap());
    tokio::time::sleep(Duration::from_secs(5)).await;

    let back = app.clone();
    let resumed = tokio::spawn(async move { back.resume().await.is_ok() });
    tokio::time::sleep(Duration::from_secs(12)).await;
    assert!(resumed.is_finished(), "the app does not come back");
    let encryption = ben.client.encryption();
    let status = encryption.cross_signing_status();
    let answers = tokio::time::timeout(Duration::from_secs(8), status).await;
    assert!(answers.is_ok(), "the encryption does not answer");
    assert!(ben.is_waited_for().await, "the request is gone");
    ben.has_keys_of(&device(ADA, "STUDIO").await).await;
    shows(&app.verifier, "Ada's request", is_adas).await;
}
