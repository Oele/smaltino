//! What time it is at the homeserver, on a device whose own clock is wrong.
//!
//! Much of what a room says holds for a while: a ring for a minute and a half, an emoji in a
//! call for some seconds, a place shared for a quarter of an hour. When it was said is told by
//! the homeserver's clock (`origin_server_ts`), and whether it still holds was asked of this
//! device's. With that a minute ahead a call did not ring at all, and with it some seconds
//! behind, messages that came while nobody looked counted as seen (an emulator 12.8 seconds
//! behind, December 2026).
//!
//! The homeserver says with each event how long ago it was sent, as it answers
//! (`unsigned.age`): the two together are what time it is there. Asaroton and Synapse both do
//! so in sliding sync, for every event of a timeline and of the state a room is asked for, and
//! the sum was right to a few milliseconds (27 December 2026). Two things are made of it:
//!
//! - **What an event says of itself** ([`Clock::by`], [`Clock::by_late`]), for whether that very
//!   event still holds. It needs nothing learned before, so it does for the first event after a
//!   start, and in a process woken for one (`woken.rs`). It may be off on purpose: the sender's
//!   homeserver says when an event was sent, and can have a say in its age. But it always
//!   could date its event as it liked, and so decide whether it still held; it decides nothing
//!   about any other.
//! - **What the homeserver's clock says** ([`Clock::now`]), learned from what sync brings, for
//!   everything else. That one nobody else is to move, or a stranger could decide what is new
//!   here, and what rings. So few events count ([`Stamped::is_vouched_for`]): only what this
//!   account did itself, through its own homeserver. Not those of others there: Synapse dates
//!   what an application service sends as that asks, and gives an age since it came, so that
//!   the sum is off by as much (an hour, in a try of 27 December 2026). A bridge passes on
//!   what people elsewhere say with the time their own device gave it.
//!
//! An answer takes a while to come, so what is learned is never ahead of the truth, and the
//! highest of the last few counts; that this device's clock is ahead, which a slow answer looks
//! like, takes more than one. It is gone by from [`COUNTS_FROM_MS`] on: for a device whose clock
//! is right, nothing is any different. And it is forgotten when the device's clock is set,
//! which shows by the time that passes ([`passed_ms`]).
//!
//! It is not kept for the next start. A clock can be set right while the app does not run, and
//! what was kept would then put it wrong; the first answer of the sync tells it anew.

use std::{
    collections::{BTreeMap, VecDeque},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError, Weak,
        atomic::{AtomicI64, Ordering},
    },
};

use matrix_sdk::{
    Client, Room,
    deserialized_responses::TimelineEventKind,
    ruma::{
        MilliSecondsSinceUnixEpoch, OwnedDeviceId, OwnedEventId, OwnedUserId, UserId, serde::Raw,
    },
    sync::{JoinedRoomUpdate, RoomUpdates, State},
};
use serde::Deserialize;
use tokio::sync::broadcast::error::RecvError;

use crate::{App, Subscription};

/// From how large a difference on the homeserver's clock is gone by.
const COUNTS_FROM_MS: i64 = 2_000;

/// An answer that was long under way, or lay waiting while the device was busy or asleep, makes
/// this device's clock seem ahead. From this much on two of them are believed that it is, or an
/// event of itself; of less, as many as are remembered ([`KEPT`]).
const NO_DELAY_MS: i64 = 30_000;

/// By how much the difference gone by is to be off before it is changed: when something is over
/// (`until`) is not to be told anew for each answer that was a little quicker.
const CHANGES_BY_MS: i64 = 1_000;

/// How many answers are remembered.
const KEPT: usize = 5;

/// How many events that could not be read as they came are remembered, with what they said.
const REMEMBERED: usize = 200;

/// What time it is by this device's clock, in milliseconds since 1970: for what it alone says
/// (how long a wait is, when something was noticed).
pub(crate) fn now_ms() -> u64 {
    MilliSecondsSinceUnixEpoch::now().get().into()
}

/// How much time has passed, in milliseconds from some moment on, also while the device slept,
/// and whatever becomes of its clock.
#[cfg(not(target_family = "wasm"))]
fn passed_ms() -> i64 {
    use rustix::time::{ClockId, clock_gettime};
    // (Linux's `CLOCK_MONOTONIC` stands still while the device sleeps, Apple's does not. The
    // standard library's `Instant` stands still on both.)
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let passed = clock_gettime(ClockId::Boottime);
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    let passed = clock_gettime(ClockId::Monotonic);
    passed.tv_sec * 1_000 + passed.tv_nsec / 1_000_000
}

/// The same in a browser, where it may stand still while the device sleeps
/// ([`STANDS_STILL_ASLEEP`]).
#[cfg(target_family = "wasm")]
fn passed_ms() -> i64 {
    use std::sync::LazyLock;

    use matrix_sdk::ruma::time::Instant;
    static FIRST: LazyLock<Instant> = LazyLock::new(Instant::now);
    i64::try_from(FIRST.elapsed().as_millis()).unwrap_or(i64::MAX)
}

/// Whether [`passed_ms`] may leave out the time that the device slept: it is up to the browser.
const STANDS_STILL_ASLEEP: bool = cfg!(target_family = "wasm");

/// How far the clock that something was dated by is ahead of this device's, in milliseconds;
/// none where the two are near enough.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Ahead(i64);

impl Ahead {
    fn of(ms: i64) -> Self {
        Self(if ms.saturating_abs() < COUNTS_FROM_MS {
            0
        } else {
            ms
        })
    }

    /// Whether this device's clock does as it is.
    pub(crate) fn is_none(self) -> bool {
        self.0 == 0
    }

    /// A moment of that clock (`theirs`), by this device's.
    pub(crate) fn ours(self, theirs: u64) -> u64 {
        theirs.saturating_add_signed(self.0.saturating_neg())
    }

    /// A moment of this device's clock (`ours`), by that one.
    pub(crate) fn theirs(self, ours: u64) -> u64 {
        ours.saturating_add_signed(self.0)
    }
}

/// The clock that one event was dated by, beside this device's: for whether it still holds, and
/// until when.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Dated {
    ahead: Ahead,
    /// What time it is by this device's clock.
    pub(crate) here: u64,
}

impl Dated {
    /// What time it is by the clock that the event was dated by.
    pub(crate) fn now(self) -> u64 {
        self.ahead.theirs(self.here)
    }

    /// A moment that the event tells of, by this device's clock.
    pub(crate) fn ours(self, theirs: u64) -> u64 {
        self.ahead.ours(theirs)
    }
}

/// The clock of one device of an account, and what it has learned of its homeserver's.
#[derive(Debug, Default)]
pub(crate) struct Clock {
    learned: Mutex<Learned>,
    /// What events that could not be read as they came said of themselves, the latest of them:
    /// read later, their age is out of date.
    unread: Mutex<VecDeque<(OwnedEventId, Ahead)>>,
    /// For the tests: how far this device's clock is put wrong ([`App::put_clock_wrong`]).
    wrong_by: AtomicI64,
}

impl Clock {
    /// What time it is by this device's clock.
    pub(crate) fn here(&self) -> u64 {
        now_ms().saturating_add_signed(self.wrong_by.load(Ordering::Relaxed))
    }

    /// What time it is at the homeserver.
    pub(crate) fn now(&self) -> u64 {
        self.ahead().theirs(self.here())
    }

    /// How far the homeserver's clock is ahead, by what was learned of it.
    pub(crate) fn ahead(&self) -> Ahead {
        self.known().unwrap_or_default()
    }

    /// The same, where anything was learned of it.
    fn known(&self) -> Option<Ahead> {
        self.learned().look(self.read())
    }

    /// The clock that `event` was dated by, as it says itself, having just come; else the
    /// homeserver's.
    pub(crate) fn by<T>(&self, event: &Raw<T>) -> Dated {
        self.dated(Stamped::read(event).and_then(|stamped| self.said_by(&stamped)))
    }

    /// The same for an event that came before, and could be read only now: as it said when it
    /// came.
    pub(crate) fn by_late<T>(&self, event: &Raw<T>) -> Dated {
        let id = event.get_field::<OwnedEventId>("event_id").ok().flatten();
        let said = self
            .unread
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|(unread, _)| Some(unread) == id.as_ref())
            .map(|(_, said)| *said);
        self.dated(said)
    }

    fn dated(&self, said: Option<Ahead>) -> Dated {
        Dated {
            ahead: said.unwrap_or_else(|| self.ahead()),
            here: self.here(),
        }
    }

    /// This moment, for [`Clock::theirs`] later on.
    pub(crate) fn moment(&self) -> Dated {
        self.dated(None)
    }

    /// A moment of before by the homeserver's clock: by what was known of it then, or else by
    /// what was learned since.
    pub(crate) fn theirs(&self, then: Dated) -> u64 {
        if then.ahead.is_none() {
            self.ahead().theirs(then.here)
        } else {
            then.now()
        }
    }

    /// How far the clock that an event was dated by is ahead, as the event says, which has just
    /// come. That is never more than it is (it may have lain waiting, on a device that was put
    /// to sleep say), so that what was learned of the homeserver's counts where it is more.
    fn said_by(&self, stamped: &Stamped) -> Option<Ahead> {
        let there = stamped.answered_at()?;
        let ahead = there.saturating_sub(i64::try_from(self.here()).ok()?);
        match self.known() {
            Some(known) => Some(Ahead::of(ahead.max(known.0))),
            // (By so little it may only have been long under way.)
            None if (1 - NO_DELAY_MS..=-COUNTS_FROM_MS).contains(&ahead) => None,
            None => Some(Ahead::of(ahead)),
        }
    }

    /// One that is `ms` ahead of the right time, and has learned nothing.
    #[cfg(test)]
    pub(crate) fn wrong_by(ms: i64) -> Self {
        Self {
            wrong_by: ms.into(),
            ..Self::default()
        }
    }

    fn read(&self) -> Reading {
        Reading {
            here: i64::try_from(self.here()).unwrap_or(i64::MAX),
            passed: passed_ms(),
        }
    }

    fn learned(&self) -> MutexGuard<'_, Learned> {
        self.learned.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes in what an answer of the sync says.
    fn take(&self, client: &Client, updates: &RoomUpdates) {
        let said = updates.joined.iter().filter_map(|(room_id, update)| {
            for event in &update.timeline.events {
                if matches!(event.kind, TimelineEventKind::UnableToDecrypt { .. }) {
                    self.keep_unread(event.raw());
                }
            }
            vouched_for(&client.get_room(room_id)?, update)
        });
        if let Some(there) = said.max() {
            let before = self.ahead();
            self.learned().take(there, self.read());
            let ahead = self.ahead();
            if ahead != before {
                tracing::info!(
                    "the homeserver's clock is {} ms ahead of this device's (thought to be {} ms)",
                    ahead.0,
                    before.0
                );
            }
        }
    }

    /// Remembers what `event`, which cannot be read yet, says of itself, where it says that
    /// this device's clock will not do.
    fn keep_unread<T>(&self, event: &Raw<T>) {
        let Some(stamped) = Stamped::read(event) else {
            return;
        };
        if let Some(said) = self.said_by(&stamped).filter(|said| !said.is_none())
            && let Some(event_id) = stamped.event_id
        {
            let mut unread = self.unread.lock().unwrap_or_else(PoisonError::into_inner);
            if unread.len() == REMEMBERED {
                unread.pop_front();
            }
            unread.push_back((event_id, said));
        }
    }
}

/// Both clocks of this device at one moment, in milliseconds: the one that can be set, and the
/// time that passes ([`passed_ms`]).
#[derive(Clone, Copy, Debug)]
struct Reading {
    here: i64,
    passed: i64,
}

/// What the last answers of the sync said of the homeserver's clock.
#[derive(Debug, Default)]
struct Learned {
    /// How far it was ahead by each, the latest last.
    said: VecDeque<i64>,
    /// How far it is taken to be ahead, once they say enough.
    ahead: Option<Ahead>,
    /// This device's clocks when they were last looked at.
    looked: Option<Reading>,
}

impl Learned {
    /// How far the homeserver's clock is ahead `now`, as far as that is known.
    fn look(&mut self, now: Reading) -> Option<Ahead> {
        if let Some(before) = self.looked.replace(now) {
            let by = (now.here - before.here) - (now.passed - before.passed);
            let ahead = self.ahead.unwrap_or_default().0;
            if was_set(by, ahead, STANDS_STILL_ASLEEP) {
                self.said.clear();
                self.ahead = None;
            }
        }
        self.ahead
    }

    /// An answer said that it was `there` at the homeserver, just before `now`.
    fn take(&mut self, there: i64, now: Reading) {
        self.look(now);
        if self.said.len() == KEPT {
            self.said.pop_front();
        }
        self.said.push_back(there.saturating_sub(now.here));
        let highest = self.said.iter().copied().max().unwrap_or_default();
        let enough = if highest <= -NO_DELAY_MS {
            2
        } else if highest <= -COUNTS_FROM_MS {
            KEPT
        } else {
            1
        };
        if self.said.len() < enough {
            self.ahead = None;
            return;
        }
        let ahead = Ahead::of(highest);
        let as_before = self
            .ahead
            .is_some_and(|before| (ahead.0 - before.0).abs() < CHANGES_BY_MS);
        if !as_before || ahead.is_none() {
            self.ahead = Some(ahead);
        }
    }
}

/// Whether this device's clock was set, where it went `by` further than the time that passed,
/// and the homeserver's was `ahead` of it. Where that time may stand still while the device
/// sleeps (`stands_still`), a clock that went further says only that it slept: unless it made up
/// for just what it was behind, for then it was set right.
fn was_set(by: i64, ahead: i64, stands_still: bool) -> bool {
    let slept = stands_still && by > 0 && ahead != 0 && (ahead - by).abs() >= COUNTS_FROM_MS;
    by.abs() >= COUNTS_FROM_MS && !slept
}

/// What is read of an event for what time it was at the homeserver as it answered.
#[derive(Deserialize)]
struct Stamped {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    event_id: Option<OwnedEventId>,
    sender: OwnedUserId,
    #[serde(default)]
    state_key: Option<String>,
    origin_server_ts: i64,
    #[serde(default)]
    unsigned: Unsigned,
}

#[derive(Default, Deserialize)]
struct Unsigned {
    #[serde(default)]
    age: Option<i64>,
    #[serde(default)]
    transaction_id: Option<String>,
}

impl Stamped {
    fn read<T>(event: &Raw<T>) -> Option<Self> {
        event.deserialize_as_unchecked().ok()
    }

    /// What time it was where the event was dated, as the homeserver answered.
    fn answered_at(&self) -> Option<i64> {
        self.origin_server_ts.checked_add(self.unsigned.age?)
    }

    /// Whether it was the homeserver of `own` alone that dated the event, by its own clock:
    ///
    /// - what this very device sent, which the homeserver tells it with the transaction it was
    ///   sent under. A homeserver takes no other time for that than its own (both lab servers
    ///   pass over one that is asked for);
    /// - the user's own membership of a room `made_there`, on that same homeserver: no other
    ///   had a hand in it. Every room says so at the start of a sync, so that it is there for
    ///   somebody who only reads too.
    fn is_vouched_for(&self, own: &UserId, made_there: bool) -> bool {
        self.sender == own
            && (self.unsigned.transaction_id.is_some()
                || (made_there
                    && self.kind == "m.room.member"
                    && self.state_key.as_deref() == Some(own.as_str())))
    }
}

/// What time it was at the homeserver as it answered with `update` of `room`, by what in it is
/// vouched for ([`Stamped::is_vouched_for`]).
fn vouched_for(room: &Room, update: &JoinedRoomUpdate) -> Option<i64> {
    let own = room.own_user_id();
    let made_there = room
        .creators()
        .and_then(|creators| Some(creators.first()?.server_name() == own.server_name()))
        .unwrap_or(false);
    vouched_in(update, own, made_there)
}

fn vouched_in(update: &JoinedRoomUpdate, own: &UserId, made_there: bool) -> Option<i64> {
    let (State::Before(state) | State::After(state)) = &update.state;
    let came = &update.timeline.events;
    state
        .iter()
        .filter_map(Stamped::read)
        .chain(came.iter().filter_map(|event| Stamped::read(event.raw())))
        .filter(|stamped| stamped.is_vouched_for(own, made_there))
        .filter_map(|stamped| stamped.answered_at())
        .max()
}

/// The clock of each device signed in in this process, for as long as its [`App`] is there.
static CLOCKS: Mutex<BTreeMap<(OwnedUserId, OwnedDeviceId), Weak<Clock>>> =
    Mutex::new(BTreeMap::new());

fn clocks() -> MutexGuard<'static, BTreeMap<(OwnedUserId, OwnedDeviceId), Weak<Clock>>> {
    CLOCKS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The clock of the device that `client` is. Where no [`App`] of it is there (a process woken
/// for one message), one that has learned nothing.
pub(crate) fn of(client: &Client) -> Arc<Clock> {
    client
        .session_meta()
        .and_then(|meta| {
            clocks()
                .get(&(meta.user_id.clone(), meta.device_id.clone()))
                .and_then(Weak::upgrade)
        })
        .unwrap_or_default()
}

/// How far the clock that `event` was dated by is ahead of this device's, as it says itself,
/// having just come: for a process that learns nothing of the homeserver's (`ring_end.rs`).
pub(crate) fn ahead_by(event: &serde_json::Value) -> Ahead {
    Stamped::deserialize(event)
        .ok()
        .and_then(|stamped| Clock::default().said_by(&stamped))
        .unwrap_or_default()
}

/// The clock of an [`App`], which learns for as long as this is kept.
pub(crate) struct Learning {
    clock: Arc<Clock>,
    _learning: Subscription,
}

impl Learning {
    /// Before the first sync, so that its answers tell.
    pub(crate) fn begin(client: &Client) -> Self {
        let clock = Arc::<Clock>::default();
        if let Some(meta) = client.session_meta() {
            let mut clocks = clocks();
            clocks.retain(|_, clock| clock.strong_count() > 0);
            clocks.insert(
                (meta.user_id.clone(), meta.device_id.clone()),
                Arc::downgrade(&clock),
            );
        }
        let mut updates = client.subscribe_to_all_room_updates();
        let learning = Subscription::spawn({
            let (client, clock) = (client.clone(), clock.clone());
            async move {
                loop {
                    match updates.recv().await {
                        Ok(updates) => clock.take(&client, &updates),
                        Err(RecvError::Lagged(_)) => {}
                        Err(RecvError::Closed) => return,
                    }
                }
            }
        });
        Self {
            clock,
            _learning: learning,
        }
    }

    pub(crate) fn clock(&self) -> &Arc<Clock> {
        &self.clock
    }
}

impl App {
    pub(crate) fn clock(&self) -> &Arc<Clock> {
        self.clock.clock()
    }

    /// Puts this device's clock `ms` milliseconds ahead of what it is, or behind (negative), for
    /// what compares it with the homeserver's: for tests, which cannot set the clock of one
    /// device in a process with others. (The SDK's own clock and vermiculatum's stay right.)
    #[doc(hidden)]
    pub fn put_clock_wrong(&self, ms: i64) {
        self.clock().wrong_by.store(ms, Ordering::Relaxed);
    }

    /// For the tests: by how much this device's clock is taken to be behind the homeserver's,
    /// in milliseconds; 0 where it does as it is.
    #[doc(hidden)]
    pub fn clock_behind_by(&self) -> i64 {
        self.clock().ahead().0
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::{
        deserialized_responses::TimelineEvent,
        ruma::{events::AnySyncTimelineEvent, user_id},
    };
    use serde_json::{Value, json};

    use super::*;

    /// This device's clock at the start of a test, in milliseconds since 1970.
    const START: i64 = 1_798_329_600_000;

    /// `after` milliseconds later, by a clock that was not set meanwhile.
    fn later(after: i64) -> Reading {
        Reading {
            here: START + after,
            passed: 5_000 + after,
        }
    }

    /// The clocks at a moment, and an answer that says the homeserver's is `ahead`.
    fn takes(learned: &mut Learned, now: Reading, ahead: i64) -> Option<Ahead> {
        learned.take(now.here + ahead, now);
        learned.look(now)
    }

    #[test]
    fn a_difference_is_gone_by_from_two_seconds_on() {
        for (said, gone_by) in [
            (0, 0),
            (1_999, 0),
            (-1_999, 0),
            (2_000, 2_000),
            (12_800, 12_800),
        ] {
            let mut learned = Learned::default();
            assert_eq!(learned.look(later(0)), None, "nothing is known yet");
            assert_eq!(takes(&mut learned, later(1), said), Some(Ahead(gone_by)));
        }
        let ahead = Ahead(12_800);
        assert_eq!((ahead.ours(20_000), ahead.theirs(20_000)), (7_200, 32_800));
        let behind = Ahead(-60_000);
        assert_eq!(behind.ours(20_000), 80_000);
        assert_eq!(behind.theirs(20_000), 0, "never before 1970");
        assert_eq!(
            Ahead::of(i64::MIN).ours(1),
            u64::try_from(i64::MAX).unwrap() + 1
        );
    }

    #[test]
    fn of_the_last_answers_the_quickest_counts() {
        let mut learned = Learned::default();
        // Under way for three seconds, then for none, then for one and a half.
        assert_eq!(takes(&mut learned, later(1), 9_800), Some(Ahead(9_800)));
        assert_eq!(takes(&mut learned, later(2), 12_800), Some(Ahead(12_800)));
        assert_eq!(takes(&mut learned, later(3), 11_300), Some(Ahead(12_800)));
        // One that says hardly more changes nothing: what is over when is not told anew.
        assert_eq!(takes(&mut learned, later(4), 13_100), Some(Ahead(12_800)));
        // After more than are remembered, what they say is all that counts.
        for n in 5..=9 {
            takes(&mut learned, later(n), 6_000);
        }
        assert_eq!(learned.look(later(10)), Some(Ahead(6_000)));
    }

    #[test]
    fn one_answer_long_under_way_does_not_put_a_right_clock_ahead() {
        let mut learned = Learned::default();
        assert_eq!(takes(&mut learned, later(1), -12_000), None);
        assert_eq!(takes(&mut learned, later(2), -20), Some(Ahead(0)));
        // Nor a few in a row, after that; and a clock that is ahead by so much does show.
        let mut learned = Learned::default();
        for n in 1..=4 {
            assert_eq!(takes(&mut learned, later(n), -12_000 - n), None);
        }
        let now = takes(&mut learned, later(5), -12_050);
        assert_eq!(now, Some(Ahead(-12_001)));
        // Ahead by more than an answer takes, a second one is enough: the first may have come
        // just before the device was put to sleep.
        let mut learned = Learned::default();
        assert_eq!(takes(&mut learned, later(1), -60_002), None);
        assert_eq!(takes(&mut learned, later(2), -60_020), Some(Ahead(-60_002)));
        let mut learned = Learned::default();
        assert_eq!(takes(&mut learned, later(1), -300_000), None);
        assert_eq!(takes(&mut learned, later(2), -30), Some(Ahead(0)));
    }

    #[test]
    fn what_was_learned_is_forgotten_when_the_clock_is_set() {
        for set_by in [12_800, -40_000, 3_600_000] {
            let mut learned = Learned::default();
            takes(&mut learned, later(1), 12_800);
            // Hours later it still holds.
            let hours = 7 * 3_600_000;
            assert_eq!(learned.look(later(hours)), Some(Ahead(12_800)));
            let mut set = later(hours + 10);
            set.here += set_by;
            assert_eq!(learned.look(set), None, "set by {set_by} ms");
            // And what comes then counts as the first.
            assert_eq!(takes(&mut learned, set, 3), Some(Ahead(0)));
        }
        // Not when it is put a little right, as a device does all the time.
        let mut learned = Learned::default();
        takes(&mut learned, later(1), 12_800);
        let mut set = later(2);
        set.here += 1_500;
        assert_eq!(learned.look(set), Some(Ahead(12_800)));
    }

    #[test]
    fn a_browser_that_slept_did_not_have_its_clock_set() {
        // Where the time that passes stands still asleep, a clock that went on says no more
        // than that; unless it made up for what it was behind.
        assert!(!was_set(3_600_000, 12_800, true));
        assert!(!was_set(3_600_000, -60_000, true));
        assert!(was_set(12_300, 12_800, true));
        assert!(was_set(-60_000, -60_000, true));
        // (One that was right may have been put wrong: that is learned anew at once.)
        assert!(was_set(3_600_000, 0, true));
        // Where that time goes on, it was set.
        assert!(was_set(3_600_000, 12_800, false));
        assert!(!was_set(1_999, 12_800, false));
    }

    /// An event of `sender` as an answer has it that was made when it was `there`, sent `age`
    /// ago; with what is in `more` besides.
    fn event(sender: &str, there: i64, age: i64, more: &Value) -> Value {
        let mut event = json!({
            "type": "m.room.message", "event_id": "$event", "sender": sender,
            "origin_server_ts": there - age, "content": {}, "unsigned": { "age": age },
        });
        for (key, value) in more.as_object().unwrap() {
            event[key] = value.clone();
        }
        event
    }

    fn raw(event: &Value) -> Raw<AnySyncTimelineEvent> {
        Raw::new(event).unwrap().cast_unchecked()
    }

    fn update(timeline: &[Value], state: &[Value]) -> JoinedRoomUpdate {
        let mut update = JoinedRoomUpdate::default();
        for event in timeline {
            let event = TimelineEvent::from_plaintext(raw(event));
            update.timeline.events.push(event);
        }
        let state = state.iter().map(|event| Raw::new(event).unwrap());
        update.state = State::Before(state.map(Raw::cast_unchecked).collect());
        update
    }

    #[test]
    fn only_what_this_account_did_through_its_own_homeserver_is_learned_from() {
        let own = user_id!("@me:home.example");
        let sent_here = json!({ "unsigned": { "age": 40, "transaction_id": "t1" } });
        let hour = 3_600_000;
        let member = |user: &str| json!({ "type": "m.room.member", "state_key": user });
        // What this device sent.
        let mine = event(own.as_str(), START, 40, &sent_here);
        assert_eq!(
            vouched_in(&update(std::slice::from_ref(&mine), &[]), own, false),
            Some(START)
        );
        // Nobody else's word moves it: not that of a user of another homeserver, nor of one of
        // the same (an application service there may date what it sends as it likes), nor what
        // the user sent from elsewhere, nor a transaction somebody else's event claims.
        let others = [
            event("@far:away.example", START + hour, 40, &json!({})),
            event("@far:away.example", START + hour, 40, &sent_here),
            event(
                "@far:away.example",
                START + hour,
                40,
                &member("@far:away.example"),
            ),
            event("@far:away.example", START + hour, 40, &member(own.as_str())),
            event("@bridged:home.example", START - hour, 40, &json!({})),
            event(
                "@bridged:home.example",
                START + hour,
                40,
                &member(own.as_str()),
            ),
            event(own.as_str(), START + hour, 40, &json!({})),
            event(own.as_str(), START + hour, 40, &member("@far:away.example")),
        ];
        assert_eq!(vouched_in(&update(&others, &others), own, true), None);
        let mut with_mine = others.to_vec();
        with_mine.push(mine);
        assert_eq!(
            vouched_in(&update(&with_mine, &others), own, true),
            Some(START)
        );
        // The user's own membership does, of years ago too, in a room that was made there; not
        // of one made elsewhere, whose homeserver had a hand in it.
        let years = 9_000 * 24 * hour;
        let joined = [event(own.as_str(), START, years, &member(own.as_str()))];
        assert_eq!(vouched_in(&update(&[], &joined), own, true), Some(START));
        assert_eq!(vouched_in(&update(&joined, &[]), own, true), Some(START));
        assert_eq!(vouched_in(&update(&joined, &joined), own, false), None);
        // Without an age nothing is said.
        let mut silent = event(own.as_str(), START, 0, &member(own.as_str()));
        silent["unsigned"] = json!({});
        assert_eq!(vouched_in(&update(&[], &[silent]), own, true), None);
    }

    /// What a room says of who made it, as its homeservers hold it: until room version 11 its
    /// content names somebody besides the sender, and may name whom it likes.
    #[tokio::test]
    async fn a_room_was_made_by_who_sent_its_beginning_whomever_that_names() {
        use crate::timeline::cache_tests::{member, signed_in, sync};
        const HERE: &str = "@somebody:example.org";
        const FAR: &str = "@far:away.example";
        let (server, client) = signed_in("CREATORS").await;
        let mut updates = client.subscribe_to_all_room_updates();
        let mut rooms = serde_json::Map::new();
        for (id, version, sender, named) in [
            ("!there:example.org", "10", HERE, json!({ "creator": FAR })),
            ("!there11:example.org", "11", HERE, json!({})),
            ("!away:away.example", "10", FAR, json!({ "creator": HERE })),
            (
                "!mine:away.example",
                "10",
                FAR,
                json!({ "creator": "@me:example.org" }),
            ),
            (
                "!away11:away.example",
                "11",
                FAR,
                json!({ "creator": HERE }),
            ),
            (
                "!away12",
                "12",
                FAR,
                json!({ "additional_creators": [HERE] }),
            ),
            ("!unsaid:example.org", "", HERE, json!({})),
        ] {
            let mut joined = member("@me:example.org", "Me");
            joined["origin_server_ts"] = json!(START - 40);
            joined["unsigned"] = json!({ "age": 40 });
            let mut state = vec![joined];
            // (One of which that did not come.)
            if !version.is_empty() {
                let mut begun = json!({
                    "type": "m.room.create", "event_id": "$begun", "sender": sender,
                    "state_key": "", "origin_server_ts": 1_000, "content": named,
                });
                begun["content"]["room_version"] = json!(version);
                state.push(begun);
            }
            rooms.insert(id.to_owned(), json!({ "state": { "events": state } }));
        }
        let answer = json!({ "next_batch": "first", "rooms": { "join": rooms } });
        sync(&server, &client, answer).await;
        let update = updates.recv().await.unwrap();
        assert_eq!(update.joined.len(), 7);
        let vouching: Vec<&str> = update
            .joined
            .iter()
            .filter(|(id, update)| {
                let said = vouched_for(&client.get_room(id).unwrap(), update);
                assert!(said.is_none_or(|said| said == START));
                said.is_some()
            })
            .map(|(id, _)| id.as_str())
            .collect();
        assert_eq!(vouching, ["!there11:example.org", "!there:example.org"]);
    }

    /// The right time, as the homeserver has it.
    fn there() -> i64 {
        i64::try_from(now_ms()).unwrap()
    }

    fn learns(clock: &Clock, there: i64) {
        clock.learned().take(there, clock.read());
    }

    #[test]
    fn an_event_that_just_came_is_dated_by_what_it_says() {
        for ms in [60_000, -15_000] {
            let clock = Clock::wrong_by(ms);
            let just_sent = raw(&event("@far:away.example", there(), 200, &json!({})));
            let dated = clock.by(&just_sent);
            assert!(dated.now().abs_diff(now_ms()) < 1_000, "{ms} ms off");
            assert!(dated.ours(now_ms()).abs_diff(clock.here()) < 1_000);
            // (Which teaches nothing about anything else.)
            assert_eq!(clock.ahead(), Ahead(0));
        }
        // With a clock that is right nothing is any different; nor without an age.
        let dated = Clock::default().by(&raw(&event("@a:b", there(), 200, &json!({}))));
        assert_eq!((dated.now(), dated.ours(7)), (dated.here, 7));
        let silent = json!({ "unsigned": {} });
        let dated = Clock::wrong_by(60_000).by(&raw(&event("@a:b", there(), 200, &silent)));
        assert_eq!((dated.now(), dated.ours(7)), (dated.here, 7));
    }

    #[test]
    fn an_event_that_lay_waiting_does_not_make_a_right_clock_wrong() {
        // The device was put to sleep for a minute between the answer and its reading.
        let waited = raw(&event("@a:b", there() - 60_000, 200, &json!({})));
        let clock = Clock::default();
        learns(&clock, there());
        let dated = clock.by(&waited);
        assert_eq!(dated.now(), dated.here);
        // One whose sender's homeserver is ahead still goes by its own.
        let ahead = raw(&event("@a:b", there() + 60_000, 200, &json!({})));
        let dated = clock.by(&ahead);
        assert!(dated.now().abs_diff(dated.here + 60_000) < 1_000);
    }

    #[test]
    fn an_event_read_late_is_dated_by_what_it_said_as_it_came() {
        let clock = Clock::wrong_by(60_000);
        let came = event("@far:away.example", there(), 200, &json!({}));
        clock.keep_unread(&raw(&came));
        // Later its age says nothing any more, whatever it is.
        let mut later = came.clone();
        later["unsigned"]["age"] = json!(-600_000);
        assert!(clock.by_late(&raw(&later)).now().abs_diff(now_ms()) < 1_000);
        // Another one goes by what was learned.
        later["event_id"] = json!("$another");
        let dated = clock.by_late(&raw(&later));
        assert_eq!(dated.now(), dated.here);
        for _ in 0..2 {
            learns(&clock, there());
        }
        assert!(clock.by_late(&raw(&later)).now().abs_diff(now_ms()) < 1_000);
        // No more are kept than are remembered.
        for n in 0..REMEMBERED + 5 {
            let more = json!({ "event_id": format!("$more{n}") });
            clock.keep_unread(&raw(&event("@a:b", there(), 200, &more)));
        }
        assert_eq!(clock.unread.lock().unwrap().len(), REMEMBERED);
    }

    #[test]
    fn a_moment_of_before_is_told_by_what_was_known_then_or_since() {
        let clock = Clock::wrong_by(-15_000);
        let then = clock.moment();
        assert_eq!(clock.theirs(then), then.here, "nothing is known yet");
        learns(&clock, there());
        assert!(clock.theirs(then).abs_diff(now_ms()) < 1_000);
        // The clock is set right: what was a moment of before remains it.
        let known = clock.moment();
        clock.wrong_by.store(0, Ordering::Relaxed);
        assert_eq!(clock.known(), None);
        assert!(clock.theirs(known).abs_diff(now_ms()) < 1_000);
    }
}
