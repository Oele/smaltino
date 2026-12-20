//! How long a fresh sign-in, and a restore, take to a room list that is up to date, on an
//! account that has read many threads. Its own threaded read receipts (`m.read` with a
//! `thread_id`) come in the first answer of every new sliding sync connection, and the SDK's
//! event cache handles them one thread at a time before it takes the next answer. Element X
//! saw 20 to 40 seconds go by that way on a phone (matrix-org/matrix-rust-sdk#7590). Beside
//! it, an account in the same rooms without thread receipts, signed in and restored the same
//! way, by turns.
//!
//! The rooms show in the list before the event cache sees the answer that brought them. What
//! waits for it is what the list shows of each room (its last message), and every answer
//! after it: the rooms beyond the first twenty, and what is said meanwhile. So the times
//! taken are those until each room shows its last message, and until a message said as the
//! first list came shows; after a restore, until a message said while the app was away
//! shows, and one said as the restored list came.
//!
//! A measurement, run by hand against each lab server (`scripts/lab.sh url`), best built for
//! release as the apps are:
//!
//! ```text
//! SMALTINO_LAB_URL=http://localhost:38008 cargo test --release -p smaltino-core \
//!     --test thread_receipts -- --ignored --nocapture
//! ```
//!
//! `SMALTINO_THREAD_ROOMS` shapes the rooms: groups joined by `+`, each `ROOMSxTHREADS`, the
//! last group the newest rooms, which the first answer brings (default `30x30`, thirty rooms
//! of thirty threads each; `29x1+1x600` has one room of six hundred threads at the top, as in
//! the upstream report). `SMALTINO_THREAD_RUNS` is how many times each account signs in and
//! is restored (default 5), after one round that is not counted; `0` only makes the rooms and
//! says the two accounts, for the apps on a device to sign in to.
//!
//! Measured on 2026-12-08, built for release, on the desktop the lab servers run on (medians
//! of five, with the thread receipts against without): thirty rooms of thirty read threads
//! held the whole list back 0.65 s on the lab asaroton (869 against 221 ms) and 0.83 s on the
//! lab Synapse (1195 against 367 ms), one room of six hundred 0.37 s on both; a restore paid
//! 0.27 to 0.43 s again before what was said next showed, as every start of the app begins a
//! new connection. That is 0.6 to 0.9 ms a thread, as the SDK's own benchmark has it on a
//! desktop (matrix-org/matrix-rust-sdk#7591); Element X measured about 50 ms a thread on a
//! phone.

use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use matrix_sdk::ruma::{
    OwnedEventId, RoomId, UserId,
    events::receipt::{ReceiptThread, ReceiptType},
};
use serde_json::{Value, json};
use smaltino_core::{App, RoomSummary, StoreConfig};
use tokio::{sync::Semaphore, task::JoinSet};

mod common;
use common::{api_login, channel, find, lab_url, register, wait_within};

const PASSWORD: &str = "thread-receipts-1";

/// How long one step may take: well beyond what the upstream report saw.
const PATIENCE: Duration = Duration::from_secs(300);

/// Requests at the lab server at once while the rooms are filled.
const AT_ONCE: usize = 16;

/// Rooms each writer makes: the lab Synapse lets an account make ten at once, and then one
/// a minute (`rc_room_creation`).
const ROOMS_PER_WRITER: usize = 10;

/// The raw client-server API, as one account.
#[derive(Clone)]
struct Api {
    http: reqwest::Client,
    lab: Arc<str>,
    token: Arc<str>,
}

impl Api {
    async fn new(lab: &str, name: &str) -> Self {
        Self {
            http: reqwest::Client::new(),
            lab: lab.into(),
            token: api_login(lab, name, PASSWORD).await.into(),
        }
    }

    /// Asks the server, again for as long as it says to wait (the lab Synapse limits how
    /// many rooms are made at once).
    async fn call(&self, method: reqwest::Method, path: &str, body: &Value) -> Value {
        let url = format!("{}/_matrix/client/v3/{path}", self.lab);
        loop {
            let response = self
                .http
                .request(method.clone(), &url)
                .bearer_auth(&*self.token)
                .json(body)
                .send()
                .await
                .expect("lab server reachable");
            let status = response.status();
            let answer: Value = response.json().await.unwrap_or(Value::Null);
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                let wait = answer["retry_after_ms"].as_u64().unwrap_or(0).max(100);
                tokio::time::sleep(Duration::from_millis(wait)).await;
                continue;
            }
            assert!(status.is_success(), "{path}: {status}, {answer}");
            return answer;
        }
    }

    /// Sends a message, and returns its event ID.
    async fn send(&self, room: &str, content: &Value) -> String {
        static SENT: AtomicU64 = AtomicU64::new(0);
        let txn = format!(
            "tr{}-{}",
            common::run(),
            SENT.fetch_add(1, Ordering::Relaxed)
        );
        let path = format!("rooms/{room}/send/m.room.message/{txn}");
        self.call(reqwest::Method::PUT, &path, content).await["event_id"]
            .as_str()
            .expect("an event ID")
            .to_owned()
    }

    async fn say(&self, room: &str, text: &str) -> String {
        self.send(room, &json!({ "msgtype": "m.text", "body": text }))
            .await
    }
}

/// A room of the account, who made it and says everything in it, the roots of its
/// threads, and the last thing said in it.
struct Room {
    id: String,
    writer: Api,
    threads: Vec<OwnedEventId>,
    last: String,
}

/// The shape asked for: how many threads each room has.
fn shape() -> (String, Vec<usize>) {
    let shape = std::env::var("SMALTINO_THREAD_ROOMS").unwrap_or_else(|_| "30x30".to_owned());
    let threads = shape
        .split('+')
        .flat_map(|group| {
            let (rooms, threads) = group
                .split_once('x')
                .expect("SMALTINO_THREAD_ROOMS: groups of ROOMSxTHREADS");
            let rooms: usize = rooms.trim().parse().expect("a number of rooms");
            let threads: usize = threads.trim().parse().expect("a number of threads");
            std::iter::repeat_n(threads, rooms)
        })
        .collect();
    (shape, threads)
}

/// Makes the rooms, `threads[n]` threads in the `n`th, which everyone joins: in each
/// thread the room's writer says something and answers it, and the reader marks the answer
/// read, in the thread. The last thing said in each room is outside its threads, room after
/// room, so that the list's order is the order the rooms were made in, newest first.
async fn fill(writers: &[Api], reader: &Api, other: &Api, threads: &[usize]) -> Vec<Room> {
    let started = Instant::now();
    let at_once = Arc::new(Semaphore::new(AT_ONCE));
    let writer_of = |n: usize| writers[n / ROOMS_PER_WRITER].clone();
    let mut made = JoinSet::new();
    for n in 0..threads.len() {
        let (writer, reader, other) = (writer_of(n), reader.clone(), other.clone());
        let at_once = at_once.clone();
        made.spawn(async move {
            let _turn = at_once.acquire().await.unwrap();
            let body = json!({ "preset": "public_chat", "name": format!("Threads {n}") });
            let created = writer
                .call(reqwest::Method::POST, "createRoom", &body)
                .await;
            let id = created["room_id"].as_str().expect("a room ID").to_owned();
            for joining in [&reader, &other] {
                joining
                    .call(reqwest::Method::POST, &format!("join/{id}"), &json!({}))
                    .await;
            }
            (n, id)
        });
    }
    let mut ids = vec![String::new(); threads.len()];
    while let Some(done) = made.join_next().await {
        let (n, id) = done.unwrap();
        ids[n] = id;
    }
    let mut said = JoinSet::new();
    for (n, &count) in threads.iter().enumerate() {
        for t in 0..count {
            let (writer, reader) = (writer_of(n), reader.clone());
            let (room_id, at_once) = (ids[n].clone(), at_once.clone());
            said.spawn(async move {
                let _turn = at_once.acquire().await.unwrap();
                let root = writer
                    .say(&room_id, &format!("Thread {t} of room {n}"))
                    .await;
                let answer = json!({
                    "msgtype": "m.text", "body": format!("An answer in thread {t}"),
                    "m.relates_to": {
                        "rel_type": "m.thread", "event_id": root, "is_falling_back": true,
                        "m.in_reply_to": { "event_id": root },
                    },
                });
                let answer = writer.send(&room_id, &answer).await;
                let path = format!("rooms/{room_id}/receipt/m.read/{answer}");
                reader
                    .call(reqwest::Method::POST, &path, &json!({ "thread_id": root }))
                    .await;
                (n, OwnedEventId::try_from(root).expect("an event ID"))
            });
        }
    }
    let mut rooms: Vec<Room> = ids
        .into_iter()
        .enumerate()
        .map(|(n, id)| Room {
            id,
            writer: writer_of(n),
            threads: Vec::new(),
            last: String::new(),
        })
        .collect();
    while let Some(done) = said.join_next().await {
        let (n, root) = done.unwrap();
        rooms[n].threads.push(root);
    }
    for (n, room) in rooms.iter_mut().enumerate() {
        room.last = format!("Room {n} is ready");
        room.writer.say(&room.id, &room.last).await;
    }
    eprintln!(
        "made {} rooms with {} threads in {:.1} s",
        rooms.len(),
        threads.iter().sum::<usize>(),
        started.elapsed().as_secs_f64()
    );
    rooms
}

/// What one sign-in and the restore after it took, each from the start of the sign-in or
/// the restore.
#[derive(Clone, Copy, Debug)]
struct Times {
    /// `App::login` alone.
    signed_in: Duration,
    /// To the first list with rooms in it: the rooms of the first answer, as the SDK takes
    /// them in, before the event cache has seen that answer.
    first_list: Duration,
    /// How many rooms that first list had.
    first_rooms: usize,
    /// To the list with every room and, for each, the last thing said in it: what the event
    /// cache made of the answers.
    whole_list: Duration,
    /// To the list showing a message said in the oldest room as the first list came: the
    /// answer that brings it comes only once those before it are handled in full.
    live: Duration,
    /// To the first list after the restore: the rooms as the store kept them.
    restored_list: Duration,
    /// To the list showing a message said in the oldest room while the app was away.
    news: Duration,
    /// To the list showing a message said in the oldest room as the restored list came.
    live_again: Duration,
}

/// Whether `text` is the last thing said in `room`, as `list` shows it.
fn last_said(list: &[RoomSummary], room: &str, text: &str) -> bool {
    find(list, room)
        .and_then(|found| found.latest.as_ref())
        .is_some_and(|latest| latest.text == text)
}

type Check<'a> = (&'a str, Box<dyn Fn(&[RoomSummary]) -> bool + 'a>);

/// Waits until the list has met every check, and returns for each the time from `started`
/// until the list first met it.
async fn until_all(
    listed: &mut tokio::sync::watch::Receiver<Vec<RoomSummary>>,
    started: Instant,
    checks: &[Check<'_>],
) -> Vec<Duration> {
    let mut met: Vec<Option<Duration>> = vec![None; checks.len()];
    loop {
        {
            let list = listed.borrow_and_update();
            for ((what, check), met) in checks.iter().zip(&mut met) {
                if met.is_none() && check(&list) {
                    *met = Some(started.elapsed());
                    eprintln!("{:>6} ms  {what}", started.elapsed().as_millis());
                }
            }
        }
        if met.iter().all(Option::is_some) {
            return met.into_iter().flatten().collect();
        }
        let left = PATIENCE.saturating_sub(started.elapsed());
        let Ok(changed) = tokio::time::timeout(left, listed.changed()).await else {
            let met: Vec<_> = checks.iter().zip(&met).map(|((w, _), m)| (w, m)).collect();
            panic!("timed out; met: {met:?}");
        };
        changed.expect("subscription alive");
    }
}

/// Has the writer say `text` in `room`, beside whatever else goes on.
fn say_beside(writer: &Api, room: &str, text: &str) {
    let (writer, room, text) = (writer.clone(), room.to_owned(), text.to_owned());
    tokio::spawn(async move { writer.say(&room, &text).await });
}

/// Signs `name` in on a fresh store and waits for the room list, puts the app away, has
/// someone say something in the oldest room, restores the app and waits for that to show in
/// the list. Then signs out. With `count_receipts`, says how many of its own thread receipts
/// the device has after the sign-in. (What is said is noted in `rooms`.)
#[allow(clippy::too_many_lines)] // one story, told in order
async fn sign_in_and_restore(
    lab: &str,
    name: &str,
    rooms: &mut [Room],
    round: usize,
    count_receipts: bool,
) -> Times {
    let dir = tempfile::tempdir().unwrap();
    // Kept encrypted, as the apps on a device keep theirs.
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: Some(
            (0..32u8)
                .map(|n| n.wrapping_mul(29).wrapping_add(7))
                .collect(),
        ),
    };
    assert!(rooms.len() > 1, "two rooms at least");
    let (oldest, next) = (rooms[0].id.clone(), rooms[1].id.clone());
    let oldest = oldest.as_str();

    let started = Instant::now();
    let app = App::login(&store, lab, name, PASSWORD, "core test")
        .await
        .unwrap();
    let signed_in = started.elapsed();
    let (on_rooms, mut listed) = channel::<Vec<RoomSummary>>();
    let list = app.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    app.start_sync().await;
    let first_rooms = wait_within(PATIENCE, &mut listed, "the first rooms", |list| {
        (!list.is_empty()).then(|| {
            rooms
                .iter()
                .filter(|room| find(list, &room.id).is_some())
                .count()
        })
    })
    .await;
    let first_list = started.elapsed();
    // The oldest room has something new as soon as the first rooms show; the others keep
    // the last thing said in them before the sign-in.
    let marker = format!("Live for {name}, round {round}");
    say_beside(&rooms[0].writer, oldest, &marker);
    let met = until_all(
        &mut listed,
        started,
        &[
            (
                "every room, with its last message",
                Box::new(|list| {
                    rooms[1..]
                        .iter()
                        .all(|room| last_said(list, &room.id, &room.last))
                }),
            ),
            (
                "what was said as the first rooms showed",
                Box::new(|list| last_said(list, oldest, &marker)),
            ),
        ],
    )
    .await;
    let (whole_list, live) = (met[0], met[1]);

    if count_receipts {
        let user = UserId::parse(app.user_id()).unwrap();
        let mut held = 0;
        for room in &*rooms {
            let id = RoomId::parse(&room.id).unwrap();
            let joined = app.client().get_room(&id).expect("a room the device knows");
            for root in &room.threads {
                let thread = ReceiptThread::Thread(root.clone());
                if joined
                    .load_user_receipt(ReceiptType::Read, &thread, &user)
                    .await
                    .unwrap()
                    .is_some()
                {
                    held += 1;
                }
            }
        }
        let threads: usize = rooms.iter().map(|r| r.threads.len()).sum();
        eprintln!("NOTED: {name} holds {held} of its own receipts in the {threads} threads");
    }

    let session = app.session().clone();
    drop(list);
    // (Put away, so that nothing of it writes to the store once the app restored on it has
    // loaded from there: one app on a store at a time, docs/ARCHITECTURE.md.)
    app.put_away().await.unwrap();
    drop(app);
    let news = format!("News for {name}, round {round}");
    rooms[0].writer.say(oldest, &news).await;

    let started = Instant::now();
    let app = App::restore(session, store.key.as_deref()).await.unwrap();
    let (on_rooms, mut listed) = channel::<Vec<RoomSummary>>();
    let list = app.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    app.start_sync().await;
    wait_within(
        PATIENCE,
        &mut listed,
        "the rooms after the restore",
        |list| (!list.is_empty()).then_some(()),
    )
    .await;
    let restored_list = started.elapsed();
    // The news is in the oldest room; what is said as the restored list shows, in the next.
    let marker = format!("Live again for {name}, round {round}");
    say_beside(&rooms[1].writer, &next, &marker);
    let met = until_all(
        &mut listed,
        started,
        &[
            (
                "what was said while away",
                Box::new(|list| last_said(list, oldest, &news)),
            ),
            (
                "what was said as the restored list showed",
                Box::new(|list| last_said(list, &next, &marker)),
            ),
        ],
    )
    .await;
    let (news, live_again) = (met[0], met[1]);
    rooms[1].last = marker;
    drop(list);
    app.logout().await.unwrap();
    Times {
        signed_in,
        first_list,
        first_rooms,
        whole_list,
        live,
        restored_list,
        news,
        live_again,
    }
}

fn ms(d: Duration) -> u128 {
    d.as_millis()
}

/// Median, lowest and highest, in milliseconds.
fn spread(mut times: Vec<Duration>) -> String {
    times.sort();
    let half = times.len() / 2;
    let median = if times.len().is_multiple_of(2) {
        (times[half - 1] + times[half]) / 2
    } else {
        times[half]
    };
    format!(
        "{} [{}-{}]",
        ms(median),
        ms(times[0]),
        ms(times[times.len() - 1])
    )
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement: run by hand, see the top of this file"]
async fn first_room_list_with_own_thread_receipts() {
    let Some(lab) = lab_url() else { return };
    let (shape, threads) = shape();
    let runs: usize = std::env::var("SMALTINO_THREAD_RUNS")
        .ok()
        .map_or(5, |runs| runs.parse().expect("a number of runs"));
    let run = common::run();
    let (reader, other) = (format!("threader{run}"), format!("thnone{run}"));
    let writers: Vec<String> = (0..threads.len().div_ceil(ROOMS_PER_WRITER))
        .map(|k| format!("thwriter{k}x{run}"))
        .collect();
    for name in writers.iter().chain([&reader, &other]) {
        register(&lab, name, PASSWORD).await;
    }
    let mut writing = Vec::new();
    for name in &writers {
        writing.push(Api::new(&lab, name).await);
    }
    let (reader_api, other_api) = (Api::new(&lab, &reader).await, Api::new(&lab, &other).await);
    let mut rooms = fill(&writing, &reader_api, &other_api, &threads).await;
    // No runs: the rooms are left for another client to sign in to, as the apps on a device
    // (the Android measurement in docs/upstream/sdk-own-thread-receipts-slow-sync.md). No
    // device of the core signs in to either account first.
    if runs == 0 {
        eprintln!(
            "NOTED: fixture at {lab}, {shape}: with thread receipts {reader}, without {other}, \
             password {PASSWORD}"
        );
        return;
    }

    let accounts = [("with", reader.as_str()), ("without", other.as_str())];
    let mut measured: Vec<(&str, Times)> = Vec::new();
    // Round 0 sets up each account's identity and is not counted. Then the two take turns,
    // each starting every other round.
    for round in 0..=runs {
        let order = if round % 2 == 0 {
            [accounts[0], accounts[1]]
        } else {
            [accounts[1], accounts[0]]
        };
        for (receipts, name) in order {
            let times = sign_in_and_restore(&lab, name, &mut rooms, round, round == 0).await;
            eprintln!(
                "NOTED: round {round}, {receipts} thread receipts: signed in {} ms, first list \
                 {} ms ({} rooms), whole list {} ms, live {} ms; restored list {} ms, news {} \
                 ms, live again {} ms",
                ms(times.signed_in),
                ms(times.first_list),
                times.first_rooms,
                ms(times.whole_list),
                ms(times.live),
                ms(times.restored_list),
                ms(times.news),
                ms(times.live_again),
            );
            if round > 0 {
                measured.push((receipts, times));
            }
        }
    }
    for (receipts, _) in accounts {
        let of = |pick: fn(&Times) -> Duration| {
            spread(
                measured
                    .iter()
                    .filter(|(r, _)| *r == receipts)
                    .map(|(_, t)| pick(t))
                    .collect(),
            )
        };
        eprintln!(
            "NOTED: {lab}, {shape}, {receipts} thread receipts, {runs} runs, median \
             [lowest-highest] ms: signed in {}, first list {}, whole list {}, live {}; \
             restored list {}, news {}, live again {}",
            of(|t| t.signed_in),
            of(|t| t.first_list),
            of(|t| t.whole_list),
            of(|t| t.live),
            of(|t| t.restored_list),
            of(|t| t.news),
            of(|t| t.live_again),
        );
    }
}
