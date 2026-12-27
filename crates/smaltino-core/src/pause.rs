//! Letting go of the stores while the app is out of sight, and taking them up again.
//!
//! On iOS an app that leaves the screen is suspended moments later: it stays in memory and
//! runs nothing. iOS ends an app that is suspended while it holds a lock on a file that
//! others can reach (a database in a folder shared with an extension is one), and the
//! process that is woken for a notification ([`crate::announcement_for`]) has to take the
//! stores' locks while the app sleeps. So before it is suspended the app pauses: it stops
//! syncing, lets what it was sending go out, and closes its databases. Coming back, it
//! opens them and syncs again, from where it stood: what arrived meanwhile comes in.
//!
//! [`App::pause`] and [`App::resume`] may be called twice, in any order and at any moment;
//! the one called last is what holds. A pause that has not closed the stores yet is called
//! off by a resume: it only puts back what it had stopped.
//!
//! What the SDK gives for this is `Client::pause` and `Client::resume`: the first stops
//! the queues of messages to send and closes the four SQLite stores (every connection,
//! after a write under way has finished and the write-ahead log is written back), the
//! second opens them again. Between the two, whatever asks a store for anything is told
//! "The store is closed". The SDK does not stop its own syncing, and does not wait for
//! anything that is under way above the stores. That is what is done here around it, in
//! this order:
//!
//! 1. Syncing stops, and with it the sync for keys, which held the lock on the key store.
//!    (Not in the moment it was started: see [`App::stop_syncing`].) The answer the sync of
//!    the rooms got last is taken in to the end: the SDK does that in a task of its own,
//!    which stopping does not end, and closed under it the event cache held that answer's
//!    events twice once the server sent it again. (The wait for that task is a change of
//!    ours to the SDK, `vendor/README.md`.)
//! 2. Messages that are on their way out get the time to go ([`SENDING_MAY_TAKE`]). One
//!    that is cut off all the same is not lost and has not failed: it stays queued, shows
//!    as being sent, and goes out after the resume.
//! 3. What sync brought last is in the event cache. The SDK writes events there a moment
//!    after it has moved on in the sync, by itself; closed in between, the cache would
//!    never get them, and the server does not send them twice. So each room's last event
//!    is looked for in the cache before the stores are closed, and once more when they are
//!    open again: what is missing then is fetched by beginning the sync anew, as a start of
//!    the app does.
//! 4. A moment of nothing ([`LOCKS_LET_GO_AFTER`], [`DIGESTED_AFTER`]). The stores' locks
//!    between processes are leases that the SDK renews every 50 ms and gives back at the
//!    first renewal after their last use: closed before that, a lease is not given back,
//!    and keeps a second process out until it runs out by itself (half a second). That is
//!    a matter of time too, and a busy machine took longer than this moment once (the soak
//!    of 26 November): so the lease on the key store, the one that the process woken for a
//!    notification takes, is given back by `Client::pause` itself before it closes the
//!    stores (a change of ours to the SDK, `vendor/README.md`). And
//!    what follows from a sync answer reads and writes the stores a moment after the
//!    answer came: an open conversation looks up who wrote, a key that came is tried on
//!    the messages that waited for it. That is a matter of time, not of knowing: what a
//!    pause cuts off there is a name or a mark of who has read missing on the last message
//!    until the conversation is opened anew. What keys do is not left to time: see 5.
//! 5. No keys are being taken in, and none that came lately is still owed to a message.
//!    Both were seen cut off by a pause on a busy machine, and both cost messages for
//!    good.
//!
//!    Stopping the sync does not stop the SDK taking in the answer it got last: it does
//!    that in a task of its own, which nothing ends or waits for. It takes in the keys and
//!    Olm sessions of an answer in one transaction of the key store. (Except a new Olm
//!    session, which the SDK wrote at once: closed in between, the store kept the session a
//!    key came in and lost the key, and not one of 24 messages was readable. A change of
//!    ours, `vendor/README.md`, has it written with the key.) Closed under that
//!    transaction, the store keeps none of it, but the sessions the app holds have
//!    decrypted the answer's messages already: the server sends the answer again, a message
//!    cannot be decrypted twice, and the key is gone, and with it every message written
//!    with it. While the transaction lasts, reading the key store waits, so the pause reads
//!    it last before closing. (That leaves an answer whose taking in begins in the last
//!    milliseconds, which only one that got no time at all since syncing stopped can do.
//!    The lock under which the SDK takes in a whole answer would close the gap; for the
//!    sync of the rooms a change of ours hands it out (see 1), not for the sync for keys.)
//!
//!    A key that came is tried on the messages that waited for it, a moment later, and
//!    what it opens is written to the event cache one message at a time, and only then
//!    put in the conversation. Closed in between, the messages written stay unreadable in
//!    the conversation, and no later try finds them: it looks for unreadable ones in the
//!    store (three to ten of 24 unreadable). So the pause waits ([`WRITTEN_WITHIN`])
//!    while the event cache holds a message unreadable that a key which came lately
//!    ([`KEY_IS_NEW_FOR`]) opens; looking at it waits while the cache writes. Should
//!    that wait run out, or a key come while the stores were closing, the keys are tried
//!    again at every resume for as long as they are new: a try that never began cost
//!    nothing.
//!
//!    When it waited for either, what followed gets its moment of nothing, and it looks
//!    again ([`TAKEN_IN_WITHIN`]).
//! 6. The stores are closed, and given a moment to be ([`CLOSING_TAKES`]).
//!
//! While paused, the app's own calls wait where waiting is what the user means, and fail
//! elsewhere:
//!
//! - What is written and sent through a [`crate::TimelineHandle`] waits for the resume, and
//!   is then queued and sent as ever. So does opening a conversation.
//! - Asking for older messages, a picture or a file, and telling that a conversation was
//!   read wait too, and are made once more if a pause cut them off.
//! - Anything else that needs a store answers with the SDK's "The store is closed", and
//!   what only needs the server works as ever. An app is to resume before it lets its
//!   user do things.
//!
//! In the browser there is no such thing: nothing suspends a tab that way.
//!
//! [`App::put_away`] is a pause for good, for an app that another is to take the place of
//! in the same process, on the same store: the same steps, with the gap before what is
//! unread that is being filled waited for too, and no resume after. The stores closed, what
//! the SDK still has going for the old app (tasks of its own, which nothing ends or waits
//! for) cannot write to them under the new one.

#[cfg(not(target_family = "wasm"))]
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use std::{future::Future, sync::Arc};

#[cfg(not(target_family = "wasm"))]
use futures_util::StreamExt;
#[cfg(not(target_family = "wasm"))]
use matrix_sdk::{
    Client,
    cross_process_lock::EXTEND_LEASE_EVERY_MS,
    deserialized_responses::TimelineEventKind,
    event_cache::DecryptionRetryRequest,
    ruma::{OwnedEventId, OwnedRoomId, events::room::encrypted::OriginalSyncRoomEncryptedEvent},
    send_queue::LocalEchoContent,
    sleep::sleep,
    store::QueueWedgeError,
    sync::RoomUpdates,
};
#[cfg(not(target_family = "wasm"))]
use matrix_sdk_ui::sync_service::{State, SyncService};
#[cfg(not(target_family = "wasm"))]
use tokio::sync::{broadcast::error::RecvError, watch};

use crate::Result;
#[cfg(not(target_family = "wasm"))]
use crate::{App, Subscription};

/// How long a pause waits for messages that are on their way out. iOS gives an app that
/// leaves the screen some thirty seconds; a message written and sent with the last touch
/// before the device is put away has to be out by then.
#[cfg(not(target_family = "wasm"))]
const SENDING_MAY_TAKE: Duration = Duration::from_secs(8);

/// How long a pause waits for keys that are being taken in, and for what follows from them.
/// Milliseconds as a rule, half a second on a busy machine; closing in the middle can cost
/// keys for good, so this is long.
#[cfg(not(target_family = "wasm"))]
const TAKEN_IN_WITHIN: Duration = Duration::from_secs(10);

/// How long a pause waits for the event cache to hold what sync brought last. It takes
/// milliseconds; a first answer with hundreds of rooms in it takes longer.
#[cfg(not(target_family = "wasm"))]
const WRITTEN_WITHIN: Duration = Duration::from_secs(3);

/// How long putting the app away waits for the gap before what is unread that is being
/// filled (`unread_gaps.rs`): a page or a few, which take well under a second each as a
/// rule. Should one take longer, it is cut off by the closing of the stores, and the gap is
/// filled by the app that comes next.
#[cfg(not(target_family = "wasm"))]
const FILLED_WITHIN: Duration = Duration::from_secs(5);

/// How often a pause looks whether what it waits for is done.
#[cfg(not(target_family = "wasm"))]
const LOOK_EVERY: Duration = Duration::from_millis(50);

/// How long before the stores are closed nothing here touches them, so that the SDK gives
/// its locks on them back: it does at the first renewal after their last use, and renews
/// every [`EXTEND_LEASE_EVERY_MS`] milliseconds. (The key store's it gives back as it
/// closes the stores, whatever the time.)
#[cfg(not(target_family = "wasm"))]
const LOCKS_LET_GO_AFTER: Duration = Duration::from_millis(2 * EXTEND_LEASE_EVERY_MS);

/// How long after a sync answer the stores stay open at least, for what follows from the
/// answer to read and write them: the conversation on screen looks up who wrote and who
/// has read, and a key that came is tried on the messages that waited for it.
#[cfg(not(target_family = "wasm"))]
const DIGESTED_AFTER: Duration = Duration::from_millis(400);

/// How long a key that came counts as new: tried again on what waited for it at every
/// resume within this time.
#[cfg(not(target_family = "wasm"))]
const KEY_IS_NEW_FOR: Duration = Duration::from_secs(10);

/// How long syncing has run at least before it is stopped: see [`App::stop_syncing`].
#[cfg(not(target_family = "wasm"))]
const SYNCED_FOR: Duration = Duration::from_millis(250);

/// How long the closing of the stores is given after the SDK has said it is done. It says
/// so when it has handed each connection to a thread that closes it (its pool does not
/// wait for those: `deadpool-sync`, where a connection is dropped), which is a moment
/// before the files are let go of.
#[cfg(not(target_family = "wasm"))]
const CLOSING_TAKES: Duration = Duration::from_millis(100);

/// What a store answers that was closed, and what its connections answer then. The SDK
/// keeps this kind of error to itself: it can be read, not told by its type.
const SAID_BY_A_CLOSED_STORE: [&str; 2] = ["The store is closed", "Pool has been closed"];

fn says_closed(words: &str) -> bool {
    SAID_BY_A_CLOSED_STORE
        .iter()
        .any(|said| words.contains(said))
}

/// Whether sending failed because a pause closed the stores under it. Such a message has
/// not failed: the queue still holds it, and sends it after the resume. (Not one the queue
/// has set down as failed for good: that one waits for the user, whatever the reason.)
pub(crate) fn cut_off_by_a_pause(error: &matrix_sdk::Error) -> bool {
    if matches!(error, matrix_sdk::Error::SendQueueWedgeError(_)) {
        return false;
    }
    let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(error) = cause {
        if says_closed(&error.to_string()) {
            return true;
        }
        cause = error.source();
    }
    false
}

#[cfg(not(target_family = "wasm"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Awake,
    /// A pause is under way: nothing new is begun, the stores are still open.
    Leaving,
    /// The stores are closed.
    Paused,
    /// Put away for good ([`App::put_away`]): the stores are closed, and stay so.
    PutAway,
}

/// Where an app stands between awake and paused, shared with the conversations it opened.
#[cfg(not(target_family = "wasm"))]
#[derive(Debug)]
pub(crate) struct Pausing {
    /// What was asked for last: true for a pause.
    wanted: watch::Sender<bool>,
    /// Whether the app is being put away, or was ([`App::put_away`]): no resume follows.
    away: AtomicBool,
    stage: watch::Sender<Stage>,
    /// One change at a time, and no syncing started or stopped in the middle of one.
    turn: tokio::sync::Mutex<()>,
    /// Whether syncing goes on when the pause is over: it did when the pause began, or was
    /// asked for since.
    sync_after: AtomicBool,
    /// How many pauses have begun, by which a call that failed tells whether one came in
    /// its way.
    begun: AtomicU64,
    /// The last event sync brought of each room, until the event cache is seen to hold it.
    brought: Mutex<HashMap<OwnedRoomId, OwnedEventId>>,
    /// As `brought`, the events a test says sync brought ([`App::pretend_sync_brought`]):
    /// kept apart, so that what sync brings after does not take their place.
    pretended: Mutex<HashMap<OwnedRoomId, OwnedEventId>>,
    /// When sync last brought anything, for rooms or of keys.
    heard: Mutex<Option<Instant>>,
    /// The keys of messages that came lately, by room and session, and when.
    keys: Mutex<Vec<(Instant, OwnedRoomId, String)>>,
    /// When syncing was last started, by the app or by the SDK itself after an outage.
    synced_since: Mutex<Option<Instant>>,
    /// Whether some of what sync brought went past unseen here.
    missed: AtomicBool,
    /// How often a resume found the event cache without what sync had brought, and had
    /// the sync begin anew.
    begun_anew: AtomicU64,
}

#[cfg(not(target_family = "wasm"))]
impl Pausing {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            wanted: watch::Sender::new(false),
            away: AtomicBool::new(false),
            stage: watch::Sender::new(Stage::Awake),
            turn: tokio::sync::Mutex::new(()),
            sync_after: AtomicBool::new(false),
            begun: AtomicU64::new(0),
            brought: Mutex::default(),
            pretended: Mutex::default(),
            heard: Mutex::default(),
            keys: Mutex::default(),
            synced_since: Mutex::default(),
            missed: AtomicBool::new(false),
            begun_anew: AtomicU64::new(0),
        })
    }

    fn stage(&self) -> Stage {
        *self.stage.borrow()
    }

    /// The turn, for starting or stopping the sync where no pause or resume is in the
    /// middle of doing so.
    pub(crate) async fn turn(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.turn.lock().await
    }

    /// Whether syncing is to go on when the pause is over.
    pub(crate) fn sync_after(&self, wanted: bool) {
        self.sync_after.store(wanted, Ordering::SeqCst);
    }

    /// Syncing was started this moment.
    pub(crate) fn sync_started(&self) {
        *self
            .synced_since
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    }

    pub(crate) fn is_awake(&self) -> bool {
        self.stage() == Stage::Awake
    }

    /// Whether the app is put away for good ([`App::put_away`]).
    pub(crate) fn is_put_away(&self) -> bool {
        self.stage() == Stage::PutAway
    }

    /// Returns once a pause is on or under way.
    pub(crate) async fn begins(&self) {
        let mut stage = self.stage.subscribe();
        // (An error would say that there is no more of this app.)
        let _ = stage.wait_for(|stage| *stage != Stage::Awake).await;
    }

    /// Returns once no pause is on or under way: at once, most of the time. And once the app
    /// is put away ([`App::put_away`]): what waited then fails, with the stores closed.
    pub(crate) async fn over(&self) {
        if matches!(self.stage(), Stage::Awake | Stage::PutAway) {
            return;
        }
        let mut stage = self.stage.subscribe();
        while !matches!(*stage.borrow_and_update(), Stage::Awake | Stage::PutAway) {
            if stage.changed().await.is_err() {
                return;
            }
        }
    }

    /// Makes a call that may be made twice, with the app awake: waits for a pause to be
    /// over first, and when the call failed and a pause began or was on meanwhile (a store
    /// closed under it, its request cut off with the app), makes it once more after.
    pub(crate) async fn through<T, Made>(&self, call: impl Fn() -> Made) -> Result<T>
    where
        Made: Future<Output = Result<T>>,
    {
        self.over().await;
        let begun = self.begun.load(Ordering::SeqCst);
        // (On the heap, so that whoever calls is no larger for the second try.)
        match Box::pin(call()).await {
            Err(e) if self.begun.load(Ordering::SeqCst) != begun || !self.is_awake() => {
                tracing::debug!("a call failed over a pause, and is made again after it: {e}");
                self.over().await;
                Box::pin(call()).await
            }
            done => done,
        }
    }

    /// Does `work`, unless a resume is asked for before it is done: then `None`, at once.
    async fn unless_called_off<T>(&self, work: impl Future<Output = T>) -> Option<T> {
        let called_off = async {
            let mut wanted = self.wanted.subscribe();
            while *wanted.borrow_and_update() {
                if wanted.changed().await.is_err() {
                    return;
                }
            }
        };
        tokio::select! {
            done = work => Some(done),
            () = called_off => None,
        }
    }

    /// Notes the last event of each room in what sync brought, and when it came.
    fn note(&self, updates: &RoomUpdates) {
        *self.heard.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
        let timelines = updates
            .joined
            .iter()
            .map(|(room, update)| (room, &update.timeline))
            .chain(
                updates
                    .left
                    .iter()
                    .map(|(room, update)| (room, &update.timeline)),
            );
        let mut brought = self.brought.lock().unwrap_or_else(PoisonError::into_inner);
        for (room, timeline) in timelines {
            if let Some(last) = timeline.events.iter().rev().find_map(|e| e.event_id()) {
                brought.insert(room.clone(), last.to_owned());
            }
        }
    }

    /// Notes the keys of messages that came, and when.
    fn note_keys(&self, keys: impl IntoIterator<Item = (OwnedRoomId, String)>) {
        let now = Instant::now();
        *self.heard.lock().unwrap_or_else(PoisonError::into_inner) = Some(now);
        let mut kept = self.keys.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|(at, ..)| at.elapsed() < KEY_IS_NEW_FOR);
        kept.extend(keys.into_iter().map(|(room, session)| (now, room, session)));
    }

    /// Keeps up with what sync brings and with when it starts, for [`App::pause`]: see the
    /// top of this file, and [`App::stop_syncing`].
    pub(crate) fn watch(self: &Arc<Self>, client: &Client, sync: &SyncService) -> Subscription {
        let mut updates = client.subscribe_to_all_room_updates();
        let mut states = sync.state();
        let pausing = self.clone();
        let rooms = async move {
            loop {
                tokio::select! {
                    brought = updates.recv() => match brought {
                        Ok(updates) => pausing.note(&updates),
                        Err(RecvError::Lagged(_)) => pausing.missed.store(true, Ordering::SeqCst),
                        Err(RecvError::Closed) => break,
                    },
                    state = states.next() => match state {
                        // (Also when the SDK starts it again by itself, after an outage.)
                        Some(State::Running) => pausing.sync_started(),
                        Some(_) => {}
                        None => break,
                    },
                }
            }
        };
        let (pausing, client) = (self.clone(), client.clone());
        let keys = async move {
            loop {
                let Some(received) = client.encryption().room_keys_received_stream().await else {
                    sleep(Duration::from_secs(1)).await;
                    continue;
                };
                futures_util::pin_mut!(received);
                while let Some(keys) = received.next().await {
                    let keys = keys.unwrap_or_default();
                    pausing.note_keys(keys.into_iter().map(|key| (key.room_id, key.session_id)));
                }
                // (It ends when the SDK makes what holds the keys anew, as it does after
                // another process had them: then there is a new one to listen to.)
                sleep(LOOK_EVERY).await;
            }
        };
        Subscription::spawn(async move {
            tokio::join!(rooms, keys);
        })
    }
}

/// In the browser nothing is paused: every call goes ahead.
#[cfg(target_family = "wasm")]
#[derive(Debug)]
pub(crate) struct Pausing;

#[cfg(target_family = "wasm")]
// The same calls as elsewhere, so that the core is written once.
#[allow(clippy::unused_async, clippy::unused_self)]
impl Pausing {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self)
    }

    pub(crate) fn is_awake(&self) -> bool {
        true
    }

    pub(crate) fn is_put_away(&self) -> bool {
        false
    }

    /// There are none.
    pub(crate) async fn begins(&self) {
        std::future::pending::<()>().await;
    }

    pub(crate) async fn over(&self) {}

    pub(crate) async fn through<T, Made>(&self, call: impl Fn() -> Made) -> Result<T>
    where
        Made: Future<Output = Result<T>>,
    {
        Box::pin(call()).await
    }
}

#[cfg(not(target_family = "wasm"))]
impl App {
    /// Lets go of the stores, for an app that is about to be suspended: syncing stops,
    /// what is being sent goes out (it is given eight seconds), and the databases are
    /// closed, with no lock of this app left on them. Returns when that is done, or when a
    /// [`App::resume`] called it off. Nothing is lost by it: what was not sent in time
    /// stays queued, what arrives meanwhile comes in after the resume, and what was open
    /// (conversations, the list of rooms) stays as it is and goes on then.
    ///
    /// Until the resume, what is sent waits, and so do a few other calls; the rest of what
    /// needs a store fails (see `pause.rs`).
    pub async fn pause(&self) -> Result<()> {
        let pausing = &self.pausing;
        pausing.wanted.send_replace(true);
        let _turn = pausing.turn.lock().await;
        // Called off, or done already, while this waited its turn; or put away for good.
        if !*pausing.wanted.borrow() || matches!(pausing.stage(), Stage::Paused | Stage::PutAway) {
            return Ok(());
        }
        let started = Instant::now();
        pausing.begun.fetch_add(1, Ordering::SeqCst);
        pausing.stage.send_replace(Stage::Leaving);
        // Nothing more comes in. (Whatever state syncing is in but stopped, it is wanted.)
        let syncing = !matches!(self.sync.state().get(), State::Idle);
        pausing.sync_after.store(syncing, Ordering::SeqCst);
        let stopped = pausing.unless_called_off(self.synced_for_a_moment()).await;
        if stopped.is_some() {
            self.stop_syncing_now().await;
        }
        // (On the heap: the SDK's futures are large.)
        if stopped.is_none()
            || pausing
                .unless_called_off(Box::pin(self.quiet()))
                .await
                .is_none()
        {
            tracing::debug!("a pause was called off before the stores were closed");
            self.awake_again().await;
            return Ok(());
        }
        if let Err(e) = self.client.pause().await {
            // Not seen to happen: the SQLite stores close without ever refusing.
            tracing::error!("the stores could not be closed: {e}");
            if let Err(e) = self.client.resume().await {
                tracing::error!("nor opened again: {e}");
            }
            self.awake_again().await;
            return Err(e.into());
        }
        sleep(CLOSING_TAKES).await;
        pausing.stage.send_replace(Stage::Paused);
        tracing::info!("paused, the stores closed, in {:?}", started.elapsed());
        Ok(())
    }

    /// Takes the stores up again after [`App::pause`]: opens the databases, sends what was
    /// waiting, and syncs again if the app did before, from where it stood. Does nothing
    /// when the app is not paused. An error leaves it paused, to be tried again.
    pub async fn resume(&self) -> Result<()> {
        let pausing = &self.pausing;
        // (An app put away is not taken up again.)
        if pausing.away.load(Ordering::SeqCst) {
            return Ok(());
        }
        pausing.wanted.send_replace(false);
        let _turn = pausing.turn.lock().await;
        // A pause asked for since goes first; or there is nothing to resume from.
        if *pausing.wanted.borrow()
            || matches!(pausing.stage(), Stage::Awake | Stage::PutAway)
            || pausing.away.load(Ordering::SeqCst)
        {
            return Ok(());
        }
        let started = Instant::now();
        self.client.resume().await?;
        self.take_up_what_closing_ended().await;
        self.try_again_what_could_not_be_read();
        // What sync brought and the event cache did not get to write down before the
        // stores were closed is nowhere now, and the server does not send it again to a
        // sync that goes on. Begun anew, the sync says where each room stands.
        let missed = pausing.missed.swap(false, Ordering::SeqCst);
        let unwritten = self.unwritten().await;
        if missed || unwritten > 0 {
            tracing::warn!(
                missed,
                unwritten,
                "a pause came between the sync and the event cache; the sync begins anew"
            );
            for brought in [&pausing.brought, &pausing.pretended] {
                brought
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clear();
            }
            pausing.begun_anew.fetch_add(1, Ordering::SeqCst);
            self.sync.expire_sessions().await;
            // The rooms it was asked to bring in full (the conversation open among them),
            // asked for again before it starts, for an SDK that forgets them with an expired
            // session (ours keeps them: `full_rooms.rs`).
            self.full_rooms.renew().await;
        }
        self.awake_again().await;
        // Another process may have renewed the tokens meanwhile (`renewals.rs`).
        self.take_up_renewals_made_elsewhere();
        tracing::info!("resumed, the stores open, in {:?}", started.elapsed());
        Ok(())
    }

    /// Whether the stores are closed, or being closed: between a [`App::pause`] and the
    /// [`App::resume`] that ends it, and once the app is put away ([`App::put_away`]).
    pub fn is_paused(&self) -> bool {
        !self.pausing.is_awake()
    }

    /// Puts the app away for good, before another one is made on the same store in this
    /// process ([`App::restore`] and the like): syncing stops, what is under way is given
    /// its time as for a pause ([`App::pause`]; and the gap before what is unread that is
    /// being filled, five seconds), and the databases are closed, so that nothing of this
    /// app writes to them any more. Returns when that is done: half a second as a rule,
    /// and each thing it waits for has a limit of its own (`pause.rs`). Nothing is lost, as
    /// with a pause: what was not done in time is done by the app that comes next.
    ///
    /// Dropping an app does not do this. The SDK goes on with what it began in tasks of its
    /// own (a page of a room's events asked for; the event cache filling a hole, or trying
    /// keys on what waited for them), which hold the room's event cache and its store, and
    /// write to the store when they are done: after a new app has loaded from it what that
    /// write changes. That new app's event cache then holds what the store no longer has
    /// (a page back failed with `CannotConnectTwoChunks`, 2026-12-20). The SDK keeps two
    /// clients on one store apart only by the name each holds its locks under, and both
    /// are the app's. A start of the app is a new process, in which nothing of the old one
    /// runs: only where an app is made again in the same process is this needed. The apps
    /// do that when a device signs in again after its server ended its sign-in
    /// ([`crate::SyncState::SignInAgain`]: [`App::login_again`] and its siblings open the
    /// store anew), and the tests between a put away and a restore. The SDK has no way to
    /// wait for those tasks or end them; closing the stores keeps them out: what they still
    /// write is refused, and a write under way is waited for.
    ///
    /// The app is of no use after this: a resume does nothing, and what needs a store
    /// fails. Calling it twice does no harm.
    pub async fn put_away(&self) -> Result<()> {
        let pausing = &self.pausing;
        pausing.away.store(true, Ordering::SeqCst);
        // (A pause under way is not called off: it closes the stores for this.)
        pausing.wanted.send_replace(true);
        let _turn = pausing.turn.lock().await;
        pausing.sync_after.store(false, Ordering::SeqCst);
        match pausing.stage() {
            Stage::PutAway => return Ok(()),
            // A pause closed the stores already.
            Stage::Paused => {
                pausing.stage.send_replace(Stage::PutAway);
                return Ok(());
            }
            Stage::Awake | Stage::Leaving => {}
        }
        let started = Instant::now();
        pausing.begun.fetch_add(1, Ordering::SeqCst);
        pausing.stage.send_replace(Stage::Leaving);
        self.stop_syncing().await;
        // The gap being filled is filled: the next waits for the pause to be over, which
        // it is not before the stores are closed.
        let began = Instant::now();
        let filling = self.gaps.busy();
        while self.gaps.busy() {
            if began.elapsed() >= FILLED_WITHIN {
                tracing::warn!("put away while a gap before what is unread was being filled");
                break;
            }
            sleep(LOOK_EVERY).await;
        }
        if filling {
            tracing::debug!(waited = ?began.elapsed(), "a gap before what is unread was being filled as the app was put away");
        }
        // (On the heap: the SDK's futures are large.)
        Box::pin(self.quiet()).await;
        let closed = self.client.pause().await;
        sleep(CLOSING_TAKES).await;
        pausing.stage.send_replace(Stage::PutAway);
        if let Err(e) = closed {
            // Not seen to happen: the SQLite stores close without ever refusing.
            tracing::error!("the stores could not be closed as the app was put away: {e}");
            return Err(e.into());
        }
        tracing::info!("put away, the stores closed, in {:?}", started.elapsed());
        Ok(())
    }

    /// As if sync had brought this event of this room and the event cache never got it:
    /// for tests, which cannot make the SDK lose one between the two. What sync brings
    /// after does not take its place (an answer that was on its way when the pause began
    /// did, and the pause did not wait for the cache).
    #[doc(hidden)]
    pub fn pretend_sync_brought(&self, room_id: &str, event_id: &str) -> Result<()> {
        let room_id = <&matrix_sdk::ruma::RoomId>::try_from(room_id)?.to_owned();
        let event_id = <&matrix_sdk::ruma::EventId>::try_from(event_id)?.to_owned();
        self.pausing
            .pretended
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(room_id, event_id);
        Ok(())
    }

    /// How often a resume had the sync begin anew, because the event cache was without
    /// something that sync had brought before the pause.
    #[doc(hidden)]
    pub fn syncs_begun_anew(&self) -> u64 {
        self.pausing.begun_anew.load(Ordering::SeqCst)
    }

    /// The pause is over: calls go ahead, and syncing goes on if it is to. With the turn
    /// held.
    async fn awake_again(&self) {
        self.pausing.stage.send_replace(Stage::Awake);
        if self.pausing.sync_after.swap(false, Ordering::SeqCst)
            && !self.identity_reset_waits()
            && !self.session_ended()
        {
            self.sync.start().await;
            self.pausing.sync_started();
        }
    }

    /// Stops syncing, and returns when it has stopped.
    ///
    /// Told to stop in the moment it was started, the SDK's sync service never comes back
    /// from it: it tells its two syncs to stop before they have begun to listen, notes that
    /// it could not ("unable to stop room list service"), and waits for them to end, which
    /// they do not (matrix-sdk-ui 0.19.1, `sync_service.rs`, where the supervisor stops its
    /// tasks; seen here in every other run of a test that pauses right after a resume). So
    /// the service is not told before it has run for a moment, and while it has not come
    /// back, the sync of the rooms is told again, which is the one it tells first and
    /// waits for.
    pub(crate) async fn stop_syncing(&self) {
        self.synced_for_a_moment().await;
        self.stop_syncing_now().await;
    }

    /// Returns once syncing has run for [`SYNCED_FOR`] since it was last started.
    async fn synced_for_a_moment(&self) {
        let since = *self
            .pausing
            .synced_since
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(since) = since {
            sleep(SYNCED_FOR.saturating_sub(since.elapsed())).await;
        }
    }

    /// [`App::stop_syncing`], once syncing has run for a moment.
    async fn stop_syncing_now(&self) {
        let stopped = self.sync.stop();
        tokio::pin!(stopped);
        loop {
            tokio::select! {
                () = &mut stopped => break,
                () = sleep(LOOK_EVERY) => {
                    // (Refused where nothing listens: then there is nothing to stop.)
                    let _ = self.sync.room_list_service().stop_sync();
                }
            }
        }
    }

    /// A message that was being sent while the stores closed comes out of it as failed, and
    /// stays in the queue to be sent after the resume: the queue could not write down that
    /// it failed. Should it have managed to (the stores open again in that instant), the
    /// message would wait for the user for no reason of theirs: it is taken up again here.
    async fn take_up_what_closing_ended(&self) {
        let Ok(waiting) = self.client.send_queue().local_echoes().await else {
            return;
        };
        for echo in waiting.into_values().flatten() {
            if let LocalEchoContent::Event {
                send_error: Some(QueueWedgeError::GenericApiError { msg }),
                send_handle,
                ..
            } = echo.content
                && says_closed(&msg)
                && let Err(e) = send_handle.unwedge().await
            {
                tracing::warn!("a message a pause cut off could not be taken up again: {e}");
            }
        }
    }

    /// Returns once nothing is under way that closing the stores would cut short, or when
    /// that has taken too long: messages being sent, and the event cache writing down what
    /// sync brought.
    async fn quiet(&self) {
        // The answer the sync got last is still being taken in, by a task that stopping the
        // sync does not end: closed under it, the stores failed what it still wrote, the
        // server sent the answer again, and the event cache held its events twice (the
        // conversation showed them twice; in 12 of 1217 runs of a test that pauses six times
        // in a row, beside the whole lab program, and none of 1175 with this wait, 2026-12-19).
        // The SDK hands out the wait for it by a change of ours (`vendor/README.md`).
        let rooms = self.sync.room_list_service();
        let taken_in = rooms.wait_until_answer_taken_in();
        if tokio::time::timeout(TAKEN_IN_WITHIN, taken_in)
            .await
            .is_err()
        {
            tracing::warn!("paused while the sync's last answer was still being taken in");
        }
        let began = Instant::now();
        let mut sent_something = false;
        while self.sending().await {
            sent_something = true;
            if began.elapsed() >= SENDING_MAY_TAKE {
                tracing::warn!(
                    "paused with messages still on their way out; they are sent after the resume"
                );
                break;
            }
            sleep(LOOK_EVERY).await;
        }
        if sent_something {
            // The queue is done with a message a moment before it has put the message
            // into the event cache, where sync would bring it otherwise.
            sleep(LOOK_EVERY).await;
        }
        // (What went past unseen cannot be looked for: the resume sees to it.)
        let began = Instant::now();
        while !self.pausing.missed.load(Ordering::SeqCst) && self.unwritten().await > 0 {
            if began.elapsed() >= WRITTEN_WITHIN {
                tracing::warn!(
                    "paused before the event cache held all that sync brought; looked at again at the resume"
                );
                break;
            }
            sleep(LOOK_EVERY).await;
        }
        // And a moment of nothing, after which no keys are being taken in, and none that
        // came lately is still to be tried on what waited for it: see the top of this file.
        // (An answer that was being read when syncing stopped can still be heard of now.)
        let began = Instant::now();
        let mut trying = Duration::ZERO;
        loop {
            self.nothing_for_a_moment(began).await;
            let looked = Instant::now();
            self.no_keys_being_taken_in().await;
            while trying < WRITTEN_WITHIN && self.owed_a_try().await {
                let slept = Instant::now();
                sleep(LOOK_EVERY).await;
                trying += slept.elapsed();
                if trying >= WRITTEN_WITHIN {
                    tracing::warn!(
                        "paused before a key that came was tried on all it opens; tried again at the resume"
                    );
                }
            }
            if looked.elapsed() < LOOK_EVERY {
                break;
            }
            // It waited: what follows from what it waited for gets its moment too.
            *self
                .pausing
                .heard
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
            if began.elapsed() >= TAKEN_IN_WITHIN {
                tracing::warn!("paused while keys were still being taken in");
                break;
            }
        }
    }

    /// Returns once nothing has been heard of for a moment, and the stores' locks have
    /// been let go of since `began`: see the top of this file.
    async fn nothing_for_a_moment(&self, began: Instant) {
        loop {
            let heard = *self
                .pausing
                .heard
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let digesting = heard.map_or(Duration::ZERO, |at| {
                DIGESTED_AFTER.saturating_sub(at.elapsed())
            });
            let left = digesting.max(LOCKS_LET_GO_AFTER.saturating_sub(began.elapsed()));
            if left.is_zero() {
                return;
            }
            sleep(left.min(LOOK_EVERY)).await;
        }
    }

    /// Returns once the SDK is not taking in keys: then it does not hold the key store in
    /// a transaction, which shuts out whoever reads the store. (What is read here is beside
    /// the point.)
    async fn no_keys_being_taken_in(&self) {
        if let Err(e) = self.client.encryption().tracked_users().await {
            tracing::warn!("could not read the key store before pausing: {e}");
        }
    }

    /// The keys that came lately, by room: their sessions.
    fn keys_lately(&self) -> BTreeMap<OwnedRoomId, BTreeSet<String>> {
        let mut kept = self
            .pausing
            .keys
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        kept.retain(|(at, ..)| at.elapsed() < KEY_IS_NEW_FOR);
        let mut lately: BTreeMap<OwnedRoomId, BTreeSet<String>> = BTreeMap::new();
        for (_, room, session) in kept.iter() {
            lately
                .entry(room.clone())
                .or_default()
                .insert(session.clone());
        }
        lately
    }

    /// Whether the event cache holds a message that a key which came lately opens, and
    /// holds it unreadable still: the SDK has yet to try the key on it, or to write down
    /// what it opened. Looking waits while the cache writes. (Only what the cache has in
    /// memory is looked at, which holds what the conversations show.)
    async fn owed_a_try(&self) -> bool {
        for (room_id, sessions) in self.keys_lately() {
            let Some(room) = self.client.get_room(&room_id) else {
                continue;
            };
            let Ok((cache, _)) = crate::rooms::event_cache(&room).await else {
                continue;
            };
            let Ok(events) = cache.events().await else {
                continue;
            };
            for event in events.iter().rev() {
                let TimelineEventKind::UnableToDecrypt { event, utd_info } = &event.kind else {
                    continue;
                };
                if !utd_info
                    .session_id
                    .as_ref()
                    .is_some_and(|session| sessions.contains(session))
                {
                    continue;
                }
                // (A key may begin later in its session than the message: then it is not
                // owed to it.)
                let tried = room
                    .decrypt_event(
                        event.cast_ref_unchecked::<OriginalSyncRoomEncryptedEvent>(),
                        None,
                    )
                    .await;
                if tried.is_ok_and(|e| !matches!(e.kind, TimelineEventKind::UnableToDecrypt { .. }))
                {
                    return true;
                }
            }
        }
        false
    }

    /// Has the event cache try again the keys that came lately on what waited for them:
    /// see the top of this file. With the stores open.
    fn try_again_what_could_not_be_read(&self) {
        let Some(cache) = self.client.event_cache() else {
            return;
        };
        for (room_id, sessions) in self.keys_lately() {
            tracing::debug!(%room_id, sessions = sessions.len(), "trying keys again");
            cache.request_decryption(DecryptionRetryRequest {
                room_id,
                // (A key that came is also a reason to look again at what it was
                // shared with.)
                utd_session_ids: sessions.clone(),
                refresh_info_session_ids: sessions,
            });
        }
    }

    /// Whether a message is on its way out: queued, in a room whose queue runs and is
    /// not held up by one that failed for good.
    async fn sending(&self) -> bool {
        let queue = self.client.send_queue();
        if !queue.is_enabled() {
            return false;
        }
        let Ok(waiting) = queue.local_echoes().await else {
            return false;
        };
        waiting.iter().any(|(room, echoes)| {
            // (A room whose sending stopped over a failure is tried again later, not now.)
            let runs = self
                .client
                .get_room(room)
                .is_some_and(|room| room.send_queue().is_enabled());
            let held_up = echoes.iter().any(|echo| {
                matches!(
                    echo.content,
                    LocalEchoContent::Event {
                        send_error: Some(_),
                        ..
                    }
                )
            });
            runs && !held_up && !echoes.is_empty()
        })
    }

    /// In how many rooms the event cache does not hold the last event sync brought. What
    /// it is seen to hold is done with.
    ///
    /// An event can be found in the cache once the cache is done with the answer that
    /// brought it, written to the store and all: the cache is locked for as long as it
    /// takes one in, and looking waits for that lock.
    async fn unwritten(&self) -> usize {
        let mut unwritten = 0;
        for kept in [&self.pausing.brought, &self.pausing.pretended] {
            unwritten += self.unwritten_of(kept).await;
        }
        unwritten
    }

    /// [`Self::unwritten`], of the events in `kept`.
    async fn unwritten_of(&self, kept: &Mutex<HashMap<OwnedRoomId, OwnedEventId>>) -> usize {
        let brought: Vec<(OwnedRoomId, OwnedEventId)> = kept
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(room, event)| (room.clone(), event.clone()))
            .collect();
        let mut unwritten = 0;
        for (room_id, event_id) in brought {
            let written = match self.client.get_room(&room_id) {
                Some(room) => match crate::rooms::event_cache(&room).await {
                    Ok((cache, _)) => matches!(cache.find_event(&event_id).await, Ok(Some(_))),
                    // Nothing keeps events at all: nothing is missing either.
                    Err(_) if self.client.event_cache().is_none() => true,
                    Err(_) => false,
                },
                // A room this device no longer knows.
                None => true,
            };
            if written {
                let mut brought = kept.lock().unwrap_or_else(PoisonError::into_inner);
                // (Unless sync has brought a later one meanwhile.)
                if brought.get(&room_id) == Some(&event_id) {
                    brought.remove(&room_id);
                }
            } else {
                unwritten += 1;
            }
        }
        unwritten
    }
}
