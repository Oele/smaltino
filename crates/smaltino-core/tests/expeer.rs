//! Element X for Android as the one who calls, our core as the one called.
//!
//! Smaltino's other tests of calls have smaltino call smaltino. Element X, the reference
//! client, keeps its membership of a call in the room's state under a key of its own, rings
//! with an encrypted event, and leaves by emptying its membership, each at its own moment:
//! a simulated peer cannot reproduce all of Element X’s behaviour. Here
//! it is the real thing: Element X's released APK on the emulator ex2, a black box driven
//! through its screen by `scripts/ex-peer.py` (docs/EXPEER.md says how to set it up).
//!
//! `scripts/ex-peer-tests.sh` runs these, one at a time, as there is one Element X. They are
//! skipped unless `SMALTINO_EXPEER` is set (scripts/check.sh does not set it), and where
//! ex2 or Element X is not there; the calls also where the lab server has no SFU (the lab
//! Synapse).

mod common;

use std::{
    process::Command,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

use common::{Proxy, collecting, find, lab_url, register, syncing, token, wait_for, wait_within};
use matrix_sdk::ruma::{events::AnySyncTimelineEvent, serde::Raw};
use smaltino_core::{
    App, CallHandle, CallUpdate, Membership, Ring, RoomListHandle, RoomSummary, StoreConfig,
    Subscription, TimelineItem,
};
use tokio::sync::{OnceCell, watch};

/// One command of `scripts/ex-peer.py`: what it printed, or what it said when it failed (it
/// keeps the screen in `.lab/expeer/` then). Said here as it goes, with how long it took.
async fn ex_says(args: &[&str]) -> Result<String, String> {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/ex-peer.py");
    let shown = args.join(" ");
    let args: Vec<String> = args.iter().map(|&a| a.to_owned()).collect();
    let started = Instant::now();
    let done = tokio::task::spawn_blocking(move || {
        Command::new("python3").arg(script).args(&args).output()
    })
    .await
    .expect("the thread that drives Element X")
    .map_err(|e| format!("python3: {e}"))?;
    let out = String::from_utf8_lossy(&done.stdout).trim().to_owned();
    let err = String::from_utf8_lossy(&done.stderr).trim().to_owned();
    let said = if done.status.success() { &out } else { &err };
    eprintln!(
        "{:>6} ms  element x: {shown} -> {said}",
        started.elapsed().as_millis()
    );
    if done.status.success() {
        Ok(out)
    } else {
        Err(format!("{out}\n{err}"))
    }
}

/// [`ex_says`], where a failure ends the test.
async fn ex_does(args: &[&str]) -> String {
    match ex_says(args).await {
        Ok(out) => out,
        Err(why) => panic!("Element X, {}: {why}", args.join(" ")),
    }
}

/// The account Element X is signed in to: one for the whole program, registered and signed
/// in to by the first test that runs. Its name and password are new with every run.
struct ExAccount {
    id: String,
}

/// The account, or why Element X could not be signed in: said by every test, which do not
/// try again.
static ACCOUNT: OnceCell<Result<ExAccount, String>> = OnceCell::const_new();

/// One test at a time: there is one Element X. (scripts/ex-peer-tests.sh also runs them
/// on one thread.)
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The lab, and Element X signed in there with nothing on its screen but the room list:
/// `None`, with why, where these tests are not to run.
async fn ready() -> Option<(String, &'static ExAccount)> {
    let lab = lab_url()?;
    if std::env::var_os("SMALTINO_EXPEER").is_none() {
        eprintln!("SMALTINO_EXPEER is not set: skipping (scripts/ex-peer-tests.sh runs these)");
        return None;
    }
    if let Err(why) = ex_says(&["check"]).await {
        // Gone in the middle of the run (the emulator died) is a failure, not a skip.
        assert!(
            ACCOUNT.get().is_none(),
            "ex2 or Element X went away during the run: {why}"
        );
        eprintln!("SKIPPED: Element X is not set up on ex2: {why}");
        return None;
    }
    let account = ACCOUNT
        .get_or_init(|| async {
            let run = common::run();
            // (Letters and digits only: they are typed on the device.)
            // check-test-names: registered once per program, for all its tests (`ACCOUNT`).
            let (name, password) = (format!("expeer{run}"), format!("ex{run}pw"));
            let id = register(&lab, &name, &password).await;
            ex_says(&["login", &lab, &name, &password])
                .await
                .map(|_| ExAccount { id: id.to_string() })
        })
        .await;
    let account = match account {
        Ok(account) => account,
        Err(why) => panic!("Element X could not be signed in: {why}"),
    };
    // Whatever the test before left on the screen, gone.
    ex_does(&["home"]).await;
    Some((lab, account))
}

/// [`ready`], for a test with a call: `None` also where the lab server offers no calls,
/// before Element X is signed in for nothing.
async fn ready_for_calls() -> Option<(String, &'static ExAccount)> {
    if !offers_calls(&lab_url()?).await {
        eprintln!("SKIPPED: this homeserver offers no calls");
        return None;
    }
    ready().await
}

/// Whether the lab server offers calls: an SFU that it names (MSC4143), which Element X
/// finds the same way. The lab Synapse has none.
async fn offers_calls(lab: &str) -> bool {
    let Ok(answer) = reqwest::get(format!("{lab}/.well-known/matrix/client")).await else {
        return false;
    };
    let known: serde_json::Value = answer.json().await.unwrap_or_default();
    known["org.matrix.msc4143.rtc_foci"]
        .as_array()
        .is_some_and(|foci| !foci.is_empty())
}

/// What one event of ours in the room was, as our own sync brought it back, decrypted.
#[derive(Clone, Debug)]
struct Sent {
    kind: String,
    content: serde_json::Value,
    /// When it came back, after the test began.
    at: Duration,
}

/// A device of our core's in a conversation of two with Element X, which has it open on
/// its screen. It is signed in through a lab proxy, so that what it sends is there to be
/// read afterwards.
struct Us {
    app: App,
    _rooms_sub: RoomListHandle,
    rooms: watch::Receiver<Vec<RoomSummary>>,
    room: String,
    proxy: Proxy,
    /// Every event of ours in the room, in the order our sync brought them back.
    sent: Arc<Mutex<Vec<Sent>>>,
    began: Instant,
    _dir: tempfile::TempDir,
}

impl Us {
    async fn with_element_x(lab: &str, ex: &ExAccount, tag: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = StoreConfig {
            base: dir.path().to_str().unwrap().to_owned(),
            key: None,
        };
        let proxy = Proxy::start(lab);
        let run = common::run();
        let (name, password) = (format!("ex{tag}{run}"), format!("ex{tag}-secret"));
        let id = register(lab, &name, &password).await.to_string();
        let (app, rooms_sub, mut rooms) = syncing(&store, proxy.url(), &name, &password).await;
        let room = app.start_direct_chat(&ex.id).await.unwrap();
        // Element X accepts our invitation, and has the conversation open.
        ex_does(&["open-dm", &id, &name]).await;
        wait_for(
            &mut rooms,
            "Element X in the conversation, at us",
            |rooms| {
                find(rooms, &room)
                    .filter(|r| r.membership == Membership::Joined && r.member_count == 2)
                    .map(|_| ())
            },
        )
        .await;
        let began = Instant::now();
        let sent = Arc::new(Mutex::new(Vec::<Sent>::new()));
        let room_id = <&matrix_sdk::ruma::RoomId>::try_from(room.as_str()).unwrap();
        app.client().add_room_event_handler(room_id, {
            let (sent, me) = (sent.clone(), id.clone());
            move |raw: Raw<AnySyncTimelineEvent>| {
                let (sent, me) = (sent.clone(), me.clone());
                async move {
                    let Ok(event) = raw.deserialize_as::<serde_json::Value>() else {
                        return;
                    };
                    if event["sender"] == me.as_str() {
                        sent.lock().unwrap().push(Sent {
                            kind: event["type"].as_str().unwrap_or_default().to_owned(),
                            content: event["content"].clone(),
                            at: began.elapsed(),
                        });
                    }
                }
            }
        });
        Self {
            app,
            _rooms_sub: rooms_sub,
            rooms,
            room,
            proxy,
            sent,
            began,
            _dir: dir,
        }
    }

    /// The latest request that went through our proxy, to read what comes after it.
    async fn mark(&self) -> u64 {
        let all = self.proxy.log(&serde_json::json!({})).await;
        all.last().map_or(0, |passed| passed.id)
    }

    /// What we asked the server to put in the room after `mark`: a request each, as
    /// "PUT …/send/TYPE" or "PUT …/state/TYPE {content}".
    async fn put_in_the_room_since(&self, mark: u64) -> Vec<String> {
        let ours = self
            .proxy
            .log(&serde_json::json!({
                "method": "PUT", "token": token(&self.app), "since": mark, "bodies": true,
            }))
            .await;
        ours.iter()
            .filter(|passed| {
                passed.path.contains(&self.room) || passed.path.contains(&urlencoded(&self.room))
            })
            .filter(|passed| passed.path.contains("/send/") || passed.path.contains("/state/"))
            .map(|passed| {
                let path = passed.path.split('?').next().unwrap_or_default();
                let tail = path.rsplit_once("/rooms/").map_or(path, |(_, tail)| tail);
                let tail = tail.split_once('/').map_or(tail, |(_, tail)| tail);
                format!("PUT {tail} {}", passed.body.as_deref().unwrap_or_default())
            })
            .collect()
    }

    /// Our events in the room that came back after `since` (time since the test began).
    fn sent_after(&self, since: Duration) -> Vec<Sent> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|sent| sent.at >= since)
            .cloned()
            .collect()
    }

    /// Rings and missed calls, from now on.
    fn listening(&self) -> Listening {
        let (to_rings, rings) = collecting::<Vec<Ring>>();
        let rings_sub = self.app.subscribe_rings(to_rings);
        let (to_missed, missed) = collecting::<Ring>();
        let missed_sub = self.app.subscribe_missed_calls(to_missed);
        Listening {
            rings,
            missed,
            _subs: (rings_sub, missed_sub),
        }
    }
}

fn urlencoded(room: &str) -> String {
    room.replace('!', "%21").replace(':', "%3A")
}

/// A word of a call (MSC4075), a ring or not: the one who answers sends none.
fn is_a_ring(sent: &Sent) -> bool {
    sent.kind.ends_with("rtc.notification")
        || sent.kind.ends_with("call.notify")
        || sent.content.get("notification_type").is_some()
}

struct Listening {
    rings: watch::Receiver<Vec<Vec<Ring>>>,
    missed: watch::Receiver<Vec<Ring>>,
    _subs: (Subscription, Subscription),
}

impl Listening {
    /// Element X's ring, once it rings here.
    async fn ring_from(&mut self, ex: &ExAccount, room: &str) -> Ring {
        let ring = wait_for(&mut self.rings, "Element X's ring, at us", |all| {
            all.last()
                .and_then(|on| on.iter().find(|ring| ring.room_id == room).cloned())
        })
        .await;
        assert_eq!(ring.caller.user_id, ex.id, "{ring:?}");
        assert!(
            ring.rings,
            "a call in a conversation of two rings: {ring:?}"
        );
        ring
    }

    fn rings_now(&self, room: &str) -> bool {
        self.rings
            .borrow()
            .last()
            .is_some_and(|on| on.iter().any(|ring| ring.room_id == room))
    }
}

/// When Element X's membership of the call in our room was emptied, as the server stamped
/// it: the moment it gave up or hung up, however long its screen took to show that. Only a
/// leave from `since` on counts. `None` where the room's state has none (a call kept in
/// sticky events alone, or a membership still there).
async fn element_x_left_at(
    lab: &str,
    us: &Us,
    ex: &ExAccount,
    since: SystemTime,
) -> Option<SystemTime> {
    let state: Vec<serde_json::Value> = reqwest::Client::new()
        .get(format!(
            "{lab}/_matrix/client/v3/rooms/{}/state",
            urlencoded(&us.room)
        ))
        .bearer_auth(token(&us.app))
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    state
        .iter()
        .filter(|event| event["sender"] == ex.id.as_str())
        .filter(|event| {
            event["type"]
                .as_str()
                .is_some_and(|kind| kind.ends_with("call.member"))
        })
        .filter(|event| {
            event["content"]
                .as_object()
                .is_some_and(serde_json::Map::is_empty)
        })
        .filter_map(|event| event["origin_server_ts"].as_u64())
        .map(|ms| SystemTime::UNIX_EPOCH + Duration::from_millis(ms))
        .filter(|left| *left >= since)
        .max()
}

/// Element X calls: until it rings out, and the ring is heard here.
async fn element_x_calls(us: &Us, ex: &ExAccount, listening: &mut Listening) -> Ring {
    let shown = ex_does(&["call"]).await;
    assert!(
        shown == "calling" || shown == "in-call",
        "Element X shows {shown}"
    );
    listening.ring_from(ex, &us.room).await
}

/// The latest list of who is in our call: how many there are.
fn members_now(all: &[CallUpdate]) -> Option<usize> {
    all.iter().rev().find_map(|update| match update {
        CallUpdate::Members { members, .. } => Some(members.len()),
        _ => None,
    })
}

/// Whether our call ended: `Ok` where it simply did, `Err` with the trouble it ended with.
fn ended(all: &[CallUpdate]) -> Option<Result<(), String>> {
    all.iter().find_map(|update| match update {
        CallUpdate::Ended { problem } => Some(problem.clone().map_or(Ok(()), Err)),
        _ => None,
    })
}

/// A message from Element X reaches us, and ours reaches it: the peer works, on any lab
/// server, calls or not.
#[tokio::test(flavor = "multi_thread")]
async fn element_x_and_we_talk() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let Some((lab, ex)) = ready().await else {
        return;
    };
    let us = Us::with_element_x(&lab, ex, "talk").await;
    let (on_items, mut items) = common::channel::<Vec<TimelineItem>>();
    let timeline = us.app.open_timeline(&us.room, on_items).await.unwrap();
    ex_does(&["send", "a word from element x"]).await;
    wait_for(&mut items, "Element X's message, at us", |items| {
        common::has_text(items, "a word from element x")
    })
    .await;
    timeline.send_text("and one back").await.unwrap();
    wait_for(&mut items, "our answer sent", |items| {
        common::is_sent(items, "and one back")
    })
    .await;
}

/// Element X calls, we answer, both are in the call; Element X hangs up. The call is over
/// here too, and we neither ring anyone nor go back into the call: an iPhone that answered
/// a ring from Element X rang it back as soon as it hung up, and showed "You are in the
/// call. Nobody else is yet".
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn element_x_hangs_up_a_call_we_answered() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let Some((lab, ex)) = ready_for_calls().await else {
        return;
    };
    let us = Us::with_element_x(&lab, ex, "hang").await;
    let mut listening = us.listening();
    element_x_calls(&us, ex, &mut listening).await;

    // We answer, as the apps do: the ring goes, and we join.
    let answered = (us.mark().await, us.began.elapsed());
    us.app.dismiss_ring(&us.room);
    let (to_call, mut heard) = collecting::<CallUpdate>();
    let call: CallHandle = us.app.join_call(&us.room, to_call).await.unwrap();
    wait_for(&mut heard, "both in the call, at us", |all| {
        (members_now(all) == Some(2)).then_some(())
    })
    .await;
    let shown = ex_says(&["wait", "in-call", "30"]).await;
    // A while together: past the ten seconds in which a call of ours waits for memberships
    // it cannot read yet.
    tokio::time::sleep(Duration::from_secs(12)).await;
    assert!(
        ended(&heard.borrow()).is_none(),
        "our call ended while Element X was in it: {:?}",
        heard.borrow()
    );
    let rang_on_answer: Vec<Sent> = us
        .sent_after(answered.1)
        .into_iter()
        .filter(is_a_ring)
        .collect();

    // Element X hangs up.
    let hung_up = (us.mark().await, us.began.elapsed(), Instant::now());
    ex_does(&["hangup"]).await;
    let trouble = wait_within(
        Duration::from_secs(20),
        &mut heard,
        "the end of the call at us, after Element X hung up",
        |all| ended(all),
    )
    .await;
    eprintln!(
        "NOTED: our call ended {} ms after Element X was told to hang up",
        hung_up.2.elapsed().as_millis()
    );
    // What we do in the seconds after.
    tokio::time::sleep(Duration::from_secs(15)).await;
    let put = us.put_in_the_room_since(hung_up.0).await;
    let sent: Vec<Sent> = us.sent_after(hung_up.1);
    eprintln!("NOTED: after Element X hung up we put in the room: {put:#?}");
    eprintln!("NOTED: after Element X hung up our events in the room were: {sent:#?}");
    let rejoined: Vec<&String> = put
        .iter()
        .filter(|p| p.contains("call.member") && !p.ends_with(" {}"))
        .collect();
    // Into a conversation whose call is over we send nothing at all: whatever went out is
    // named, decrypted, by what came back of it.
    let sent_into: Vec<&String> = put.iter().filter(|p| p.starts_with("PUT send/")).collect();
    let rang: Vec<&Sent> = sent.iter().filter(|s| is_a_ring(s)).collect();
    let sent_since_answer = us.put_in_the_room_since(answered.0).await;

    // The checks, all together, so that one failure does not hide another.
    let mut faults = Vec::new();
    if shown.is_err() {
        faults.push(format!(
            "Element X never showed us in its call: {}",
            shown.unwrap_err()
        ));
    }
    if !rang_on_answer.is_empty() {
        faults.push(format!(
            "answering, we rang: {rang_on_answer:#?} (all we put in the room since: {sent_since_answer:#?})"
        ));
    }
    if let Err(why) = &trouble {
        faults.push(format!("our call ended with trouble: {why}"));
    }
    if !rang.is_empty() {
        faults.push(format!("after Element X hung up, we rang: {rang:#?}"));
    }
    if !sent_into.is_empty() {
        faults.push(format!(
            "after Element X hung up, we sent into the room: {sent_into:#?} (back, decrypted: {sent:#?})"
        ));
    }
    if !rejoined.is_empty() {
        faults.push(format!(
            "after Element X hung up, we went back into the call: {rejoined:#?}"
        ));
    }
    if listening.rings_now(&us.room) {
        faults.push("a ring is on at us after the call".to_owned());
    }
    drop(call);
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// Element X calls and gives up before we answer. The ring stops at once and is a missed
/// call; and the app, started again and reading that room, does not ring for it: an iPhone
/// stopped ringing, and when the app was opened afterwards it rang the old ring again for
/// a few seconds before it said it was missed.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn element_x_gives_up_and_the_ring_stops_for_good() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let Some((lab, ex)) = ready_for_calls().await else {
        return;
    };
    let us = Us::with_element_x(&lab, ex, "gone").await;
    let mut listening = us.listening();
    let ring = element_x_calls(&us, ex, &mut listening).await;
    assert!(listening.missed.borrow().is_empty());

    // The ring is watched while Element X is told to give up: it stops before the command
    // `cancel` is done, which takes seconds of its own on a busy emulator (reading the screen
    // before and after the touch), and so the moment it stopped is taken as it happens.
    let told = SystemTime::now();
    let (cancelled, stopped) = tokio::join!(
        async {
            ex_does(&["cancel"]).await;
            SystemTime::now()
        },
        tokio::time::timeout(Duration::from_secs(30), async {
            while listening.rings_now(&us.room) {
                listening.rings.changed().await.unwrap();
            }
            SystemTime::now()
        }),
    );
    let mut faults = Vec::new();
    match stopped {
        Ok(stopped) => {
            // "At once": counted from when Element X gave up, which is when its membership
            // of the call was emptied, as the server stamped it; where the room's state does
            // not show that, from when the command was done. The core looks every two
            // seconds whether the caller is still there.
            let left = element_x_left_at(&lab, &us, ex, told).await;
            let (from, what) = match left {
                Some(left) => (left, "Element X's leave reached the server"),
                None => (
                    cancelled,
                    "the command that made Element X give up was done",
                ),
            };
            let after = stopped.duration_since(from).unwrap_or_default();
            let ms = |from: SystemTime, to: SystemTime| {
                to.duration_since(from).unwrap_or_default().as_millis()
            };
            eprintln!(
                "NOTED: the ring stopped {} ms after {what} (Element X was told to give up; \
                 its leave was on the server after {}, the command done after {} ms, the \
                 ring stopped after {} ms)",
                after.as_millis(),
                left.map_or_else(|| "-".to_owned(), |left| format!("{} ms", ms(told, left))),
                ms(told, cancelled),
                ms(told, stopped),
            );
            if after > Duration::from_secs(4) {
                faults.push(format!(
                    "the ring stopped only {} ms after {what}",
                    after.as_millis()
                ));
            }
        }
        Err(_) => faults.push("the ring never stopped after Element X gave up".to_owned()),
    }
    let missed = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Some(missed) = listening
                .missed
                .borrow_and_update()
                .iter()
                .find(|m| m.event_id == ring.event_id)
                .cloned()
            {
                return missed;
            }
            listening.missed.changed().await.unwrap();
        }
    })
    .await;
    if missed.is_err() {
        faults.push("Element X's ring was not a missed call".to_owned());
    }

    // The app starts again: from its store, as the same device, and the room is opened.
    // (Through the same proxy: the session has its address.)
    let session = us.app.session().clone();
    drop(listening);
    let Us {
        app,
        _rooms_sub: rooms_sub,
        room,
        proxy,
        _dir: dir,
        ..
    } = us;
    drop(rooms_sub);
    // (Put away, so that nothing of it writes to the store once the app restored on it has
    // loaded from there: one app on a store at a time, docs/ARCHITECTURE.md.)
    app.put_away().await.unwrap();
    drop(app);
    let again = App::restore(session, None).await.unwrap();
    let (to_rings, rings) = collecting::<Vec<Ring>>();
    let _rings_sub = again.subscribe_rings(to_rings);
    let (to_missed, missed_again) = collecting::<Ring>();
    let _missed_sub = again.subscribe_missed_calls(to_missed);
    again.start_sync().await;
    tokio::time::sleep(Duration::from_secs(6)).await;
    let (on_items, _items) = common::channel::<Vec<TimelineItem>>();
    let _timeline = again.open_timeline(&room, on_items).await.unwrap();
    tokio::time::sleep(Duration::from_secs(8)).await;
    let rang_again: Vec<Ring> = rings
        .borrow()
        .iter()
        .flatten()
        .filter(|r| r.room_id == room)
        .cloned()
        .collect();
    eprintln!(
        "NOTED: started again, the app said these were missed: {:?}",
        missed_again.borrow()
    );
    if !rang_again.is_empty() {
        faults.push(format!(
            "started again, the app rang for the ring Element X gave up on: {rang_again:?}"
        ));
    }
    drop((proxy, dir));
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// The same while our app is out of sight: it heard the ring and was paused, as an app in
/// the background is, and Element X gave up meanwhile. Back, the ring is over at once, and
/// a missed call; it does not ring on.
#[tokio::test(flavor = "multi_thread")]
async fn element_x_gives_up_while_we_are_away() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let Some((lab, ex)) = ready_for_calls().await else {
        return;
    };
    let us = Us::with_element_x(&lab, ex, "away").await;
    let mut listening = us.listening();
    let ring = element_x_calls(&us, ex, &mut listening).await;

    us.app.pause().await.unwrap();
    ex_does(&["cancel"]).await;
    // Long enough for the leave to be on the server well before we are back.
    tokio::time::sleep(Duration::from_secs(5)).await;
    let back = Instant::now();
    us.app.resume().await.unwrap();
    let mut faults = Vec::new();
    let stopped = tokio::time::timeout(Duration::from_secs(20), async {
        while listening.rings_now(&us.room) {
            listening.rings.changed().await.unwrap();
        }
    })
    .await;
    match stopped {
        Ok(()) => {
            let after = back.elapsed();
            eprintln!(
                "NOTED: back, the ring stopped after {} ms",
                after.as_millis()
            );
            if after > Duration::from_secs(3) {
                faults.push(format!(
                    "back after Element X gave up, the ring rang on for {} ms",
                    after.as_millis()
                ));
            }
        }
        Err(_) => faults.push("back, the ring never stopped".to_owned()),
    }
    let missed = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if listening
                .missed
                .borrow_and_update()
                .iter()
                .any(|m| m.event_id == ring.event_id)
            {
                return;
            }
            listening.missed.changed().await.unwrap();
        }
    })
    .await;
    if missed.is_err() {
        faults.push("Element X's ring was not a missed call".to_owned());
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// Element X calls, we decline: Element X is told, and leaves its call.
#[tokio::test(flavor = "multi_thread")]
async fn we_decline_and_element_x_is_told() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let Some((lab, ex)) = ready_for_calls().await else {
        return;
    };
    let mut us = Us::with_element_x(&lab, ex, "decl").await;
    let mut listening = us.listening();
    element_x_calls(&us, ex, &mut listening).await;
    wait_for(
        &mut us.rooms,
        "Element X in the call, in our list",
        |rooms| {
            find(rooms, &us.room)
                .filter(|r| r.in_call.iter().any(|p| p.user_id == ex.id))
                .map(|_| ())
        },
    )
    .await;

    let declined = Instant::now();
    us.app.decline_ring(&us.room).await.unwrap();
    assert!(
        !listening.rings_now(&us.room),
        "the ring is on after we declined"
    );
    // Element X takes the decline as the end of the call: its call's screen goes.
    let shown = ex_says(&["wait", "conversation,call-ended,home", "30"]).await;
    wait_within(
        Duration::from_secs(30),
        &mut us.rooms,
        "Element X out of the call, in our list",
        |rooms| {
            find(rooms, &us.room)
                .filter(|r| r.in_call.is_empty())
                .map(|_| ())
        },
    )
    .await;
    eprintln!(
        "NOTED: Element X left its call {} ms after we declined; it shows {shown:?}",
        declined.elapsed().as_millis()
    );
    assert!(
        shown.is_ok(),
        "Element X did not take the decline: {shown:?}"
    );
    assert!(
        listening.missed.borrow().is_empty(),
        "a declined ring was a missed call: {:?}",
        listening.missed.borrow()
    );
}

/// We call Element X, as the apps do: our core joins the conversation's call, which rings
/// it; until Element X shows the ring (it is rung through ntfy, docs/EXPEER.md). Returns the
/// call, what it tells, and when it began (time since the test began).
async fn we_call(us: &Us) -> (CallHandle, watch::Receiver<Vec<CallUpdate>>, Duration) {
    // (Element X makes its pusher anew whenever it starts, to an address the lab server
    // does not push to.)
    ex_does(&["pusher"]).await;
    let (to_call, heard) = collecting::<CallUpdate>();
    let called = (us.began.elapsed(), Instant::now());
    let call = us.app.join_call(&us.room, to_call).await.unwrap();
    let shown = ex_says(&["wait", "ringing", "45"]).await;
    eprintln!(
        "NOTED: Element X rang {} ms after we called",
        called.1.elapsed().as_millis()
    );
    if let Err(why) = shown {
        panic!("Element X never rang: {why}");
    }
    (call, heard, called.0)
}

/// Our rings in the room since `since` (time since the test began), as our sync brought
/// them back.
fn our_rings(us: &Us, since: Duration) -> Vec<Sent> {
    us.sent_after(since).into_iter().filter(is_a_ring).collect()
}

/// Waits up to `patience` for what `check` finds in what the call told: `None` when it
/// never came, for the test to say so among its faults.
async fn heard_within<R>(
    patience: Duration,
    heard: &mut watch::Receiver<Vec<CallUpdate>>,
    check: impl Fn(&[CallUpdate]) -> Option<R>,
) -> Option<R> {
    tokio::time::timeout(patience, async {
        loop {
            if let Some(found) = check(&heard.borrow_and_update()) {
                return found;
            }
            heard.changed().await.unwrap();
        }
    })
    .await
    .ok()
}

/// We call, Element X answers (from the system's notification that pops up over its
/// conversation: "Video"), both are in the call; we hang up, and Element X's call ends
/// with ours. Afterwards Element X does not ring again. A previous regression caused an extra ring: a call that could not read the other's membership yet rang ten seconds into the call,
/// with a ring good for a minute and a half, which Element X, in the call, showed as soon
/// as its call was over. So the two stay together past those ten seconds, we ring once
/// only, before Element X answers, and Element X is watched for a while after. (With cause
/// A put back by hand, a second ring of ours ten seconds into the call, it is the count of
/// our rings that fails: Element X 26.11.1 did not show that ring once we had hung up, as
/// nobody was left in the call. 3 December 2026.)
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn we_call_and_element_x_answers() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let Some((lab, ex)) = ready_for_calls().await else {
        return;
    };
    let mut us = Us::with_element_x(&lab, ex, "ans").await;
    let listening = us.listening();
    let (call, mut heard, called) = we_call(&us).await;

    let answered = us.began.elapsed();
    ex_does(&["answer"]).await;
    let mut faults = Vec::new();
    if heard_within(Duration::from_secs(30), &mut heard, |all| {
        (members_now(all) == Some(2)).then_some(())
    })
    .await
    .is_none()
    {
        faults.push(format!(
            "Element X answered, but we never saw it in the call: {:#?}",
            heard.borrow()
        ));
    }
    if let Err(why) = ex_says(&["wait", "in-call", "30"]).await {
        faults.push(format!("Element X never showed itself in the call: {why}"));
    }
    // Together, past the ten seconds after which a call of ours that could not read the
    // other's membership used to ring.
    tokio::time::sleep(Duration::from_secs(15)).await;
    if let Some(end) = ended(&heard.borrow()) {
        faults.push(format!("our call ended while Element X was in it: {end:?}"));
    }

    // We hang up: our call ends, and Element X's with it.
    let hung_up = (us.mark().await, Instant::now());
    call.leave();
    match heard_within(Duration::from_secs(20), &mut heard, ended).await {
        None => faults.push("our call never ended after we hung up".to_owned()),
        Some(Err(why)) => faults.push(format!("our call ended with trouble: {why}")),
        Some(Ok(())) => {}
    }
    let shown = ex_says(&["wait", "conversation,call-ended,home", "30"]).await;
    eprintln!(
        "NOTED: Element X's call ended {} ms after we hung up; it shows {shown:?}",
        hung_up.1.elapsed().as_millis()
    );
    if let Err(why) = &shown {
        faults.push(format!(
            "Element X stayed in the call after we hung up: {why}"
        ));
    }
    let room = us.room.clone();
    let out = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            if find(&us.rooms.borrow_and_update(), &room).is_some_and(|r| r.in_call.is_empty()) {
                return;
            }
            us.rooms.changed().await.unwrap();
        }
    })
    .await;
    if out.is_err() {
        faults.push("Element X is still in the call, in our list".to_owned());
    }

    // And it does not ring again.
    if let Err(why) = ex_says(&["no-ring", "20"]).await {
        faults.push(format!("after we hung up, Element X rang again: {why}"));
    }
    let rings = our_rings(&us, called);
    eprintln!("NOTED: our rings: {rings:#?}");
    if rings.len() != 1 {
        faults.push(format!(
            "we rang {} times, not once: {rings:#?}",
            rings.len()
        ));
    }
    // (A ring comes back through our sync a moment after it went out: one sent before
    // Element X answered may come back a little after.)
    let late: Vec<&Sent> = rings
        .iter()
        .filter(|r| r.at > answered + Duration::from_secs(3))
        .collect();
    if !late.is_empty() {
        faults.push(format!("we rang after Element X answered: {late:#?}"));
    }
    let put = us.put_in_the_room_since(hung_up.0).await;
    let rejoined: Vec<&String> = put
        .iter()
        .filter(|p| p.contains("call.member") && !p.ends_with(" {}"))
        .collect();
    if !rejoined.is_empty() {
        faults.push(format!(
            "after we hung up, we went back into the call: {rejoined:#?}"
        ));
    }
    if listening.rings_now(&us.room) {
        faults.push("a ring is on at us".to_owned());
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// We call, and Element X declines, from the screen it wakes the device to when the call
/// comes in with the screen off ("Reject"). We are told at once (Element X's decline), and
/// with nobody else in the call we leave, as the apps do: our call ends. Element X stops
/// ringing, and does not ring again.
#[tokio::test(flavor = "multi_thread")]
async fn we_call_and_element_x_declines() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let Some((lab, ex)) = ready_for_calls().await else {
        return;
    };
    let us = Us::with_element_x(&lab, ex, "nay").await;
    ex_does(&["screen-off"]).await;
    let (call, mut heard, called) = we_call(&us).await;

    // (Watched from before the command, which takes seconds of its own: it looks for the
    // ring, taps, and looks until the ring is gone.)
    let told_at = tokio::spawn({
        let mut heard = heard.clone();
        async move {
            loop {
                let by = heard
                    .borrow_and_update()
                    .iter()
                    .find_map(|update| match update {
                        CallUpdate::Declined { user_id, .. } => Some(user_id.clone()),
                        _ => None,
                    });
                if let Some(by) = by {
                    return (by, Instant::now());
                }
                heard.changed().await.unwrap();
            }
        }
    });
    let declined = Instant::now();
    ex_does(&["decline"]).await;
    let mut faults = Vec::new();
    match tokio::time::timeout(Duration::from_secs(15), told_at).await {
        Err(_) => faults.push(format!(
            "we were never told of the decline: {:#?}",
            heard.borrow()
        )),
        Ok(told) => {
            let (by, at) = told.unwrap();
            let after = at - declined;
            eprintln!(
                "NOTED: we were told of Element X's decline {} ms after it was told to decline",
                after.as_millis()
            );
            if by != ex.id {
                faults.push(format!(
                    "the decline was said to be {by}'s, not Element X's"
                ));
            }
            // "At once": the command looks for the ring (a second or two) before it taps.
            if after > Duration::from_secs(6) {
                faults.push(format!(
                    "we were told of the decline only after {} ms",
                    after.as_millis()
                ));
            }
        }
    }
    // As the apps: with nobody else in the call, there is no one to wait for.
    if members_now(&heard.borrow()) != Some(1) {
        faults.push(format!(
            "someone else was in our call: {:#?}",
            heard.borrow()
        ));
    }
    call.leave();
    match heard_within(Duration::from_secs(10), &mut heard, ended).await {
        None => faults.push("our call never ended".to_owned()),
        Some(Err(why)) => faults.push(format!("our call ended with trouble: {why}")),
        Some(Ok(())) => {}
    }
    if let Err(why) = ex_says(&["no-ring", "10"]).await {
        faults.push(format!("after it declined, Element X rang again: {why}"));
    }
    let rings = our_rings(&us, called);
    if rings.len() != 1 {
        faults.push(format!(
            "we rang {} times, not once: {rings:#?}",
            rings.len()
        ));
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// We call Element X while it is out of sight (the device's home screen; the system's
/// notification rings), and give up before it answers. Element X stops ringing at once,
/// and says the call was missed: a notification of its own (category `missed_call`) under
/// our name, "📹 Incoming call", as Element X 26.11.1 has it.
#[tokio::test(flavor = "multi_thread")]
async fn we_give_up_and_element_x_stops_ringing() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let Some((lab, ex)) = ready_for_calls().await else {
        return;
    };
    let us = Us::with_element_x(&lab, ex, "give").await;
    ex_does(&["background"]).await;
    let (call, mut heard, called) = we_call(&us).await;

    let gave_up = Instant::now();
    call.leave();
    let mut faults = Vec::new();
    match heard_within(Duration::from_secs(10), &mut heard, ended).await {
        None => faults.push("our call never ended".to_owned()),
        Some(Err(why)) => faults.push(format!("our call ended with trouble: {why}")),
        Some(Ok(())) => {}
    }
    match ex_says(&["ring-gone", "30"]).await {
        Ok(_) => {
            let after = gave_up.elapsed();
            eprintln!(
                "NOTED: Element X stopped ringing {} ms after we gave up",
                after.as_millis()
            );
            if after > Duration::from_secs(10) {
                faults.push(format!(
                    "Element X stopped ringing only {} ms after we gave up",
                    after.as_millis()
                ));
            }
        }
        Err(why) => faults.push(format!("Element X never stopped ringing: {why}")),
    }
    // (It comes a moment after the ring has gone.)
    let name = us.app.client().user_id().unwrap().localpart().to_owned();
    match ex_says(&["notified", "missed_call", "20"]).await {
        Ok(shown) => {
            eprintln!(
                "NOTED: {} ms after we gave up, Element X said it missed a call:\n{shown}",
                gave_up.elapsed().as_millis()
            );
            if !shown.contains(&name) {
                faults.push(format!(
                    "Element X's missed call is not ours ({name}): {shown}"
                ));
            }
        }
        Err(why) => faults.push(format!("Element X said nothing of a missed call: {why}")),
    }
    if let Err(why) = ex_says(&["no-ring", "10"]).await {
        faults.push(format!("Element X rang again: {why}"));
    }
    let rings = our_rings(&us, called);
    if rings.len() != 1 {
        faults.push(format!(
            "we rang {} times, not once: {rings:#?}",
            rings.len()
        ));
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}
