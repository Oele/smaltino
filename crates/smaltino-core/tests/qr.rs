//! Signing in with a QR code, against the lab asaroton with its OAuth 2.0 server switched on
//! (`scripts/lab-oauth.sh start`; its address in `SMALTINO_OAUTH_LAB_URL`, without which these are
//! skipped). Two devices of one account, both ways round: the new one showing the code and
//! the one signed in scanning it, and the other way. The user's approval in the browser is
//! given over HTTP, as a browser would: the server's sign-in page, then its consent page.
//!
//! And, as this is the lab where a core test can sign in at the server's page at all: what
//! a process woken for one message does with such a session's tokens (`woken.rs`), and how
//! it and the app share their renewals (`renewals.rs`). A token that "ran out" is one the
//! server does not take, which it answers as it answers one that ran out; this lab's tokens
//! last an hour.
// The SDK's timeline futures nest deeply.
#![recursion_limit = "256"]

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use smaltino_core::{
    App, DeviceTrust, QrLogin, QrStep, RecoveryStatus, RoomListHandle, Session, SessionKeeper,
    StoreConfig, Subscription, SyncState, TimelineHandle, TimelineItem, Woken, announcement_for,
};
use tokio::sync::watch;

mod common;
use common::{TIMEOUT, register, security, syncing, wait_for};

fn oauth_lab() -> Option<String> {
    common::init_logging();
    let url = std::env::var("SMALTINO_OAUTH_LAB_URL").ok();
    if url.is_none() {
        eprintln!("SMALTINO_OAUTH_LAB_URL is not set: skipping");
    }
    url
}

/// A sign-in by QR code that hangs fails the test instead of holding up the check: one
/// waited half an hour on a step that never came, with an iOS test signing in by QR code on
/// the same lab server at the same time. The steps have their own waits; this bounds what
/// lies between them (the server's answers, the sync that hands the keys over). Boxed: a
/// whole test is too large a future to be moved about.
async fn at_most(test: std::pin::Pin<Box<impl Future<Output = ()>>>) {
    tokio::time::timeout(WHOLE_TEST, test)
        .await
        .expect("the test did not end within five minutes");
}

const WHOLE_TEST: std::time::Duration = std::time::Duration::from_secs(300);

/// The steps one device was told of, as they came; and a way to wait for one. Where either
/// device's side of it ends in an error, the wait ends with that (the two share `failed`).
#[derive(Clone, Default)]
struct Steps(Arc<Mutex<Vec<QrStep>>>, Arc<Mutex<Option<String>>>);

impl Steps {
    /// Steps of the other device of the same sign-in: its failures end this one's waits too.
    fn beside(&self) -> Self {
        Self(Arc::default(), self.1.clone())
    }

    /// Runs one side's work, keeping its error for the waits.
    fn run<T: Send + 'static>(
        &self,
        work: impl Future<Output = smaltino_core::Result<T>> + Send + 'static,
    ) -> tokio::task::JoinHandle<smaltino_core::Result<T>> {
        let failed = self.1.clone();
        tokio::spawn(async move {
            let done = work.await;
            if let Err(e) = &done {
                *failed.lock().unwrap() = Some(format!("{e:?}: {}", e.message()));
            }
            done
        })
    }

    fn callback(&self) -> Box<dyn Fn(QrStep) + Send + Sync> {
        let steps = self.0.clone();
        Box::new(move |step| steps.lock().unwrap().push(step))
    }

    async fn wait_for<R>(&self, what: &str, find: impl Fn(&QrStep) -> Option<R>) -> R {
        let deadline = tokio::time::Instant::now() + TIMEOUT;
        loop {
            if let Some(found) = self.0.lock().unwrap().iter().find_map(&find) {
                return found;
            }
            if let Some(failed) = self.1.lock().unwrap().clone() {
                panic!("while waiting for {what}, this side failed: {failed}");
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "timed out waiting for {what}; steps: {:?}",
                self.0.lock().unwrap()
            );
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }
}

/// The user approves the new device's sign-in at `url`, in a browser: signed in at the
/// server's page first, then allowing it.
async fn approve_in_browser(url: &str, name: &str, password: &str) -> String {
    let browser = reqwest::Client::builder()
        .cookie_store(true)
        .build()
        .unwrap();
    let mut answer = browser.get(url).send().await.unwrap();
    let mut at = answer.url().clone();
    let mut page = answer.text().await.unwrap();
    if page.contains("name=\"password\"") {
        let (action, mut fields) = form(&page, &at, None);
        fields.push(("username".to_owned(), name.to_owned()));
        fields.push(("password".to_owned(), password.to_owned()));
        answer = browser.post(action).form(&fields).send().await.unwrap();
        at = answer.url().clone();
        page = answer.text().await.unwrap();
    }
    let (action, fields) = form(&page, &at, Some(("action", "allow")));
    let allowed = browser.post(action).form(&fields).send().await.unwrap();
    assert!(
        allowed.status().is_success(),
        "allowing: {}",
        allowed.status()
    );
    page
}

/// Whether the page where a sign-in is approved shows `code`, however it groups it.
fn shows_code(page: &str, code: &str) -> bool {
    let letters: String = page.chars().filter(char::is_ascii_alphanumeric).collect();
    !code.is_empty() && letters.contains(&code.replace(['-', ' '], ""))
}

/// The first form on `page` (or the one that sends `want`, as a named button or a hidden
/// field): where it goes, and the fields it sends of itself.
fn form(
    page: &str,
    base: &reqwest::Url,
    want: Option<(&str, &str)>,
) -> (reqwest::Url, Vec<(String, String)>) {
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
            return (base.join(&action).unwrap(), fields);
        }
    }
    panic!("no such form on the page: {page}");
}

/// A device of `name`, signed in with the password, with its keys backed up behind a
/// recovery key: one that can let another in.
async fn first_device(store: &StoreConfig, lab: &str, name: &str, password: &str) -> App {
    let (app, _rooms, _list) = syncing(store, lab, name, password).await;
    let (_sub, mut states) = security(&app);
    wait_for(&mut states, "the first device verified", |s| {
        s.filter(|s| s.device == DeviceTrust::Verified).map(|_| ())
    })
    .await;
    app.new_recovery_key().await.unwrap();
    wait_for(&mut states, "recovery on", |s| {
        s.filter(|s| s.recovery == RecoveryStatus::Enabled)
            .map(|_| ())
    })
    .await;
    app
}

/// Waits until the new device is signed in as `name`'s, and verified by what it was handed.
async fn verified(app: &App) {
    let (_sub, mut states) = security(app);
    wait_for(&mut states, "the new device verified", |s| {
        s.filter(|s| s.device == DeviceTrust::Verified).map(|_| ())
    })
    .await;
}

/// The user signs in at the server's page at `url` and allows the app there, as
/// [`approve_in_browser`] does; returns the address the browser is then sent back to,
/// which is the app's own (`smaltino.example` here) and not gone to.
async fn sign_in_at_the_page(url: &str, name: &str, password: &str) -> String {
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
            form(&page, &at, Some(("action", "allow")))
        };
        answer = browser.post(action).form(&fields).send().await.unwrap();
    }
    panic!(
        "the server's page did not send the browser back: {}",
        answer.status()
    );
}

/// The keychain that iOS's app shares with its extension for notifications, as the core
/// sees it: what is kept, by Matrix ID. The app and the woken process of a test both use
/// it, as both of iOS's do. It refuses to be written to as often as the second field says.
#[derive(Default)]
struct Keychain(Mutex<HashMap<String, String>>, AtomicUsize);

impl SessionKeeper for Keychain {
    fn kept(&self, user_id: String) -> Option<String> {
        self.0.lock().unwrap().get(&user_id).cloned()
    }

    fn keep(&self, user_id: String, session: String) -> bool {
        let refusing = self
            .1
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1));
        if refusing.is_ok() {
            return false;
        }
        // As iOS's keychain is written: in place of what is kept, and nowhere else.
        match self.0.lock().unwrap().get_mut(&user_id) {
            Some(kept) => {
                *kept = session;
                true
            }
            None => false,
        }
    }
}

impl Keychain {
    /// Keeps `session`, as the app does once it is signed in.
    fn signed_in(&self, session: &Session) {
        self.0
            .lock()
            .unwrap()
            .insert(session.matrix.meta.user_id.to_string(), session.to_json());
    }

    fn session(&self, user_id: &str) -> Session {
        Session::from_json(&self.kept(user_id.to_owned()).expect("a session kept")).unwrap()
    }

    /// What is kept, with an access token that has run out: as it is in the keychain when
    /// the device is woken an hour or more after anyone renewed.
    fn ran_out(&self, user_id: &str) -> Session {
        let mut session = self.session(user_id);
        "ran-out".clone_into(&mut session.matrix.tokens.access_token);
        self.signed_in(&session);
        session
    }
}

/// A keychain that is read and cannot be written to: where keeping fails.
struct Refusing(Arc<Keychain>);

impl SessionKeeper for Refusing {
    fn kept(&self, user_id: String) -> Option<String> {
        self.0.kept(user_id)
    }

    fn keep(&self, _user_id: String, _session: String) -> bool {
        false
    }
}

/// The keychain as the woken process writes to it: how often it kept a renewal of its own.
struct Counting(Arc<Keychain>, AtomicUsize);

impl SessionKeeper for Counting {
    fn kept(&self, user_id: String) -> Option<String> {
        self.0.kept(user_id)
    }

    fn keep(&self, user_id: String, session: String) -> bool {
        self.1.fetch_add(1, Ordering::SeqCst);
        self.0.keep(user_id, session)
    }
}

/// Whether the server takes `token`.
async fn accepted(lab: &str, token: &str) -> bool {
    reqwest::Client::new()
        .get(format!("{lab}/_matrix/client/v3/account/whoami"))
        .bearer_auth(token)
        .send()
        .await
        .unwrap()
        .status()
        .is_success()
}

/// Two people in a room nobody encrypted (what is tested is the session): one who writes,
/// signed in with a password, and one who reads, signed in at the server's own page as
/// iOS's app is, with renewals shared through `keychain`. The reader's app syncs, with the
/// room open; its sync states are kept.
struct Two {
    lab: String,
    room: String,
    keychain: Arc<Keychain>,
    reader_id: String,
    writer_id: String,
    reader: App,
    states: watch::Receiver<Vec<SyncState>>,
    read: watch::Receiver<Vec<TimelineItem>>,
    written: watch::Receiver<Vec<TimelineItem>>,
    writing: TimelineHandle,
    /// What keeps the reader's app reading: its room list, its sync states, its timeline.
    reading: Option<(RoomListHandle, Subscription, TimelineHandle)>,
    _writer: (App, RoomListHandle),
    _dir: tempfile::TempDir,
}

impl Two {
    async fn new(lab: &str, name: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = StoreConfig {
            base: dir.path().to_str().unwrap().to_owned(),
            key: None,
        };
        let run = common::run();
        let (writer_name, reader_name) = (format!("{name}w{run}"), format!("{name}r{run}"));
        let writer_id = register(lab, &writer_name, "renew-secret-1").await;
        let reader_id = register(lab, &reader_name, "renew-secret-1").await;
        let (writer, writer_list, _) = syncing(&store, lab, &writer_name, "renew-secret-1").await;

        // The reader signs in at the server's page, renewals shared from the start, and
        // the app keeps the session (`Account.keep` on iOS).
        let keychain = Arc::new(Keychain::default());
        let mut asked = App::begin_oauth(
            &store,
            lab,
            "https://smaltino.example/back",
            "https://smaltino.example/",
            false,
        )
        .await
        .unwrap();
        asked.share_renewals(keychain.clone());
        let came_back = sign_in_at_the_page(asked.url(), &reader_name, "renew-secret-1").await;
        let reader = asked.finish(&came_back).await.unwrap();
        assert_eq!(reader.user_id(), reader_id.as_str());
        assert!(reader.session().oauth_client.is_some());
        assert!(reader.session().matrix.tokens.refresh_token.is_some());
        keychain.signed_in(reader.session());

        let room = writer
            .create_room(Some("Kiln keys"), &[reader_id.to_string()], false, None)
            .await
            .unwrap();
        let (on_written, written) = common::channel::<Vec<TimelineItem>>();
        let writing = writer.open_timeline(&room, on_written).await.unwrap();
        let mut two = Self {
            lab: lab.to_owned(),
            room,
            keychain,
            reader_id: reader_id.to_string(),
            writer_id: writer_id.to_string(),
            reader,
            states: watch::channel(Vec::new()).1,
            read: watch::channel(Vec::new()).1,
            written,
            writing,
            reading: None,
            _writer: (writer, writer_list),
            _dir: dir,
        };
        two.reading(true).await;
        two
    }

    /// The reader's app, syncing with the room open; `invited`, the first time, when it
    /// joins the room it was invited to first.
    async fn reading(&mut self, invited: bool) {
        let (on_states, states) = common::collecting::<SyncState>();
        let states_sub = self.reader.subscribe_sync_state(on_states);
        let (on_rooms, mut rooms) = common::channel::<Vec<smaltino_core::RoomSummary>>();
        let rooms_sub = self
            .reader
            .subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
        self.reader.start_sync().await;
        let room = self.room.clone();
        wait_for(&mut rooms, "the room, at the reader", |rooms| {
            common::find(rooms, &room).map(|_| ())
        })
        .await;
        if invited {
            self.reader.join_room(&self.room).await.unwrap();
        }
        let (on_read, read) = common::channel::<Vec<TimelineItem>>();
        let timeline = self
            .reader
            .open_timeline(&self.room, on_read)
            .await
            .unwrap();
        self.states = states;
        self.read = read;
        self.reading = Some((rooms_sub, states_sub, timeline));
    }

    /// The writer writes `text`; its event's ID once the server has it.
    async fn send(&mut self, text: &str) -> String {
        self.writing.send_text(text).await.unwrap();
        wait_for(&mut self.written, "the message on the server", |items| {
            items.iter().find_map(|item| match item {
                TimelineItem::Event {
                    event_id: Some(id), ..
                } if common::text_of(item) == Some(text) => Some(id.clone()),
                _ => None,
            })
        })
        .await
    }

    /// The reader's app shows `text`.
    async fn reads(&mut self, text: &str) {
        wait_for(
            &mut self.read,
            &format!("\"{text}\" at the reader"),
            |items| common::has_text(items, text),
        )
        .await;
    }

    /// Asked of a woken process, with `keeper`, for `event_id`, where the token kept has
    /// run out: what it announces must be the writer's `text`. (Holding nothing of `self`,
    /// so that the app can be busy at the same time.)
    fn woken_announces(
        &self,
        keeper: Arc<dyn SessionKeeper>,
        event_id: &str,
        text: &str,
    ) -> impl Future<Output = ()> + use<> {
        let (keychain, user) = (self.keychain.clone(), self.reader_id.clone());
        let (room, writer) = (self.room.clone(), self.writer_id.clone());
        let (event_id, text) = (event_id.to_owned(), text.to_owned());
        async move {
            let session = keychain.ran_out(&user);
            let woken =
                announcement_for(session, None, &room, &event_id, TIMEOUT * 2, Some(keeper)).await;
            let Woken::Announce { announcement, .. } = woken else {
                panic!("nothing was announced of \"{text}\": {woken:?}");
            };
            assert_eq!(announcement.text, text);
            assert_eq!(announcement.sender.user_id, writer);
        }
    }

    /// The tokens the reader's app holds now.
    fn held(&self) -> matrix_sdk::SessionTokens {
        self.reader.client().session_tokens().unwrap()
    }

    /// One session: what is kept is good at the server, and the reader's app comes to hold
    /// it (at its next request, where it held what the server no longer takes).
    async fn one_session(&self, what: &str) {
        let deadline = tokio::time::Instant::now() + TIMEOUT;
        loop {
            let kept = self.keychain.session(&self.reader_id).matrix.tokens;
            if self.held() == kept && accepted(&self.lab, &kept.access_token).await {
                break;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "{what}: the app does not hold what is kept, or the server does not take it"
            );
            // A request of the app's own, which takes up a renewal made elsewhere.
            let _ = self.reader.client().whoami().await;
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        self.not_signed_out(what);
    }

    /// The reader's app never took itself for signed out, nor said that it failed.
    fn not_signed_out(&self, what: &str) {
        let states = self.states.borrow();
        assert!(
            !states
                .iter()
                .any(|state| matches!(state, SyncState::SignedOut | SyncState::Error { .. })),
            "{what}: the app's sync states: {states:?}"
        );
    }

    /// The reader's app, stopped and started again from what is kept, with an access token
    /// that has run out: as iOS starts the app an hour later.
    async fn start_again(&mut self) -> Session {
        drop(self.reading.take());
        self.reader.stop_sync().await;
        let session = self.keychain.ran_out(&self.reader_id);
        let app = App::restore_shared(session.clone(), None, self.keychain.clone())
            .await
            .unwrap();
        drop(std::mem::replace(&mut self.reader, app));
        session
    }
}

/// A process woken for a message, whose kept access token has run out: without the
/// keychain it renews nothing (as before stage G, and as everywhere but on iOS); with it,
/// it renews, announces the message, and keeps the new session there. The app, which still
/// holds the tokens from before, then goes on: refused at its next request, it finds under
/// the lock that the woken process renewed, takes up what it kept, syncs on and renews
/// itself later. And paused while a woken process renews, it takes the new tokens up when it
/// resumes. It never takes itself for signed out.
#[tokio::test(flavor = "multi_thread")]
async fn a_woken_process_renews_a_token_that_ran_out_and_the_app_goes_on_with_it() {
    at_most(Box::pin(async {
        let Some(lab) = oauth_lab() else { return };
        let mut two = Box::pin(Two::new(&lab, "renewa")).await;
        let user = two.reader_id.clone();
        let event_id = two.send("the spare is under the mat").await;
        two.reads("the spare is under the mat").await;
        let within = TIMEOUT * 2;

        // Given no keeper: with the kept token the message is found, and with one that ran
        // out nothing is known, and nothing is renewed or kept.
        let kept = two.keychain.session(&user);
        let woken = announcement_for(kept.clone(), None, &two.room, &event_id, within, None).await;
        assert!(matches!(woken, Woken::Announce { .. }), "{woken:?}");
        let mut ran_out = kept.clone();
        "ran-out".clone_into(&mut ran_out.matrix.tokens.access_token);
        let woken = announcement_for(ran_out, None, &two.room, &event_id, within, None).await;
        assert_eq!(woken, Woken::Unknown);
        assert_eq!(
            two.keychain.session(&user).matrix.tokens,
            kept.matrix.tokens
        );
        assert_eq!(two.held(), kept.matrix.tokens);

        // Given the keychain, where the token kept has run out: renewed, the message
        // announced, and the new session in the keychain.
        let started = std::time::Instant::now();
        two.woken_announces(
            two.keychain.clone(),
            &event_id,
            "the spare is under the mat",
        )
        .await;
        eprintln!(
            "{:>6} ms  woken, the token renewed",
            started.elapsed().as_millis()
        );
        let renewed = two.keychain.session(&user);
        assert_ne!(
            renewed.matrix.tokens.refresh_token, kept.matrix.tokens.refresh_token,
            "a new refresh token, kept"
        );
        assert_eq!(renewed.matrix.meta, kept.matrix.meta, "the same device");
        assert_eq!(renewed.store, kept.store, "the same store");
        assert!(accepted(&lab, &renewed.matrix.tokens.access_token).await);
        // (This lab ends the tokens from before once the new ones are used.)
        assert!(!accepted(&lab, &kept.matrix.tokens.access_token).await);

        // The app goes on with what the woken process kept.
        two.send("and the key to the shed beside it").await;
        two.reads("and the key to the shed beside it").await;
        two.one_session("after the woken process renewed").await;
        two.reader
            .client()
            .oauth()
            .refresh_access_token()
            .await
            .expect("the app renews with what the woken process kept");
        let own = two.keychain.session(&user).matrix.tokens;
        assert!(own != renewed.matrix.tokens, "the app's own renewal, kept");
        two.one_session("after the app renewed").await;

        // Paused, as iOS puts the app away; a woken process renews meanwhile. Resumed, the
        // app takes up what it kept by itself, with no request of the test's. (And may renew
        // once more right after: a request that set out with the tokens from before is
        // refused, and the SDK renews for it, with what was taken up. So it is what is kept,
        // and not necessarily the woken process's renewal, that the app comes to hold.)
        two.reader.pause().await.unwrap();
        let event_id = two.send("the shed is locked after six").await;
        two.woken_announces(
            two.keychain.clone(),
            &event_id,
            "the shed is locked after six",
        )
        .await;
        let renewed = two.keychain.session(&user).matrix.tokens;
        assert!(renewed != own, "renewed while the app was paused");
        two.reader.resume().await.unwrap();
        let deadline = tokio::time::Instant::now() + TIMEOUT;
        while two.held() == own || two.held() != two.keychain.session(&user).matrix.tokens {
            assert!(
                tokio::time::Instant::now() < deadline,
                "the app did not take up the renewal when it resumed"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        two.reads("the shed is locked after six").await;
        two.send("back at seven").await;
        two.reads("back at seven").await;
        two.one_session("after the pause").await;
    }))
    .await;
}

/// The app and a woken process renewing at the same moment: the app renewing (as when its
/// own token ran out), or started again from a kept token that ran out, while a process is
/// woken with the same. Whichever has the lock first renews, the other waits for it and
/// takes up what it kept; and each time it ends with one session that the server takes,
/// held by the app and kept, the app not signed out, and the message announced. The app
/// sets out a little later in each round, so that the two meet at every point of the woken
/// process's way: the app renewing first, the two at once, the woken process first (both
/// orders are seen to happen).
#[tokio::test(flavor = "multi_thread")]
async fn the_app_and_a_woken_process_renewing_at_once_end_with_one_session() {
    at_most(Box::pin(async {
        let Some(lab) = oauth_lab() else { return };
        let mut two = Box::pin(Two::new(&lab, "renewb")).await;
        let woken = Arc::new(Counting(two.keychain.clone(), AtomicUsize::new(0)));
        let (mut app_first, mut woken_first) = (0, 0);
        for round in 0..8u64 {
            let text = format!("firing {round}");
            let event_id = two.send(&text).await;
            let before = woken.1.load(Ordering::SeqCst);
            let announced = two.woken_announces(woken.clone(), &event_id, &text);
            let oauth = two.reader.client().oauth();
            let app = async {
                tokio::time::sleep(Duration::from_millis(40 * round)).await;
                oauth.refresh_access_token().await
            };
            let ((), renewed) = tokio::join!(announced, app);
            renewed.expect("the app's renewal");
            if woken.1.load(Ordering::SeqCst) > before {
                woken_first += 1;
            } else {
                app_first += 1;
            }
            two.one_session(&format!("round {round}, the app renewing"))
                .await;
        }
        eprintln!(
            "NOTED: renewing at once, the app renewed first {app_first} times, the woken process {woken_first} times"
        );
        assert!(app_first > 0 && woken_first > 0, "both orders, at some point");
        for round in 0..4u64 {
            let text = format!("cooling {round}");
            let event_id = two.send(&text).await;
            two.start_again().await;
            let announced = two.woken_announces(woken.clone(), &event_id, &text);
            let app = async {
                tokio::time::sleep(Duration::from_millis(60 * round)).await;
                two.reading(false).await;
            };
            tokio::join!(announced, app);
            two.reads(&text).await;
            two.one_session(&format!("round {round}, the app started again"))
                .await;
        }
        two.send("all fired").await;
        two.reads("all fired").await;
        two.reader
            .client()
            .oauth()
            .refresh_access_token()
            .await
            .unwrap();
        two.one_session("at the end").await;
    }))
    .await;
}

/// A renewal of the app's own that the keychain refused to keep (as often as it was asked),
/// and then a woken process, which finds only the tokens before it (the server ended them
/// when the app used the new ones) and puts them in the store as the newest. The app does
/// not take those up, which would end in a refused renewal and the app signed out: what is
/// kept was renewed fewer times than what it holds, so it keeps its own again, and goes on;
/// and the next woken process reads the message.
#[tokio::test(flavor = "multi_thread")]
async fn a_renewal_the_app_could_not_keep_is_kept_again_and_not_lost() {
    at_most(Box::pin(async {
        let Some(lab) = oauth_lab() else { return };
        let mut two = Box::pin(Two::new(&lab, "renewd")).await;
        let user = two.reader_id.clone();
        let before = two.keychain.session(&user);

        // The app renews, the keychain refuses it, and the app uses what it renewed.
        two.keychain.1.store(3, Ordering::SeqCst);
        two.reader
            .client()
            .oauth()
            .refresh_access_token()
            .await
            .unwrap();
        assert_eq!(
            two.keychain.1.load(Ordering::SeqCst),
            0,
            "asked three times"
        );
        let kept = two.keychain.session(&user);
        assert_eq!(kept.matrix.tokens, before.matrix.tokens, "nothing kept");
        two.reader.client().whoami().await.unwrap();
        assert!(!accepted(&lab, &before.matrix.tokens.access_token).await);

        // A woken process finds only the tokens before: nothing is known.
        let event_id = two.send("the lids are dry").await;
        let keeper: Arc<dyn SessionKeeper> = two.keychain.clone();
        let within = TIMEOUT * 2;
        let woken = announcement_for(
            before.clone(),
            None,
            &two.room,
            &event_id,
            within,
            Some(keeper),
        )
        .await;
        assert_eq!(woken, Woken::Unknown);

        // The app renews: it keeps its own again rather than take up what was kept.
        two.reader
            .client()
            .oauth()
            .refresh_access_token()
            .await
            .expect("the app renews after the keychain lost a renewal of its own");
        two.reads("the lids are dry").await;
        two.one_session("after the keychain lost a renewal").await;
        assert!(two.keychain.session(&user).renewals > before.renewals);

        // And the next woken process reads the message.
        let event_id = two.send("glaze on Monday").await;
        two.woken_announces(two.keychain.clone(), &event_id, "glaze on Monday")
            .await;
        two.send("kiln on Tuesday").await;
        two.reads("kiln on Tuesday").await;
        two.one_session("at the end").await;
    }))
    .await;
}

/// Where the keychain cannot be written to in the woken process, what it renewed is not
/// used there and the answer is "unknown". The app is not signed out over it: the server
/// keeps the refresh token from before good until the new tokens are used, and the app
/// renews with it.
#[tokio::test(flavor = "multi_thread")]
async fn a_renewal_the_woken_process_cannot_keep_signs_the_app_out_of_nothing() {
    at_most(Box::pin(async {
        let Some(lab) = oauth_lab() else { return };
        let mut two = Box::pin(Two::new(&lab, "renewc")).await;
        let user = two.reader_id.clone();
        let event_id = two.send("glaze the lids first").await;
        two.reads("glaze the lids first").await;
        let before = two.keychain.session(&user).matrix.tokens;

        let session = two.keychain.ran_out(&user);
        let refusing: Arc<dyn SessionKeeper> = Arc::new(Refusing(two.keychain.clone()));
        let woken = announcement_for(
            session,
            None,
            &two.room,
            &event_id,
            TIMEOUT * 2,
            Some(refusing),
        )
        .await;
        assert_eq!(woken, Woken::Unknown);
        let kept = two.keychain.session(&user).matrix.tokens;
        assert_eq!(kept.refresh_token, before.refresh_token, "nothing kept");

        // The app syncs on, and renews.
        two.send("then the bowls").await;
        two.reads("then the bowls").await;
        two.reader
            .client()
            .oauth()
            .refresh_access_token()
            .await
            .expect("the app renews after a renewal the woken process could not keep");
        two.one_session("after a renewal that was not kept").await;
        two.send("then the cups").await;
        two.reads("then the cups").await;
        two.not_signed_out("at the end");
    }))
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_device_shows_a_code_and_the_other_scans_it() {
    at_most(Box::pin(async {
        let Some(lab) = oauth_lab() else { return };
        let dir = tempfile::tempdir().unwrap();
        let store = StoreConfig {
            base: dir.path().to_str().unwrap().to_owned(),
            key: None,
        };
        let name = format!("qra{}", common::run());
        let user = register(&lab, &name, "qra-secret-1").await;
        let old = first_device(&store, &lab, &name, "qra-secret-1").await;

        let new_login = Arc::new(QrLogin::new());
        let new_steps = Steps::default();
        let signing_in = {
            let (login, store, lab, told) = (
                new_login.clone(),
                store.clone(),
                lab.clone(),
                new_steps.callback(),
            );
            new_steps.run(async move {
                login
                    .sign_in_showing(&store, &lab, "https://smaltino.example/", true, told)
                    .await
            })
        };
        let code = new_steps
            .wait_for("the code shown", |s| match s {
                QrStep::ShowCode { code } => Some(code.clone()),
                _ => None,
            })
            .await;

        let old_login = Arc::new(QrLogin::new());
        let old_steps = new_steps.beside();
        let granting = {
            let (login, told) = (old_login.clone(), old_steps.callback());
            let old = Arc::new(old);
            let granted = old.clone();
            (
                old_steps.run(async move { granted.grant_scanned(&login, &code, told).await }),
                old,
            )
        };
        // The scanning device shows two digits, which the user types in on the new one.
        let digits = old_steps
            .wait_for("the check code at the old device", |s| match s {
                QrStep::TellCheckCode { digits } => Some(digits.clone()),
                _ => None,
            })
            .await;
        new_steps
            .wait_for("the new device asking for it", |s| {
                (*s == QrStep::TypeCheckCode).then_some(())
            })
            .await;
        assert!(new_login.enter_check_code("1x").await.is_err());
        new_login.enter_check_code(&digits).await.unwrap();

        // The old device is asked to approve, in the browser.
        let url = old_steps
            .wait_for("the page to approve at", |s| match s {
                QrStep::Approve { url } => Some(url.clone()),
                _ => None,
            })
            .await;
        old_login.approval_opened().await.unwrap();
        // The new device then shows the code the server's page shows, for the user to check
        // that it is this device the page lets in.
        let code = new_steps
            .wait_for("the code on the new device", |s| match s {
                QrStep::AwaitingApproval { code } => Some(code.clone()),
                _ => None,
            })
            .await;
        let page = approve_in_browser(&url, &name, "qra-secret-1").await;
        assert!(shows_code(&page, &code), "{code} not on the page: {page}");

        let new = signing_in.await.unwrap().unwrap();
        granting.0.await.unwrap().unwrap();
        assert_eq!(new.user_id(), user.as_str());
        assert_ne!(new.device_id(), granting.1.device_id());
        assert!(new.session().oauth_client.is_some());
        new.start_sync().await;
        verified(&new).await;
        old_steps
            .wait_for("done at the old device", |s| {
                (*s == QrStep::Done).then_some(())
            })
            .await;
    }))
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_signed_in_shows_a_code_and_the_new_one_scans_it() {
    at_most(Box::pin(async {
        let Some(lab) = oauth_lab() else { return };
        let dir = tempfile::tempdir().unwrap();
        let store = StoreConfig {
            base: dir.path().to_str().unwrap().to_owned(),
            key: None,
        };
        let name = format!("qrb{}", common::run());
        let user = register(&lab, &name, "qrb-secret-1").await;
        let old = Arc::new(first_device(&store, &lab, &name, "qrb-secret-1").await);

        let old_login = Arc::new(QrLogin::new());
        let old_steps = Steps::default();
        let granting = {
            let (login, told, old) = (old_login.clone(), old_steps.callback(), old.clone());
            old_steps.run(async move { old.grant_showing(&login, told).await })
        };
        let code = old_steps
            .wait_for("the code shown by the old device", |s| match s {
                QrStep::ShowCode { code } => Some(code.clone()),
                _ => None,
            })
            .await;

        let new_login = Arc::new(QrLogin::new());
        let new_steps = old_steps.beside();
        let signing_in = {
            let (login, store, told) = (new_login.clone(), store.clone(), new_steps.callback());
            new_steps.run(async move {
                login
                    .sign_in_scanned(&store, &code, "https://smaltino.example/", false, told)
                    .await
            })
        };
        // Now the new device shows the digits, and the user types them in on the old one.
        let digits = new_steps
            .wait_for("the check code at the new device", |s| match s {
                QrStep::TellCheckCode { digits } => Some(digits.clone()),
                _ => None,
            })
            .await;
        old_steps
            .wait_for("the old device asking for it", |s| {
                (*s == QrStep::TypeCheckCode).then_some(())
            })
            .await;
        old_login.enter_check_code(&digits).await.unwrap();
        let url = old_steps
            .wait_for("the page to approve at", |s| match s {
                QrStep::Approve { url } => Some(url.clone()),
                _ => None,
            })
            .await;
        old_login.approval_opened().await.unwrap();
        // The new device then shows the code the server's page shows, for the user to check
        // that it is this device the page lets in.
        let code = new_steps
            .wait_for("the code on the new device", |s| match s {
                QrStep::AwaitingApproval { code } => Some(code.clone()),
                _ => None,
            })
            .await;
        let page = approve_in_browser(&url, &name, "qrb-secret-1").await;
        assert!(shows_code(&page, &code), "{code} not on the page: {page}");

        let new = signing_in.await.unwrap().unwrap();
        granting.await.unwrap().unwrap();
        assert_eq!(new.user_id(), user.as_str());
        new.start_sync().await;
        verified(&new).await;
        // And signed out again, as from the account's settings: the server takes back its
        // tokens (on this lab's plain HTTP too, where the SDK alone could not).
        let token = new.client().session_tokens().unwrap().access_token;
        new.logout().await.unwrap();
        let asked = reqwest::Client::new()
            .get(format!("{lab}/_matrix/client/v3/account/whoami"))
            .bearer_auth(token)
            .send()
            .await
            .unwrap();
        assert_eq!(
            asked.status(),
            401,
            "the token still works after signing out"
        );
    }))
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_no_sign_in_code_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let login = QrLogin::new();
    let refused = login
        .sign_in_scanned(
            &store,
            b"https://example.org",
            "https://smaltino.example/",
            true,
            Box::new(|_| {}),
        )
        .await;
    assert!(matches!(refused, Err(smaltino_core::Error::NotASignInCode)));
    assert!(matches!(
        login.enter_check_code("12").await,
        Err(smaltino_core::Error::NotAskedForCheckCode)
    ));
}
