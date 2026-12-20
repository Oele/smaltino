//! Counting what is unread across a gap in what sync brought.
//!
//! The list's sync asks for each room's newest event alone. Where more than one thing
//! happened in a room since the answer before (a night with the app out of sight, a moment
//! without a connection, two messages at once, every start of the app), the answer brings
//! that newest event and says "limited". So does the first answer after a fresh sign-in, for
//! every room with more in it than that event. The SDK's event cache takes it in after a
//! gap, counts what is unread from the user's read receipt among what it holds (that newest
//! event: one), and lets go of all it held of the room but what came after the gap. Every
//! room said "1" on iOS (25 November 2026).
//!
//! Here the gap is filled: the room's events are paged back until the event the receipt is
//! on is among them again, and the SDK counts anew with every page it takes in, from that
//! event once it holds it. That makes the counts exact where the server's cannot be (it
//! cannot read an encrypted room, and counts the edits and reactions in it too), and right
//! at all where the server gives none (Synapse's sliding sync, and sliding sync as MSC4186
//! was accepted, `/v4/sync`, which dropped `notification_count` and `highlight_count`). It
//! costs a request or a few for each room in which more than one thing happened since the
//! device last heard; opening the room would have asked for the same. The list takes the
//! server's counts where they are larger and the gap is not filled (`unread` in rooms.rs),
//! and the device's own once it is.
//!
//! Where the device knows no read receipt of the user's in a room (a fresh sign-in, in a
//! room the user never read), the room is paged back to the user's own latest event, which
//! the SDK takes for a receipt (the implicit one: their joining, at least), or to the room's
//! start. Without a receipt that is where the user has read up to, and where the line above
//! what is new goes in a room without `m.fully_read`: the SDK draws it under the user's
//! latest receipt among the events it holds when a timeline opens, and the core under their
//! own latest event once that is loaded, where the timeline opened before that
//! (`Left::under_own_latest` in timeline.rs). Neither form of sliding sync leaves a receipt
//! out: its receipts extension gives a room that comes for the first time all the user's own
//! receipts, as MSC4551 has it for `/v4/sync` and as Synapse does in the unstable form, so a
//! room that came without one has none. A fresh sign-in said "1" for a room with six messages
//! waiting, and no mention unless the newest named the user (`/v4/sync`, until 28 November
//! 2026); against Synapse, until 11 December, it said "1" and drew no line, where the room
//! was not paged back without a receipt. (A server whose unstable form gave only the receipts
//! on the events it brings, as the lab asaroton's once did, would have the device count from
//! the user's own latest event where a later receipt was not told: what was read would count
//! as unread until the receipt came.)
//!
//! The limits, so that a fresh sign-in into many rooms does not flood the server: one room
//! at a time, in the order of the sync's answers (the list's first answer brings its first
//! twenty rooms, the most recent); at most [`PAGES`] pages of [`PAGE`] events for a gap; and
//! none for a room whose receipt's event (or own latest event) came with the answer, which
//! is every room the user has read.
//!
//! A receipt further back than [`PAGES`] pages is given up on, and not looked for again
//! until the room's receipt is another one (a room without one: until it has one): in a
//! lively room the user does not read, every answer of the sync can be limited, and each
//! would have paged back as far again, for nothing (the SDK lets go of what came before each
//! gap). What the device counted then, all it held, is kept: after the next gap the SDK
//! counts only what came after that, and the list adds it (`unread` in rooms.rs), so that
//! the room goes on saying "99+" where the server gives no counts.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use matrix_sdk::{
    Client, Room,
    event_cache::{BackPaginationOutcome, RoomEventCache},
    ruma::{EventId, OwnedEventId, OwnedRoomId, RoomId},
    sleep::sleep,
    timeout::timeout,
};
use tokio::sync::{broadcast::error::RecvError, mpsc};

use crate::{Error, Result, Subscription, pause::Pausing};

/// How many events one page brings: as many as the SDK asks for when it pages back by itself.
pub(crate) const PAGE: u16 = 30;

/// How many pages are asked for at most, for one gap. Beyond a hundred unread, the list
/// says "99+"; and a receipt that lies further back than this is counted from no more
/// exactly by asking further.
pub(crate) const PAGES: usize = 4;

/// How long the event cache is given to take in the answer that made the gap: it does in
/// a task of its own, which may come after this one.
const TAKEN_IN_WITHIN: Duration = Duration::from_secs(5);
const LOOK_EVERY: Duration = Duration::from_millis(100);

/// How long a page may take before it is no longer waited for. One usually comes in well
/// under a second; one that never came back would hold up every room after it.
const PAGE_WITHIN: Duration = Duration::from_secs(30);

/// How much of a room is unread, as the SDK counts it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Counted {
    pub(crate) messages: u64,
    pub(crate) notifications: u64,
    pub(crate) mentions: u64,
}

impl Counted {
    /// What the SDK counted in `room`, from its read receipt among the events it holds (or
    /// all of them, where it holds none).
    pub(crate) fn of(room: &Room) -> Self {
        let seen = room.read_receipts();
        Self {
            messages: seen.num_unread,
            notifications: seen.num_notifications,
            mentions: seen.num_mentions,
        }
    }
}

/// A room whose read receipt lay further back than [`PAGES`] pages.
#[derive(Debug)]
struct GivenUp {
    /// The receipt that was looked for; none where the device knew of none.
    receipt: Option<OwnedEventId>,
    /// What the device counted then: all it held of the room, which came after the receipt.
    counted: Counted,
    /// The newest event of the room it held then.
    newest: Option<OwnedEventId>,
}

/// What the filling of gaps keeps: the receipts it gave up on, and, for the tests, what it
/// did.
#[derive(Debug, Default)]
pub(crate) struct Filling {
    /// By room, the receipt that lay further back than [`PAGES`] pages.
    given_up: Mutex<HashMap<OwnedRoomId, GivenUp>>,
    /// How many limited answers of the sync were handled.
    handled: AtomicU64,
    /// How many pages of events were asked for, of the store or of the server.
    pages: AtomicU64,
    /// Whether a gap is being filled this moment: its pages are on their way, or being
    /// written to the store ([`App::put_away`](crate::App::put_away) waits for them).
    busy: AtomicBool,
}

/// Says that a gap is being filled, for as long as it lives.
struct Busy<'a>(&'a AtomicBool);

impl<'a> Busy<'a> {
    fn new(busy: &'a AtomicBool) -> Self {
        busy.store(true, Ordering::SeqCst);
        Self(busy)
    }
}

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl Filling {
    /// How many limited answers were handled, and how many pages were asked for.
    pub(crate) fn counts(&self) -> (u64, u64) {
        (
            self.handled.load(Ordering::SeqCst),
            self.pages.load(Ordering::SeqCst),
        )
    }

    /// Whether a gap is being filled this moment. (The next one waits while the app is
    /// paused, or being put away: see [`Pausing::through`].)
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn busy(&self) -> bool {
        self.busy.load(Ordering::SeqCst)
    }

    fn given_up(&self) -> std::sync::MutexGuard<'_, HashMap<OwnedRoomId, GivenUp>> {
        self.given_up.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the device counted in `room` before a gap it no longer holds: where the filling
    /// gave up on the receipt the room still has, and a gap came after the newest event it
    /// held then. The SDK counts only what came after that gap now.
    pub(crate) async fn counted_before_gap(&self, room: &Room) -> Option<Counted> {
        let (counted, newest) = {
            let given_up = self.given_up();
            let up = given_up.get(room.room_id())?;
            let receipt = room.read_receipts().latest_active.map(|r| r.event_id);
            if up.receipt != receipt {
                return None;
            }
            (up.counted, up.newest.clone()?)
        };
        // (Where the room's events cannot be looked at, the stores being closed for a
        // pause, what the device counted is taken.)
        let (cache, _handles) = crate::rooms::event_cache(room).await.ok()?;
        let held = cache
            .rfind_map_event_in_memory_by(|event| (event.event_id() == Some(&newest)).then_some(()))
            .await
            .ok()?;
        held.is_none().then_some(counted)
    }
}

/// Loads `count` more of a room's events, from the store or the server, into its event
/// cache, which counts what is unread anew. `None` where that took longer than
/// [`PAGE_WITHIN`].
pub(crate) async fn page_back(
    cache: &RoomEventCache,
    count: u16,
) -> Result<Option<BackPaginationOutcome>> {
    let Ok(outcome) = timeout(cache.pagination().run_backwards_once(count), PAGE_WITHIN).await
    else {
        tracing::warn!(room = %cache.room_id(), "a page of events did not come in {PAGE_WITHIN:?}");
        return Ok(None);
    };
    Ok(Some(outcome.map_err(|e| Error::Sdk(e.into()))?))
}

/// Fills, room after room, the gaps that limited answers of the sync leave between what was
/// read and what came: see the top of this file.
pub(crate) fn fill(client: &Client, pausing: &Arc<Pausing>) -> (Subscription, Arc<Filling>) {
    let mut updates = client.subscribe_to_all_room_updates();
    let (wanted, mut asked) = mpsc::unbounded_channel::<(OwnedRoomId, OwnedEventId)>();
    let listen = async move {
        loop {
            match updates.recv().await {
                Ok(updates) => {
                    for (room, update) in &updates.joined {
                        let timeline = &update.timeline;
                        if !timeline.limited || timeline.prev_batch.is_none() {
                            continue;
                        }
                        if let Some(last) = timeline.events.iter().rev().find_map(|e| e.event_id())
                            && wanted.send((room.clone(), last.to_owned())).is_err()
                        {
                            return;
                        }
                    }
                }
                // (What was missed is counted from what the server says: rooms.rs.)
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            }
        }
    };
    let filling = Arc::new(Filling::default());
    let (client, pausing, kept) = (client.clone(), pausing.clone(), filling.clone());
    let work = async move {
        while let Some((room, last)) = asked.recv().await {
            // Cut off by a pause, it is done after the resume.
            if let Err(e) = pausing
                .through(|| fill_gap(&client, &kept, &room, &last))
                .await
            {
                tracing::debug!(%room, "could not fill the gap before what is unread: {e}");
            }
            kept.handled.fetch_add(1, Ordering::SeqCst);
        }
    };
    let task = Subscription::spawn(async move {
        futures_util::join!(listen, work);
    });
    (task, filling)
}

/// Pages back the events of `room_id` until the event its read receipt is on is among them
/// (where the device knows none, the user's own latest event, which the SDK then takes for
/// one), after a limited answer of the sync whose last event was `last`.
async fn fill_gap(
    client: &Client,
    filling: &Filling,
    room_id: &RoomId,
    last: &EventId,
) -> Result<()> {
    let _busy = Busy::new(&filling.busy);
    let Some(room) = client.get_room(room_id) else {
        return Ok(());
    };
    let (cache, _handles) = crate::rooms::event_cache(&room)
        .await
        .map_err(matrix_sdk::Error::from)?;
    // Once the cache holds the answer's last event, it has made the gap, and counted from
    // the receipts the answer brought.
    let mut waited = Duration::ZERO;
    while cache
        .find_event(last)
        .await
        .map_err(matrix_sdk::Error::from)?
        .is_none()
    {
        if waited >= TAKEN_IN_WITHIN {
            return Ok(());
        }
        sleep(LOOK_EVERY).await;
        waited += LOOK_EVERY;
    }
    let mut receipt = room.read_receipts().latest_active.map(|r| r.event_id);
    if filling
        .given_up()
        .get(room_id)
        .is_some_and(|up| up.receipt == receipt)
    {
        return Ok(());
    }
    for page in 0..=PAGES {
        // (Asked again each time: the SDK takes the user's own message for a receipt too,
        // and one may be among what a page brought.)
        receipt = room.read_receipts().latest_active.map(|r| r.event_id);
        if let Some(receipt) = &receipt {
            // (Failing where the stores were closed for a pause: then it is done after the
            // resume.)
            let held = cache
                .rfind_map_event_in_memory_by(|event| {
                    (event.event_id() == Some(receipt)).then_some(())
                })
                .await
                .map_err(matrix_sdk::Error::from)?;
            if held.is_some() {
                filling.given_up().remove(room_id);
                return Ok(());
            }
        }
        if page == PAGES {
            break;
        }
        filling.pages.fetch_add(1, Ordering::SeqCst);
        match page_back(&cache, PAGE).await? {
            // All of the room is held: the SDK counted it all, from a receipt if it found one.
            Some(outcome) if outcome.reached_start => {
                filling.given_up().remove(room_id);
                return Ok(());
            }
            Some(_) => {}
            // (Tried again after the next limited answer.)
            None => return Ok(()),
        }
    }
    tracing::debug!(%room_id, "the read receipt lies further back than the gap was filled");
    let newest = cache
        .rfind_map_event_in_memory_by(|event| event.event_id().map(ToOwned::to_owned))
        .await
        .map_err(matrix_sdk::Error::from)?;
    filling.given_up().insert(
        room_id.to_owned(),
        GivenUp {
            receipt,
            counted: Counted::of(&room),
            newest,
        },
    );
    Ok(())
}
