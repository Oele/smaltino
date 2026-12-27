//! Being called: someone started a call in a room and asked for the others to be rung, as
//! a phone rings, or to be told, as of a message (MSC4075). Starting a call with such a
//! word of our own is in `calls.rs`.
//!
//! The word is an event in the room, which says for how long it holds. Here it becomes a
//! [`Ring`] that lasts until that time is up, the one who called has left the call, the
//! user is in it (on this device or another), or the interface takes it away.
//!
//! A ring that is declined is answered with an event of its own (MSC4310), which tells the
//! one who called, and the user's other devices, which stop ringing.
//!
//! The word comes in two forms. The first, `org.matrix.msc4075.rtc.notification`, is an
//! ordinary event that says itself whether it rings (`notification_type`); smaltino sends
//! it, and Element X rings only for it. Newer senders send it sticky, keyed on the call's
//! slot. The form MSC4075 has now, `m.rtc.invite`, says no such thing: it is a sticky event
//! (MSC4354) whose sticky key is the call's slot, and how it is shown is for the one who gets
//! it. Until MSC4075 is accepted, the older name is its unstable name, so the newer shape can
//! come under it too: content without `notification_type` is taken as an `m.rtc.invite`
//! whatever its name. vermiculatum reads both names and both shapes
//! (`notification::Received`), and the first form under `m.rtc.notification` as well, the
//! stable name an earlier MSC4075 gave it, which ruma sends it under. The newer shape rings in
//! a conversation of two (a room of at most two, as smaltino's own calls ring there:
//! `calls.rs`) and is told of elsewhere, as the MSC suggests. It is declined in its own form,
//! as vermiculatum makes it (`Invite::decline`: sticky as well, `m.rtc.decline`, or MSC4310's
//! name under the older one), and its sender can take it back: an invitation with nothing
//! but its sticky key (a withdrawal), or a redaction of it, which ends its ring as a missed
//! call. A sticky word of the first form can be taken back the same way. Where the
//! homeserver keeps no sticky events, an invitation of the newer shape that comes without
//! its `sticky` field is an ordinary event, in no client's map of sticky events and so never
//! active (MSC4075): it counts for nothing, as a membership of that form counts for nothing
//! there (`call_items.rs`).
//!
//! An invitation of the newer shape is active only while the room's state has its slot open
//! (an `m.rtc.slot` event, or MSC4143's unstable one, whose `status` is `open`: MSC4075), as
//! vermiculatum has it (`Invite::slot_allows`). Under the stable name the slot has to be
//! there; under the older name a slot the room has no event for counts as open, as the
//! reference client calls without one, and only a closed one stops it. A ring whose slot
//! closes is given up. The first form goes by the call's memberships alone, as before: a
//! call in the room's state (smaltino's, Element X's) is no call of a slot.

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use matrix_sdk::{
    Client, Room,
    config::RequestConfig,
    ruma::{
        EventId, MilliSecondsSinceUnixEpoch, OwnedEventId, OwnedRoomId, OwnedUserId, RoomId,
        TransactionId, UserId,
        events::{AnySyncTimelineEvent, rtc::decline::RtcDeclineEventContent},
        serde::Raw,
        time::Instant,
    },
    sleep::sleep,
};
use matrix_sdk_ui::room_list_service::State as ListState;
use serde::Serialize;
use tokio::sync::{broadcast, watch};
use vermiculatum::notification::{self, Invite, Kind, Received};

use crate::{
    App, Callback, Person, Result, Subscription,
    clock::{Clock, Dated},
    full_rooms::FullRooms,
    parental::Rules,
    read_late,
    redactions::Named,
    ring_again::goes_on_from,
    rooms::{in_call_as_read, membership_since},
};

/// A call the user is being rung for, or told of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Ring {
    pub room_id: String,
    /// Empty while the room has no name here (yet).
    pub room_name: String,
    /// `mxc://` URI.
    pub room_avatar: Option<String>,
    /// Who started the call.
    pub caller: Person,
    /// Whether to ring, as for a phone call; otherwise it is enough to say so once.
    pub rings: bool,
    /// Whether it rings for a video call, or for one to talk, as whoever calls says
    /// (`m.call.intent`); none where they do not say, as other apps may not. Answered, our own
    /// camera stays off all the same. (Smaltino before this said video of every call.)
    pub video: Option<bool>,
    /// When it stops by itself, by this device's clock, also where that is wrong
    /// (`clock.rs`): milliseconds since 1970.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub until: u64,
    /// The event that said so: tells one ring from the next in the same room.
    pub event_id: String,
    /// The event of the ring that this one goes on from, where the one who called was gone for
    /// a moment and rings again (`ring_again.rs`): the same call. If that ring was said to be a
    /// missed call, it is not any more: the apps take that back.
    pub goes_on_from: Option<String>,
}

/// What a call says of itself (`m.call.intent`) where its members mean to see each other, and
/// where they mean only to talk.
pub(crate) const VIDEO: &str = "video";
pub(crate) const AUDIO: &str = "audio";

/// The types of the word in its first form: unstable, and the stable name an earlier MSC4075
/// gave it, which ruma sends it under (vermiculatum reads it as the unstable one).
pub(crate) const EVENT_TYPES: [&str; 2] = [
    notification::EVENT_TYPE,
    notification::EARLIER_STABLE_EVENT_TYPE,
];

/// The type of the word in the form MSC4075 has now, a sticky event (see the top).
pub(crate) const INVITE_TYPE: &str = notification::STABLE_EVENT_TYPE;

/// The types of the answer that a ring is declined: MSC4310's unstable name, and the one
/// MSC4075 gives it (which declines an `m.rtc.invite`).
pub(crate) const DECLINE_TYPES: [&str; 2] = [
    notification::DECLINE_EVENT_TYPE,
    notification::STABLE_DECLINE_EVENT_TYPE,
];

/// Whether an event is the word that a call has started, in either form.
pub(crate) fn is_word_of_a_call(kind: &str) -> bool {
    EVENT_TYPES.contains(&kind) || kind == INVITE_TYPE
}

/// What the word of a call of type `kind` says, as vermiculatum reads it under any of its
/// names: an invitation, or one taken back. `None` for any other event, and for content that
/// is neither.
pub(crate) fn received(kind: &str, content: &serde_json::Value) -> Option<Received> {
    Received::parse(kind, content).ok()
}

/// What the word of a call in `raw` says (see [`received`]).
pub(crate) fn received_in(raw: &Raw<AnySyncTimelineEvent>) -> Option<Received> {
    let kind: String = raw.get_field("type").ok()??;
    if !is_word_of_a_call(&kind) {
        return None;
    }
    received(&kind, &raw.get_field("content").ok()??)
}

/// Whether an invitation has the shape MSC4075 has now: under its stable name, or without
/// `notification_type` under the older one (see the top). Whether it rings is then the room's.
pub(crate) fn newer_shape(invite: &Invite) -> bool {
    invite.is_stable() || invite.notification().notification_type.is_none()
}

/// Whether `raw` is an invitation of the newer shape (see [`newer_shape`]).
pub(crate) fn is_invitation(raw: &Raw<AnySyncTimelineEvent>) -> bool {
    matches!(received_in(raw), Some(Received::Invite(invite)) if newer_shape(&invite))
}

/// The event in `raw`, read as the SDK reads it; one that the SDK cannot read because it is an
/// invitation of the newer shape under the older name (ruma requires `notification_type`
/// there) is read as the `m.rtc.invite` it is (see the top).
pub(crate) fn readable(raw: &Raw<AnySyncTimelineEvent>) -> Option<AnySyncTimelineEvent> {
    if let Ok(event) = raw.deserialize() {
        return Some(event);
    }
    if !is_invitation(raw) {
        return None;
    }
    let mut event: serde_json::Value = raw.deserialize_as_unchecked().ok()?;
    event["type"] = INVITE_TYPE.into();
    serde_json::from_value(event).ok()
}

/// Whether the word of a call in `room` rings, where it does not say so itself (an
/// `m.rtc.invite`): in a conversation of two, a room of at most two, as smaltino's own calls
/// ring there (`calls.rs`). One whose members are not known (yet) rings.
pub(crate) fn in_two(room: &Room) -> bool {
    room.active_members_count() <= 2
}

/// Whether the homeserver keeps sticky events (MSC4354), by what it said in `/versions`, as
/// Vermiculatum decides it (`call_answer::has_sticky_events`); where that cannot be told, it
/// is taken to, as `call_items.rs` takes it.
pub(crate) async fn sticky_events_kept(client: &Client) -> bool {
    crate::call_answer::server_versions(client)
        .await
        .map_or(true, |versions| {
            crate::call_answer::has_sticky_events(&versions)
        })
}

/// Whether `raw` is an invitation of the newer shape that is an ordinary event and counts for
/// nothing: one without its `sticky` field where the homeserver keeps no sticky events (see
/// the top). No other event is.
pub(crate) async fn ordinary_invite(raw: &Raw<AnySyncTimelineEvent>, client: &Client) -> bool {
    is_invitation(raw) && !came_sticky(raw) && !sticky_events_kept(client).await
}

/// Whether an event came with its `sticky` field (MSC4354), in either spelling.
fn came_sticky(raw: &Raw<AnySyncTimelineEvent>) -> bool {
    ["sticky", "msc4354_sticky"].iter().any(|field| {
        raw.get_field::<serde_json::Value>(field)
            .ok()
            .flatten()
            .is_some_and(|sticky| !sticky.is_null())
    })
}

/// Someone declined a ring that this account sent.
#[derive(Clone, Debug)]
pub(crate) struct Declined {
    pub room_id: OwnedRoomId,
    pub by: OwnedUserId,
    /// When the ring went out, by the homeserver's clock: milliseconds since 1970.
    pub sent: u64,
}

/// How often a ring looks whether it is still wanted; and at once whenever sync brought
/// something (see [`Ears::stirred`]): a ring whose caller left while the app was paused
/// stops as soon as the first answer after the resume says so. Looking only every two
/// seconds, it rang on for four and a half after Element X had given up (the Element X
/// peer, 3 December 2026).
const LOOK_EVERY: Duration = Duration::from_secs(2);

/// How long the ring that another says it goes on from is looked up for: see
/// [`Heard::of_one_caller`].
const FIRST_RING_LOOKED_UP_FOR: Duration = Duration::from_secs(3);

/// How long [`App::rings_looked_at`] waits at most for the sync to answer after a resume.
const ANSWER_AFTER_RESUME_MS: u64 = 5_000;

/// For how long a decline that did not go out is tried again: the one who called rings
/// on until it comes, or gives up. An app just started or woken may not reach the server,
/// or have the room, at the first try.
const DECLINE_TRIED_FOR: Duration = Duration::from_secs(30);

/// How long the one who called may be missing from the call before the ring is taken for
/// given up: their word can reach this device a moment before their being in the call does.
const CALLER_MAY_LAG_MS: u64 = 6_000;

/// How often a ring looks for the one who called before it rings (see [`before_ringing`]).
const FIRST_LOOKS_EVERY: Duration = Duration::from_millis(250);

/// For how long a ring looks for the one who called, or their leave, before it rings all the
/// same: what came with the ring settles meanwhile.
const FIRST_LOOKS_FOR_MS: u64 = 2_000;

/// For how long after a ring was answered here, from its notification or over the screen,
/// a call joined in its room answers it: the apps join once the room is there, which after
/// a start of the app can take a while.
const ANSWER_JOINS_WITHIN_MS: u64 = 60_000;

/// How many events that rang are remembered, so that none rings twice: a room's latest
/// events come by again when the room is opened, and one that was declined stays declined.
const REMEMBERED: usize = 200;

/// The rings that are on, for whoever shows them.
#[derive(Debug)]
pub(crate) struct Ringer {
    rings: watch::Sender<Vec<Ring>>,
    /// The rings of ours that others declined, for the call they were for (`calls.rs`).
    pub(crate) declines: broadcast::Sender<Declined>,
    /// The rings of ours, for the call they were for to ring again.
    pub(crate) own_rings: OwnRings,
    /// The rings that ran out unanswered: the one who called gave up, or it was over.
    missed: broadcast::Sender<Ring>,
    /// The events that rang already (see [`HeardBefore`]): one declined from its
    /// notification before this device heard it is put among them, so that it never rings.
    heard_before: HeardBefore,
    /// The rings of each room that were on lately or were answered here (see [`Lately`]).
    lately: Lately,
    /// The rings taken away by their event before they rang (see [`Taken`]).
    taken: Taken,
    /// The form of each word of a call heard, the latest of them (see [`Forms`]).
    forms: Forms,
    /// Stirs the rings on to look at once (see [`Ears::stirred`]).
    stirred: watch::Sender<()>,
    /// When a ring last looked whether it is still wanted (see [`Ears::looked`]).
    looked: watch::Sender<Instant>,
    /// See [`Ears::clock`].
    clock: Arc<Clock>,
    /// The task that hears what could be read only late (`read_late.rs`).
    _late: Subscription,
    /// The task that keeps the rooms that ring delivered in full (see [`keep_rung_in_full`]).
    _in_full: Subscription,
}

/// The events that rang already, the latest of them: an event comes by at every start,
/// and one that could be read only late comes by a second time when it can.
type HeardBefore = Arc<Mutex<VecDeque<OwnedEventId>>>;

/// The rings this account sent, the latest of them: what a decline refers to is looked up
/// here, and what is rung again (`ring_again.rs`).
#[derive(Clone, Debug, Default)]
pub(crate) struct OwnRings(Arc<Mutex<VecDeque<OwnRing>>>);

/// A word of a call that this account sent, from this device or another.
#[derive(Clone, Debug)]
pub(crate) struct OwnRing {
    room_id: OwnedRoomId,
    pub(crate) event_id: OwnedEventId,
    /// When it went out, by the homeserver's clock: milliseconds since 1970.
    pub(crate) sent: u64,
    /// When it stops holding, by this device's clock: milliseconds since 1970.
    pub(crate) until: u64,
    pub(crate) content: serde_json::Value,
}

impl OwnRings {
    /// Keeps `raw`, a word of a call of type `kind` that this account sent in `room_id`, by the
    /// clock it was `dated` by.
    fn keep(&self, raw: &Raw<AnySyncTimelineEvent>, kind: &str, room_id: &RoomId, dated: Dated) {
        let (Ok(Some(event_id)), Ok(Some(sent)), Ok(Some(content))) = (
            raw.get_field::<OwnedEventId>("event_id"),
            raw.get_field::<MilliSecondsSinceUnixEpoch>("origin_server_ts"),
            raw.get_field::<serde_json::Value>("content"),
        ) else {
            return;
        };
        let sent = sent.get().into();
        let mut mine = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if mine.iter().any(|ring| ring.event_id == event_id) {
            return;
        }
        if mine.len() == REMEMBERED {
            mine.pop_front();
        }
        mine.push_back(OwnRing {
            room_id: room_id.to_owned(),
            event_id,
            sent,
            until: match received(kind, &content) {
                Some(Received::Invite(invite)) => holds_until(&invite, sent, dated),
                _ => dated.ours(sent),
            },
            content,
        });
    }

    /// When the one with this event went out, if it is one of them.
    fn sent(&self, event_id: &EventId) -> Option<u64> {
        let mine = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let ring = mine.iter().find(|ring| ring.event_id == event_id)?;
        Some(ring.sent)
    }

    /// The last one in `room_id` at `since` or after (milliseconds, the homeserver's clock).
    pub(crate) fn last_in(&self, room_id: &RoomId, since: u64) -> Option<OwnRing> {
        let mine = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        mine.iter()
            .filter(|ring| ring.room_id == room_id && ring.sent >= since)
            .max_by_key(|ring| ring.sent)
            .cloned()
    }
}

/// The ring of each room that is on, or was answered here, until when a call joined in that
/// room answers it: such a call rings nobody (`calls.rs`). An iPhone that answered a ring
/// from Element X before its sync showed Element X in the call rang it back, which Element X
/// heard once it had hung up (build 1238, 3 December 2026).
type Lately = Arc<Mutex<HashMap<OwnedRoomId, Rung>>>;

/// The rings taken away by their event (answered or declined from their notification),
/// the latest of them: one that was still looking for the one who called does not ring.
type Taken = Arc<Mutex<VecDeque<OwnedEventId>>>;

/// The words of calls heard, the latest of them, each with the form of its decline: a ring is
/// declined in the form of its word.
type Forms = Arc<Mutex<VecDeque<(OwnedEventId, Decline)>>>;

/// The words of calls taken back by their senders (withdrawals), the latest of them.
type Withdrawn = Arc<Mutex<VecDeque<Withdrawal>>>;

/// The events redacted, the latest of them: a word of a call redacted is taken back (MSC4075).
type Redacted = Arc<Mutex<VecDeque<OwnedEventId>>>;

/// A word of a call taken back: one of `sender` in `room_id` with nothing but its sticky key
/// `key`, under the stable name or not, sent at `at` by the homeserver's clock. It takes back
/// theirs of that key and name.
#[derive(Clone, Debug)]
struct Withdrawal {
    room_id: OwnedRoomId,
    sender: OwnedUserId,
    key: String,
    stable: bool,
    at: u64,
}

/// Whether the word of a call `form` that `caller` sent in `room_id` at `sent` was taken back
/// since. (One that names no slot cannot be: it is no sticky event.)
fn taken_back(
    withdrawn: &Withdrawn,
    room_id: &RoomId,
    (caller, sent): (&UserId, u64),
    form: &Form,
) -> bool {
    let Some(key) = form.slot() else {
        return false;
    };
    withdrawn
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .any(|back| {
            back.room_id == room_id
                && back.sender == caller
                && back.key == key
                && back.stable == form.is_stable()
                && back.at >= sent
        })
}

/// A ring that a call joined in its room answers.
#[derive(Clone, Debug)]
pub(crate) struct Rung {
    pub(crate) event_id: OwnedEventId,
    /// The membership this ring references, if the notification names one.
    pub(crate) membership: Option<OwnedEventId>,
    /// Who called, where it is known: a ring answered from its notification may not have
    /// been heard here yet.
    pub(crate) caller: Option<OwnedUserId>,
    /// When it went out, by the homeserver's clock (milliseconds since 1970), where known.
    pub(crate) sent: Option<u64>,
    /// Whether it rang for a video call, where that is known and it said so: the call that
    /// answers it says the same, and else that it is one to talk.
    pub(crate) video: Option<bool>,
    /// Until when a call joined in the room answers it, by this device's clock: milliseconds
    /// since 1970.
    until: u64,
}

/// The sticky events (MSC4354) of each room that this device could not read as they came:
/// encrypted with a key it did not have (yet). What they are stays unknown, but in a room
/// with a call they are likely memberships of it: Element X sends its own encrypted, and an
/// iPhone that did not get the key saw nobody in the call it answered (3 December 2026).
/// vermiculatum goes by them too (since 17a79f4: a later one of the same sender, read or
/// not, says they were there). A ring is not given up while one of the caller's is sticky
/// (see [`ring`]).
#[derive(Clone, Debug, Default)]
struct UnreadSticky(Arc<Mutex<HashMap<OwnedRoomId, Vec<Unread>>>>);

/// One of [`UnreadSticky`].
#[derive(Clone, Debug)]
struct Unread {
    sender: OwnedUserId,
    /// Until when it is sticky, at the latest, by this device's clock: milliseconds since 1970.
    until: u64,
}

impl UnreadSticky {
    /// Keeps an event of `room_id` that came, by the clock it was `dated` by, where it is a
    /// sticky one that could not be read; lets go of those no longer sticky.
    fn hear(&self, raw: &Raw<AnySyncTimelineEvent>, room_id: &RoomId, dated: Dated) {
        if raw.get_field::<String>("type").ok().flatten().as_deref() != Some("m.room.encrypted") {
            return;
        }
        let duration = ["sticky", "msc4354_sticky"].iter().find_map(|field| {
            raw.get_field::<serde_json::Value>(field)
                .ok()
                .flatten()
                .map(|sticky| sticky["duration_ms"].as_u64().unwrap_or(MAX_STICKY_MS))
        });
        let (Some(duration), Ok(Some(sender)), Ok(Some(sent))) = (
            duration,
            raw.get_field::<OwnedUserId>("sender"),
            raw.get_field::<MilliSecondsSinceUnixEpoch>("origin_server_ts"),
        ) else {
            return;
        };
        let sent = dated.ours(sent.get().into());
        let now = dated.here;
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        for kept in all.values_mut() {
            kept.retain(|unread| unread.until > now);
        }
        all.retain(|_, kept| !kept.is_empty());
        all.entry(room_id.to_owned()).or_default().push(Unread {
            sender,
            until: sent.min(now) + duration.min(MAX_STICKY_MS),
        });
    }

    /// Whether one of `user` is sticky still in `room_id` at `now`, by this device's clock:
    /// they may be in its call by it. (What it is cannot be told: a membership, sent again or
    /// not, or a leave.)
    fn sticky_from(&self, room_id: &RoomId, user: &UserId, now: u64) -> bool {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(room_id)
            .is_some_and(|kept| {
                kept.iter()
                    .any(|unread| unread.sender == user && unread.until > now)
            })
    }
}

/// How long a sticky event can be sticky at most (MSC4354).
const MAX_STICKY_MS: u64 = 60 * 60 * 1000;

/// Puts `event_id` among `remembered`, the latest of them, once.
fn remember(remembered: &Mutex<VecDeque<OwnedEventId>>, event_id: &EventId) {
    let mut kept = remembered.lock().unwrap_or_else(PoisonError::into_inner);
    if !kept.iter().any(|kept| kept == event_id) {
        if kept.len() == REMEMBERED {
            kept.pop_front();
        }
        kept.push_back(event_id.to_owned());
    }
}

/// Whether `event_id` is among those `remembered` (see [`remember`]).
fn remembered(remembered: &Mutex<VecDeque<OwnedEventId>>, event_id: &EventId) -> bool {
    remembered
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .any(|kept| kept == event_id)
}

/// What the event handler shares with the task that reads late events.
#[derive(Clone)]
struct Ears {
    rings: watch::Sender<Vec<Ring>>,
    /// Parental control: while it holds, only what it allows rings.
    rules: watch::Receiver<Rules>,
    heard_before: HeardBefore,
    own_rings: OwnRings,
    declines: broadcast::Sender<Declined>,
    missed: broadcast::Sender<Ring>,
    lately: Lately,
    taken: Taken,
    forms: Forms,
    withdrawn: Withdrawn,
    redacted: Redacted,
    unread: UnreadSticky,
    /// Told of every event sync brings, once it is stored: the rings on look at once
    /// whether they are still wanted, rather than at their next [`LOOK_EVERY`].
    stirred: watch::Sender<()>,
    /// When a ring on last looked with what this device holds (not while it is paused),
    /// and did what it found: went on, or was over and taken away.
    looked: watch::Sender<Instant>,
    /// This device's clock beside the homeserver's: with its own a minute ahead, a ring was
    /// over before it came. What a ring says of itself is enough for it (`Clock::by`).
    clock: Arc<Clock>,
}

impl Ears {
    /// Whatever an event means here, by the clock it was `dated` by: a ring, one of our own,
    /// or a ring declined; or a sticky event that could not be read.
    fn take(&self, raw: &Raw<AnySyncTimelineEvent>, room: &Room, dated: Dated) {
        self.stirred.send_replace(());
        self.unread.hear(raw, room.room_id(), dated);
        if let Some(heard) = hear(raw, room, dated) {
            if !self.rules.borrow().allows(room) {
                return;
            }
            take_up(heard, room.clone(), self);
        } else {
            self.notice(raw, room, dated);
        }
    }

    /// A ring of our own, which may be declined later; or a ring declined. Declined on
    /// another device of ours, it stops ringing here; declined by someone else, the call
    /// it was for is told. Or a word of a call taken back, by its sender or by a redaction,
    /// whose ring is then a missed call.
    fn notice(&self, raw: &Raw<AnySyncTimelineEvent>, room: &Room, dated: Dated) {
        let (Ok(Some(kind)), Ok(Some(sender))) = (
            raw.get_field::<String>("type"),
            raw.get_field::<OwnedUserId>("sender"),
        ) else {
            return;
        };
        if kind == "m.room.redaction" {
            self.redaction(raw, Named::of(room));
            return;
        }
        let own = sender == room.own_user_id();
        if own && EVENT_TYPES.contains(&kind.as_str()) {
            self.own_rings.keep(raw, &kind, room.room_id(), dated);
            return;
        }
        if is_word_of_a_call(&kind) {
            if !own && let Some(Received::Withdrawn { sticky_key }) = received_in(raw) {
                self.withdrawal(raw, room, sender, (sticky_key, kind == INVITE_TYPE));
            }
            return;
        }
        if !DECLINE_TYPES.contains(&kind.as_str()) {
            return;
        }
        let Some(of) = raw
            .get_field::<serde_json::Value>("content")
            .ok()
            .flatten()
            .and_then(|content| notification::declined_event_id(&content).map(str::to_owned))
            .and_then(|id| OwnedEventId::try_from(id).ok())
        else {
            return;
        };
        if own {
            remember(&self.taken, &of);
            self.rings.send_if_modified(|all| {
                let before = all.len();
                all.retain(|ring| ring.event_id != of.as_str());
                all.len() != before
            });
            return;
        }
        if let Some(sent) = self.own_rings.sent(&of) {
            let _ = self.declines.send(Declined {
                room_id: room.room_id().to_owned(),
                by: sender,
                sent,
            });
        }
    }

    /// Keeps a word of a call of `sender` that takes theirs of its sticky key and name back
    /// (see [`Withdrawal`]).
    fn withdrawal(
        &self,
        raw: &Raw<AnySyncTimelineEvent>,
        room: &Room,
        sender: OwnedUserId,
        (key, stable): (String, bool),
    ) {
        let Ok(Some(at)) = raw.get_field::<MilliSecondsSinceUnixEpoch>("origin_server_ts") else {
            return;
        };
        let mut withdrawn = self
            .withdrawn
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if withdrawn.len() == REMEMBERED {
            withdrawn.pop_front();
        }
        withdrawn.push_back(Withdrawal {
            room_id: room.room_id().to_owned(),
            sender,
            key,
            stable,
            at: at.get().into(),
        });
        drop(withdrawn);
        // (Stirred again now that it is kept: a ring that looked meanwhile looks once more.)
        self.stirred.send_replace(());
    }

    /// Keeps the event a redaction takes away: where it is a word of a call, its ring is given
    /// up (MSC4075 takes a redacted invitation out of the map of sticky events).
    fn redaction(&self, raw: &Raw<AnySyncTimelineEvent>, named: Named) {
        let redacts = raw
            .deserialize_as_unchecked::<serde_json::Value>()
            .ok()
            .and_then(|event| OwnedEventId::try_from(named.event(&event)?).ok());
        if let Some(redacts) = redacts {
            remember(&self.redacted, &redacts);
            self.stirred.send_replace(());
        }
    }
}

/// What an event said, once it is known to ask for this user.
pub(crate) struct Heard {
    pub(crate) event_id: OwnedEventId,
    pub(crate) membership: Option<OwnedEventId>,
    pub(crate) caller: OwnedUserId,
    /// When it went out, by the homeserver's clock: milliseconds since 1970.
    pub(crate) sent: u64,
    kind: Kind,
    /// Whether it says that it is a video call, or one to talk: see [`Ring::video`].
    pub(crate) video: Option<bool>,
    /// When it stops holding, by this device's clock: milliseconds since 1970.
    pub(crate) until: u64,
    pub(crate) form: Form,
    /// See [`Ring::goes_on_from`].
    pub(crate) goes_on_from: Option<OwnedEventId>,
}

/// The form of a word of a call (see the top of this file).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Form {
    /// The first form, which says whether it rings (`notification_type`), with its slot where
    /// it names one.
    Notification { slot: Option<String> },
    /// The shape MSC4075 has now ([`newer_shape`]), as vermiculatum read it (its slot, where
    /// it names one, is always its sticky key; whether it came under the stable name), and
    /// whether it came with its `sticky` field.
    Invite { invite: Invite, sticky: bool },
}

/// The form in which a ring is declined: that of its word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Decline {
    /// MSC4310's decline, an ordinary event, for the first form.
    First,
    /// The decline vermiculatum makes for an invitation of the newer shape
    /// ([`Invite::decline`]): MSC4075's `m.rtc.decline` for an `m.rtc.invite`, MSC4310's name
    /// for one under the older name (its unstable name), a sticky event whose sticky key is
    /// what it declines (see [`decline_invitation`]).
    Invite(Invite),
}

impl Form {
    /// The slot it names: also its sticky key, where it was sent sticky.
    pub(crate) fn slot(&self) -> Option<&str> {
        match self {
            Form::Notification { slot } => slot.as_deref(),
            Form::Invite { invite, .. } => invite.slot_id(),
        }
    }

    /// Whether it came under MSC4075's stable name, `m.rtc.invite`.
    fn is_stable(&self) -> bool {
        matches!(self, Form::Invite { invite, .. } if invite.is_stable())
    }

    /// Whether the slot it invites to leaves it to act on in `room`, as the room's state says
    /// and vermiculatum reads it (`Invite::slot_allows`, MSC4075: see the top). One that
    /// names no slot cannot be told: it does. The first form goes by memberships alone, as
    /// the reference client does: a slot closed in the room says nothing of a call in its
    /// state, which smaltino and Element X make.
    pub(crate) async fn slot_open(&self, room: &Room) -> bool {
        let Form::Invite { invite, .. } = self else {
            return true;
        };
        let Some(slot) = invite.slot_id() else {
            return true;
        };
        invite.slot_allows(crate::rooms::slot_state_of(room, slot).await)
    }

    /// How a ring of this form is declined.
    pub(crate) fn decline(&self) -> Decline {
        match self {
            Form::Notification { .. } => Decline::First,
            Form::Invite { invite, .. } => Decline::Invite(invite.clone()),
        }
    }
}

impl Heard {
    /// Whether it counts at all: not an invitation that is an ordinary event (see
    /// [`ordinary_invite`]).
    pub(crate) async fn counts(&self, client: &Client) -> bool {
        match self.form {
            Form::Invite { sticky: false, .. } => sticky_events_kept(client).await,
            Form::Notification { .. } | Form::Invite { sticky: true, .. } => true,
        }
    }

    /// Whether the slot it invites to is open in `room` (see [`Form::slot_open`]).
    pub(crate) async fn slot_open(&self, room: &Room) -> bool {
        self.form.slot_open(room).await
    }
}

impl Heard {
    /// What was heard, but going on from an earlier ring (`goes_on_from`) only where whoever rings
    /// now sent that one too: the "Missed call" said of it is taken back by this, and in a
    /// room of more than two anybody can write that their ring goes on from another's. One
    /// that cannot be looked up, here or at the homeserver, is not gone on from.
    pub(crate) async fn of_one_caller(mut self, room: Option<&Room>) -> Self {
        let Some(from) = self.goes_on_from.take() else {
            return self;
        };
        let Some(room) = room else {
            return self;
        };
        // (Shortly: a ring waits for it.)
        let shortly = RequestConfig::short_retry().timeout(FIRST_RING_LOOKED_UP_FOR);
        let looked_up = matrix_sdk::timeout::timeout(
            Box::pin(room.load_or_fetch_event(&from, Some(shortly))),
            FIRST_RING_LOOKED_UP_FOR,
        );
        if let Ok(Ok(first)) = looked_up.await
            && first.sender().as_ref() == Some(&self.caller)
        {
            self.goes_on_from = Some(from);
        } else {
            tracing::debug!(event_id = %self.event_id, %from, "a ring that says it goes on from one that is not known as its caller's");
        }
        self
    }

    /// The [`Ring`] of what was heard, in the room `room_id` as it is named and pictured
    /// here, from `caller` as they are known there.
    pub(crate) fn ring(
        self,
        room_id: &RoomId,
        room_name: String,
        room_avatar: Option<String>,
        caller: Person,
    ) -> Ring {
        Ring {
            room_id: room_id.to_string(),
            room_name,
            room_avatar,
            caller,
            rings: self.kind == Kind::Ring,
            video: self.video.filter(|_| self.kind == Kind::Ring),
            until: self.until,
            event_id: self.event_id.to_string(),
            goes_on_from: self.goes_on_from.map(|id| id.to_string()),
        }
    }
}

/// When `invite`, sent at `sent` by the clock it was `dated` by, stops holding, by this
/// device's.
fn holds_until(invite: &Invite, sent: u64, dated: Dated) -> u64 {
    dated.ours(invite.expires_ts(sent, dated.now()))
}

impl Ringer {
    pub(crate) fn new(
        client: &Client,
        rules: watch::Receiver<Rules>,
        full_rooms: Arc<FullRooms>,
        clock: Arc<Clock>,
    ) -> Self {
        let (rings, _) = watch::channel(Vec::new());
        let (declines, _) = broadcast::channel(16);
        let (missed, _) = broadcast::channel(16);
        let heard_before = HeardBefore::default();
        let lately = Lately::default();
        let taken = Taken::default();
        let forms = Forms::default();
        let own_rings = OwnRings::default();
        let (stirred, _) = watch::channel(());
        let (looked, _) = watch::channel(Instant::now());
        let ears = Ears {
            rings: rings.clone(),
            rules,
            heard_before: heard_before.clone(),
            own_rings: own_rings.clone(),
            declines: declines.clone(),
            missed: missed.clone(),
            lately: lately.clone(),
            taken: taken.clone(),
            forms: forms.clone(),
            withdrawn: Withdrawn::default(),
            redacted: Redacted::default(),
            unread: UnreadSticky::default(),
            stirred: stirred.clone(),
            looked: looked.clone(),
            clock: clock.clone(),
        };
        // Every event of every room passes by here, decrypted where it could be; the SDK
        // waits for this before it goes on, so what takes time happens on the side.
        client.add_event_handler({
            let ears = ears.clone();
            move |raw: Raw<AnySyncTimelineEvent>, room: Room| {
                let ears = ears.clone();
                async move { ears.take(&raw, &room, ears.clock.by(&raw)) }
            }
        });
        let late = Subscription::spawn(read_late::each(client.clone(), move |raw, room| {
            ears.take(raw, room, ears.clock.by_late(raw));
        }));
        let in_full = Subscription::spawn(keep_rung_in_full(rings.subscribe(), full_rooms));
        Self {
            rings,
            declines,
            own_rings,
            missed,
            heard_before,
            lately,
            taken,
            forms,
            stirred,
            looked,
            clock,
            _late: late,
            _in_full: in_full,
        }
    }
}

/// Has every room that rings delivered in full while it does (see `FullRooms`): a decline
/// on another device of the user's is to reach this one. A call that is only told of is
/// declined nowhere, and has nothing more to hear.
async fn keep_rung_in_full(mut rings: watch::Receiver<Vec<Ring>>, full_rooms: Arc<FullRooms>) {
    loop {
        let rung = rings
            .borrow_and_update()
            .iter()
            .filter(|ring| ring.rings)
            .filter_map(|ring| RoomId::parse(&ring.room_id).ok())
            .collect();
        full_rooms.rung(rung).await;
        if rings.changed().await.is_err() {
            break;
        }
    }
}

/// Sends the decline of the invitation `invite`, the event `event_id`, in `room`, as the
/// transaction `txn_id`: the event vermiculatum makes for it ([`Invite::decline`]), which
/// refers to it and has its ID for a sticky key, under the name that goes with the
/// invitation's. Sticky for [`notification::DECLINE_STICKY_DURATION_MS`], no shorter than any
/// invitation holds (MSC4075), where the homeserver keeps sticky events; where it keeps none,
/// the same content as an ordinary event, as the reference client sends it.
///
/// Ruma takes `m.rtc.decline` for another name of MSC4310's `org.matrix.msc4310.rtc.decline`,
/// and the SDK sends an event under ruma's name of its type: sent through it in a room
/// without encryption, the decline went out as MSC4310's, which is not what MSC4075 asks for.
/// So there it is sent here ([`send_as_named`]). In an encrypted room the type is said inside
/// what is encrypted, as it is given, and the SDK sends it.
async fn decline_invitation(
    room: &Room,
    invite: &Invite,
    event_id: &EventId,
    txn_id: &TransactionId,
) -> Result<()> {
    let (kind, content) = invite.decline(event_id.as_str());
    let sticky = sticky_events_kept(&room.client())
        .await
        .then(|| Duration::from_millis(notification::DECLINE_STICKY_DURATION_MS));
    if kind == notification::STABLE_DECLINE_EVENT_TYPE
        && !room.latest_encryption_state().await?.is_encrypted()
    {
        return send_as_named(room, kind, &content, sticky, txn_id).await;
    }
    let send = room.send_raw(kind, content).with_transaction_id(txn_id);
    match sticky {
        Some(duration) => send.with_sticky_duration(duration).await?,
        None => send.await?,
    };
    Ok(())
}

/// Sends `content` as an event of type `kind` in `room`, as the transaction `txn_id`, sticky
/// for `sticky` where that is given: with the SDK's HTTP client and access token, so that it
/// goes out under the name it is given, where the SDK would send it under ruma's name of the
/// type (see [`decline_invitation`]).
async fn send_as_named(
    room: &Room,
    kind: &str,
    content: &serde_json::Value,
    sticky: Option<Duration>,
    txn_id: &TransactionId,
) -> Result<()> {
    let client = room.client();
    let mut url = client.homeserver();
    url.path_segments_mut()
        .map_err(|()| crate::Error::Call("a homeserver address without a path".to_owned()))?
        .pop_if_empty()
        .extend([
            "_matrix",
            "client",
            "v3",
            "rooms",
            room.room_id().as_str(),
            "send",
        ])
        .extend([kind, txn_id.as_str()]);
    if let Some(sticky) = sticky {
        // (The name of the duration that the SDK sends, which homeservers of sticky events
        // take.)
        url.query_pairs_mut().append_pair(
            "org.matrix.msc4354.sticky_duration_ms",
            &sticky.as_millis().to_string(),
        );
    }
    // Refused, it goes once more, as what the SDK sends itself does: after a renewal of a
    // token that ran out, or with the tokens a renewal gave while it was on its way
    // (`renewals::renewed_since`). The same transaction ID makes a second try safe.
    let mut refreshed = false;
    loop {
        let token = client.access_token().ok_or(crate::Error::NotSignedIn)?;
        let answer = client
            .http_client()
            .raw()
            .put(url.clone())
            .bearer_auth(&token)
            .header("content-type", "application/json")
            .body(content.to_string())
            .send()
            .await
            .map_err(|e| crate::Error::Call(e.without_url().to_string()))?;
        let status = answer.status();
        if status.is_success() {
            return Ok(());
        }
        if status.as_u16() == 401 && !refreshed {
            refreshed = true;
            if crate::renewals::renewed_since(&client, &token).await {
                continue;
            }
        }
        return Err(crate::Error::Call(format!(
            "the homeserver did not take the decline: {status}"
        )));
    }
}

/// Puts a ring on for what was heard, unless that event rang before. One answered from its
/// notification before it was heard here learns who called (see [`Lately`]).
fn take_up(heard: Heard, room: Room, ears: &Ears) {
    {
        let mut forms = ears.forms.lock().unwrap_or_else(PoisonError::into_inner);
        if !forms.iter().any(|(id, _)| *id == heard.event_id) {
            if forms.len() == REMEMBERED {
                forms.pop_front();
            }
            forms.push_back((heard.event_id.clone(), heard.form.decline()));
        }
    }
    {
        let mut lately = ears.lately.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(rung) = lately.get_mut(room.room_id())
            && rung.event_id == heard.event_id
        {
            rung.caller.get_or_insert_with(|| heard.caller.clone());
            rung.sent.get_or_insert(heard.sent);
        }
    }
    {
        let mut before = ears
            .heard_before
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if before.contains(&heard.event_id) {
            return;
        }
        if before.len() == REMEMBERED {
            before.pop_front();
        }
        before.push_back(heard.event_id.clone());
    }
    matrix_sdk::executor::spawn(ring(heard, room, ears.clone()));
}

/// Whether an event is the word that a call has started, meant for this user and still
/// holding: and then what it says. (Not one that has run out: the latest events of every
/// room come by again at each start.)
fn hear(raw: &Raw<AnySyncTimelineEvent>, room: &Room, dated: Dated) -> Option<Heard> {
    heard_of(raw, room.own_user_id(), in_two(room), dated).filter(|heard| dated.here < heard.until)
}

/// Whether an event is the word that a call has started that rings for the user in `room`
/// now: the ring is its notice, and what became of it is said when it ends ("Missed call",
/// or nothing where it was answered), so it is not announced as a message as well
/// (`announcements.rs`), as a device woken for it does not (`woken.rs`). One that only
/// tells of a call does not ring, nor one whose time is up.
pub(crate) fn rings_for(raw: &Raw<AnySyncTimelineEvent>, room: &Room) -> bool {
    let dated = crate::clock::of(&room.client()).by(raw);
    hear(raw, room, dated).is_some_and(|heard| heard.kind == Kind::Ring)
}

/// Whether an event is the word that a call has started, meant for `own`: from someone
/// else, and for them by name or as one of the room. And then what it says, whether it
/// still holds or not (`until`): a device woken for it after its time has a call to say
/// was missed (`woken.rs`). `two` is whether the room is a conversation of two
/// ([`in_two`]), where an invitation of the newer shape rings, and `dated` the clock that it
/// was dated by. (Whether an invitation counts at all is [`Heard::counts`], and whether its
/// slot is open [`Heard::slot_open`].)
pub(crate) fn heard_of(
    raw: &Raw<AnySyncTimelineEvent>,
    own: &UserId,
    two: bool,
    dated: Dated,
) -> Option<Heard> {
    // (A withdrawal is no word: see `Ears::notice`.)
    let Some(Received::Invite(invite)) = received_in(raw) else {
        return None;
    };
    let caller: OwnedUserId = raw.get_field("sender").ok()??;
    let event_id: OwnedEventId = raw.get_field("event_id").ok()??;
    let sent: u64 = raw
        .get_field::<MilliSecondsSinceUnixEpoch>("origin_server_ts")
        .ok()??
        .get()
        .into();
    let mentions = &invite.notification().mentions;
    let mentioned = mentions.room || mentions.user_ids.iter().any(|id| id == own.as_str());
    if caller == own || !mentioned {
        return None;
    }
    let (kind, form) = if newer_shape(&invite) {
        (
            if two { Kind::Ring } else { Kind::Notification },
            Form::Invite {
                invite: invite.clone(),
                sticky: came_sticky(raw),
            },
        )
    } else {
        (
            invite.kind().unwrap_or(Kind::Notification),
            Form::Notification {
                slot: invite.slot_id().map(str::to_owned),
            },
        )
    };
    // A ring of the first form can name the exact membership its sender published; the
    // newer shape names none, nor does a word that only tells of a call.
    let membership = (kind == Kind::Ring && matches!(form, Form::Notification { .. }))
        .then(|| invite.membership_event_id())
        .flatten()
        .and_then(|id| OwnedEventId::try_from(id).ok());
    Some(Heard {
        event_id,
        membership,
        caller,
        sent,
        kind,
        video: match invite.notification().intent.as_deref() {
            Some(VIDEO) => Some(true),
            Some(AUDIO) => Some(false),
            _ => None,
        },
        // Its time runs from when its sender made it: under the stable name never later than
        // the homeserver took it (MSC4075), under the older one up to twenty seconds later.
        until: holds_until(&invite, sent, dated),
        form,
        goes_on_from: raw
            .get_field::<serde_json::Value>("content")
            .ok()
            .flatten()
            .and_then(|content| goes_on_from(&content)),
    })
}

/// Puts a ring on, and takes it off again when it is no longer wanted. One that ran out
/// unanswered (the one who called gave up, or its time was over) is a missed call; one that
/// was answered, declined or taken away here or on another device is not.
///
/// It does not ring where the one who called left after the ring. What was said while the
/// app was away comes in when it is back, the ring with what became of it: an iPhone opened
/// after the one who called had hung up rang with its sound again, "… is calling", and said
/// the call was missed only some seconds later (build 1238, 3 December 2026). Such a call is
/// missed at once, and never rang here (see [`before_ringing`]).
async fn ring(heard: Heard, room: Room, ears: Ears) {
    let event_id = heard.event_id.clone();
    if !heard.counts(&room.client()).await {
        tracing::debug!(%event_id, "an invitation that is an ordinary event here: nothing");
        return;
    }
    if was_over(&room, &event_id).await {
        tracing::debug!(%event_id, "a ring over before the app started: not again");
        return;
    }
    ring_until_over(heard, room.clone(), ears).await;
    keep_over(&room, &event_id).await;
}

/// Where the rings that are over (missed, answered, declined, taken away) are kept, by their
/// events' IDs, the latest [`REMEMBERED`]: heard again after the app started anew, as its
/// room's latest events come again, one never rings, nor is it missed again. The app started
/// anew from its store rang a ring again that Element X had given up on, with its time not
/// yet over (the Element X peer, 3 December 2026).
const OVER_KEY: &[u8] = b"smaltino.rings_over";

/// One change to [`OVER_KEY`] at a time.
fn over_turn() -> &'static tokio::sync::Mutex<()> {
    static TURN: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    TURN.get_or_init(|| tokio::sync::Mutex::new(()))
}

/// The rings over, as kept (see [`OVER_KEY`]); none where they cannot be read (the stores
/// closed while the app is paused).
async fn rings_over(room: &Room) -> VecDeque<String> {
    match room.client().state_store().get_custom_value(OVER_KEY).await {
        Ok(Some(bytes)) => serde_json::from_slice(&bytes).unwrap_or_default(),
        _ => VecDeque::new(),
    }
}

/// Whether the ring `event_id` was over already, as kept.
async fn was_over(room: &Room, event_id: &EventId) -> bool {
    rings_over(room)
        .await
        .iter()
        .any(|over| over == event_id.as_str())
}

/// Keeps the ring `event_id` among those over (see [`OVER_KEY`]).
async fn keep_over(room: &Room, event_id: &EventId) {
    let _turn = over_turn().lock().await;
    let mut over = rings_over(room).await;
    if over.iter().any(|kept| kept == event_id.as_str()) {
        return;
    }
    if over.len() >= REMEMBERED {
        over.pop_front();
    }
    over.push_back(event_id.to_string());
    let Ok(bytes) = serde_json::to_vec(&over) else {
        return;
    };
    if let Err(e) = room
        .client()
        .state_store()
        .set_custom_value(OVER_KEY, bytes)
        .await
    {
        tracing::debug!(%event_id, "a ring over was not kept: {e}");
    }
}

/// Puts `ring` on in `room_id`, in place of any other there, and keeps it as `kept` there.
fn put_on(
    rings: &watch::Sender<Vec<Ring>>,
    lately: &Lately,
    (room_id, ring): (&RoomId, &Ring),
    kept: Rung,
) {
    rings.send_modify(|all| {
        // One ring to a room: a later one takes the place of an earlier.
        all.retain(|other| other.room_id != ring.room_id);
        all.push(ring.clone());
    });
    lately
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(room_id.to_owned(), kept);
}

/// [`ring`], once it is known not to have been over before.
async fn ring_until_over(heard: Heard, room: Room, ears: Ears) {
    let heard = heard.of_one_caller(Some(&room)).await;
    let (event_id, caller_id, sent) = (heard.event_id.clone(), heard.caller.clone(), heard.sent);
    let (membership, form) = (heard.membership.clone(), heard.form.clone());
    let caller = Person::in_room(&room, &heard.caller).await;
    let ring = heard.ring(
        room.room_id(),
        room.cached_display_name()
            .map_or_default(|name| name.to_string()),
        room.avatar_url().map(|url| url.to_string()),
        caller,
    );
    let Ears {
        rings,
        missed,
        lately,
        taken,
        withdrawn,
        redacted,
        unread,
        stirred,
        looked,
        clock,
        ..
    } = ears;
    let mut stirred = stirred.subscribe();
    let own = room.own_user_id().to_owned();
    // Taken back by the one who called, or redacted: they gave up.
    let word = event_id.clone();
    let given_up = || {
        taken_back(&withdrawn, room.room_id(), (&caller_id, sent), &form)
            || remembered(&redacted, &word)
    };
    let (calling, over) = ((&*caller_id, sent), (&taken, &given_up));
    match before_ringing(&ring, calling, &room, over, (&unread, &form, &clock)).await {
        Before::Ring => {}
        Before::Missed => return said_missed(&ring, &missed, &lately, room.room_id()),
        Before::Nothing => return,
    }
    let kept = Rung {
        event_id,
        membership,
        caller: Some(caller_id.clone()),
        sent: Some(sent),
        video: ring.video,
        until: ring.until,
    };
    put_on(&rings, &lately, (room.room_id(), &ring), kept);
    let mut began = clock.here();
    let unanswered = loop {
        tokio::select! {
            () = sleep(LOOK_EVERY) => {}
            _ = stirred.changed() => {}
        }
        // Taken away meanwhile: declined, answered, or another took its place.
        if !rings
            .borrow()
            .iter()
            .any(|other| other.event_id == ring.event_id)
        {
            return;
        }
        if given_up() {
            break true;
        }
        let now = clock.here();
        // Who is in the call cannot be read while the app is paused: then only its time
        // can be over, and the one who called may lag as at the start once it can be read
        // again. Read as nobody, the one who called was taken for gone: an iPhone woken out
        // of sight heard a ring, paused again, and said the ring, still on, was a missed call
        // (3 December 2026).
        let Some(people) = in_call_as_read(&room).await else {
            if now >= ring.until {
                break true;
            }
            began = now;
            continue;
        };
        if people.iter().any(|person| person.user_id == own.as_str()) {
            break false;
        }
        // Gone once their leave is here, or once they were missing for long enough; not
        // while they may be in the call by a membership this device cannot read.
        let given_up = !people
            .iter()
            .any(|person| person.user_id == ring.caller.user_id)
            && (left_since(&room, &caller_id, sent).await
                || (!maybe_there(&unread, room.room_id(), &caller_id, now)
                    && now.saturating_sub(began) > CALLER_MAY_LAG_MS));
        // Or its slot closed: the invitation is no longer active (MSC4075).
        if given_up || now >= ring.until || !form.slot_open(&room).await {
            break true;
        }
        looked.send_replace(Instant::now());
    };
    rings.send_if_modified(|all| {
        let before = all.len();
        all.retain(|other| other.event_id != ring.event_id);
        all.len() != before
    });
    if unanswered {
        said_missed(&ring, &missed, &lately, room.room_id());
    } else {
        // Answered, here or on another device, by being in the call: nothing more to answer.
        forget(&lately, room.room_id(), &ring.event_id);
    }
    looked.send_replace(Instant::now());
}

/// What a ring heard is to do, once it has looked for the one who called.
enum Before {
    /// Ring: they are in the call, or may be (by a membership this device cannot read), or
    /// were not seen to leave.
    Ring,
    /// Say it was missed, without ringing: they left since, or its time is over.
    Missed,
    /// Nothing: it was answered or taken away.
    Nothing,
}

/// Looks for the one who called (`caller`, who rang at `sent`) in the call, before `ring`
/// rings: as long as the call cannot be read (the app paused), and for
/// [`FIRST_LOOKS_FOR_MS`] once it can. Seen there, it rings; left since the ring, or taken
/// back by them (`given_up`), it is a missed call, without ringing; neither, it rings all
/// the same, and is given up as before once they stay away ([`CALLER_MAY_LAG_MS`]): their
/// membership may not have come, or not be readable here, and a ring is not lost for that.
/// One whose slot (by its `form`) is not open, nor opens within that time, is no invitation
/// that is active (MSC4075): nothing, also where it is taken back or its time is over.
async fn before_ringing(
    ring: &Ring,
    (caller, sent): (&UserId, u64),
    room: &Room,
    (taken, given_up): (&Taken, &impl Fn() -> bool),
    (unread, form, clock): (&UnreadSticky, &Form, &Clock),
) -> Before {
    let own = room.own_user_id();
    let mut began = clock.here();
    loop {
        // Or the ring it goes on from was, before the one who called heard of it.
        if taken
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .any(|id| ring.event_id == *id || ring.goes_on_from.as_deref() == Some(id.as_str()))
        {
            return Before::Nothing;
        }
        let now = clock.here();
        if now >= ring.until || given_up() {
            // One whose slot is not open was never active: no missed call either.
            if !form.slot_open(room).await {
                return Before::Nothing;
            }
            return Before::Missed;
        }
        // (Not readable while the app is paused: looked at again once it is.)
        if let Some(people) = in_call_as_read(room).await {
            // Its slot not open: the slot's event may come a moment after the invitation.
            if !form.slot_open(room).await {
                if now.saturating_sub(began) >= FIRST_LOOKS_FOR_MS {
                    tracing::debug!(event_id = %ring.event_id, "an invitation to a slot not open");
                    return Before::Nothing;
                }
                sleep(FIRST_LOOKS_EVERY).await;
                continue;
            }
            // In the call already, from another device say: nothing to ring for.
            if people.iter().any(|person| person.user_id == own.as_str()) {
                return Before::Nothing;
            }
            if people
                .iter()
                .any(|person| person.user_id == caller.as_str())
            {
                return Before::Ring;
            }
            // Answered on another device, in a call that is over by now: not missed.
            if membership_since(room, own, sent).await == Some(true) {
                return Before::Nothing;
            }
            if left_since(room, caller, sent).await {
                tracing::debug!(
                    event_id = %ring.event_id,
                    "a ring whose caller left since: missed, without ringing"
                );
                return Before::Missed;
            }
            if maybe_there(unread, room.room_id(), caller, now)
                || now.saturating_sub(began) >= FIRST_LOOKS_FOR_MS
            {
                return Before::Ring;
            }
        } else {
            began = now;
        }
        sleep(FIRST_LOOKS_EVERY).await;
    }
}

/// Whether `caller`, not in the call of `room`, sent a membership of it at `since` or after
/// that this device reads: their leave. (One it cannot read may be their membership sent
/// again, as a call does when someone joins: that says nothing.)
async fn left_since(room: &Room, caller: &UserId, since: u64) -> bool {
    membership_since(room, caller, since).await == Some(true)
}

/// Whether `caller` may be in the call of `room_id` at `now` by a membership this device
/// cannot read.
fn maybe_there(unread: &UnreadSticky, room_id: &RoomId, caller: &UserId, now: u64) -> bool {
    unread.sticky_from(room_id, caller, now)
}

/// Forgets the ring `event_id` of `room_id` among those a call joined there answers.
fn forget(lately: &Lately, room_id: &RoomId, event_id: &str) {
    let mut lately = lately.lock().unwrap_or_else(PoisonError::into_inner);
    if lately
        .get(room_id)
        .is_some_and(|rung| rung.event_id.as_str() == event_id)
    {
        lately.remove(room_id);
    }
}

/// A ring that ran out unanswered: a missed call, where it rang (a call the user was only
/// told of is not missed: nothing rang). A call joined in its room no longer answers it.
fn said_missed(ring: &Ring, missed: &broadcast::Sender<Ring>, lately: &Lately, room_id: &RoomId) {
    forget(lately, room_id, &ring.event_id);
    if ring.rings {
        let _ = missed.send(ring.clone());
    }
}

impl App {
    /// Calls `on_rings` with the calls the user is being rung for or told of: those that
    /// are on now, and again whenever that changes. One that is over is no longer among
    /// them. Whether and how to ring is for the interface.
    pub fn subscribe_rings(&self, on_rings: Callback<Vec<Ring>>) -> Subscription {
        let mut rings = self.ringer.rings.subscribe();
        Subscription::spawn(async move {
            loop {
                let now = rings.borrow_and_update().clone();
                on_rings(now);
                if rings.changed().await.is_err() {
                    break;
                }
            }
        })
    }

    /// Calls `on_missed` with each call the user was rung for and did not answer: the one
    /// who called gave up, or the ring was over. One declined or taken away is not missed.
    pub fn subscribe_missed_calls(&self, on_missed: Callback<Ring>) -> Subscription {
        let mut missed = self.ringer.missed.subscribe();
        Subscription::spawn(async move {
            loop {
                match missed.recv().await {
                    Ok(ring) => on_missed(ring),
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        })
    }

    /// The rings still on once they have looked with what the sync brought first after a
    /// resume ([`App::resume`]): one whose caller left meanwhile is over by then, a missed
    /// call. For the interface, which does not sound or show again the rings that were on
    /// as the app left the screen until it is back and this has returned: an iPhone opened
    /// after Element X had given up rang the old ring again, with its sound, for a few
    /// seconds (build 1238, 3 December 2026). Waits for the sync's answer at most
    /// [`ANSWER_AFTER_RESUME_MS`]; at once where the app was not paused.
    pub async fn rings_looked_at(&self) -> Vec<Ring> {
        if self.ringer.rings.borrow().is_empty() {
            return Vec::new();
        }
        let mut listing = self.sync.room_list_service().state();
        let answered = async {
            // (The room list's sync is `Terminated` while the app is paused, and
            // `Recovering` from the first answer after the resume.)
            while !matches!(
                listing.get(),
                ListState::Recovering | ListState::Running | ListState::SettingUp
            ) {
                if listing.next().await.is_none() {
                    break;
                }
            }
        };
        if matrix_sdk::timeout::timeout(answered, Duration::from_millis(ANSWER_AFTER_RESUME_MS))
            .await
            .is_err()
        {
            tracing::debug!("no answer of the sync after the resume: the rings as they are");
        }
        let asked = Instant::now();
        let mut looked = self.ringer.looked.subscribe();
        self.ringer.stirred.send_replace(());
        let _ = matrix_sdk::timeout::timeout(
            looked.wait_for(|at| *at >= asked),
            Duration::from_millis(500),
        )
        .await;
        self.ringer.rings.borrow().clone()
    }

    /// Declines the ring of a room: it is taken away, and the one who called is told, as
    /// are the user's other devices, which stop ringing. A call the user was only told of
    /// is just taken away.
    pub async fn decline_ring(&self, room_id: &str) -> Result<()> {
        let ring = self
            .ringer
            .rings
            .borrow()
            .iter()
            .find(|ring| ring.room_id == room_id)
            .cloned();
        self.take_ring_away(room_id);
        self.forget_answer(room_id);
        let Some(ring) = ring.filter(|ring| ring.rings) else {
            return Ok(());
        };
        self.send_decline(room_id, &ring.event_id).await
    }

    /// Declines the ring that the event `event_id` in `room_id` is, as its notification
    /// knows it, whether this device has heard it itself or not: an app woken for the
    /// notification's "Decline" need not wait for its sync to bring the ring. It does not
    /// ring here afterwards, and the one who called is told, as by [`App::decline_ring`].
    pub async fn decline_ring_event(&self, room_id: &str, event_id: &str) -> Result<()> {
        self.take_ring_event_away(event_id)?;
        self.forget_answer(room_id);
        self.send_decline(room_id, event_id).await
    }

    /// Takes the ring that the event `event_id` in `room_id` is away, as its notification
    /// knows it, whether this device has heard it itself or not, without a word to anyone:
    /// it does not ring here afterwards. As the notification's "Answer" does, which joins the
    /// room's call (an app woken for it can join before its sync brings the ring): a call
    /// joined in the room within a minute answers it, and rings nobody. (The notification's
    /// "Decline" is [`App::decline_ring_event`].)
    pub fn dismiss_ring_event(&self, room_id: &str, event_id: &str) -> Result<()> {
        let room_id = <&RoomId>::try_from(room_id)?.to_owned();
        let event = <&EventId>::try_from(event_id)?.to_owned();
        let known = self
            .ringer
            .rings
            .borrow()
            .iter()
            .find(|ring| ring.event_id == event_id)
            .cloned();
        self.take_ring_event_away(event_id)?;
        let mut lately = self
            .ringer
            .lately
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let before = lately
            .get(&room_id)
            .filter(|rung| rung.event_id == event)
            .cloned();
        lately.insert(
            room_id,
            Rung {
                membership: before.as_ref().and_then(|rung| rung.membership.clone()),
                video: before
                    .as_ref()
                    .and_then(|rung| rung.video)
                    .or_else(|| known.as_ref().and_then(|ring| ring.video)),
                caller: before
                    .as_ref()
                    .and_then(|rung| rung.caller.clone())
                    .or_else(|| {
                        known.and_then(|ring| OwnedUserId::try_from(ring.caller.user_id).ok())
                    }),
                sent: before.and_then(|rung| rung.sent),
                event_id: event,
                until: self.ringer.clock.here() + ANSWER_JOINS_WITHIN_MS,
            },
        );
        Ok(())
    }

    /// Takes the ring that the event `event_id` is away: it does not ring here afterwards.
    fn take_ring_event_away(&self, event_id: &str) -> Result<()> {
        let event = <&EventId>::try_from(event_id)?.to_owned();
        remember(&self.ringer.heard_before, &event);
        remember(&self.ringer.taken, &event);
        self.ringer.rings.send_if_modified(|all| {
            let before = all.len();
            all.retain(|ring| ring.event_id != event_id);
            all.len() != before
        });
        Ok(())
    }

    /// A ring of the room was declined: a call joined there no longer answers it.
    fn forget_answer(&self, room_id: &str) {
        if let Ok(room_id) = <&RoomId>::try_from(room_id) {
            self.ringer
                .lately
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(room_id);
        }
    }

    /// The ring that a call joined in `room_id` now answers, if any: one that is on there,
    /// or that was answered here a moment ago (see [`Lately`]). Such a call rings nobody. It
    /// answers it once: a call begun there after that rings.
    pub(crate) fn answered_ring(&self, room_id: &RoomId) -> Option<Rung> {
        let now = self.ringer.clock.here();
        let mut lately = self
            .ringer
            .lately
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        lately.retain(|_, rung| rung.until > now);
        if let Some(rung) = lately.remove(room_id) {
            return Some(rung);
        }
        drop(lately);
        let on = self
            .ringer
            .rings
            .borrow()
            .iter()
            .find(|ring| ring.room_id == room_id.as_str())
            .cloned()?;
        Some(Rung {
            event_id: OwnedEventId::try_from(on.event_id).ok()?,
            membership: None,
            caller: OwnedUserId::try_from(on.caller.user_id).ok(),
            sent: None,
            video: on.video,
            until: on.until,
        })
    }

    /// Sends the word that the ring `event_id` in `room_id` is declined, trying again for
    /// [`DECLINE_TRIED_FOR`] where it does not go out: a decline that is lost leaves the one
    /// who called ringing (an iPhone opened from the ring's notification, 2 December 2026).
    /// In the form of the ring's word ([`Decline`]): an invitation of the newer shape is
    /// declined with the sticky decline vermiculatum makes for it, whose sticky key is the
    /// invitation's ID (MSC4075), the first form as before.
    async fn send_decline(&self, room_id: &str, event_id: &str) -> Result<()> {
        let event_id = <&EventId>::try_from(event_id)?.to_owned();
        let form = self.decline_form(room_id, &event_id).await;
        // (One transaction for every try: a decline that went out once is not sent twice.)
        let txn_id = TransactionId::new();
        let until = Instant::now() + DECLINE_TRIED_FOR;
        let mut wait = Duration::from_millis(500);
        loop {
            let sent = async {
                let room = self.room(room_id)?;
                match &form {
                    Decline::Invite(invite) => {
                        decline_invitation(&room, invite, &event_id, &txn_id).await?;
                    }
                    Decline::First => {
                        room.send(RtcDeclineEventContent::new(event_id.clone()))
                            .await?;
                    }
                }
                Ok::<_, crate::Error>(())
            }
            .await;
            match sent {
                Ok(()) => return Ok(()),
                Err(error) if Instant::now() + wait < until => {
                    tracing::warn!(%error, %event_id, "a decline did not go out; trying again");
                    sleep(wait).await;
                    wait = (wait * 2).min(Duration::from_secs(8));
                }
                Err(error) => return Err(error),
            }
        }
    }

    /// The form in which the ring `event_id` of `room_id` is declined: as it was heard here,
    /// or else as the homeserver has it (one declined from its notification before this
    /// device heard it). The first form where that cannot be told.
    async fn decline_form(&self, room_id: &str, event_id: &EventId) -> Decline {
        let heard = self
            .ringer
            .forms
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|(id, _)| id == event_id)
            .map(|(_, form)| form.clone());
        if let Some(form) = heard {
            return form;
        }
        let Ok(room) = self.room(room_id) else {
            return Decline::First;
        };
        let fetched =
            matrix_sdk::timeout::timeout(room.event(event_id, None), Duration::from_secs(3)).await;
        let Ok(Ok(event)) = fetched else {
            return Decline::First;
        };
        match received_in(event.raw()) {
            Some(Received::Invite(invite)) if newer_shape(&invite) => Decline::Invite(invite),
            _ => Decline::First,
        }
    }

    /// Takes the ring of a room away, as when it is answered, without a word to anyone: a
    /// call joined in the room within a minute answers it, and rings nobody.
    pub fn dismiss_ring(&self, room_id: &str) {
        let on = self
            .ringer
            .rings
            .borrow()
            .iter()
            .find(|ring| ring.room_id == room_id)
            .cloned();
        if let Some(on) = on
            && let (Ok(room), Ok(event_id)) = (
                <&RoomId>::try_from(room_id),
                OwnedEventId::try_from(on.event_id.as_str()),
            )
        {
            let mut lately = self
                .ringer
                .lately
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let before = lately.get(room).filter(|rung| rung.event_id == event_id);
            let membership = before.and_then(|rung| rung.membership.clone());
            let sent = before.and_then(|rung| rung.sent);
            lately.insert(
                room.to_owned(),
                Rung {
                    event_id,
                    membership,
                    caller: OwnedUserId::try_from(on.caller.user_id).ok(),
                    sent,
                    video: on.video,
                    until: on
                        .until
                        .max(self.ringer.clock.here() + ANSWER_JOINS_WITHIN_MS),
                },
            );
        }
        self.take_ring_away(room_id);
    }

    /// Takes the ring of a room away, without a word to anyone.
    fn take_ring_away(&self, room_id: &str) {
        self.ringer.rings.send_if_modified(|all| {
            let before = all.len();
            all.retain(|ring| ring.room_id != room_id);
            all.len() != before
        });
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::clock::now_ms;

    const ME: &str = "@me:x";
    const THEM: &str = "@them:x";

    /// [`super::heard_of`], of an event as it comes to a device that has learned nothing of
    /// the homeserver's clock.
    fn heard_of(raw: &Raw<AnySyncTimelineEvent>, own: &UserId, two: bool) -> Option<Heard> {
        super::heard_of(raw, own, two, Clock::default().by(raw))
    }

    fn raw(event: &serde_json::Value) -> Raw<AnySyncTimelineEvent> {
        Raw::new(event).unwrap().cast_unchecked()
    }

    /// An `m.rtc.invite` from them, sent at `sent`, with `content` over the rest.
    fn invite(sent: u64, content: &serde_json::Value) -> serde_json::Value {
        let mut event = json!({
            "type": "m.rtc.invite", "event_id": "$invite", "sender": THEM,
            "origin_server_ts": sent,
            "content": {
                "slot_id": "m.call#ROOM", "sticky_key": "m.call#ROOM", "sender_ts": sent,
                "lifetime": 90_000, "m.mentions": { "user_ids": [ME] },
            },
            "sticky": { "duration_ms": 120_000 },
        });
        for (key, value) in content.as_object().unwrap() {
            event["content"][key] = value.clone();
        }
        event
    }

    /// The same content under the older name, as MSC4075's unstable name for it.
    fn under_the_older_name(mut event: serde_json::Value) -> serde_json::Value {
        event["type"] = json!(notification::EVENT_TYPE);
        event
    }

    /// The form of an invitation of the newer shape from them under `kind`, keyed on `slot`,
    /// that came sticky.
    fn invitation(kind: &str, slot: &str) -> Form {
        let content = json!({
            "slot_id": slot, "sticky_key": slot, "sender_ts": 1_000, "lifetime": 90_000,
            "m.mentions": { "room": true },
        });
        let Some(Received::Invite(invite)) = received(kind, &content) else {
            panic!("an invitation");
        };
        Form::Invite {
            invite,
            sticky: true,
        }
    }

    /// The type and content of the decline of the ring `event_id` of a form, where it is the
    /// sticky one vermiculatum makes.
    fn sticky_decline(form: &Form, event_id: &str) -> Option<(&'static str, serde_json::Value)> {
        match form.decline() {
            Decline::Invite(invite) => Some(invite.decline(event_id)),
            Decline::First => None,
        }
    }

    #[test]
    fn an_invitation_rings_in_a_conversation_of_two_and_is_told_of_elsewhere() {
        let me = UserId::parse(ME).unwrap();
        let event = raw(&invite(now_ms() - 1_000, &json!({})));
        let in_two = heard_of(&event, &me, true).expect("an invitation for me");
        assert_eq!(in_two.kind, Kind::Ring);
        assert_eq!(in_two.caller, THEM);
        assert_eq!(in_two.membership, None);
        assert!(matches!(in_two.form, Form::Invite { sticky: true, .. }));
        assert!(in_two.form.is_stable());
        assert_eq!(in_two.form.slot(), Some("m.call#ROOM"));
        // Declined with MSC4075's decline, sticky, keyed on the invitation.
        assert_eq!(
            sticky_decline(&in_two.form, "$invite"),
            Some((
                notification::STABLE_DECLINE_EVENT_TYPE,
                json!({
                    "m.relates_to": { "rel_type": "m.reference", "event_id": "$invite" },
                    "sticky_key": "$invite", "msc4354_sticky_key": "$invite",
                })
            ))
        );
        let in_more = heard_of(&event, &me, false).expect("an invitation for me");
        assert_eq!(in_more.kind, Kind::Notification);
        // For the room, as for the user by name.
        let everyone = raw(&invite(
            now_ms() - 1_000,
            &json!({ "m.mentions": { "room": true } }),
        ));
        assert_eq!(heard_of(&everyone, &me, true).unwrap().kind, Kind::Ring);
        // Not for someone else, nor from the user.
        let others = raw(&invite(
            now_ms() - 1_000,
            &json!({ "m.mentions": { "user_ids": [THEM] } }),
        ));
        assert!(heard_of(&others, &me, true).is_none());
        let them = UserId::parse(THEM).unwrap();
        assert!(heard_of(&everyone, &them, true).is_none());
        // A `notification_type` it should not have says nothing: the room does.
        let typed = raw(&invite(
            now_ms() - 1_000,
            &json!({ "notification_type": "ring" }),
        ));
        assert_eq!(
            heard_of(&typed, &me, false).unwrap().kind,
            Kind::Notification
        );
    }

    /// The shape MSC4075 has now under the older name, its unstable one, is an invitation as
    /// under the stable name: it rings in a conversation of two only, is declined in the
    /// shape MSC4075 has now, and is withdrawn under its own name.
    #[test]
    fn the_newer_shape_under_the_older_name_is_an_invitation() {
        let me = UserId::parse(ME).unwrap();
        let event = under_the_older_name(invite(now_ms() - 1_000, &json!({})));
        assert!(is_invitation(&raw(&event)));
        let heard = heard_of(&raw(&event), &me, true).expect("an invitation for me");
        assert_eq!(heard.kind, Kind::Ring);
        assert!(matches!(heard.form, Form::Invite { sticky: true, .. }));
        assert!(!heard.form.is_stable());
        assert_eq!(heard.form.slot(), Some("m.call#ROOM"));
        // Declined with MSC4310's decline in MSC4075's shape.
        let (kind, content) = sticky_decline(&heard.form, "$invite").unwrap();
        assert_eq!(kind, notification::DECLINE_EVENT_TYPE);
        assert_eq!(content["msc4354_sticky_key"], "$invite");
        assert_eq!(notification::declined_event_id(&content), Some("$invite"));
        assert_eq!(
            heard_of(&raw(&event), &me, false).unwrap().kind,
            Kind::Notification
        );
        // In MSC4354's unstable spelling as well, and without a slot of its own.
        let mut unstable = event.clone();
        let content = unstable["content"].as_object_mut().unwrap();
        content.remove("sticky_key");
        content.remove("slot_id");
        content.insert("msc4354_sticky_key".to_owned(), json!("m.call#ROOM"));
        unstable["msc4354_sticky"] = unstable["sticky"].take();
        let heard = heard_of(&raw(&unstable), &me, true).unwrap();
        assert_eq!(heard.kind, Kind::Ring);
        assert_eq!(heard.form.slot(), Some("m.call#ROOM"));
        // The SDK cannot read it (ruma requires `notification_type` there): read as the
        // `m.rtc.invite` it is.
        assert!(raw(&event).deserialize().is_err());
        let read = readable(&raw(&event)).expect("readable");
        assert_eq!(read.event_type().to_string(), INVITE_TYPE);
        assert_eq!(read.event_id().as_str(), "$invite");
    }

    /// The first form as the reference client sends it now, sticky with a `notification_type`
    /// and MSC4354's unstable sticky key, says itself whether it rings, as before.
    #[test]
    fn a_sticky_word_of_the_first_form_says_itself_whether_it_rings() {
        let me = UserId::parse(ME).unwrap();
        let sent = now_ms() - 1_000;
        let word = json!({
            "type": notification::EVENT_TYPE, "event_id": "$ring", "sender": THEM,
            "origin_server_ts": sent, "msc4354_sticky": { "duration_ms": 90_000 },
            "content": {
                "slot_id": "m.call#ROOM", "msc4354_sticky_key": "m.call#ROOM",
                "m.mentions": { "user_ids": [], "room": true }, "notification_type": "ring",
                "m.relates_to": { "rel_type": "m.reference", "event_id": "$membership" },
                "sender_ts": sent, "lifetime": 90_000,
            },
        });
        assert!(!is_invitation(&raw(&word)));
        let heard = heard_of(&raw(&word), &me, false).unwrap();
        assert_eq!(heard.kind, Kind::Ring);
        assert_eq!(
            heard.form,
            Form::Notification {
                slot: Some("m.call#ROOM".to_owned())
            }
        );
        assert_eq!(heard.form.decline(), Decline::First);
        assert_eq!(sticky_decline(&heard.form, "$ring"), None);
        assert_eq!(heard.membership.as_ref().unwrap().as_str(), "$membership");
    }

    #[test]
    fn an_invitation_holds_from_its_making_and_no_later_than_the_server_took_it() {
        let me = UserId::parse(ME).unwrap();
        let sent = now_ms() - 10_000;
        let held = heard_of(&raw(&invite(sent, &json!({}))), &me, true).unwrap();
        assert_eq!(held.until, sent + 90_000);
        // Made by a clock five seconds ahead: from when the server took it (the first form
        // allowed twenty seconds).
        let ahead = invite(sent, &json!({ "sender_ts": sent + 5_000 }));
        assert_eq!(
            heard_of(&raw(&ahead), &me, true).unwrap().until,
            sent + 90_000
        );
        // Under the older name the reference client's twenty seconds hold.
        assert_eq!(
            heard_of(&raw(&under_the_older_name(ahead)), &me, true)
                .unwrap()
                .until,
            sent + 95_000
        );
        // Never more than two minutes.
        let long = raw(&invite(sent, &json!({ "lifetime": 600_000 })));
        assert_eq!(heard_of(&long, &me, true).unwrap().until, sent + 120_000);
    }

    #[test]
    fn a_ring_holds_as_long_on_a_device_whose_clock_is_wrong() {
        let me = UserId::parse(ME).unwrap();
        for (wrong_by, older) in [
            (60_000, false),
            (60_000, true),
            (-60_000, false),
            (0, false),
        ] {
            let mut said = invite(now_ms() - 1_000, &json!({}));
            said["unsigned"] = json!({ "age": 1_000 });
            if older {
                said = under_the_older_name(said);
            }
            let clock = Clock::wrong_by(wrong_by);
            let left = |event: &Raw<AnySyncTimelineEvent>, dated: Dated| {
                let heard = super::heard_of(event, &me, true, dated).unwrap();
                i64::try_from(heard.until).unwrap() - i64::try_from(clock.here()).unwrap()
            };
            let event = raw(&said);
            let lasts = left(&event, clock.by(&event));
            assert!(
                (88_000..=89_100).contains(&lasts),
                "{lasts} ms left, {wrong_by} ms off"
            );
            // By this device's clock alone, as one that comes with no word of its age.
            if wrong_by > 0 {
                let alone = left(&event, clock.by_late(&event));
                assert!((28_000..=29_100).contains(&alone), "{alone} ms left");
            }
        }
    }

    #[test]
    fn a_withdrawal_is_no_word_of_a_call() {
        let me = UserId::parse(ME).unwrap();
        for (kind, key) in [
            ("m.rtc.invite", "sticky_key"),
            (notification::EVENT_TYPE, "sticky_key"),
            (notification::EVENT_TYPE, "msc4354_sticky_key"),
        ] {
            let mut back = invite(now_ms() - 1_000, &json!({}));
            back["type"] = json!(kind);
            back["content"] = json!({ key: "m.call#ROOM" });
            assert!(
                matches!(
                    received_in(&raw(&back)),
                    Some(Received::Withdrawn { sticky_key }) if sticky_key == "m.call#ROOM"
                ),
                "{kind} {key}"
            );
            assert!(heard_of(&raw(&back), &me, true).is_none());
            assert!(!is_invitation(&raw(&back)));
        }
        // Redacted, it says nothing at all.
        let mut redacted = invite(now_ms() - 1_000, &json!({}));
        redacted["content"] = json!({});
        assert!(received_in(&raw(&redacted)).is_none());
    }

    #[test]
    fn an_invitation_says_whether_it_came_sticky() {
        let me = UserId::parse(ME).unwrap();
        let mut plain = invite(now_ms() - 1_000, &json!({}));
        plain.as_object_mut().unwrap().remove("sticky");
        let form = |event: serde_json::Value| heard_of(&raw(&event), &me, true).map(|h| h.form);
        let heard = form(plain.clone()).expect("an invitation for me");
        assert!(matches!(heard, Form::Invite { sticky: false, .. }));
        assert!(heard.is_stable());
        assert_eq!(heard.slot(), Some("m.call#ROOM"));
        let mut unstable = plain.clone();
        unstable["msc4354_sticky"] = json!({ "duration_ms": 120_000 });
        assert!(matches!(
            form(unstable),
            Some(Form::Invite { sticky: true, .. })
        ));
        // Without its sticky key, or with another than its slot, it is none (MSC4075).
        let mut keyless = plain.clone();
        keyless["content"]
            .as_object_mut()
            .unwrap()
            .remove("sticky_key");
        assert_eq!(form(keyless), None);
        plain["content"]["sticky_key"] = json!("m.call#other");
        assert_eq!(form(plain), None);
    }

    #[test]
    fn the_first_form_says_itself_whether_it_rings() {
        let me = UserId::parse(ME).unwrap();
        let sent = now_ms() - 1_000;
        let word_as = |name: &str, kind: &str| {
            raw(&json!({
                "type": name, "event_id": "$ring", "sender": THEM,
                "origin_server_ts": sent, "content": {
                    "m.mentions": { "room": true }, "notification_type": kind,
                    "sender_ts": sent, "lifetime": 30_000,
                },
            }))
        };
        let word = |kind: &str| word_as(notification::EVENT_TYPE, kind);
        // Under the stable name an earlier MSC4075 gave it, as ruma sends it, as under the
        // unstable one.
        let named = heard_of(&word_as(EVENT_TYPES[1], "ring"), &me, false).unwrap();
        assert_eq!(named.kind, Kind::Ring);
        assert_eq!(named.form, Form::Notification { slot: None });
        assert_eq!(named.until, sent + 30_000);
        // Whatever the room.
        assert_eq!(
            heard_of(&word("ring"), &me, false).unwrap().kind,
            Kind::Ring
        );
        assert_eq!(
            heard_of(&word("notification"), &me, true).unwrap().kind,
            Kind::Notification
        );
        assert_eq!(
            heard_of(&word("ring"), &me, true).unwrap().form,
            Form::Notification { slot: None }
        );
        // One it does not know does not ring.
        assert_eq!(
            heard_of(&word("shout"), &me, true).unwrap().kind,
            Kind::Notification
        );
    }

    /// The apps say "Incoming call" of one that does not say whether to talk or by video.
    #[test]
    fn a_ring_says_whether_it_is_by_video_only_where_its_caller_did() {
        let me = UserId::parse(ME).unwrap();
        let room = RoomId::parse("!r:x").unwrap();
        let sent = now_ms() - 1_000;
        let rung = |event: &serde_json::Value, two: bool| {
            let caller = Person {
                user_id: THEM.to_owned(),
                display_name: None,
                avatar_url: None,
            };
            let heard = heard_of(&raw(event), &me, two).unwrap();
            let ring = heard.ring(&room, String::new(), None, caller);
            (ring.rings, ring.video)
        };
        for (intent, video) in [
            (json!("video"), Some(true)),
            (json!("audio"), Some(false)),
            (json!("screen"), None),
            (json!(null), None),
        ] {
            let word = |kind: &str| {
                let mut event = json!({
                    "type": notification::EVENT_TYPE, "event_id": "$ring", "sender": THEM,
                    "origin_server_ts": sent, "content": {
                        "m.mentions": { "room": true }, "notification_type": kind,
                        "sender_ts": sent, "lifetime": 30_000,
                    },
                });
                if !intent.is_null() {
                    event["content"]["m.call.intent"] = intent.clone();
                }
                event
            };
            assert_eq!(rung(&word("ring"), false), (true, video), "{intent}");
            // One that is only told of is not said to be either.
            assert_eq!(rung(&word("notification"), true), (false, None), "{intent}");
        }
        // The newer shape, which says it in the same place.
        assert_eq!(rung(&invite(sent, &json!({})), true), (true, None));
        let by_video = invite(sent, &json!({ "m.call.intent": "video" }));
        assert_eq!(rung(&by_video, true), (true, Some(true)));
    }

    #[test]
    fn a_withdrawal_takes_back_the_invitation_of_its_sender_key_and_name_since() {
        let withdrawn = Withdrawn::default();
        let room = RoomId::parse("!r:x").unwrap();
        let them = UserId::parse(THEM).unwrap();
        let me = UserId::parse(ME).unwrap();
        let form = invitation(INVITE_TYPE, "m.call#ROOM");
        withdrawn.lock().unwrap().push_back(Withdrawal {
            room_id: room.clone(),
            sender: them.clone(),
            key: "m.call#ROOM".to_owned(),
            stable: true,
            at: 2_000,
        });
        assert!(taken_back(&withdrawn, &room, (&them, 1_000), &form));
        assert!(taken_back(&withdrawn, &room, (&them, 2_000), &form));
        // Not a later invitation, nor another's, another key's, another room's, another
        // name's; nor a word that names no slot, which is no sticky event.
        assert!(!taken_back(&withdrawn, &room, (&them, 3_000), &form));
        assert!(!taken_back(&withdrawn, &room, (&me, 1_000), &form));
        let other_key = invitation(INVITE_TYPE, "m.call#other");
        assert!(!taken_back(&withdrawn, &room, (&them, 1_000), &other_key));
        let other_room = RoomId::parse("!s:x").unwrap();
        assert!(!taken_back(&withdrawn, &other_room, (&them, 1_000), &form));
        let older_name = invitation(notification::EVENT_TYPE, "m.call#ROOM");
        assert!(!taken_back(&withdrawn, &room, (&them, 1_000), &older_name));
        assert!(!taken_back(
            &withdrawn,
            &room,
            (&them, 1_000),
            &Form::Notification { slot: None }
        ));
        // A sticky word of the first form, under the older name: by a withdrawal of that name.
        withdrawn.lock().unwrap().push_back(Withdrawal {
            room_id: room.clone(),
            sender: them.clone(),
            key: "m.call#ROOM".to_owned(),
            stable: false,
            at: 2_000,
        });
        assert!(taken_back(&withdrawn, &room, (&them, 1_000), &older_name));
        assert!(taken_back(
            &withdrawn,
            &room,
            (&them, 1_000),
            &Form::Notification {
                slot: Some("m.call#ROOM".to_owned())
            }
        ));
    }

    #[test]
    fn only_a_ringing_reference_identifies_which_membership_to_answer() {
        let me = UserId::parse(ME).unwrap();
        let sent = now_ms() - 1_000;
        let word = |kind: &str, relation: serde_json::Value| {
            raw(&json!({
                "type": notification::EVENT_TYPE, "event_id": "$ring", "sender": THEM,
                "origin_server_ts": sent, "content": {
                    "m.mentions": { "room": true }, "notification_type": kind,
                    "sender_ts": sent, "lifetime": 30_000, "m.relates_to": relation,
                },
            }))
        };
        let membership = |kind: &str, relation: serde_json::Value| {
            heard_of(&word(kind, relation), &me, true)
                .unwrap()
                .membership
                .map(|id| id.to_string())
        };
        let reference = json!({ "rel_type": "m.reference", "event_id": "$join" });
        assert_eq!(
            membership("ring", reference.clone()).as_deref(),
            Some("$join")
        );
        assert_eq!(membership("notification", reference), None);
        assert_eq!(
            membership(
                "ring",
                json!({ "rel_type": "m.replace", "event_id": "$join" })
            ),
            None
        );
        assert_eq!(
            membership("ring", json!({ "rel_type": "m.reference" })),
            None
        );
    }
}
