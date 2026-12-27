//! What became of a call, on the word in the conversation that started it: "Oele started a
//! call" while it goes on, with the way into it; "Call ended" and how long it lasted once it
//! is over; "No answer" or "Missed call" for a ring nobody answered.
//!
//! Matrix has no event that says a call is over. A call of a room (`MatrixRTC`) is over when
//! nobody is in it any more: when no device's membership of it is left, in the room's state
//! (MSC3401) or in a sticky event (MSC4354), taken back by a
//! leave or run out. Before, the word that started a call said so for ever, and nothing said
//! that it had stopped.
//!
//! So the memberships the device has of the room are put in order, each read as vermiculatum
//! reads them (as a call here is made, and as `rooms::in_call` and `ring_end` read them):
//! those among the room's events in memory, which are the timeline's, those of its state now,
//! and the sticky ones that count now. Each device's stay in the call runs from its join to
//! its leave; stays that overlap make one call, from its first join to its last leave. The
//! word of a call belongs to the call it falls in, or that starts within moments after it.
//!
//! A word of a call comes in two forms (`rings.rs`), as vermiculatum reads them: the first,
//! which says itself whether it rings, and the shape MSC4075 has now (`m.rtc.invite`, or that
//! shape under the older name), which rings in a conversation of two only. The latter is a
//! sticky event, and counts only as such (see [`Read::take`]); one that takes an invitation
//! back is no word (the SDK leaves it out of the timeline).
//!
//! Only the latest word of a call says how the call stands; a call may be told of more than
//! once, and the words before say no more than that it started. A call that is on, as the
//! room says (`rooms::in_call`, which the bar over the conversation goes by), is on; one that
//! the memberships end is over. A ring that nobody but the one who rang was in the call for
//! is unanswered, and for whom it rang, missed.
//!
//! An open timeline holds what it found for its words of calls, and a task of its own looks
//! again whenever a membership of the room's call comes, goes or runs out, or something new
//! comes into the timeline; only when how a call stands changed is the timeline told, and
//! then only those items change.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use matrix_sdk::{
    Room,
    deserialized_responses::RawAnySyncOrStrippedState,
    ruma::{
        events::{AnySyncTimelineEvent, StateEventType},
        serde::Raw,
    },
    sleep::sleep,
};
use matrix_sdk_ui::{
    eyeball_im::Vector,
    timeline::{EventTimelineItem, TimelineItem as SdkItem, TimelineItemContent},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::{Notify, broadcast::error::RecvError};
use vermiculatum::{
    Slot,
    notification::{Invite, Kind, Received},
    room_state::{self, MemberEvent},
    sticky::{self, StickyEvent},
};

use crate::{
    Subscription, clock,
    ring_again::goes_on_from,
    rings,
    rooms::{in_call_as_read, sticky_memberships},
};

/// How the call that a word of a call started stands, as its item says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CallStanding {
    /// Nothing more than that it started: a later word of the same call says how it
    /// stands; or what became of it cannot be told here (a call of the older kind,
    /// `m.call.invite`, or a moment before its first membership has come).
    Started,
    /// The call is going on: the way into it is offered, as over the conversation.
    Ongoing,
    /// The call is over. How long it lasted, from the first join to the last leave, in
    /// milliseconds, where that is known: not where its memberships are not among what
    /// the device has of the room.
    Ended {
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        duration_ms: Option<u64>,
    },
    /// A ring that nobody answered, as the one who rang sees it ("No answer").
    Unanswered,
    /// A ring that nobody answered, as the one it rang for sees it ("Missed call").
    Missed,
}

/// For how long after a word of a call the first membership of the call it started may
/// come: one may come a moment after the word, and the two need not come together.
const JOIN_SLACK_MS: u64 = 10_000;

/// How long a look waits after it was stirred, for what came with that to settle: a
/// membership taken back stands in the room's state before its event is among the room's
/// events, and the timeline is stirred again when it is.
const SETTLE: Duration = Duration::from_millis(250);

/// The longest wait at once for a membership to run out. How long one holds is for its
/// sender to say, and a browser's timer of more than 24 days goes off at once.
const LONGEST_WAIT: Duration = Duration::from_hours(24);

/// Where a call that the memberships say is on is not on by the room's word: how soon it
/// is looked at again, while its last membership is this recent (a leave can come just
/// after its being out of the call is told).
const AGAIN_AFTER_MS: u64 = 2_000;
const AGAIN_WHILE_MS: u64 = 30_000;

/// The words of calls among an open timeline's items, how each call stands, and the task
/// that keeps that up to date. (Part of what the timeline knows: `timeline::Known`.)
#[derive(Default)]
pub(crate) struct CallItems {
    shared: Arc<Shared>,
    /// The words of calls among the items when they were last looked at: a new one is
    /// looked at at once, so that it shows how its call stands from the start.
    seen: HashSet<String>,
    /// The latest item then, and how many there were: whether anything came since.
    latest: Option<(String, usize)>,
    /// Looks again whenever a membership of the room's call changes; there while the
    /// timeline holds a word of a call.
    watching: Option<Subscription>,
    /// Whether the room is a conversation of two (`rings::in_two`), as last learnt: where it
    /// is not, an `m.rtc.invite` did not ring (see [`CallItems::standing`]).
    in_two: bool,
}

#[derive(Default)]
struct Shared {
    standings: Mutex<Standings>,
    /// Told when how a call stands changed: the timeline shows it.
    changed: Notify,
    /// Told when the timeline got something new: the task looks again.
    stirred: Notify,
}

/// How each call that the room's events in memory tell of stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Standings {
    /// By the event ID of each word of a call.
    of: HashMap<String, CallStanding>,
    /// Whether this was looked at at all.
    looked: bool,
    /// Whether anyone is in the room's call now, as the room says.
    on_now: bool,
}

impl CallItems {
    /// Takes in a timeline's items: the words of calls among them are looked at, at once
    /// where one is new, and are kept up to date from then on.
    pub(crate) async fn learn(&mut self, room: &Room, items: &Vector<Arc<SdkItem>>) {
        self.in_two = rings::in_two(room);
        let words: HashSet<String> = items
            .iter()
            .filter_map(|item| item.as_event())
            .filter(|event| matches!(event.content(), TimelineItemContent::RtcNotification { .. }))
            .filter_map(|event| event.event_id().map(ToString::to_string))
            .collect();
        let latest = items
            .last()
            .map(|item| (item.unique_id().0.clone(), items.len()));
        if words.is_empty() {
            self.watching = None;
            self.seen.clear();
            self.latest = latest;
            return;
        }
        if !words.is_subset(&self.seen) {
            if let Some((found, _)) = look(room).await {
                *self
                    .shared
                    .standings
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = found;
            }
        } else if latest != self.latest {
            // Something came: a membership in the room's state is among it, maybe.
            self.shared.stirred.notify_one();
        }
        self.seen = words;
        self.latest = latest;
        if self.watching.is_none() {
            self.watching = Some(Subscription::spawn(watch(
                room.clone(),
                self.shared.clone(),
            )));
        }
    }

    /// How the call in the timeline stands. Legacy call invitations have no RTC memberships.
    pub(crate) fn standing(&self, event: &EventTimelineItem) -> CallStanding {
        if !matches!(event.content(), TimelineItemContent::RtcNotification { .. }) {
            return CallStanding::Started;
        }
        let Some(event_id) = event.event_id() else {
            return CallStanding::Started;
        };
        let standings = self
            .shared
            .standings
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(found) = standings.of.get(event_id.as_str()) {
            return self.as_rung(event, *found);
        }
        // One that is not among the room's events in memory (in a part of the room opened
        // around an older event): over, unless a call is going on, which it may have started.
        if standings.looked && !standings.on_now {
            CallStanding::Ended { duration_ms: None }
        } else {
            CallStanding::Started
        }
    }

    /// How the call of `event` stands, `found` as read: an invitation of the newer shape, read
    /// as a ring (see [`Read::take`]), only told of the call where the room is no conversation
    /// of two, and its call is over unanswered rather than missed. (How long the one who called
    /// was in it alone is not said then.)
    fn as_rung(&self, event: &EventTimelineItem, found: CallStanding) -> CallStanding {
        let invite = event.original_json().is_some_and(rings::is_invitation);
        match found {
            CallStanding::Missed | CallStanding::Unanswered if invite && !self.in_two => {
                CallStanding::Ended { duration_ms: None }
            }
            found => found,
        }
    }

    /// What tells the timeline that how a call stands changed.
    pub(crate) fn changes(&self) -> CallChanges {
        CallChanges(self.shared.clone())
    }
}

/// Tells an open timeline that how one of its calls stands changed (`CallItems::changes`).
pub(crate) struct CallChanges(Arc<Shared>);

impl CallChanges {
    /// Returns when how a call stands changed since this last returned.
    pub(crate) async fn changed(&self) {
        self.0.changed.notified().await;
    }
}

/// Looks again at how the room's calls stand whenever a membership of its call comes, goes
/// or runs out, or the timeline got something new; tells the timeline when that changed.
async fn watch(room: Room, shared: Arc<Shared>) {
    let clock = clock::of(&room.client());
    let mut info = room.subscribe_info();
    let mut sticky = room.sticky_events().subscribe();
    let mut hearing_sticky = true;
    let mut next: Option<u64> = None;
    // (Looked at once to begin with: for when something changes by itself.)
    let mut first = true;
    loop {
        let wait =
            next.map(|at| Duration::from_millis(at.saturating_sub(clock.now())).min(LONGEST_WAIT));
        if !std::mem::take(&mut first) {
            tokio::select! {
                Some(_) = info.next() => {}
                heard = sticky.recv(), if hearing_sticky => match heard {
                    Ok(update) => {
                        let calls = update
                            .added
                            .iter()
                            .chain(&update.updated)
                            .map(|event| &event.key)
                            .chain(update.removed.iter().map(|removal| &removal.key))
                            .any(|key| {
                                let kind = key.event_type.to_string();
                                kind == sticky::EVENT_TYPE || kind == sticky::STABLE_EVENT_TYPE
                            });
                        if !calls {
                            continue;
                        }
                    }
                    // Missed some: one of them may have been.
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => hearing_sticky = false,
                },
                () = shared.stirred.notified() => {}
                () = sleep(wait.unwrap_or_default()), if wait.is_some() => {}
            }
        }
        sleep(SETTLE).await;
        let Some((found, again)) = look(&room).await else {
            // (The stores are closed for a pause: looked at again after the resume, which
            // the room's information tells.)
            next = None;
            continue;
        };
        next = again;
        let mut standings = shared
            .standings
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if *standings != found {
            *standings = found;
            drop(standings);
            shared.changed.notify_one();
        }
    }
}

/// How the calls of the room stand that its events in memory tell of, and when to look
/// again (milliseconds since 1970, by the homeserver's clock, which all of this goes by)
/// where something will change by itself. `None` where the room cannot be read (the stores are
/// closed for a pause).
async fn look(room: &Room) -> Option<(Standings, Option<u64>)> {
    let now = clock::of(&room.client()).now();
    let on_now = !in_call_as_read(room).await?.is_empty();
    // (The SDK keeps what the server said it offers. Where that cannot be told, sticky events
    // are taken to be kept, as they were before this was asked.)
    let sticky_events = crate::call_answer::server_versions(&room.client())
        .await
        .map_or(true, |versions| {
            crate::call_answer::has_sticky_events(&versions)
        });
    let mut read = Read {
        sticky_events_kept: sticky_events,
        ..Read::default()
    };
    let (cache, _handles) = crate::rooms::event_cache(room).await.ok()?;
    cache
        .rfind_map_event_in_memory_by(|event| {
            read.take(event.raw());
            None::<()>
        })
        .await
        .ok()?;
    // What counts now, which replaces what the events in memory said of the same event:
    // the room's state, and the sticky memberships the SDK keeps.
    for state in room
        .get_state_events(StateEventType::from(room_state::EVENT_TYPE))
        .await
        .ok()?
    {
        if let RawAnySyncOrStrippedState::Sync(raw) = state
            && let Ok(event) = raw.deserialize_as_unchecked::<Full>()
        {
            read.state(event);
        }
    }
    for event in sticky_memberships(room, now) {
        read.sticky(&event);
    }
    let own = room.own_user_id().as_str();
    let (of, again) = standings(read, own, on_now, now);
    Some((
        Standings {
            of,
            looked: true,
            on_now,
        },
        again,
    ))
}

/// What is read of an event to know what it is.
#[derive(Deserialize)]
struct Head {
    #[serde(rename = "type")]
    kind: String,
    origin_server_ts: u64,
}

/// What is read of an event that is a membership of a call or a word of one.
#[derive(Deserialize)]
struct Full {
    event_id: String,
    sender: String,
    origin_server_ts: u64,
    #[serde(default)]
    state_key: Option<String>,
    #[serde(default)]
    content: Value,
    #[serde(default, alias = "msc4354_sticky")]
    sticky: Option<StickyFor>,
}

#[derive(Deserialize)]
struct StickyFor {
    duration_ms: u64,
}

/// A device's membership of the room's call, as one event says it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Said {
    event_id: String,
    at: u64,
    /// Whose membership it is: of a state key in the room's state, or of a sticky key.
    key: (bool, String, String),
    user: String,
    /// In the call, since when and until when it runs out; or not (a leave).
    joined: Option<(u64, u64)>,
}

/// A word of a call.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Word {
    event_id: String,
    at: u64,
    sender: String,
    /// Whether it rings, as a phone does, rather than tells.
    ring: bool,
    /// Whom it is for: the room, or these users.
    room: bool,
    users: Vec<String>,
    /// The ring it goes on from, where it rings again for the same call (`ring_again.rs`).
    goes_on_from: Option<String>,
}

/// What was read of the room: its memberships of the room's call by event ID, its words of
/// calls, and when its oldest event in memory was sent.
#[derive(Debug)]
struct Read {
    said: HashMap<String, Said>,
    words: Vec<Word>,
    oldest: Option<u64>,
    /// Whether the homeserver keeps sticky events (MSC4354): where it does not, a membership
    /// in a sticky event's form that comes without its `sticky` field is an ordinary event.
    sticky_events_kept: bool,
}

impl Default for Read {
    fn default() -> Self {
        Self {
            said: HashMap::new(),
            words: Vec::new(),
            oldest: None,
            sticky_events_kept: true,
        }
    }
}

impl Read {
    /// Takes in an event among the room's events in memory.
    fn take(&mut self, raw: &Raw<AnySyncTimelineEvent>) {
        let Ok(head) = raw.deserialize_as_unchecked::<Head>() else {
            return;
        };
        self.oldest = Some(self.oldest.map_or(head.origin_server_ts, |oldest| {
            oldest.min(head.origin_server_ts)
        }));
        let kind = head.kind.as_str();
        let relevant = kind == room_state::EVENT_TYPE
            || kind == sticky::EVENT_TYPE
            || kind == sticky::STABLE_EVENT_TYPE
            || rings::is_word_of_a_call(kind);
        if !relevant {
            return;
        }
        let Ok(event) = raw.deserialize_as_unchecked::<Full>() else {
            return;
        };
        match kind {
            room_state::EVENT_TYPE => self.state(event),
            sticky::EVENT_TYPE | sticky::STABLE_EVENT_TYPE => {
                let Some(event_type) = sticky::EventType::of(kind) else {
                    return;
                };
                // One without its `sticky` field, where the homeserver keeps no sticky events,
                // is an ordinary event that puts nobody in the call (Synapse 1.166 advertises
                // the accepted format, `org.matrix.msc4143.stable`, with `org.matrix.msc4354`
                // false). Taken for sticky for up to an hour, a ring beside it said "call
                // ended" instead of missed, and that its call was going on while a later one
                // was. Where they are kept, such a one is still taken for sticky for as long as
                // one can be, unless the SDK's own reading of it, which replaces this one, says
                // less: it was taken for one that decrypting had stripped, though
                // matrix-sdk-crypto carries the field over from the encrypted envelope.
                let duration = match &event.sticky {
                    Some(sticky) => sticky.duration_ms,
                    None if !self.sticky_events_kept => return,
                    None => sticky::MAX_STICKY_MS,
                }
                .min(sticky::MAX_STICKY_MS);
                self.sticky(&StickyEvent {
                    sticky_until: event.origin_server_ts.saturating_add(duration),
                    event_id: event.event_id,
                    event_type,
                    sender: event.sender,
                    origin_server_ts: event.origin_server_ts,
                    sticky_duration_ms: duration,
                    content: event.content,
                });
            }
            _ => {
                let invite = match rings::received(kind, &event.content) {
                    Some(Received::Invite(invite)) => Some(invite),
                    // One of the first form that cannot be read still tells of a call, as its
                    // item does where the SDK reads it.
                    None if kind != rings::INVITE_TYPE => None,
                    // One that takes an invitation back is no word, nor an `m.rtc.invite` that
                    // cannot be read.
                    Some(Received::Withdrawn { .. }) | None => return,
                };
                let newer = invite.as_ref().is_some_and(rings::newer_shape);
                // The newer shape is a sticky event: one without its `sticky` field is an
                // ordinary event where the homeserver keeps none, which counts for nothing, as
                // a membership of that form above.
                if newer && event.sticky.is_none() && !self.sticky_events_kept {
                    return;
                }
                let mentions = invite
                    .as_ref()
                    .map_or_default(|invite| invite.notification().mentions.clone());
                self.words.push(Word {
                    // Whether the newer shape rang is the room's (`rings::in_two`), which is not
                    // known here: read as a ring, and told as a call that was only told of where
                    // the room is no conversation of two (`CallItems::standing`).
                    ring: newer || invite.as_ref().and_then(Invite::kind) == Some(Kind::Ring),
                    room: mentions.room,
                    users: mentions.user_ids,
                    goes_on_from: goes_on_from(&event.content).map(|id| id.to_string()),
                    event_id: event.event_id,
                    at: event.origin_server_ts,
                    sender: event.sender,
                });
            }
        }
    }

    /// Takes in a membership in the room's state, as vermiculatum reads it.
    fn state(&mut self, event: Full) {
        let Some(state_key) = event.state_key else {
            return;
        };
        let member = MemberEvent {
            event_id: event.event_id,
            sender: event.sender,
            origin_server_ts: event.origin_server_ts,
            content: event.content,
        };
        let slot = Slot::room_call();
        // (One that cannot be read is not in the call, as vermiculatum has it.)
        let joined = match room_state::Membership::from_event(&member) {
            Ok(Some(membership))
                if membership.content.application == slot.application
                    && membership.content.call_id == slot.id =>
            {
                Some((
                    membership.created_ts.min(member.origin_server_ts),
                    membership.expires_ts(),
                ))
            }
            _ => None,
        };
        self.said.insert(
            member.event_id.clone(),
            Said {
                at: member.origin_server_ts,
                key: (false, member.sender.clone(), state_key),
                user: member.sender,
                event_id: member.event_id,
                joined,
            },
        );
    }

    /// Takes in a membership in a sticky event, as vermiculatum reads it.
    fn sticky(&mut self, event: &StickyEvent) {
        let Some(key) = event.sticky_key() else {
            return;
        };
        let joined = match sticky::Membership::from_event(event) {
            sticky::Membership::Joined(content)
                if Slot::room_call().matches_slot_id(&content.slot_id) =>
            {
                Some((event.origin_server_ts, event.sticky_until))
            }
            _ => None,
        };
        self.said.insert(
            event.event_id.clone(),
            Said {
                event_id: event.event_id.clone(),
                at: event.origin_server_ts,
                key: (true, event.sender.clone(), key.to_owned()),
                user: event.sender.clone(),
                joined,
            },
        );
    }
}

/// One device's time in the call: from its join until its leave, or until now.
#[derive(Debug)]
struct Stay {
    user: String,
    from: u64,
    /// Whether its join is known: not where its leave is all that is in memory.
    known: bool,
    /// When its membership runs out, unless it is renewed or taken back before.
    until: u64,
    left: Option<u64>,
}

/// One call: the time from its first join to its last leave, in which someone was in it
/// all along.
#[derive(Debug)]
struct Call {
    from: u64,
    /// Whether its first join is known.
    known: bool,
    /// When the last one left; `None` while someone is in it.
    to: Option<u64>,
    users: BTreeSet<String>,
}

/// How each call stands that the words of `read` started, for the user `own`, with
/// `on_now` whether the room says someone is in its call now; and when to look again.
fn standings(
    read: Read,
    own: &str,
    on_now: bool,
    now: u64,
) -> (HashMap<String, CallStanding>, Option<u64>) {
    let mut again: Option<u64> = None;
    let mut look_at = |at: u64| again = Some(again.map_or(at, |again| again.min(at)));
    let newest = read.said.values().map(|said| said.at).max();
    let calls = calls(read.said, read.oldest, now, &mut look_at);
    let mut words = read.words;
    words.sort_by(|a, b| (a.at, &a.event_id).cmp(&(b.at, &b.event_id)));
    // The call each word belongs to: the one it falls in, or else one that starts moments
    // after it.
    let belongs: Vec<Option<usize>> = words
        .iter()
        .map(|word| {
            calls
                .iter()
                .position(|call| call.from <= word.at && call.to.is_none_or(|to| word.at <= to))
                .or_else(|| {
                    calls.iter().position(|call| {
                        word.at < call.from && call.from <= word.at + JOIN_SLACK_MS
                    })
                })
        })
        .collect();
    let any_on = calls.iter().any(|call| call.to.is_none());
    // On by its memberships and not by the room's word: its leave may come just after.
    if any_on && !on_now && newest.is_some_and(|newest| now < newest + AGAIN_WHILE_MS) {
        look_at(now + AGAIN_AFTER_MS);
    }
    let mut of = HashMap::new();
    for (index, word) in words.iter().enumerate() {
        let standing = match belongs[index] {
            // A later word tells of the same call: it says so itself where the one who called was
            // gone from it for a moment,
            _ if words[index + 1..].iter().any(|later| {
                later.sender == word.sender && later.goes_on_from.as_ref() == Some(&word.event_id)
            }) =>
            {
                CallStanding::Started
            }
            // or it falls in the same call.
            Some(call) if belongs[index + 1..].contains(&Some(call)) => CallStanding::Started,
            Some(call) => match calls[call].to {
                None if on_now => CallStanding::Ongoing,
                // Still in it by its memberships, out of it by the room's word: over, though
                // when is not known (yet).
                None => CallStanding::Ended { duration_ms: None },
                Some(_)
                    if word.ring && calls[call].users.iter().all(|user| *user == word.sender) =>
                {
                    unanswered(word, own)
                }
                Some(to) => CallStanding::Ended {
                    duration_ms: calls[call]
                        .known
                        .then(|| to.saturating_sub(calls[call].from)),
                },
            },
            // Not in the call yet; or nothing of the call can be read, while one goes on.
            None if now < word.at + JOIN_SLACK_MS => {
                look_at(word.at + JOIN_SLACK_MS);
                CallStanding::Started
            }
            None if on_now && !any_on => CallStanding::Started,
            None if word.ring => unanswered(word, own),
            None => CallStanding::Ended { duration_ms: None },
        };
        of.insert(word.event_id.clone(), standing);
    }
    (of, again)
}

/// A ring that nobody answered: missed, for whom it rang.
fn unanswered(word: &Word, own: &str) -> CallStanding {
    if word.sender != own && (word.room || word.users.iter().any(|user| user == own)) {
        CallStanding::Missed
    } else {
        CallStanding::Unanswered
    }
}

/// The calls that the memberships `said` make, oldest first, given when the oldest event
/// in memory was sent; `look_at` is told when one of them changes by itself.
fn calls(
    said: HashMap<String, Said>,
    oldest: Option<u64>,
    now: u64,
    look_at: &mut impl FnMut(u64),
) -> Vec<Call> {
    let mut said: Vec<Said> = said.into_values().collect();
    said.sort_by(|a, b| (a.at, &a.event_id).cmp(&(b.at, &b.event_id)));
    let mut open: HashMap<(bool, String, String), Stay> = HashMap::new();
    let mut stays: Vec<Stay> = Vec::new();
    let mut known_keys = HashSet::new();
    for one in said {
        let first = known_keys.insert(one.key.clone());
        match one.joined {
            Some((since, until)) => {
                if let Some(stay) = open.get_mut(&one.key) {
                    if stay.until > one.at {
                        // Renewed, or said again.
                        stay.until = until;
                        if stay.known {
                            stay.from = stay.from.min(since);
                        }
                        continue;
                    }
                    // It ran out before this one came: a join anew.
                    if let Some(mut gone) = open.remove(&one.key) {
                        gone.left = Some(gone.until);
                        stays.push(gone);
                    }
                }
                open.insert(
                    one.key,
                    Stay {
                        user: one.user,
                        from: since,
                        known: true,
                        until,
                        left: None,
                    },
                );
            }
            None => match open.remove(&one.key) {
                Some(mut stay) => {
                    stay.left = Some(one.at.min(stay.until));
                    stays.push(stay);
                }
                // A leave of one whose join came before what is in memory: in the call
                // from before then.
                None if first && oldest.is_some_and(|oldest| oldest <= one.at) => {
                    stays.push(Stay {
                        user: one.user,
                        from: oldest.unwrap_or(one.at),
                        known: false,
                        until: u64::MAX,
                        left: Some(one.at),
                    });
                }
                None => {}
            },
        }
    }
    for (_, mut stay) in open {
        if stay.until <= now {
            stay.left = Some(stay.until);
        } else {
            look_at(stay.until);
        }
        stays.push(stay);
    }
    stays.sort_by_key(|stay| stay.from);
    let mut calls: Vec<Call> = Vec::new();
    for stay in stays {
        match calls.last_mut() {
            Some(call) if call.to.is_none_or(|to| stay.from <= to) => {
                call.to = call.to.zip(stay.left).map(|(a, b)| a.max(b));
                call.known &= stay.known;
                call.users.insert(stay.user);
            }
            _ => calls.push(Call {
                from: stay.from,
                known: stay.known,
                to: stay.left,
                users: BTreeSet::from([stay.user]),
            }),
        }
    }
    calls
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const ANN: &str = "@ann:example.org";
    const BO: &str = "@bo:example.org";
    /// When the calls of the tests are looked at.
    const NOW: u64 = 10_000_000;

    /// A membership in the room's state of `who`'s one device (`device`), sent at `at`: in
    /// the call, or out of it.
    fn state(read: &mut Read, who: &str, device: &str, at: u64, joined: bool) {
        let content = if joined {
            json!({
                "application": "m.call", "call_id": "", "scope": "m.room", "device_id": device,
                "expires": 3_600_000,
                "focus_active": { "type": "livekit", "focus_selection": "oldest_membership" },
                "foci_preferred": [],
            })
        } else {
            json!({})
        };
        read.state(Full {
            event_id: format!("${who}{device}{at}"),
            sender: who.to_owned(),
            origin_server_ts: at,
            state_key: Some(format!("_{who}_{device}")),
            content,
            sticky: None,
        });
    }

    /// A word of a call from `who` at `at`, ringing or telling, for everyone.
    fn word(read: &mut Read, who: &str, at: u64, ring: bool) -> String {
        let event_id = format!("$word{at}");
        read.words.push(Word {
            event_id: event_id.clone(),
            at,
            sender: who.to_owned(),
            ring,
            room: true,
            users: Vec::new(),
            goes_on_from: None,
        });
        event_id
    }

    /// How the call stands that the word `id` started, for `own`.
    fn standing_of(read: Read, own: &str, on_now: bool, id: &str) -> CallStanding {
        standings(read, own, on_now, NOW).0[id]
    }

    fn ended(ms: u64) -> CallStanding {
        CallStanding::Ended {
            duration_ms: Some(ms),
        }
    }

    #[test]
    fn a_call_over_says_how_long_it_lasted() {
        let mut read = Read {
            oldest: Some(999_000),
            ..Read::default()
        };
        state(&mut read, ANN, "D", 1_000_000, true);
        let id = word(&mut read, ANN, 1_000_050, false);
        state(&mut read, ANN, "D", 1_012_000, false);
        assert_eq!(standing_of(read, BO, false, &id), ended(12_000));
    }

    #[test]
    fn a_call_going_on_is_ongoing_and_only_its_latest_word_says_so() {
        let mut read = Read {
            oldest: Some(999_000),
            ..Read::default()
        };
        state(&mut read, ANN, "D", NOW - 9_000, true);
        let first = word(&mut read, ANN, NOW - 8_950, false);
        state(&mut read, BO, "D", NOW - 5_000, true);
        let second = word(&mut read, BO, NOW - 4_000, false);
        let (of, _) = standings(read, ANN, true, NOW);
        assert_eq!(of[&first], CallStanding::Started);
        assert_eq!(of[&second], CallStanding::Ongoing);
    }

    #[test]
    fn a_call_the_room_says_is_over_is_over_without_a_length() {
        let mut read = Read {
            oldest: Some(999_000),
            ..Read::default()
        };
        state(&mut read, ANN, "D", NOW - 5_000, true);
        let id = word(&mut read, ANN, NOW - 4_900, false);
        let (of, again) = standings(read, BO, false, NOW);
        assert_eq!(of[&id], CallStanding::Ended { duration_ms: None });
        // And looked at again soon: its leave may be on its way.
        assert_eq!(again, Some(NOW + AGAIN_AFTER_MS));
    }

    #[test]
    fn a_ring_nobody_answered_is_unanswered_and_missed() {
        let ring = |own: &str| {
            let mut read = Read {
                oldest: Some(999_000),
                ..Read::default()
            };
            state(&mut read, ANN, "D", 1_000_000, true);
            // (On two of her devices: still nobody but her.)
            state(&mut read, ANN, "E", 1_001_000, true);
            let id = word(&mut read, ANN, 1_000_020, true);
            state(&mut read, ANN, "D", 1_030_000, false);
            state(&mut read, ANN, "E", 1_030_000, false);
            standing_of(read, own, false, &id)
        };
        assert_eq!(ring(ANN), CallStanding::Unanswered);
        assert_eq!(ring(BO), CallStanding::Missed);
        // Rung for the whole room: missed by anyone else in it too.
        assert_eq!(ring("@cy:example.org"), CallStanding::Missed);
    }

    #[test]
    fn a_ring_that_goes_on_from_another_says_how_their_call_stands() {
        let mut read = Read {
            oldest: Some(999_000),
            ..Read::default()
        };
        state(&mut read, ANN, "D", 1_000_000, true);
        let first = word(&mut read, ANN, 1_000_020, true);
        // Her homeserver ended her membership; it is back, and she rings again.
        state(&mut read, ANN, "D", 1_020_000, false);
        state(&mut read, ANN, "D", 1_030_000, true);
        let again = word(&mut read, ANN, 1_030_500, true);
        read.words[1].goes_on_from = Some(first.clone());
        state(&mut read, ANN, "D", 1_050_000, false);
        let (of, _) = standings(read, BO, false, NOW);
        assert_eq!(of[&first], CallStanding::Started);
        assert_eq!(of[&again], CallStanding::Missed);
    }

    #[test]
    fn a_ring_for_someone_else_is_unanswered_for_the_rest() {
        let mut read = Read {
            oldest: Some(999_000),
            ..Read::default()
        };
        state(&mut read, ANN, "D", 1_000_000, true);
        let id = word(&mut read, ANN, 1_000_020, true);
        read.words[0].room = false;
        read.words[0].users = vec![BO.to_owned()];
        state(&mut read, ANN, "D", 1_030_000, false);
        let (of, _) = standings(read, "@cy:example.org", false, NOW);
        assert_eq!(of[&id], CallStanding::Unanswered);
    }

    #[test]
    fn a_ring_answered_says_how_long_the_call_lasted() {
        let mut read = Read {
            oldest: Some(999_000),
            ..Read::default()
        };
        state(&mut read, ANN, "D", 1_000_000, true);
        let id = word(&mut read, ANN, 1_000_020, true);
        state(&mut read, BO, "D", 1_004_000, true);
        state(&mut read, ANN, "D", 1_064_000, false);
        state(&mut read, BO, "D", 1_066_000, false);
        assert_eq!(standing_of(read, BO, false, &id), ended(66_000));
    }

    #[test]
    fn a_word_before_its_first_membership_waits_for_it() {
        // Just sent, nobody in the call yet: nothing more than that it started, for now.
        let mut read = Read::default();
        let id = word(&mut read, ANN, NOW - 1_000, true);
        let (of, again) = standings(read, BO, false, NOW);
        assert_eq!(of[&id], CallStanding::Started);
        assert_eq!(again, Some(NOW - 1_000 + JOIN_SLACK_MS));
        // The membership comes a moment after the word.
        let mut read = Read::default();
        let id = word(&mut read, ANN, NOW - 1_000, true);
        state(&mut read, ANN, "D", NOW - 900, true);
        assert_eq!(standing_of(read, BO, true, &id), CallStanding::Ongoing);
        // Nothing came of it.
        let mut read = Read::default();
        let id = word(&mut read, ANN, 1_000_000, true);
        assert_eq!(standing_of(read, BO, false, &id), CallStanding::Missed);
        // Nothing of the call can be read, and one goes on: no more than that it started.
        let mut read = Read::default();
        let id = word(&mut read, ANN, 1_000_000, true);
        assert_eq!(standing_of(read, BO, true, &id), CallStanding::Started);
    }

    #[test]
    fn a_leave_whose_join_is_not_in_memory_ends_a_call_of_unknown_length() {
        let mut read = Read {
            oldest: Some(1_000_000),
            ..Read::default()
        };
        let id = word(&mut read, ANN, 1_000_000, false);
        state(&mut read, ANN, "D", 1_020_000, false);
        assert_eq!(
            standing_of(read, BO, false, &id),
            CallStanding::Ended { duration_ms: None }
        );
    }

    #[test]
    fn a_membership_that_ran_out_ended_the_call_then() {
        let mut read = Read {
            oldest: Some(999_000),
            ..Read::default()
        };
        // In for an hour, and never taken back.
        state(&mut read, ANN, "D", 1_000_000, true);
        let id = word(&mut read, ANN, 1_000_050, false);
        assert_eq!(standing_of(read, BO, false, &id), ended(3_600_000));
    }

    #[test]
    fn two_calls_one_after_the_other_are_two() {
        let mut read = Read {
            oldest: Some(999_000),
            ..Read::default()
        };
        state(&mut read, ANN, "D", NOW - 900_000, true);
        let first = word(&mut read, ANN, NOW - 899_950, false);
        state(&mut read, ANN, "D", NOW - 890_000, false);
        state(&mut read, ANN, "D", NOW - 100_000, true);
        let second = word(&mut read, ANN, NOW - 99_950, false);
        let (of, _) = standings(read, BO, true, NOW);
        assert_eq!(of[&first], ended(10_000));
        assert_eq!(of[&second], CallStanding::Ongoing);
    }

    #[test]
    fn a_notification_at_hangup_does_not_offer_the_next_call() {
        let mut read = Read::default();
        state(&mut read, ANN, "D", NOW - 4_000, true);
        let id = word(&mut read, ANN, NOW - 3_000, false);
        state(&mut read, ANN, "D", NOW - 3_000, false);
        state(&mut read, BO, "D", NOW - 1_000, true);
        assert_eq!(standing_of(read, BO, true, &id), ended(1_000));
    }

    #[test]
    fn a_sticky_membership_is_read_and_its_leave_ends_it() {
        for slot_id in ["m.call#room", "m.call#ROOM"] {
            let mut read = Read {
                oldest: Some(999_000),
                ..Read::default()
            };
            let slot = Slot::room_call();
            let mut join = sticky::join_content(ANN, "D", "m1", &slot, &[], Some("audio"));
            join["slot_id"] = serde_json::json!(slot_id);
            let mut leave = sticky::leave_content(&slot, "m1");
            leave["slot_id"] = serde_json::json!(slot_id);
            read.sticky(&StickyEvent {
                event_id: "$join".to_owned(),
                event_type: sticky::EventType::Stable,
                sender: ANN.to_owned(),
                origin_server_ts: 1_000_000,
                sticky_duration_ms: 3_600_000,
                sticky_until: 4_600_000,
                content: join,
            });
            let id = word(&mut read, ANN, 1_000_050, false);
            read.sticky(&StickyEvent {
                event_id: "$leave".to_owned(),
                event_type: sticky::EventType::Stable,
                sender: ANN.to_owned(),
                origin_server_ts: 1_007_000,
                sticky_duration_ms: 3_600_000,
                sticky_until: 4_607_000,
                content: leave,
            });
            assert_eq!(standing_of(read, BO, false, &id), ended(7_000));
        }
    }

    #[test]
    fn a_membership_without_its_sticky_field_counts_only_where_sticky_events_are_kept() {
        let raw = |value: serde_json::Value| Raw::new(&value).unwrap().cast_unchecked();
        let slot = Slot::room_call();
        let membership = |sticky: Option<u64>| {
            let mut event = json!({
                "type": sticky::STABLE_EVENT_TYPE, "event_id": "$in", "sender": ANN,
                "origin_server_ts": 1_000_000,
                "content": sticky::join_content(ANN, "D", "m1", &slot, &[], Some("audio")),
            });
            if let Some(duration_ms) = sticky {
                event["sticky"] = json!({ "duration_ms": duration_ms });
            }
            raw(event)
        };
        let told = raw(json!({
            "type": "m.rtc.notification", "event_id": "$told", "sender": ANN,
            "origin_server_ts": 1_000_010, "content": {
                "m.mentions": { "room": true }, "notification_type": "notification",
                "sender_ts": 1_000_009, "lifetime": 30_000,
            },
        }));
        let read = |kept: bool, sticky: Option<u64>| {
            let mut read = Read {
                oldest: Some(999_000),
                sticky_events_kept: kept,
                ..Read::default()
            };
            read.take(&membership(sticky));
            read.take(&told);
            read
        };
        // Where sticky events are kept: in the call for as long as one can be, unless the
        // SDK's reading of it says less.
        assert_eq!(
            standing_of(read(true, None), BO, false, "$told"),
            ended(sticky::MAX_STICKY_MS)
        );
        // An ordinary event, where they are not: nobody was in the call.
        let ordinary = read(false, None);
        assert!(ordinary.said.is_empty());
        assert_eq!(
            standing_of(ordinary, BO, false, "$told"),
            CallStanding::Ended { duration_ms: None }
        );
        // One that says that it is sticky, as another server can make it, is.
        assert_eq!(
            standing_of(read(false, Some(60_000)), BO, false, "$told"),
            ended(60_000)
        );
    }

    #[test]
    fn a_ring_beside_an_ordinary_membership_is_no_part_of_a_later_call() {
        let raw = |value: serde_json::Value| Raw::new(&value).unwrap().cast_unchecked();
        let slot = Slot::room_call();
        // Ann joins in the accepted format and rings; Bo calls eleven seconds later, in the
        // room's state, and is in that call now.
        let read = |kept: bool| {
            let mut read = Read {
                oldest: Some(999_000),
                sticky_events_kept: kept,
                ..Read::default()
            };
            read.take(&raw(json!({
                "type": sticky::STABLE_EVENT_TYPE, "event_id": "$in", "sender": ANN,
                "origin_server_ts": NOW - 20_000,
                "content": sticky::join_content(ANN, "D", "m1", &slot, &[], Some("audio")),
            })));
            read.take(&raw(json!({
                "type": "m.rtc.notification", "event_id": "$ring", "sender": ANN,
                "origin_server_ts": NOW - 19_990, "content": {
                    "m.mentions": { "room": true }, "notification_type": "ring",
                    "sender_ts": NOW - 19_991, "lifetime": 30_000,
                },
            })));
            state(&mut read, BO, "D", NOW - 9_000, true);
            read
        };
        // Where sticky events are kept, Bo answered late: Ann is in it still.
        assert_eq!(
            standing_of(read(true), BO, true, "$ring"),
            CallStanding::Ongoing
        );
        // Where they are not, nobody was in the call it rang for (what the lab's Synapse
        // showed as going on, before its membership was read as an ordinary event).
        assert_eq!(
            standing_of(read(false), BO, true, "$ring"),
            CallStanding::Missed
        );
    }

    #[test]
    fn a_legacy_invite_does_not_follow_the_rooms_rtc_call() {
        let mut read = Read::default();
        read.take(
            &Raw::new(&json!({
                "type": "m.call.invite", "event_id": "$invite", "sender": ANN,
                "origin_server_ts": 1_000_000, "content": {},
            }))
            .unwrap()
            .cast_unchecked(),
        );
        assert_eq!(read.words, []);
    }

    #[test]
    fn events_of_a_call_are_read_from_their_json() {
        let mut read = Read::default();
        let raw = |value: serde_json::Value| Raw::new(&value).unwrap().cast_unchecked();
        read.take(&raw(json!({
            "type": "m.room.message", "event_id": "$m", "sender": ANN,
            "origin_server_ts": 900_000, "content": { "body": "hi", "msgtype": "m.text" },
        })));
        read.take(&raw(json!({
            "type": room_state::EVENT_TYPE, "event_id": "$in", "sender": ANN, "state_key": "_ann_D",
            "origin_server_ts": 1_000_000, "content": {
                "application": "m.call", "call_id": "", "scope": "m.room", "device_id": "D",
                "focus_active": { "type": "livekit" }, "foci_preferred": [],
            },
        })));
        read.take(&raw(json!({
            "type": vermiculatum::notification::EVENT_TYPE, "event_id": "$ring", "sender": ANN,
            "origin_server_ts": 1_000_010, "content": {
                "m.mentions": { "user_ids": [BO] }, "notification_type": "ring",
                "sender_ts": 1_000_009, "lifetime": 30_000,
            },
        })));
        read.take(&raw(json!({
            "type": room_state::EVENT_TYPE, "event_id": "$out", "sender": ANN, "state_key": "_ann_D",
            "origin_server_ts": 1_003_000, "content": {},
        })));
        assert_eq!(read.oldest, Some(900_000));
        assert_eq!(read.said.len(), 2);
        assert!(read.words[0].ring);
        assert_eq!(standing_of(read, BO, false, "$ring"), CallStanding::Missed);
    }

    /// MSC4075's `m.rtc.invite` is a word of a call where it is a sticky event: everywhere
    /// with its `sticky` field, and without it only where the homeserver keeps sticky events
    /// (as a membership of that form). One that takes an invitation back is no word.
    #[test]
    fn an_invitation_is_a_word_of_a_call_where_it_is_sticky() {
        let raw = |value: serde_json::Value| Raw::new(&value).unwrap().cast_unchecked();
        // Under the stable name, and in the same shape under the older one (MSC4075's unstable
        // name), which says nothing of ringing either.
        for kind in ["m.rtc.invite", vermiculatum::notification::EVENT_TYPE] {
            let invite = |sticky: bool| {
                let mut event = json!({
                    "type": kind, "event_id": "$invite", "sender": ANN,
                    "origin_server_ts": 1_000_010, "content": {
                        "slot_id": "m.call#ROOM", "sticky_key": "m.call#ROOM",
                        "m.mentions": { "user_ids": [BO] }, "sender_ts": 1_000_009,
                        "lifetime": 30_000,
                    },
                });
                if sticky {
                    event["sticky"] = json!({ "duration_ms": 120_000 });
                }
                raw(event)
            };
            let withdrawal = raw(json!({
                "type": kind, "event_id": "$back", "sender": ANN,
                "origin_server_ts": 1_000_020, "content": { "sticky_key": "m.call#ROOM" },
            }));
            for (kept, sticky, counted) in [
                (true, true, true),
                (true, false, true),
                (false, true, true),
                (false, false, false),
            ] {
                let mut read = Read {
                    sticky_events_kept: kept,
                    ..Read::default()
                };
                read.take(&invite(sticky));
                read.take(&withdrawal);
                let ids: Vec<&str> = read.words.iter().map(|w| w.event_id.as_str()).collect();
                let expected: &[&str] = if counted { &["$invite"] } else { &[] };
                assert_eq!(ids, expected, "{kind}: kept {kept}, sticky {sticky}");
            }
            // Read as a ring: nobody but the one who called was in its call, so it was missed.
            let mut read = Read {
                oldest: Some(999_000),
                ..Read::default()
            };
            state(&mut read, ANN, "D", 1_000_000, true);
            read.take(&invite(true));
            state(&mut read, ANN, "D", 1_003_000, false);
            assert_eq!(
                standing_of(read, BO, false, "$invite"),
                CallStanding::Missed,
                "{kind}"
            );
        }
    }
}
