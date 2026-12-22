//! The core for the small process iOS starts for a notification on its way to the screen
//! (a notification service extension; `ios/SmaltinoNotifications`): three calls, for Swift,
//! and one before them that names the extension in its requests ([`name_the_app`]).
//!
//! The push says which room and which event. [`announcement_for`] hands those, with what
//! the app kept to come back as the same device, to the core's own `announcement_for`
//! (`smaltino-core`, `woken.rs`), which reads the message with the keys on the device and
//! says what to tell the user of it: a message, a call that rings for them (or rang, and was
//! missed), or nothing. All the thinking is there; this file is the way in. Then
//! [`pictures_for`], for the pictures of who wrote and of the room, which iOS shows on the
//! notification. And for a ring, [`ring_end_for`]: what became of it while the extension
//! holds its notification, which nothing pushes.
//!
//! It is a library of its own, beside `smaltino-ffi`, because the extension has little
//! memory (some 24 MB for everything, its code included) and needs none of what the app
//! calls: `UniFFI` generates Swift for these functions and for the core's records, and the
//! linker takes out of the static library only what they reach.
//!
//! Nothing is kept open, and nothing written back but what reading a message needs (its key),
//! a picture fetched (into the app's cache of them), and a session renewed because its
//! token ran out, which goes to the keeper the extension gives (the keychain it shares with
//! the app): see `woken.rs` and `renewals.rs` for what the calls do and deliberately do not.

use std::{
    sync::{Arc, LazyLock},
    time::Duration,
};

use smaltino_core::{RingEnd, Session, SessionKeeper, Woken};
use tokio::{runtime::Runtime, task::JoinHandle};

uniffi::setup_scaffolding!();

/// Where the call's work is done: two threads of this crate's own, and a few more for
/// what blocks (the databases, looking a server's name up).
///
/// Swift asks from threads of 512 KiB, and the SDK's futures nest deeper than that in an
/// unoptimised build. Here, as in `smaltino-ffi` for the app, nothing of the core is polled
/// on the thread that asks: it only waits for the answer. A stack costs memory only as far
/// as it is used, so these are as large as a main thread's.
static RUNTIME: LazyLock<Option<Runtime>> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(4)
        .thread_stack_size(8 * 1024 * 1024)
        .thread_name("smaltino-notify")
        .enable_all()
        .build()
        .inspect_err(|e| tracing::error!("no runtime for the core: {e}"))
        .ok()
});

/// Names the extension in every request the core makes from it, as its User-Agent: the
/// app's (`smaltino-ffi`'s `name_the_app`), with `notifications` beside the system, as in
/// `smaltino/1327 (iOS 26.1; notifications)`. `build` is the extension's `CFBundleVersion`,
/// which is the app's, and `system` the version of iOS. Called before the other calls.
/// Returns that User-Agent, for the extension's own requests that do not go through the core.
// (UniFFI hands over what it owns.)
#[allow(clippy::needless_pass_by_value)]
#[uniffi::export]
pub fn name_the_app(build: String, system: String) -> String {
    smaltino_core::name_the_app(&build, &system, Some("notifications"));
    smaltino_core::user_agent()
}

/// Whether the extension may use plain HTTP with servers that are not on the device: as the
/// app (`smaltino-ffi`'s `allow_plain_http`), `true` in a Debug build only. Called before the
/// other calls. See `smaltino_core::allow_plain_http`.
#[uniffi::export]
pub fn allow_plain_http(allowed: bool) {
    smaltino_core::allow_plain_http(allowed);
}

/// What to tell the user about the event `event_id` in the room `room_id`, for which this
/// device was woken.
///
/// `session` is the string the app kept to resume with (`Client.session()` of the app's
/// bindings, or what the core handed `keeper` since), `store_key` the key it made the
/// device's store with, if any, and `stores` the folder below which the stores are now:
/// the app's files can have moved since the session was kept. `keeper` is where the app
/// keeps the session, and where the core reads and writes it when a token ran out and is
/// renewed here, as the app does (`renewals.rs` in the core).
///
/// The answer is there within `within`, whatever happens, and is [`Woken::Unknown`] when
/// nothing better is known than what the push said: also for a session that cannot be
/// read, and when this call is given up half-way, which ends its work. Only a renewal of
/// the tokens that has begun is waited for past `within`, by six seconds at most.
#[uniffi::export]
pub async fn announcement_for(
    session: String,
    store_key: Option<Vec<u8>>,
    stores: String,
    room_id: String,
    event_id: String,
    within: Duration,
    keeper: Arc<dyn SessionKeeper>,
) -> Woken {
    // (First, so that a runtime that does not start is said too. Compiled in every build,
    // so that an optimised one does not leave the log's crate unused, and done in an
    // unoptimised one only.)
    if cfg!(debug_assertions) {
        said::beside(&stores);
    }
    let Some(runtime) = RUNTIME.as_ref() else {
        return Woken::Unknown;
    };
    let mut asked = Asked(runtime.spawn(async move {
        let session = match Session::from_json(&session) {
            Ok(session) => session.below(&stores),
            Err(e) => {
                tracing::warn!("what was kept is not a session: {e}");
                return Woken::Unknown;
            }
        };
        smaltino_core::announcement_for(
            session,
            store_key.as_deref(),
            &room_id,
            &event_id,
            within,
            Some(keeper),
        )
        .await
    }));
    // (The core's own call does not panic and is never late; the task around it is not
    // ended by anyone but `Asked`.)
    (&mut asked.0).await.unwrap_or(Woken::Unknown)
}

/// Small square versions of the pictures `mxc_uris` (`mxc://`: of who wrote, of the room),
/// at most `size` pixels wide and high, for the notification of something in the room
/// `room_id` that [`announcement_for`] told of: from the app's cache where it has them at
/// that size, and else from the homeserver. In the order asked, each absent that could not
/// be had within `within`, or at all. `session`, `store_key` and `stores` as for
/// [`announcement_for`]: the session as kept now, after that call. Nothing is renewed here.
#[uniffi::export]
pub async fn pictures_for(
    session: String,
    store_key: Option<Vec<u8>>,
    stores: String,
    room_id: String,
    mxc_uris: Vec<String>,
    size: u32,
    within: Duration,
) -> Vec<Option<Vec<u8>>> {
    if cfg!(debug_assertions) {
        said::beside(&stores);
    }
    let none = vec![None; mxc_uris.len()];
    let Some(runtime) = RUNTIME.as_ref() else {
        return none;
    };
    let mut asked = Asked(runtime.spawn(async move {
        let session = match Session::from_json(&session) {
            Ok(session) => session.below(&stores),
            Err(e) => {
                tracing::warn!("what was kept is not a session: {e}");
                return vec![None; mxc_uris.len()];
            }
        };
        smaltino_core::pictures_for(
            session,
            store_key.as_deref(),
            &room_id,
            &mxc_uris,
            size,
            within,
        )
        .await
    }));
    (&mut asked.0).await.unwrap_or(none)
}

/// What became of the ring `event_id` in `room_id`, of which [`announcement_for`] told: the
/// homeserver is asked every second until the one who called gave up, the user answered it
/// or declined it on a device of theirs, or `within` is up (`Unknown`, as for anything that
/// fails). For the extension, which shows the ring and holds back the push's own
/// notification meanwhile, to put "Missed call" in the ring's place as soon as it is one:
/// nothing pushes the one who called giving up (`ring_end.rs` in the core). `session` and
/// `stores` as for [`announcement_for`], the session as kept now; only its access token is
/// used, and nothing of the stores is opened.
#[uniffi::export]
pub async fn ring_end_for(
    session: String,
    stores: String,
    room_id: String,
    event_id: String,
    within: Duration,
) -> RingEnd {
    if cfg!(debug_assertions) {
        said::beside(&stores);
    }
    let Some(runtime) = RUNTIME.as_ref() else {
        return RingEnd::Unknown;
    };
    let mut asked = Asked(runtime.spawn(async move {
        let session = match Session::from_json(&session) {
            Ok(session) => session.below(&stores),
            Err(e) => {
                tracing::warn!("what was kept is not a session: {e}");
                return RingEnd::Unknown;
            }
        };
        smaltino_core::ring_end(&session, &room_id, &event_id, within).await
    }));
    (&mut asked.0).await.unwrap_or(RingEnd::Unknown)
}

/// A call under way in [`RUNTIME`], which ends with whoever asked: iOS takes the
/// notification as it is when time is up, and nothing should go on reading the stores
/// after that. (A renewal of the tokens that has begun is a task of its own, and goes on
/// to its end, so that what it renewed is kept: see `woken.rs`.)
struct Asked<T>(JoinHandle<T>);

impl<T> Drop for Asked<T> {
    fn drop(&mut self) {
        // (Nothing to end once the answer was given.)
        self.0.abort();
    }
}

/// What the core says of a call, in a build that is not optimised: a file beside the
/// folder of the stores (`notify.log`), since an extension has no window and no terminal,
/// and Apple's log can only be written to with code this crate may not hold. The core's
/// own lines of a call (why it knew nothing, how long it took) and whatever else warns.
mod said {
    use std::{
        fs::{File, OpenOptions},
        path::Path,
        sync::{Mutex, Once},
    };

    use tracing::Level;
    use tracing_subscriber::{filter::Targets, layer::SubscriberExt, util::SubscriberInitExt};

    static ONCE: Once = Once::new();

    /// Larger than this, and the file is begun anew.
    const LARGE: u64 = 1024 * 1024;

    /// Has what is said from now on written beside `stores`: once in a process, at the
    /// first call. Where the file cannot be written, nothing is said.
    pub(crate) fn beside(stores: &str) {
        ONCE.call_once(|| {
            let Some(folder) = Path::new(stores).parent() else {
                return;
            };
            let path = folder.join("notify.log");
            let large = std::fs::metadata(&path).is_ok_and(|file| file.len() > LARGE);
            let file = if large {
                File::create(&path)
            } else {
                OpenOptions::new().create(true).append(true).open(&path)
            };
            let Ok(file) = file else { return };
            let wanted = Targets::new()
                .with_default(Level::WARN)
                .with_target("smaltino_core", Level::DEBUG)
                .with_target("smaltino_notify", Level::DEBUG);
            let _ = tracing_subscriber::registry()
                .with(
                    tracing_subscriber::fmt::layer()
                        .with_ansi(false)
                        .with_writer(Mutex::new(file)),
                )
                .with(wanted)
                .try_init();
        });
    }
}

#[cfg(test)]
mod tests {
    use std::{
        future::Future,
        pin::pin,
        sync::Arc,
        task::{Context, Poll, Wake, Waker},
        thread::{self, Thread},
        time::Duration,
    };

    use serde_json::{Value, json};
    use smaltino_core::{App, SessionKeeper, StoreConfig, Woken};

    use super::announcement_for;

    /// The keychain, as the extension has it: what the app kept, by Matrix ID.
    struct Keychain(std::sync::Mutex<std::collections::HashMap<String, String>>);

    impl SessionKeeper for Keychain {
        fn kept(&self, user_id: String) -> Option<String> {
            self.0.lock().unwrap().get(&user_id).cloned()
        }

        fn keep(&self, user_id: String, session: String) -> bool {
            self.0.lock().unwrap().insert(user_id, session).is_some()
        }
    }

    /// Wakes the thread that waits for a call's answer.
    struct Unpark(Thread);

    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }

    /// Asks as Swift does: from a thread with 512 KiB of stack that is none of tokio's,
    /// which polls the call when it is woken and does nothing else.
    fn asked_as_swift_does<F>(call: F) -> Woken
    where
        F: Future<Output = Woken> + Send + 'static,
    {
        thread::Builder::new()
            .stack_size(512 * 1024)
            .spawn(move || {
                let mut call = pin!(call);
                let waker = Waker::from(Arc::new(Unpark(thread::current())));
                let mut context = Context::from_waker(&waker);
                loop {
                    if let Poll::Ready(woken) = call.as_mut().poll(&mut context) {
                        return woken;
                    }
                    thread::park();
                }
            })
            .unwrap()
            .join()
            .unwrap()
    }

    /// One request to the lab server's API, as `token` if there is one; its answer.
    async fn api(lab: &str, token: Option<&str>, method: &str, path: &str, body: Value) -> Value {
        let method = reqwest::Method::from_bytes(method.as_bytes()).unwrap();
        let mut request = reqwest::Client::new()
            .request(method, format!("{lab}/_matrix/client/v3{path}"))
            .json(&body);
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        let answer = request.send().await.expect("lab server reachable");
        assert!(answer.status().is_success(), "{path}: {}", answer.status());
        answer.json().await.expect("a JSON response")
    }

    /// Registers `name` at the lab server and signs in there as a device that never
    /// publishes keys: its Matrix ID and that device's token.
    async fn registered(lab: &str, name: &str) -> (String, String) {
        let body = json!({
            "username": name, "password": "notify-secret-1", "inhibit_login": true,
            "auth": { "type": "m.login.dummy" },
        });
        let made = api(lab, None, "POST", "/register", body).await;
        let body = json!({
            "type": "m.login.password", "password": "notify-secret-1",
            "identifier": { "type": "m.id.user", "user": name },
        });
        let signed_in = api(lab, None, "POST", "/login", body).await;
        (
            made["user_id"].as_str().expect("a user ID").to_owned(),
            signed_in["access_token"]
                .as_str()
                .expect("an access token")
                .to_owned(),
        )
    }

    /// The whole way through this crate, as the extension goes it: what the app kept as a
    /// string, the store's key, the stores in another folder than the session says, and
    /// the question asked from a thread like Swift's. What the core then answers of all
    /// kinds of messages is tested where the core is (`woken_*` in its `tests/lab.rs`).
    #[test]
    fn asked_as_the_extension_asks() {
        let Ok(lab) = std::env::var("SMALTINO_LAB_URL") else {
            eprintln!("SMALTINO_LAB_URL is not set: skipping");
            return;
        };
        let setting_up = tokio::runtime::Runtime::new().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first");
        let stores = dir.path().join("stores");
        let key = vec![7u8; 32];
        let since = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let run = format!("{:x}{:04x}", std::process::id(), since % 0x1_0000);

        let (kept, room, event_id, writer_id, reader_id) = setting_up.block_on(async {
            let (writer_id, writer) = registered(&lab, &format!("notifywim{run}")).await;
            let (reader_id, reader) = registered(&lab, &format!("notifyvic{run}")).await;
            // The device that is woken: an app that signed in, and was put away.
            let store = StoreConfig {
                base: first.to_str().unwrap().to_owned(),
                key: Some(key.clone()),
            };
            let app = App::login(
                &store,
                &lab,
                &format!("notifyvic{run}"),
                "notify-secret-1",
                "woken",
            )
            .await
            .unwrap();
            let kept = app.session().to_json();
            drop(app);
            let body =
                json!({ "name": "Glaze notes", "preset": "private_chat", "invite": [reader_id] });
            let made = api(&lab, Some(&writer), "POST", "/createRoom", body).await;
            let room = made["room_id"].as_str().expect("a room ID").to_owned();
            api(
                &lab,
                Some(&reader),
                "POST",
                &format!("/rooms/{room}/join"),
                json!({}),
            )
            .await;
            let body = json!({ "msgtype": "m.text", "body": "the kiln is free at four" });
            let path = format!("/rooms/{room}/send/m.room.message/notify{run}");
            let sent = api(&lab, Some(&writer), "PUT", &path, body).await;
            let event_id = sent["event_id"].as_str().expect("an event ID").to_owned();
            (kept, room, event_id, writer_id, reader_id)
        });
        // Where the app kept it: a password's session has no tokens to renew, and the
        // keychain is not asked.
        let keychain: Arc<dyn SessionKeeper> = Arc::new(Keychain(std::sync::Mutex::new(
            [(reader_id, kept.clone())].into(),
        )));
        // The app's files have moved since the session was kept, as iOS moves them.
        std::fs::rename(&first, &stores).unwrap();
        let stores = stores.to_str().unwrap().to_owned();
        let within = Duration::from_secs(30);

        // Asked as the extension asks, with what the app kept, the key and the folder.
        let ask = |kept: &str, key: Option<&[u8]>, stores: &str| {
            asked_as_swift_does(announcement_for(
                kept.to_owned(),
                key.map(<[u8]>::to_vec),
                stores.to_owned(),
                room.clone(),
                event_id.clone(),
                within,
                keychain.clone(),
            ))
        };

        let started = std::time::Instant::now();
        let woken = ask(&kept, Some(&key), &stores);
        eprintln!(
            "{:>6} ms  asked as the extension asks",
            started.elapsed().as_millis()
        );
        let Woken::Announce { announcement, .. } = woken else {
            panic!("nothing was announced: {woken:?}");
        };
        assert_eq!(announcement.text, "the kiln is free at four");
        assert_eq!(announcement.room_id, room);
        assert_eq!(announcement.room_name, "Glaze notes");
        assert_eq!(announcement.sender.user_id, writer_id);
        assert_eq!(announcement.event_id.as_deref(), Some(event_id.as_str()));

        // Nothing to go by is "unknown", not a failure: the store's key missing, the
        // stores looked for where they are not, and something kept that is no session.
        assert_eq!(ask(&kept, None, &stores), Woken::Unknown);
        let elsewhere = first.to_str().unwrap();
        assert_eq!(ask(&kept, Some(&key), elsewhere), Woken::Unknown);
        assert_eq!(ask("{}", Some(&key), &stores), Woken::Unknown);
    }
}
