//! A thread read on a device that was closed and opened again: its history, paged back,
//! goes up to the message it hangs under, with every answer in it once and in order, in
//! about as many pages as its length calls for.
//!
//! The answers to a thread come to a device by sync while the room is open, whether or not
//! the thread is, and the SDK's event cache keeps them in a list of the thread's own, on
//! disk. After a new start it takes up only the newest part of that list again and loads
//! the rest from disk as the reader goes up. The upstream report
//! (matrix-org/matrix-rust-sdk#7625) is of a thread that, after a restart, ended at the
//! answers that had come by sync: the start said to be reached, without the message on top
//! and the answers before them. With the lab servers, which give every answer a token, the
//! thread did reach its message, but it put a gap before every answer, and each was paged
//! back to the message again: 24 pages for a thread of 25 answers read while the app ran,
//! 57 to 138 for threads of 55 to 70 after a restart (2026-12-18, `vendor/README.md`).
//!
//! These tests need the lab server, as `lab.rs` does:
//! `SMALTINO_LAB_URL=http://localhost:38008 cargo test -p smaltino-core --test thread_history`.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use serde_json::{Value, json};
use smaltino_core::{
    App, RoomListHandle, RoomSummary, Session, StoreConfig, ThreadSummary, TimelineHandle,
    TimelineItem,
};
use tokio::sync::watch;

mod common;
use common::{
    Proxy, TIMEOUT, api_login, channel, find, lab_url, register, syncing, text_of, wait_for,
    wait_within,
};

const PASSWORD: &str = "thread-history-1";

/// How many answers the other person sends before waiting until the device has them: few
/// enough for one sync answer of the open room to hold them all (it holds twenty), so that
/// they come by sync and never in an answer the server cut short.
const PACE: usize = 8;

/// How many of a thread's older messages one page asks for, as the apps ask when the
/// reader reaches the top of what is loaded.
const PAGE: u16 = 30;

/// How many pages are asked for at most before a thread is taken to never reach its start.
const MOST_PAGES: usize = 200;

/// How many pages a thread may take to reach its start beyond one for every [`PAGE`] of its
/// answers: for the gap before the answers of a new start of the app, one that an answer
/// the server cut short left, and a chunk of them from the store.
const PAGES_SPARE: usize = 3;

/// The path of a sliding sync request, for the lab proxy.
const SYNC: &str = "(simplified_msc3575|client/v4|client/v5)/sync";

/// What the message with this text says of its thread, among these items.
fn summary_of(items: &[TimelineItem], text: &str) -> Option<ThreadSummary> {
    items.iter().find_map(|item| match item {
        TimelineItem::Event { thread, .. } if text_of(item) == Some(text) => thread.clone(),
        _ => None,
    })
}

/// The texts of the messages among these items, in order.
fn texts(items: &[TimelineItem]) -> Vec<String> {
    items
        .iter()
        .filter_map(text_of)
        .map(str::to_owned)
        .collect()
}

/// What is wrong with `shown` where `expected` was due: what is missing, what is there
/// more than once, and where the order first goes wrong.
fn differences(shown: &[String], expected: &[String]) -> String {
    let missing: Vec<&String> = expected.iter().filter(|e| !shown.contains(e)).collect();
    let mut twice: Vec<&String> = Vec::new();
    for (n, text) in shown.iter().enumerate() {
        if shown[..n].contains(text) && !twice.contains(&text) {
            twice.push(text);
        }
    }
    let first_off = shown
        .iter()
        .zip(expected)
        .position(|(s, e)| s != e)
        .map_or_else(|| "none".to_owned(), |n| n.to_string());
    format!(
        "{} shown of {} due; missing {}: {missing:?}; more than once: {twice:?}; first out of \
         place at {first_off}; first shown: {:?}; last shown: {:?}",
        shown.len(),
        expected.len(),
        missing.len(),
        shown.first(),
        shown.last(),
    )
}

/// The other person in the room, who writes there over the raw API.
struct Writer {
    http: reqwest::Client,
    lab: String,
    token: String,
    room: String,
}

impl Writer {
    /// Joins `room` as the user of `token`.
    async fn joining(lab: &str, token: String, room: &str) -> Self {
        let http = reqwest::Client::new();
        let response = http
            .post(format!("{lab}/_matrix/client/v3/join/{room}"))
            .bearer_auth(&token)
            .json(&json!({}))
            .send()
            .await
            .expect("lab server reachable");
        assert!(
            response.status().is_success(),
            "join failed: {}",
            response.status()
        );
        Writer {
            http,
            lab: lab.to_owned(),
            token,
            room: room.to_owned(),
        }
    }

    /// Says something, in the thread under `thread` if one is given (`m.thread`, falling
    /// back to an answer to `after`, the thread's latest message). Returns the event ID.
    async fn say(&self, text: &str, thread: Option<(&str, &str)>) -> String {
        let mut content = json!({ "msgtype": "m.text", "body": text });
        if let Some((root, after)) = thread {
            content["m.relates_to"] = json!({
                "rel_type": "m.thread",
                "event_id": root,
                "is_falling_back": true,
                "m.in_reply_to": { "event_id": after },
            });
        }
        let txn = format!(
            "thread-history-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let response = self
            .http
            .put(format!(
                "{}/_matrix/client/v3/rooms/{}/send/m.room.message/{txn}",
                self.lab, self.room
            ))
            .bearer_auth(&self.token)
            .json(&content)
            .send()
            .await
            .expect("lab server reachable");
        assert!(
            response.status().is_success(),
            "sending {text:?}: {}",
            response.status()
        );
        let answer: Value = response.json().await.expect("a JSON answer");
        answer["event_id"].as_str().expect("an event ID").to_owned()
    }

    /// Writes the message that a thread named `name` hangs under.
    async fn start(&self, name: &str) -> Thread {
        let root_text = format!("{name}: the log");
        let root = self.say(&root_text, None).await;
        Thread {
            root_text,
            latest: root.clone(),
            root,
            answers: Vec::new(),
        }
    }

    /// Sends `count` more answers in `thread`. With `seen`, the device's open room, a few
    /// at a time ([`PACE`]), each few waited for until it shows the latest under the
    /// thread's message.
    async fn answer(
        &self,
        thread: &mut Thread,
        count: usize,
        mut seen: Option<&mut watch::Receiver<Vec<TimelineItem>>>,
    ) {
        for _ in 0..count {
            let text = format!("{}, entry {}", thread.root_text, thread.answers.len() + 1);
            thread.latest = self.say(&text, Some((&thread.root, &thread.latest))).await;
            thread.answers.push(text);
            if let Some(items) = seen.as_deref_mut()
                && thread.answers.len().is_multiple_of(PACE)
            {
                thread.wait_until_shown(items).await;
            }
        }
        if let Some(items) = seen {
            thread.wait_until_shown(items).await;
        }
    }
}

/// One thread the other person writes in: the message it hangs under and its answers.
struct Thread {
    root_text: String,
    root: String,
    answers: Vec<String>,
    latest: String,
}

impl Thread {
    /// Waits until the room's timeline shows the latest answer under the thread's message.
    async fn wait_until_shown(&self, items: &mut watch::Receiver<Vec<TimelineItem>>) {
        let latest = self.answers.last().expect("an answer");
        wait_for(items, &format!("{latest} under its message"), |items| {
            summary_of(items, &self.root_text)
                .filter(|s| s.latest_text.as_ref() == Some(latest))
                .map(|_| ())
        })
        .await;
    }

    /// What the thread shows when read to its start: its message and every answer.
    fn expected(&self) -> Vec<String> {
        std::iter::once(self.root_text.clone())
            .chain(self.answers.iter().cloned())
            .collect()
    }

    /// Opens the thread on `app` and pages back until the start is said to be reached, as
    /// an app does while the reader goes up, with what is shown in order at every step; then it
    /// must hold its message and every answer once, in order, after about as many pages as its length calls for. Returns how many
    /// pages it took, or what went wrong.
    async fn read_to_its_start(&self, app: &App, room: &str, when: &str) -> Result<usize, String> {
        let (on_items, mut items) = channel::<Vec<TimelineItem>>();
        // The order holds at every step, not only once the start is reached: a reader who
        // stopped on the way keeps looking at what stands there.
        let misplaced = Arc::new(Mutex::new(None));
        let on_items = {
            let (expected, misplaced) = (self.expected(), misplaced.clone());
            Box::new(move |items: Vec<TimelineItem>| {
                let shown = texts(&items);
                let places = shown
                    .iter()
                    .filter_map(|text| expected.iter().position(|e| e == text));
                if !places.is_sorted() {
                    misplaced.lock().unwrap().get_or_insert_with(|| {
                        differences(
                            &shown,
                            &expected[expected.len() - shown.len().min(expected.len())..],
                        )
                    });
                }
                on_items(items);
            })
        };
        let thread = app.open_thread(room, &self.root, on_items).await.unwrap();
        let mut pages = 0;
        let mut reached = false;
        while pages < MOST_PAGES {
            pages += 1;
            if thread.paginate_backwards(PAGE).await.unwrap() {
                reached = true;
                break;
            }
        }
        let expected = self.expected();
        // What the last page brought shows a moment after it is done.
        let shown = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let shown = texts(&items.borrow_and_update());
                if shown == expected || items.changed().await.is_err() {
                    return shown;
                }
            }
        })
        .await
        .unwrap_or_else(|_| texts(&items.borrow()));
        let most = self.answers.len() / usize::from(PAGE) + PAGES_SPARE;
        let wrong = if !reached {
            Some(format!(
                "the start never said to be reached after {pages} pages"
            ))
        } else if pages > most {
            Some(format!(
                "the start said to be reached only after {pages} pages, not within {most}"
            ))
        } else if shown != expected {
            Some(format!("the start said to be reached after {pages} pages"))
        } else {
            misplaced
                .lock()
                .unwrap()
                .take()
                .map(|what| format!("out of order on the way to the start: {what}"))
        };
        let outcome = match wrong {
            Some(wrong) => Err(format!(
                "{}, {when}: {wrong}; {}",
                self.root_text,
                differences(&shown, &expected)
            )),
            None => Ok(pages),
        };
        match &outcome {
            Ok(pages) => eprintln!("{}, {when}: {pages} pages", self.root_text),
            Err(wrong) => eprintln!("{wrong}"),
        }
        outcome
    }
}

/// A store in a folder of its own, which the test keeps until it ends.
fn store_in(dir: &tempfile::TempDir) -> StoreConfig {
    StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    }
}

/// `app` closed: what opens it again.
async fn closed(app: App) -> Session {
    let session = app.session().clone();
    app.stop_sync().await;
    drop(app);
    session
}

/// The app of `session` opened again on the same store, with `room` open as the reader goes
/// there first: the app, its room list and the room's timeline.
async fn reopened(
    session: Session,
    room: &str,
) -> (
    App,
    RoomListHandle,
    TimelineHandle,
    watch::Receiver<Vec<TimelineItem>>,
) {
    let app = App::restore(session, None).await.unwrap();
    let (on_rooms, mut rooms) = channel::<Vec<RoomSummary>>();
    let list = app.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    app.start_sync().await;
    wait_for(&mut rooms, "the room after the restart", |rooms| {
        find(rooms, room).map(|_| ())
    })
    .await;
    let (on_items, items) = channel::<Vec<TimelineItem>>();
    let timeline = app.open_timeline(room, on_items).await.unwrap();
    (app, list, timeline, items)
}

/// Three threads in one room, their answers come by sync while the room is open on the
/// device: one the device never opens, one it opens after its first answers and leaves
/// while more come, and one that gets more answers while the app is closed. After a new
/// start on the same store each is read back to its start.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_read_after_a_restart_goes_back_to_its_message() {
    const NEVER_OPENED: usize = 70;
    const READ_EARLY: usize = 25;
    const READ_LATER: usize = 45;
    const BEFORE_CLOSING: usize = 40;
    const WHILE_CLOSED: usize = 15;
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (anke_name, bram_name) = (format!("anke{run}"), format!("bram{run}"));
    let anke_id = register(&lab, &anke_name, PASSWORD).await;
    register(&lab, &bram_name, PASSWORD).await;
    let (bram, _bram_sub, mut bram_rooms) = syncing(&store, &lab, &bram_name, PASSWORD).await;
    let room = bram
        .create_room(Some("Kiln log"), &[anke_id.to_string()], false, None)
        .await
        .unwrap();
    let anke = Writer::joining(&lab, api_login(&lab, &anke_name, PASSWORD).await, &room).await;
    wait_for(&mut bram_rooms, "the room at bram", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;

    // Bram has the conversation open while Anke writes in three threads.
    let (on_items, mut bram_items) = channel::<Vec<TimelineItem>>();
    let bram_timeline = bram.open_timeline(&room, on_items).await.unwrap();

    let mut never = anke.start("kiln one").await;
    anke.answer(&mut never, NEVER_OPENED, Some(&mut bram_items))
        .await;

    let mut early = anke.start("kiln two").await;
    anke.answer(&mut early, READ_EARLY, Some(&mut bram_items))
        .await;
    early
        .read_to_its_start(&bram, &room, "read early")
        .await
        .unwrap();
    anke.answer(&mut early, READ_LATER, Some(&mut bram_items))
        .await;

    let mut away = anke.start("kiln three").await;
    anke.answer(&mut away, BEFORE_CLOSING, Some(&mut bram_items))
        .await;

    // Bram's app is closed; Anke goes on in the third thread meanwhile.
    drop(bram_timeline);
    let session = closed(bram).await;
    anke.answer(&mut away, WHILE_CLOSED, None).await;
    let (bram, _bram_sub, _bram_timeline, mut bram_items) = reopened(session, &room).await;
    wait_within(
        TIMEOUT * 2,
        &mut bram_items,
        "the answers said while the app was closed, under their message",
        |items| {
            summary_of(items, &away.root_text)
                .filter(|s| s.latest_text.as_ref() == away.answers.last())
                .map(|_| ())
        },
    )
    .await;

    let mut wrong = Vec::new();
    for thread in [&never, &early, &away] {
        if let Err(what) = thread
            .read_to_its_start(&bram, &room, "after the restart")
            .await
        {
            wrong.push(what);
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The same with a homeserver that gives a room's answer no previous-batch token when the
/// answer is not limited, as the server of the upstream report seems to: the lab proxy takes
/// the token out of the room's answers while a thread's answers come by sync. The device
/// keeps them without a gap before them, and a thread of more answers than one page holds
/// was said to be read to its start without its message on top (matrix-sdk 0.20.0 as
/// vendored before 2026-12-18), after a restart and before one.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_whose_answers_came_without_a_token_goes_back_to_its_message() {
    const ANSWERS: usize = 70;
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (cato_name, dina_name) = (format!("cato{run}"), format!("dina{run}"));
    let cato_id = register(&lab, &cato_name, PASSWORD).await;
    register(&lab, &dina_name, PASSWORD).await;
    let proxy = Proxy::start(&lab);
    let (dina, _dina_sub, mut dina_rooms) =
        syncing(&store, proxy.url(), &dina_name, PASSWORD).await;
    let room = dina
        .create_room(Some("Glaze log"), &[cato_id.to_string()], false, None)
        .await
        .unwrap();
    let cato = Writer::joining(&lab, api_login(&lab, &cato_name, PASSWORD).await, &room).await;
    wait_for(&mut dina_rooms, "the room at dina", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    let (on_items, mut dina_items) = channel::<Vec<TimelineItem>>();
    let dina_timeline = dina.open_timeline(&room, on_items).await.unwrap();
    // The room's own subscription has come, with its token; what follows comes without one.
    let mut before = cato.start("glaze zero").await;
    cato.answer(&mut before, 1, Some(&mut dina_items)).await;
    let untold = proxy
        .add(&json!({
            "action": "strip", "path": SYNC, "member": ["rooms", room, "prev_batch"],
        }))
        .await;

    let mut thread = cato.start("glaze one").await;
    cato.answer(&mut thread, ANSWERS, Some(&mut dina_items))
        .await;
    let stripped = proxy
        .log(&json!({ "path": SYNC }))
        .await
        .iter()
        .filter(|p| p.rule == Some(untold))
        .count();
    assert!(stripped > 0, "no answer passed without its token");
    eprintln!("{stripped} sync answers passed without their token");
    proxy.remove(untold).await;

    drop(dina_timeline);
    let session = closed(dina).await;
    let (dina, _dina_sub, _dina_timeline, _dina_items) = reopened(session, &room).await;
    thread
        .read_to_its_start(&dina, &room, "after the restart")
        .await
        .unwrap();
}

/// A thread somebody wrote in alone, read on a device they just signed in on, as when their
/// earlier notes are looked up there. The list of rooms brings the thread's latest answer
/// alone, and the room, once open, its latest twenty events with that answer among them: the
/// thread is left with two gaps and nothing between them. Paged back over the later one to
/// its message, it went on over the earlier: the latest answers a second time, which the
/// SDK does not take for known where all of them are the user's own, and they were moved to
/// where that gap was, above the message the thread hangs under. In a second thread more
/// answers come while it is read. (iOS `ThreadTests/testOlderQuotedAnswerOpensInTheSameThread`.)
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_of_ones_own_read_on_a_new_device_goes_back_to_its_message() {
    const ANSWERS: usize = 130;
    const MEANWHILE: usize = 12;
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let edda_name = format!("edda{run}");
    register(&lab, &edda_name, PASSWORD).await;
    let (first, _first_sub, _first_rooms) = syncing(&store, &lab, &edda_name, PASSWORD).await;
    let mut rooms = Vec::new();
    for name in ["Loom log", "Dye log"] {
        rooms.push(
            first
                .create_room(Some(name), &[], false, None)
                .await
                .unwrap(),
        );
    }
    closed(first).await;
    let token = api_login(&lab, &edda_name, PASSWORD).await;
    let mut written = Vec::new();
    for room in &rooms {
        let writer = Writer::joining(&lab, token.clone(), room).await;
        let mut thread = writer.start("loom one").await;
        writer.answer(&mut thread, ANSWERS, None).await;
        written.push((writer, thread));
    }

    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let (edda, _edda_sub, mut edda_rooms) = syncing(&store, &lab, &edda_name, PASSWORD).await;
    let mut wrong = Vec::new();
    for (n, (room, (writer, thread))) in rooms.iter().zip(&mut written).enumerate() {
        wait_for(&mut edda_rooms, "the room on the new device", |rooms| {
            find(rooms, room).map(|_| ())
        })
        .await;
        let (on_items, mut items) = channel::<Vec<TimelineItem>>();
        let timeline = edda.open_timeline(room, on_items).await.unwrap();
        // The answers do not show in the conversation: the message they hang under comes with
        // its older pages, which an app asks for as long as there is nothing to show.
        while summary_of(&items.borrow(), &thread.root_text).is_none() {
            if timeline.paginate_backwards(PAGE).await.unwrap() {
                break;
            }
        }
        thread.wait_until_shown(&mut items).await;
        let mut when = "on a new device";
        let mut open = None;
        if n == 1 {
            when = "on a new device, with answers meanwhile";
            let (on_thread, _items) = channel::<Vec<TimelineItem>>();
            open = Some(
                edda.open_thread(room, &thread.root, on_thread)
                    .await
                    .unwrap(),
            );
            writer.answer(thread, MEANWHILE, Some(&mut items)).await;
        }
        if let Err(what) = thread.read_to_its_start(&edda, room, when).await {
            wrong.push(what);
        }
        drop(open);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
