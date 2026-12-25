//! What the end-to-end test files share: signing in against the lab server, waiting for a
//! state with a reason, and the fault-injecting proxy.

// Each test file uses its own part of this.
#![allow(dead_code)]

use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, Command, Stdio},
    time::Duration,
};

use matrix_sdk::ruma::{OwnedUserId, UserId};
use smaltino_core::{
    App, DeviceTrust, EventBody, RoomListHandle, RoomSummary, Security, StoreConfig, TimelineItem,
    Verification, VerificationEmoji,
};
use tokio::sync::watch;

pub const TIMEOUT: Duration = Duration::from_secs(30);

/// With `SMALTINO_TEST_LOG` set to a tracing filter (`debug`, `matrix_sdk_crypto=trace`, ...),
/// the SDK's log goes to stderr.
pub fn init_logging() {
    if let Ok(filter) = std::env::var("SMALTINO_TEST_LOG") {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::new(filter))
            .with_writer(std::io::stderr)
            .with_ansi(false)
            .try_init();
    }
}

pub fn lab_url() -> Option<String> {
    init_logging();
    let url = std::env::var("SMALTINO_LAB_URL").ok();
    if url.is_none() {
        eprintln!("SMALTINO_LAB_URL is not set: skipping");
    }
    url
}

/// A few letters that are new to the lab server with every run of a test program: names
/// made with them are free. The number of the process alone is not enough: it comes round
/// again, and the server remembers who had it last (one run in some hundreds failed to
/// register for that).
pub fn run() -> String {
    static RUN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    RUN.get_or_init(|| {
        let seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        format!("{:x}{:04x}", std::process::id(), seconds % 0x1_0000)
    })
    .clone()
}

/// What the lab server answers to `/versions`.
async fn versions(lab: &str) -> serde_json::Value {
    reqwest::get(format!("{lab}/_matrix/client/versions"))
        .await
        .expect("lab server reachable")
        .json()
        .await
        .expect("a JSON response")
}

/// What the lab server says of its unstable features in `/versions`, each on or off.
async fn unstable_features(lab: &str) -> serde_json::Value {
    versions(lab).await["unstable_features"].clone()
}

/// Whether the lab server says, in `/versions`, that it takes the unstable feature `name`.
pub async fn advertises(lab: &str, name: &str) -> bool {
    unstable_features(lab).await[name].as_bool() == Some(true)
}

/// Whether the lab server keeps sticky events (MSC4354), which every membership of the
/// accepted format of calls (`m.rtc.member`, MSC4143) is, as the core decides it and
/// Vermiculatum before it sends one (`call_answer::has_sticky_events`): where
/// `org.matrix.msc4354` is true; else where it lists Matrix 1.20 or later, or says
/// `org.matrix.msc4354.stable`, or `org.matrix.msc4143.stable` with `org.matrix.msc4354`
/// not false. The lab Synapse says that false beside `org.matrix.msc4143.stable`, and keeps
/// such a membership as an ordinary event, which nobody counts as being in the call.
pub async fn has_sticky_events(lab: &str) -> bool {
    let answer = versions(lab).await;
    let features = &answer["unstable_features"];
    let matrix_1_20 = answer["versions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .any(|version| {
            version
                .strip_prefix('v')
                .and_then(|version| version.split_once('.'))
                .and_then(|(major, minor)| {
                    Some((major.parse::<u32>().ok()?, minor.parse::<u32>().ok()?))
                })
                .is_some_and(|listed| listed >= (1, 20))
        });
    features["org.matrix.msc4354"] == true
        || matrix_1_20
        || features["org.matrix.msc4354.stable"] == true
        || (features["org.matrix.msc4143.stable"] == true
            && features["org.matrix.msc4354"] != false)
}

/// Whether the homeserver of `app` offers an SFU of the `LiveKit` kind to call through. The
/// lab Synapse offers none (its `/rtc/transports` is an empty list, its well-known names no
/// focus): a call joined there ends at once, with "no `LiveKit` transport to publish on".
pub async fn offers_calls(app: &App) -> bool {
    use vermiculatum::MatrixClient as _;
    let Some(client) = vermiculatum_matrix_sdk::SdkClient::new(app.client().clone()) else {
        return false;
    };
    client
        .rtc_transports()
        .await
        .is_ok_and(|offered| vermiculatum::livekit::select(&offered).is_some())
}

/// Registers a user and returns its full ID, whatever the lab server is called.
pub async fn register(lab: &str, name: &str, password: &str) -> OwnedUserId {
    let body = serde_json::json!({
        "username": name, "password": password, "inhibit_login": true,
        "auth": { "type": "m.login.dummy" },
    });
    let response = reqwest::Client::new()
        .post(format!("{lab}/_matrix/client/v3/register"))
        .json(&body)
        .send()
        .await
        .expect("lab server reachable");
    assert!(
        response.status().is_success(),
        "register {name}: {}",
        response.status()
    );
    let body: serde_json::Value = response.json().await.expect("a JSON response");
    UserId::parse(body["user_id"].as_str().expect("a user ID")).unwrap()
}

/// Signs in over the raw API as a separate device that never publishes keys, and returns
/// its access token: for arranging rooms before the clients under test exist.
pub async fn api_login(lab: &str, name: &str, password: &str) -> String {
    let body = serde_json::json!({
        "type": "m.login.password", "password": password,
        "identifier": { "type": "m.id.user", "user": name },
    });
    let response: serde_json::Value = reqwest::Client::new()
        .post(format!("{lab}/_matrix/client/v3/login"))
        .json(&body)
        .send()
        .await
        .expect("lab server reachable")
        .json()
        .await
        .expect("a JSON response");
    response["access_token"]
        .as_str()
        .expect("an access token")
        .to_owned()
}

/// Creates an encrypted room over the raw API and invites `invitee`.
pub async fn api_create_encrypted_room(
    lab: &str,
    token: &str,
    name: &str,
    invitee: &UserId,
) -> String {
    let body = serde_json::json!({
        "name": name, "preset": "private_chat", "invite": [invitee],
        "initial_state": [{
            "type": "m.room.encryption", "state_key": "",
            "content": { "algorithm": "m.megolm.v1.aes-sha2" },
        }],
    });
    let response: serde_json::Value = reqwest::Client::new()
        .post(format!("{lab}/_matrix/client/v3/createRoom"))
        .bearer_auth(token)
        .json(&body)
        .send()
        .await
        .expect("lab server reachable")
        .json()
        .await
        .expect("a JSON response");
    response["room_id"].as_str().expect("a room ID").to_owned()
}

/// Creates a room that anyone may find and join, with an address of its own, through the
/// plain API. Returns its ID.
pub async fn api_create_public_room(lab: &str, token: &str, name: &str, alias: &str) -> String {
    let body = serde_json::json!({
        "name": name, "preset": "public_chat", "visibility": "public", "room_alias_name": alias,
    });
    let response: serde_json::Value = reqwest::Client::new()
        .post(format!("{lab}/_matrix/client/v3/createRoom"))
        .bearer_auth(token)
        .json(&body)
        .send()
        .await
        .expect("lab server reachable")
        .json()
        .await
        .expect("a JSON response");
    response["room_id"].as_str().expect("a room ID").to_owned()
}

/// Creates a space that anyone may join, with an address of its own, which holds the
/// rooms `children`, through the plain API. `server` is where those rooms are (a room's ID
/// no longer says). Returns its ID.
pub async fn api_create_space(
    lab: &str,
    token: &str,
    name: &str,
    alias: &str,
    children: &[&str],
    server: &str,
) -> String {
    let http = reqwest::Client::new();
    let body = serde_json::json!({
        "name": name, "preset": "public_chat", "room_alias_name": alias,
        "creation_content": { "type": "m.space" },
    });
    let response: serde_json::Value = http
        .post(format!("{lab}/_matrix/client/v3/createRoom"))
        .bearer_auth(token)
        .json(&body)
        .send()
        .await
        .expect("lab server reachable")
        .json()
        .await
        .expect("a JSON response");
    let space = response["room_id"].as_str().expect("a room ID").to_owned();
    for child in children {
        let put = http
            .put(format!(
                "{lab}/_matrix/client/v3/rooms/{space}/state/m.space.child/{child}"
            ))
            .bearer_auth(token)
            .json(&serde_json::json!({ "via": [server] }))
            .send()
            .await
            .expect("lab server reachable");
        assert!(put.status().is_success(), "m.space.child: {}", put.status());
    }
    space
}

/// Has the lab server's admin `suspend`, `unsuspend`, `lock` or `unlock` the account `user`
/// (`scripts/lab-admin.py`, which is the lab's admin where it can be). False, with a line
/// that says why, where it could not: the test then has nothing to go on.
pub async fn lab_admin(lab: &str, what: &str, user: &str) -> bool {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/lab-admin.py");
    let (lab, what, user) = (lab.to_owned(), what.to_owned(), user.to_owned());
    let done = tokio::task::spawn_blocking(move || {
        Command::new("python3")
            .args([script, &what, &user])
            .env("SMALTINO_LAB_URL", &lab)
            .env_remove("LAB_SERVER")
            .output()
    })
    .await
    .expect("the admin's task");
    match done {
        Ok(done) if done.status.success() => true,
        Ok(done) => {
            eprintln!(
                "NOTED: the lab's admin could not do that: {}{}",
                String::from_utf8_lossy(&done.stdout),
                String::from_utf8_lossy(&done.stderr)
            );
            false
        }
        Err(e) => {
            eprintln!("NOTED: scripts/lab-admin.py could not be run: {e}");
            false
        }
    }
}

/// Whether the server under test has this bug, reported and not fixed yet. `scripts/lab.sh`
/// keeps the list per server, so that one open bug does not hold up everything else; a
/// check skipped for it says so, and counts again once the issue is off the list.
pub fn known_issue(issue: &str) -> bool {
    let known = std::env::var("SMALTINO_KNOWN_ISSUES")
        .is_ok_and(|issues| issues.split(',').any(|i| i.trim() == issue));
    if known {
        eprintln!("SKIPPED a check because of {issue}");
    }
    known
}

/// Whether the client speaks sliding sync to the lab server as MSC4186 was accepted,
/// `/v4/sync`: to a server whose `/versions` has `org.matrix.simplified_msc3575.stable`, or
/// neither flag, as `vendor/matrix-sdk/src/sliding_sync/v4.rs` decides.
pub async fn speaks_v4(lab: &str) -> bool {
    advertises(lab, "org.matrix.simplified_msc3575.stable").await
        || !advertises(lab, "org.matrix.simplified_msc3575").await
}

/// Whether the lab server's sliding sync gives each room's unread counts
/// (`notification_count`, `highlight_count`), which the room list takes where the device has
/// not counted from the read receipt (`unread` in rooms.rs). The unstable form has them;
/// Synapse's says 0 for both (the known issue `sliding-sync-gives-no-unread-counts`). The
/// accepted form, `/v4/sync`, has none: MSC4186 dropped them.
pub async fn server_counts_unread(lab: &str) -> bool {
    !speaks_v4(lab).await && !known_issue("sliding-sync-gives-no-unread-counts")
}

/// The newest mail the lab server sent to `address`, as text (quoted-printable undone),
/// once it is there: the lab asaroton writes each mail to a file (`scripts/lab.sh mail`).
pub async fn mail_to(address: &str) -> String {
    let folder = std::env::var("SMALTINO_LAB_MAIL")
        .ok()
        .filter(|folder| !folder.is_empty())
        .unwrap_or_else(|| format!("{}/../../.lab/mail", env!("CARGO_MANIFEST_DIR")));
    let to = format!("To: {address}");
    let started = std::time::Instant::now();
    loop {
        let mut found: Vec<(String, String)> = std::fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let text = std::fs::read_to_string(entry.path()).ok()?;
                text.lines()
                    .any(|line| line == to)
                    .then(|| (entry.file_name().to_string_lossy().into_owned(), text))
            })
            .collect();
        // Their names start with when they were written.
        found.sort();
        if let Some((_, text)) = found.pop() {
            return unquoted(&text);
        }
        assert!(
            started.elapsed() < TIMEOUT,
            "no mail to {address} in {folder}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Quoted-printable undone: soft line breaks joined, `=XX` made the byte it stands for.
fn unquoted(text: &str) -> String {
    let joined = text.replace("=\r\n", "").replace("=\n", "");
    let bytes = joined.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match (bytes[i], hex) {
            (b'=', Some(byte)) => {
                out.push(byte);
                i += 3;
            }
            (byte, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A callback that publishes every snapshot on a channel the test can wait on.
pub fn channel<T: Clone + Default + Send + Sync + 'static>()
-> (Box<dyn Fn(T) + Send + Sync>, watch::Receiver<T>) {
    let (tx, rx) = watch::channel(T::default());
    (Box::new(move |value| drop(tx.send(value))), rx)
}

pub type Collected<T> = (Box<dyn Fn(T) + Send + Sync>, watch::Receiver<Vec<T>>);

/// A callback that keeps everything it is called with, in order, on a channel.
pub fn collecting<T: Clone + Send + Sync + 'static>() -> Collected<T> {
    let (tx, rx) = watch::channel(Vec::new());
    (
        Box::new(move |value| tx.send_modify(|all| all.push(value))),
        rx,
    )
}

pub async fn wait_for<T: Clone + std::fmt::Debug, R>(
    rx: &mut watch::Receiver<T>,
    what: &str,
    check: impl FnMut(&T) -> Option<R>,
) -> R {
    wait_within(TIMEOUT, rx, what, check).await
}

/// [`wait_for`] for many messages sent one after the other, which a server takes one at a
/// time: patient for as long as more of them reach it, failing only when none has for
/// [`TIMEOUT`]. A set time was too short in the first pass of a soak, where every strand
/// sends its many at the same moment with six test programs at the servers: forty took
/// Synapse more than half a minute (2026-11-10), and of 150, 94 were through after a
/// minute and a half, each send taking it one to four seconds (2026-11-13 to 15).
pub async fn wait_while_sending<R>(
    rx: &mut watch::Receiver<Vec<TimelineItem>>,
    what: &str,
    mut check: impl FnMut(&Vec<TimelineItem>) -> Option<R>,
) -> R {
    let on_server = |items: &[TimelineItem]| {
        items
            .iter()
            .filter(|i| {
                matches!(
                    i,
                    TimelineItem::Event {
                        event_id: Some(_),
                        ..
                    }
                )
            })
            .count()
    };
    let started = std::time::Instant::now();
    let (mut through, mut moved) = (0, started);
    loop {
        {
            let items = rx.borrow_and_update();
            if let Some(found) = check(&items) {
                eprintln!("{:>6} ms  {what}", started.elapsed().as_millis());
                return found;
            }
            let now = on_server(&items);
            if now > through {
                (through, moved) = (now, std::time::Instant::now());
            }
        }
        let left = TIMEOUT.saturating_sub(moved.elapsed());
        let Ok(changed) = tokio::time::timeout(left, rx.changed()).await else {
            panic!(
                "timed out waiting for {what}: {through} events on the server, and no more for {}s; last seen: {:#?}",
                TIMEOUT.as_secs(),
                *rx.borrow()
            );
        };
        changed.expect("subscription alive");
    }
}

pub async fn wait_within<T: Clone + std::fmt::Debug, R>(
    patience: Duration,
    rx: &mut watch::Receiver<T>,
    what: &str,
    mut check: impl FnMut(&T) -> Option<R>,
) -> R {
    let started = std::time::Instant::now();
    let found = tokio::time::timeout(patience, async {
        loop {
            if let Some(found) = check(&rx.borrow_and_update()) {
                return found;
            }
            // (What it said last says why it ended: a call's own end, with its problem.)
            assert!(
                rx.changed().await.is_ok(),
                "the subscription ended while waiting for {what}; last seen: {:#?}",
                *rx.borrow()
            );
        }
    })
    .await;
    let Ok(found) = found else {
        panic!(
            "timed out waiting for {what}; last seen: {:#?}",
            *rx.borrow()
        );
    };
    // Shown with `--nocapture`: a step that takes seconds usually means a missed wake-up.
    eprintln!("{:>6} ms  {what}", started.elapsed().as_millis());
    found
}

pub fn text_of(item: &TimelineItem) -> Option<&str> {
    match item {
        TimelineItem::Event {
            body: EventBody::Text { text, .. },
            ..
        } => Some(text),
        _ => None,
    }
}

pub fn has_text(items: &[TimelineItem], wanted: &str) -> Option<()> {
    items
        .iter()
        .any(|i| text_of(i) == Some(wanted))
        .then_some(())
}

pub fn is_sent(items: &[TimelineItem], wanted: &str) -> Option<()> {
    items
        .iter()
        .any(|i| {
            text_of(i) == Some(wanted)
                && matches!(
                    i,
                    TimelineItem::Event {
                        event_id: Some(_),
                        ..
                    }
                )
        })
        .then_some(())
}

/// Waits until others can both see `app`'s device and open an encrypted channel to it: the
/// server lists the device's keys and holds one-time keys for it. Until then a message sent
/// to it is lost on it for good. The two do not appear at the same instant, and servers
/// differ in which comes first (asaroton changed its order for
/// <https://github.com/Oele/asaroton/issues/18>), hence both checks.
pub async fn wait_until_reachable(lab: &str, app: &App) {
    let started = std::time::Instant::now();
    let token = &app.session().matrix.tokens.access_token;
    let http = reqwest::Client::new();
    let ask = |path: &'static str, body: serde_json::Value| {
        let request = http
            .post(format!("{lab}/_matrix/client/v3/keys/{path}"))
            .bearer_auth(token)
            .json(&body);
        async move {
            let response = request.send().await.expect("lab server reachable");
            response
                .json::<serde_json::Value>()
                .await
                .expect("a JSON response")
        }
    };
    loop {
        // An upload of nothing answers with the current one-time key counts.
        let counts = ask("upload", serde_json::json!({})).await;
        let has_one_time_keys = counts["one_time_key_counts"]["signed_curve25519"]
            .as_u64()
            .unwrap_or(0)
            > 0;
        let listed = ask(
            "query",
            serde_json::json!({ "device_keys": { app.user_id(): [] } }),
        )
        .await;
        let is_listed = listed["device_keys"][app.user_id()]
            .get(app.device_id())
            .is_some();
        if has_one_time_keys && is_listed {
            break;
        }
        assert!(
            started.elapsed() < TIMEOUT,
            "{} never published keys",
            app.user_id()
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    eprintln!(
        "{:>6} ms  {} is reachable",
        started.elapsed().as_millis(),
        app.user_id()
    );
}

/// Waits until `app` knows the device that `other` is running on. What `app` sends before
/// then is encrypted for the devices it knew, and stays unreadable on this one for good.
/// The server says when someone's devices change, and the news can be seconds behind the
/// device itself when the machine is busy: in a soak with six test programs at once, a
/// first message went out without its only reader twice in some four hundred passes.
pub async fn wait_until_known(app: &App, other: &App) {
    wait_until_client_knows(app.client(), other).await;
}

/// [`wait_until_known`] for a client of the SDK's own, such as `other_app::another_app`.
pub async fn wait_until_client_knows(app: &matrix_sdk::Client, other: &App) {
    let started = std::time::Instant::now();
    let user = UserId::parse(other.user_id()).expect("a user ID");
    let device = <&matrix_sdk::ruma::DeviceId>::from(other.device_id());
    let me = app.user_id().map_or_else(String::new, ToString::to_string);
    loop {
        let known = app
            .encryption()
            .get_device(&user, device)
            .await
            .is_ok_and(|device| device.is_some());
        if known {
            break;
        }
        // Twice the usual patience. The lab's Synapse tells of the device of someone who
        // has just joined only when the sync that was waiting gives up, which is after
        // thirty seconds: seen as waits of 29.9 s, time and again, and as this failing
        // whenever the machine was busy enough to add a little to that.
        assert!(
            started.elapsed() < TIMEOUT * 2,
            "{me} never learned of the device {device} of {user}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    eprintln!(
        "{:>6} ms  {me} knows the device {device} of {user}",
        started.elapsed().as_millis()
    );
}

/// The devices [`sign_in`] has signed in, with the account's name: held weakly, so that a
/// device a test is done with goes as before.
static SIGNED_IN: std::sync::Mutex<Vec<(String, matrix_sdk::WeakClient)>> =
    std::sync::Mutex::new(Vec::new());

/// The account that `name` stands for, by its local part: the same for `@ida:server` and `ida`.
fn account_of(name: &str) -> &str {
    let name = name.strip_prefix('@').unwrap_or(name);
    name.split(':').next().unwrap_or(name)
}

/// Signs `name` in as a new device, as `App::login` does, once each device of the account
/// that this signed in before has set up its encryption.
///
/// A device makes the account's identity (cross-signing) in the background after signing in,
/// and knows it before the server has it. A second device that signed in in between found
/// none on the server, made one of its own and was verified by it: on lab asaroton beside the
/// whole lab program, the second device's query of the keys came 50 ms before the first
/// device's upload (`someone_is_asked_in_from_a_device_not_verified_yet`, 1 run in 240). Most
/// tests with a second device do not look at the identity, and passed all the same: in lab
/// asaroton's log of 2026-12-19, two devices put up an identity 0.1 to 1.5 s apart for 35 of
/// 80 accounts of `pictures_are_hidden_as_the_account_says`, 35 of 78 of
/// `the_emoji_picked_most_often_are_shared_between_devices` and 18 of 92 of
/// `the_theme_is_kept_with_the_account`, and now and then of others.
///
/// (The SDK hands the task of the set-up to whoever waits for it first: what of the core waits
/// for it afterwards finds it done.)
pub async fn sign_in(store: &StoreConfig, lab: &str, name: &str, password: &str) -> App {
    let account = account_of(name);
    let earlier: Vec<matrix_sdk::Client> = {
        let mut signed_in = SIGNED_IN.lock().unwrap();
        signed_in.retain(|(_, device)| device.strong_count() > 0);
        signed_in
            .iter()
            .filter(|(of, _)| of == account)
            .filter_map(|(_, device)| device.get())
            .collect()
    };
    for device in earlier {
        let encryption = device.encryption();
        let set_up = encryption.wait_for_e2ee_initialization_tasks();
        assert!(
            tokio::time::timeout(TIMEOUT, set_up).await.is_ok(),
            "the encryption of an earlier device of {account} was not set up after {}s",
            TIMEOUT.as_secs()
        );
    }
    let app = App::login(store, lab, name, password, "core test")
        .await
        .unwrap();
    SIGNED_IN
        .lock()
        .unwrap()
        .push((account.to_owned(), app.client().downgrade()));
    app
}

/// Signs in ([`sign_in`]), starts syncing and returns the app with a channel of its room
/// list.
pub async fn syncing(
    store: &StoreConfig,
    lab: &str,
    name: &str,
    password: &str,
) -> (App, RoomListHandle, watch::Receiver<Vec<RoomSummary>>) {
    let app = sign_in(store, lab, name, password).await;
    let (on_rooms, rooms) = channel::<Vec<RoomSummary>>();
    let subscription = app.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    app.start_sync().await;
    (app, subscription, rooms)
}

pub fn find<'a>(rooms: &'a [RoomSummary], id: &str) -> Option<&'a RoomSummary> {
    rooms.iter().find(|r| r.id == id)
}

/// The security state of `app` on a channel the test can wait on; `None` until first reported.
pub fn security(
    app: &App,
) -> (
    smaltino_core::Subscription,
    watch::Receiver<Option<Security>>,
) {
    let (on_change, states) = channel::<Option<Security>>();
    (
        app.subscribe_security(Box::new(move |state| on_change(Some(state)))),
        states,
    )
}

/// The verification stage of `app` on a channel the test can wait on.
pub fn verification(app: &App) -> (smaltino_core::Subscription, watch::Receiver<Verification>) {
    let (on_change, stages) = channel::<Verification>();
    (app.subscribe_verification(on_change), stages)
}

pub fn emoji_shown(stage: &Verification) -> Option<Vec<VerificationEmoji>> {
    match stage {
        Verification::Comparing { emoji, .. } => Some(emoji.clone()),
        _ => None,
    }
}

// The shape `wait_for` gives its check.
#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
pub fn is_trusted(security: &Option<Security>) -> Option<()> {
    security
        .as_ref()
        .filter(|s| s.device == DeviceTrust::Verified && s.backing_up)
        .map(|_| ())
}

/// Asks the account's other devices to verify `asker` until `other_stage` shows the request.
///
/// The SDK drops a request from a device it has not heard of yet, and a device hears of a
/// new sign-in only a moment later: over Synapse's sliding sync sometimes only when its long
/// poll ends. The core then refreshes its list of devices, so that asking again works; the
/// interface has an "Ask again" for it. A person takes seconds to get here; a test does not.
pub async fn ask_until_seen(asker: &App, other_stage: &mut watch::Receiver<Verification>) {
    let started = std::time::Instant::now();
    for attempt in 1..=10 {
        asker.request_verification().await.unwrap();
        let seen = tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let wanted = matches!(&*other_stage.borrow_and_update(), Verification::Requested { device_id, .. } if device_id == asker.device_id());
                if wanted {
                    break;
                }
                other_stage.changed().await.expect("subscription alive");
            }
        })
        .await;
        if seen.is_ok() {
            eprintln!(
                "{:>6} ms  the request is on the other device, asked {attempt} time(s)",
                started.elapsed().as_millis()
            );
            return;
        }
    }
    panic!("the other device never showed the verification request");
}

/// Accepts on `accepter` whatever request is on screen there until the comparison has
/// started, and returns the emoji of the asking device and of the accepting one.
///
/// After asking more than once, the request that shows may be one the asking device has
/// replaced in the meantime. Accepting that one leads nowhere; the newer request shows up
/// a moment later, and a person accepts that. So does this.
///
/// Patient for as long as either device moves on, and failing only when neither has for
/// [`TIMEOUT`]. From the acceptance to the emoji five messages go between the two devices
/// (ready, start, accept, and a key each way), and on a busy machine each can take
/// seconds: about five apiece with three whole faults programs and twenty copies of one
/// test at once (2026-12-01), where a limit of [`TIMEOUT`] for all of them together failed
/// 19 of 21 runs that were still under way.
pub async fn accept_until_comparing(
    accepter: &App,
    accepter_stage: &mut watch::Receiver<Verification>,
    asker_stage: &mut watch::Receiver<Verification>,
) -> (Vec<VerificationEmoji>, Vec<VerificationEmoji>) {
    async fn emoji(stage: &mut watch::Receiver<Verification>) -> Vec<VerificationEmoji> {
        loop {
            if let Some(emoji) = emoji_shown(&stage.borrow_and_update()) {
                return emoji;
            }
            stage.changed().await.expect("subscription alive");
        }
    }
    let started = std::time::Instant::now();
    let (mut accepts, mut moved) = (0, started);
    let stages = |accepter: &watch::Receiver<Verification>,
                  asker: &watch::Receiver<Verification>| {
        (accepter.borrow().clone(), asker.borrow().clone())
    };
    let mut last = stages(accepter_stage, asker_stage);
    loop {
        if matches!(*accepter_stage.borrow(), Verification::Requested { .. }) {
            // Refused if the request has just been withdrawn; the next one is on its way.
            let _ = accepter.accept_verification().await;
            accepts += 1;
        }
        let both = tokio::time::timeout(Duration::from_secs(3), async {
            (emoji(asker_stage).await, emoji(accepter_stage).await)
        })
        .await;
        if let Ok(both) = both {
            eprintln!(
                "{:>6} ms  emoji on both devices, accepted {accepts} time(s)",
                started.elapsed().as_millis()
            );
            return both;
        }
        let now = stages(accepter_stage, asker_stage);
        if now != last {
            (last, moved) = (now, std::time::Instant::now());
        }
        assert!(
            moved.elapsed() < TIMEOUT,
            "the comparison never started: neither device moved on for {}s; last seen \
             (accepting, asking): {last:#?}",
            TIMEOUT.as_secs()
        );
    }
}

/// The access token of `app`: what a proxy rule tells one device from another by.
pub fn token(app: &App) -> String {
    app.session().matrix.tokens.access_token.clone()
}

/// A sync connection of a user's own, beside their app's (which may be stopped or paused),
/// that tells when the homeserver hands out events and receipts of one room: from then on
/// every answer to the app has them too.
///
/// A server answers with what came before the writes that are still under way: of two
/// events sent one after the other the first can be in an answer and the second not yet,
/// while a slower write of something else (another test's, with the machine busy) holds the
/// second back (asaroton's `settled_positions`; receipts are a stream of their own, where the
/// same holds). So what is sent while an app is away can reach it in two answers when it is
/// back; once this has seen it, in one. Only an answer that goes on from a position shows
/// that: one that starts a connection gives a room its newest events even where a write
/// before them is still under way (asaroton, "a room sent for the first time"), and seeing
/// them there said nothing of the app's next answer (2026-12-12). So it is opened before
/// what it is to see is sent, and sees only what comes after.
pub struct Handout {
    http: reqwest::Client,
    url: String,
    token: String,
    room: String,
    pos: Option<String>,
    /// The events of the room handed out since it was opened.
    events: std::collections::HashSet<String>,
    /// The read receipts of the room handed out since it was opened, as (user, event).
    receipts: std::collections::HashSet<(String, String)>,
}

impl Handout {
    /// Opened with `token` for `room`, before what it is to see is sent.
    pub async fn open(lab: &str, token: &str, room: &str) -> Self {
        let mut handout = Self {
            http: reqwest::Client::new(),
            url: format!("{lab}/_matrix/client/unstable/org.matrix.simplified_msc3575/sync"),
            token: token.to_owned(),
            room: room.to_owned(),
            pos: None,
            events: std::collections::HashSet::new(),
            receipts: std::collections::HashSet::new(),
        };
        handout.next().await;
        // What the start brought was there before.
        handout.events.clear();
        handout.receipts.clear();
        handout
    }

    /// Waits until `events` of the room have been handed out.
    pub async fn events(&mut self, events: &[&str]) {
        let started = std::time::Instant::now();
        while !events.iter().all(|e| self.events.contains(*e)) {
            assert!(
                started.elapsed() < TIMEOUT,
                "the server did not hand out {events:?}"
            );
            self.next().await;
        }
        eprintln!(
            "{:>6} ms  {} handed out",
            started.elapsed().as_millis(),
            events.join(" and ")
        );
    }

    /// Waits until the read receipt of `user` on `event` has been handed out.
    pub async fn receipt(&mut self, user: &str, event: &str) {
        let started = std::time::Instant::now();
        let wanted = (user.to_owned(), event.to_owned());
        while !self.receipts.contains(&wanted) {
            assert!(
                started.elapsed() < TIMEOUT,
                "the server did not hand out the read receipt on {event}"
            );
            self.next().await;
        }
        eprintln!(
            "{:>6} ms  the read receipt on {event} handed out",
            started.elapsed().as_millis()
        );
    }

    /// The next answer, which the server gives when it has something new, or after a
    /// second; what it brought is added to what was handed out.
    async fn next(&mut self) {
        use std::fmt::Write;
        let room = &self.room;
        let mut url = format!("{}?timeout=1000", self.url);
        if let Some(pos) = &self.pos {
            // (Percent-encoded: a position is the server's own string.)
            url.push_str("&pos=");
            for byte in pos.bytes() {
                if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                    url.push(char::from(byte));
                } else {
                    let _ = write!(url, "%{byte:02X}");
                }
            }
        }
        let answer: serde_json::Value = self
            .http
            .post(url)
            .bearer_auth(&self.token)
            .json(&serde_json::json!({
                "conn_id": "handout",
                "room_subscriptions": { room: { "timeline_limit": 20, "required_state": [] } },
                "extensions": { "receipts": { "enabled": true, "lists": ["*"], "rooms": ["*"] } },
            }))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .expect("a sync answer")
            .json()
            .await
            .unwrap();
        self.pos = Some(answer["pos"].as_str().expect("a position").to_owned());
        for event in answer["rooms"][room]["timeline"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if let Some(id) = event["event_id"].as_str() {
                self.events.insert(id.to_owned());
            }
        }
        let content = &answer["extensions"]["receipts"]["rooms"][room]["content"];
        for (event, kinds) in content.as_object().into_iter().flatten() {
            for user in kinds["m.read"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(u, _)| u)
            {
                self.receipts.insert((user.clone(), event.clone()));
            }
        }
    }
}

/// One request as the proxy saw it; `scripts/lab-proxy.py` says what the fields mean.
#[derive(Clone, Debug, serde::Deserialize)]
pub struct Passed {
    pub id: u64,
    pub method: String,
    pub path: String,
    pub token: Option<String>,
    /// The User-Agent the request came with.
    #[serde(default)]
    pub agent: Option<String>,
    pub at: u64,
    pub state: String,
    pub upstream: Option<u16>,
    pub status: Option<u16>,
    pub ms: Option<u64>,
    pub rule: Option<u64>,
    pub fault: Option<String>,
    /// The request's body, when the query asked for it with `"bodies": true`.
    #[serde(default)]
    pub body: Option<String>,
}

/// `scripts/lab-proxy.py` in front of the lab server, for one test. A client that signs in
/// at [`Proxy::url`] has all its requests pass through it, and the test decides with rules
/// which of them go wrong and how; the script lists what a rule can say. A client that is
/// to be left alone signs in at the lab server itself. The proxy stops when this is dropped.
pub struct Proxy {
    process: Child,
    url: String,
    http: reqwest::Client,
}

impl Proxy {
    pub fn start(lab: &str) -> Self {
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/lab-proxy.py");
        let mut process = Command::new("python3")
            .args([script, lab, "0", "--follow-stdin"])
            // Held open for as long as the test lives; the proxy exits when it closes.
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("python3 to run the lab proxy");
        let mut url = String::new();
        BufReader::new(process.stdout.take().expect("the proxy's output"))
            .read_line(&mut url)
            .expect("the proxy's first line");
        let url = url.trim().to_owned();
        assert!(url.starts_with("http://"), "the lab proxy did not start");
        Self {
            process,
            url,
            http: reqwest::Client::new(),
        }
    }

    /// The address to use as the homeserver.
    pub fn url(&self) -> &str {
        &self.url
    }

    async fn control(
        &self,
        method: reqwest::Method,
        path: &str,
        body: &serde_json::Value,
    ) -> serde_json::Value {
        let response = self
            .http
            .request(method, format!("{}/_proxy/{path}", self.url))
            .json(body)
            .send()
            .await
            .expect("lab proxy reachable");
        let status = response.status();
        let answer = response.json().await.expect("a JSON response");
        assert!(status.is_success(), "lab proxy, {path}: {answer}");
        answer
    }

    /// Adds a rule, such as `{"action": "hold", "path": "/keys/query$", "token": ...}`, and
    /// returns its number.
    pub async fn add(&self, rule: &serde_json::Value) -> u64 {
        let added = self.control(reqwest::Method::POST, "rules", rule).await;
        added["id"].as_u64().expect("a rule number")
    }

    /// Takes a rule out; what it holds is let go.
    pub async fn remove(&self, rule: u64) {
        let none = serde_json::json!({});
        self.control(reqwest::Method::DELETE, &format!("rules/{rule}"), &none)
            .await;
    }

    /// Lets go of what a rule holds now. The rule stays and holds what comes next.
    pub async fn release(&self, rule: u64) {
        let which = serde_json::json!({ "rule": rule });
        self.control(reqwest::Method::POST, "release", &which).await;
    }

    /// The requests so far that `query` selects, oldest first. A query is written like a
    /// rule without an action: `{"method": ..., "path": ..., "token": ..., "body": ...}`.
    pub async fn log(&self, query: &serde_json::Value) -> Vec<Passed> {
        let entries = self.control(reqwest::Method::POST, "log", query).await;
        serde_json::from_value(entries).expect("log entries")
    }

    /// [`Proxy::log`] once each request that `query` selects is over: answered (`done`) or
    /// given up by its client (`gone`). The proxy notes what a client got only after it has
    /// sent it, so a log read the moment the client has its answer can still show that
    /// request under way, its status null. Waits a few seconds at most, then gives the log as
    /// it is, for the caller's assertion to show.
    pub async fn log_settled(&self, query: &serde_json::Value) -> Vec<Passed> {
        let started = std::time::Instant::now();
        loop {
            let passed = self.log(query).await;
            let over = passed
                .iter()
                .all(|p| p.state == "done" || p.state == "gone");
            if over || started.elapsed() > Duration::from_secs(5) {
                return passed;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Waits until `check` finds what it looks for among the requests that `query` selects.
    pub async fn wait_for<R>(
        &self,
        what: &str,
        query: &serde_json::Value,
        mut check: impl FnMut(&[Passed]) -> Option<R>,
    ) -> R {
        let started = std::time::Instant::now();
        loop {
            let passed = self.log(query).await;
            if let Some(found) = check(&passed) {
                eprintln!("{:>6} ms  {what}", started.elapsed().as_millis());
                return found;
            }
            assert!(
                started.elapsed() < TIMEOUT,
                "timed out waiting for {what}; the proxy saw: {passed:#?}"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

impl Proxy {
    /// Every request the proxy saw, a line of text for each (`GET /_proxy/story`). Without
    /// the async client: it is asked for while a failed test unwinds.
    fn story(&self) -> std::io::Result<String> {
        let address = self.url.trim_start_matches("http://");
        let mut proxy = std::net::TcpStream::connect(address)?;
        proxy.set_read_timeout(Some(Duration::from_secs(5)))?;
        write!(
            proxy,
            "GET /_proxy/story HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
        )?;
        let mut answer = String::new();
        proxy.read_to_string(&mut answer)?;
        Ok(answer
            .split_once("\r\n\r\n")
            .map_or(String::new(), |(_, story)| story.to_owned()))
    }
}

/// A test that fails says what its proxy saw. A device that stayed unverified for the 30
/// seconds a test waits, once in a full check and in none of 180 runs after it, left nothing
/// to tell whether the server, the SDK or the app was at fault (2026-12-23).
impl Drop for Proxy {
    fn drop(&mut self) {
        if std::thread::panicking() {
            match self.story() {
                Ok(story) => eprintln!("what the lab proxy saw:\n{story}"),
                Err(e) => eprintln!("the lab proxy could not say what it saw: {e}"),
            }
        }
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// The first form on `page` (or the one that sends `want`, as a named button or a hidden
/// field): where it goes, and the fields it sends of itself. Fails the test where there is
/// no such form.
pub fn form(
    page: &str,
    base: &reqwest::Url,
    want: Option<(&str, &str)>,
) -> (reqwest::Url, Vec<(String, String)>) {
    find_form(page, base, want).unwrap_or_else(|| panic!("no such form on the page: {page}"))
}

/// [`form`], or none where the page has no such form.
pub fn find_form(
    page: &str,
    base: &reqwest::Url,
    want: Option<(&str, &str)>,
) -> Option<(reqwest::Url, Vec<(String, String)>)> {
    let attribute = |tag: &str, name: &str| -> Option<String> {
        let start = tag.find(&format!("{name}=\""))? + name.len() + 2;
        let end = tag[start..].find('"')? + start;
        Some(tag[start..end].replace("&amp;", "&"))
    };
    for form in page.split("<form").skip(1) {
        let form = &form[..form.find("</form>").unwrap_or(form.len())];
        let head = &form[..form.find('>').unwrap_or(0)];
        let mut fields = Vec::new();
        let mut has_want = want.is_none();
        for tag in form
            .split('<')
            .filter(|t| t.starts_with("input") || t.starts_with("button"))
        {
            let (Some(name), value) = (
                attribute(tag, "name"),
                attribute(tag, "value").unwrap_or_default(),
            ) else {
                continue;
            };
            // The choice is a named button, or a hidden field beside a plain one.
            let wanted = want == Some((name.as_str(), value.as_str()));
            has_want |= wanted;
            if wanted || tag.contains("type=\"hidden\"") {
                fields.push((name, value));
            }
        }
        if has_want {
            let action = attribute(head, "action").unwrap_or_default();
            return Some((base.join(&action).unwrap(), fields));
        }
    }
    None
}

/// The user signs in at the server's page at `url` and allows the app there, as a browser
/// would; returns the address the browser is then sent back to, which is the app's own
/// (`smaltino.example` here) and not gone to. The OAuth lab's page allows with a button
/// named `action`; MAS's with the first form of its page, the one that is not for signing
/// out.
pub async fn sign_in_at_the_page(url: &str, name: &str, password: &str) -> String {
    let back_at_the_app = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.url().host_str() == Some("smaltino.example") {
            attempt.stop()
        } else {
            attempt.follow()
        }
    });
    let browser = reqwest::Client::builder()
        .cookie_store(true)
        .redirect(back_at_the_app)
        .build()
        .unwrap();
    let mut answer = browser.get(url).send().await.unwrap();
    // The page to sign in at, the page to allow at, and back.
    for _ in 0..3 {
        if answer.status().is_redirection() {
            return answer.headers()["location"].to_str().unwrap().to_owned();
        }
        let at = answer.url().clone();
        let page = answer.text().await.unwrap();
        let (action, fields) = if page.contains("name=\"password\"") {
            let (action, mut fields) = form(&page, &at, None);
            fields.push(("username".to_owned(), name.to_owned()));
            fields.push(("password".to_owned(), password.to_owned()));
            (action, fields)
        } else {
            find_form(&page, &at, Some(("action", "allow")))
                .unwrap_or_else(|| form(&page, &at, None))
        };
        answer = browser.post(action).form(&fields).send().await.unwrap();
    }
    panic!(
        "the server's page did not send the browser back: {}",
        answer.status()
    );
}
