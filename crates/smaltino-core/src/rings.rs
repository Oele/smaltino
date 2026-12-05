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

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use futures_util::{StreamExt, pin_mut};
use matrix_sdk::{
    Client, Room,
    event_cache::RedecryptorReport,
    ruma::{
        EventId, MilliSecondsSinceUnixEpoch, OwnedEventId, OwnedRoomId, OwnedUserId, RoomId,
        UserId,
        events::{AnySyncTimelineEvent, rtc::decline::RtcDeclineEventContent},
        serde::Raw,
        time::Instant,
    },
    sleep::sleep,
};
use matrix_sdk_ui::room_list_service::State as ListState;
use serde::Serialize;
use tokio::sync::{broadcast, watch};
use vermiculatum::notification::{self, Kind, Notification};

use crate::{
    App, Callback, Person, Result, Subscription,
    full_rooms::FullRooms,
    parental::Rules,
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
    /// When it stops by itself: milliseconds since 1970.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub until: u64,
    /// The event that said so: tells one ring from the next in the same room.
    pub event_id: String,
}

/// The type the word has while its MSC is not part of Matrix, and the one it gets then.
const EVENT_TYPES: [&str; 2] = [notification::EVENT_TYPE, "m.rtc.notification"];

/// The same for the answer that a ring is declined (MSC4310).
const DECLINE_TYPES: [&str; 2] = ["org.matrix.msc4310.rtc.decline", "m.rtc.decline"];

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
    /// The rings that ran out unanswered: the one who called gave up, or it was over.
    missed: broadcast::Sender<Ring>,
    /// The events that rang already (see [`HeardBefore`]): one declined from its
    /// notification before this device heard it is put among them, so that it never rings.
    heard_before: HeardBefore,
    /// The rings of each room that were on lately or were answered here (see [`Lately`]).
    lately: Lately,
    /// The rings taken away by their event before they rang (see [`Taken`]).
    taken: Taken,
    /// Stirs the rings on to look at once (see [`Ears::stirred`]).
    stirred: watch::Sender<()>,
    /// When a ring last looked whether it is still wanted (see [`Ears::looked`]).
    looked: watch::Sender<Instant>,
    /// The task that hears what could be read only late (see [`hear_late`]).
    _late: Subscription,
    /// The task that keeps the rooms that ring delivered in full (see [`keep_rung_in_full`]).
    _in_full: Subscription,
}

/// The events that rang already, the latest of them: an event comes by at every start,
/// and one that could be read only late comes by a second time when it can.
type HeardBefore = Arc<Mutex<VecDeque<OwnedEventId>>>;

/// The rings this account sent, the latest of them, with when they went out: what a
/// decline refers to is looked up here.
type OwnRings = Arc<Mutex<VecDeque<(OwnedEventId, u64)>>>;

/// The ring of each room that is on, or was answered here, until when a call joined in that
/// room answers it: such a call rings nobody (`calls.rs`). An iPhone that answered a ring
/// from Element X before its sync showed Element X in the call rang it back, which Element X
/// heard once it had hung up (build 1238, 3 December 2026).
type Lately = Arc<Mutex<HashMap<OwnedRoomId, Rung>>>;

/// The rings taken away by their event (answered or declined from their notification),
/// the latest of them: one that was still looking for the one who called does not ring.
type Taken = Arc<Mutex<VecDeque<OwnedEventId>>>;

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
    /// Until when a call joined in the room answers it: milliseconds since 1970.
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
    /// Until when it is sticky, at the latest: milliseconds since 1970.
    until: u64,
}

impl UnreadSticky {
    /// Keeps an event of `room_id` that came, where it is a sticky one that could not be
    /// read; lets go of those no longer sticky.
    fn hear(&self, raw: &Raw<AnySyncTimelineEvent>, room_id: &RoomId) {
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
        let sent: u64 = sent.get().into();
        let now = now_ms();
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

    /// Whether one of `user` is sticky still in `room_id`: they may be in its call by it.
    /// (What it is cannot be told: a membership, sent again or not, or a leave.)
    fn sticky_from(&self, room_id: &RoomId, user: &UserId) -> bool {
        let now = now_ms();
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
    unread: UnreadSticky,
    /// Told of every event sync brings, once it is stored: the rings on look at once
    /// whether they are still wanted, rather than at their next [`LOOK_EVERY`].
    stirred: watch::Sender<()>,
    /// When a ring on last looked with what this device holds (not while it is paused),
    /// and did what it found: went on, or was over and taken away.
    looked: watch::Sender<Instant>,
}

impl Ears {
    /// Whatever an event means here: a ring, one of our own, or a ring declined; or a
    /// sticky event that could not be read.
    fn take(&self, raw: &Raw<AnySyncTimelineEvent>, room: &Room) {
        self.stirred.send_replace(());
        self.unread.hear(raw, room.room_id());
        if let Some(heard) = hear(raw, room) {
            if !self.rules.borrow().allows(room) {
                return;
            }
            take_up(heard, room.clone(), self);
        } else {
            self.notice(raw, room);
        }
    }

    /// A ring of our own, which may be declined later; or a ring declined. Declined on
    /// another device of ours, it stops ringing here; declined by someone else, the call
    /// it was for is told.
    fn notice(&self, raw: &Raw<AnySyncTimelineEvent>, room: &Room) {
        let (Ok(Some(kind)), Ok(Some(sender))) = (
            raw.get_field::<String>("type"),
            raw.get_field::<OwnedUserId>("sender"),
        ) else {
            return;
        };
        let own = sender == room.own_user_id();
        if own && EVENT_TYPES.contains(&kind.as_str()) {
            let (Ok(Some(event_id)), Ok(Some(sent))) = (
                raw.get_field::<OwnedEventId>("event_id"),
                raw.get_field::<MilliSecondsSinceUnixEpoch>("origin_server_ts"),
            ) else {
                return;
            };
            let mut mine = self
                .own_rings
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if !mine.iter().any(|(id, _)| *id == event_id) {
                if mine.len() == REMEMBERED {
                    mine.pop_front();
                }
                mine.push_back((event_id, sent.get().into()));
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
            .and_then(|content| {
                content["m.relates_to"]["event_id"]
                    .as_str()
                    .map(str::to_owned)
            })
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
        let sent = self
            .own_rings
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|(id, _)| *id == of)
            .map(|(_, sent)| *sent);
        if let Some(sent) = sent {
            let _ = self.declines.send(Declined {
                room_id: room.room_id().to_owned(),
                by: sender,
                sent,
            });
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
    /// When it stops holding: milliseconds since 1970.
    pub(crate) until: u64,
}

impl Heard {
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
            until: self.until,
            event_id: self.event_id.to_string(),
        }
    }
}

pub(crate) fn now_ms() -> u64 {
    MilliSecondsSinceUnixEpoch::now().get().into()
}

impl Ringer {
    pub(crate) fn new(
        client: &Client,
        rules: watch::Receiver<Rules>,
        full_rooms: Arc<FullRooms>,
    ) -> Self {
        let (rings, _) = watch::channel(Vec::new());
        let (declines, _) = broadcast::channel(16);
        let (missed, _) = broadcast::channel(16);
        let heard_before = HeardBefore::default();
        let lately = Lately::default();
        let taken = Taken::default();
        let (stirred, _) = watch::channel(());
        let (looked, _) = watch::channel(Instant::now());
        let ears = Ears {
            rings: rings.clone(),
            rules,
            heard_before: heard_before.clone(),
            own_rings: OwnRings::default(),
            declines: declines.clone(),
            missed: missed.clone(),
            lately: lately.clone(),
            taken: taken.clone(),
            unread: UnreadSticky::default(),
            stirred: stirred.clone(),
            looked: looked.clone(),
        };
        // Every event of every room passes by here, decrypted where it could be; the SDK
        // waits for this before it goes on, so what takes time happens on the side.
        client.add_event_handler({
            let ears = ears.clone();
            move |raw: Raw<AnySyncTimelineEvent>, room: Room| {
                let ears = ears.clone();
                async move { ears.take(&raw, &room) }
            }
        });
        let late = Subscription::spawn(hear_late(client.clone(), ears));
        let in_full = Subscription::spawn(keep_rung_in_full(rings.subscribe(), full_rooms));
        Self {
            rings,
            declines,
            missed,
            heard_before,
            lately,
            taken,
            stirred,
            looked,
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

/// Puts a ring on for what was heard, unless that event rang before. One answered from its
/// notification before it was heard here learns who called (see [`Lately`]).
fn take_up(heard: Heard, room: Room, ears: &Ears) {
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

/// Hears the word of a call that could be read only after it had arrived.
///
/// In an encrypted room an event and the key to it travel on two connections. The word
/// that a call has started is often the first thing its sender says in the room, with a
/// new key: when it is there before its key, the handler above gets something it cannot
/// read, and is not called again when the SDK reads it after all. The one called was then
/// never rung, though the room showed the caller in the call (once in three or four full
/// checks, and in a soak, on 2026-11-14). The SDK reports what it could decrypt late;
/// those events are looked at here.
async fn hear_late(client: Client, ears: Ears) {
    let Some(cache) = client.event_cache() else {
        return;
    };
    let reports = cache.subscribe_to_decryption_reports();
    pin_mut!(reports);
    while let Some(report) = reports.next().await {
        let Ok(RedecryptorReport::ResolvedUtds { room_id, events }) = report else {
            continue;
        };
        let Some(room) = client.get_room(&room_id) else {
            continue;
        };
        let Ok((cache, _handles)) = crate::rooms::event_cache(&room).await else {
            continue;
        };
        for event_id in &events {
            let Ok(Some(event)) = cache.find_event(event_id).await else {
                continue;
            };
            tracing::debug!(%event_id, "an event could be read only late");
            ears.take(event.raw(), &room);
        }
    }
}

/// Whether an event is the word that a call has started, meant for this user and still
/// holding: and then what it says. (Not one that has run out: the latest events of every
/// room come by again at each start.)
fn hear(raw: &Raw<AnySyncTimelineEvent>, room: &Room) -> Option<Heard> {
    heard_of(raw, room.own_user_id()).filter(|heard| now_ms() < heard.until)
}

/// Whether an event is the word that a call has started that rings for `own` now: the ring
/// is its notice, and what became of it is said when it ends ("Missed call", or nothing
/// where it was answered), so it is not announced as a message as well (`announcements.rs`),
/// as a device woken for it does not (`woken.rs`). One that only tells of a call does not
/// ring, nor one whose time is up.
pub(crate) fn rings_for(raw: &Raw<AnySyncTimelineEvent>, own: &UserId) -> bool {
    heard_of(raw, own).is_some_and(|heard| heard.kind == Kind::Ring && now_ms() < heard.until)
}

/// Whether an event is the word that a call has started, meant for `own`: from someone
/// else, and for them by name or as one of the room. And then what it says, whether it
/// still holds or not (`until`): a device woken for it after its time has a call to say
/// was missed (`woken.rs`).
pub(crate) fn heard_of(raw: &Raw<AnySyncTimelineEvent>, own: &UserId) -> Option<Heard> {
    let kind: String = raw.get_field("type").ok()??;
    if !EVENT_TYPES.contains(&kind.as_str()) {
        return None;
    }
    let content: serde_json::Value = raw.get_field("content").ok()??;
    let caller: OwnedUserId = raw.get_field("sender").ok()??;
    let event_id: OwnedEventId = raw.get_field("event_id").ok()??;
    let sent: u64 = raw
        .get_field::<MilliSecondsSinceUnixEpoch>("origin_server_ts")
        .ok()??
        .get()
        .into();
    let said = Notification::parse(&content).ok()?;
    let mentioned =
        said.mentions.room || said.mentions.user_ids.iter().any(|id| id == own.as_str());
    if caller == own || !mentioned {
        return None;
    }
    Some(Heard {
        event_id,
        membership: ring_membership(&content, said.kind()),
        caller,
        sent,
        kind: said.kind().unwrap_or(Kind::Notification),
        until: said.expires_ts(sent, now_ms()),
    })
}

/// A ring can identify the exact membership the caller published. Replies, other
/// relations, and notifications that merely announce a group call do not select it.
fn ring_membership(content: &serde_json::Value, kind: Option<Kind>) -> Option<OwnedEventId> {
    let relation = &content["m.relates_to"];
    if kind != Some(Kind::Ring) || relation["rel_type"] != "m.reference" {
        return None;
    }
    OwnedEventId::try_from(relation["event_id"].as_str()?).ok()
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

/// [`ring`], once it is known not to have been over before.
async fn ring_until_over(heard: Heard, room: Room, ears: Ears) {
    let (event_id, caller_id, sent) = (heard.event_id.clone(), heard.caller.clone(), heard.sent);
    let membership = heard.membership.clone();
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
        unread,
        stirred,
        looked,
        ..
    } = ears;
    let mut stirred = stirred.subscribe();
    let own = room.own_user_id().to_owned();
    match before_ringing(&ring, (&caller_id, sent), &room, &taken, &unread).await {
        Before::Ring => {}
        Before::Missed => return said_missed(&ring, &missed, &lately, room.room_id()),
        Before::Nothing => return,
    }
    rings.send_modify(|all| {
        // One ring to a room: a later one takes the place of an earlier.
        all.retain(|other| other.room_id != ring.room_id);
        all.push(ring.clone());
    });
    lately
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(
            room.room_id().to_owned(),
            Rung {
                event_id,
                membership,
                caller: Some(caller_id.clone()),
                sent: Some(sent),
                until: ring.until,
            },
        );
    let mut began = now_ms();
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
        let now = now_ms();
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
                || (!maybe_there(&unread, room.room_id(), &caller_id)
                    && now.saturating_sub(began) > CALLER_MAY_LAG_MS));
        if given_up || now >= ring.until {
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
/// [`FIRST_LOOKS_FOR_MS`] once it can. Seen there, it rings; left since the ring, it is a
/// missed call, without ringing; neither, it rings all the same, and is given up as before
/// once they stay away ([`CALLER_MAY_LAG_MS`]): their membership may not have come, or not
/// be readable here, and a ring is not lost for that.
async fn before_ringing(
    ring: &Ring,
    (caller, sent): (&UserId, u64),
    room: &Room,
    taken: &Taken,
    unread: &UnreadSticky,
) -> Before {
    let own = room.own_user_id();
    let mut began = now_ms();
    loop {
        if taken
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .any(|id| id.as_str() == ring.event_id)
        {
            return Before::Nothing;
        }
        let now = now_ms();
        if now >= ring.until {
            return Before::Missed;
        }
        // (Not readable while the app is paused: looked at again once it is.)
        if let Some(people) = in_call_as_read(room).await {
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
            if maybe_there(unread, room.room_id(), caller)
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

/// Whether `caller` may be in the call of `room_id` by a membership this device cannot read.
fn maybe_there(unread: &UnreadSticky, room_id: &RoomId, caller: &UserId) -> bool {
    unread.sticky_from(room_id, caller)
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
                caller: before
                    .as_ref()
                    .and_then(|rung| rung.caller.clone())
                    .or_else(|| {
                        known.and_then(|ring| OwnedUserId::try_from(ring.caller.user_id).ok())
                    }),
                sent: before.and_then(|rung| rung.sent),
                event_id: event,
                until: now_ms() + ANSWER_JOINS_WITHIN_MS,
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
        let now = now_ms();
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
            until: on.until,
        })
    }

    /// Sends the word that the ring `event_id` in `room_id` is declined, trying again for
    /// [`DECLINE_TRIED_FOR`] where it does not go out: a decline that is lost leaves the one
    /// who called ringing (an iPhone opened from the ring's notification, 2 December 2026).
    async fn send_decline(&self, room_id: &str, event_id: &str) -> Result<()> {
        let event_id = <&EventId>::try_from(event_id)?.to_owned();
        let until = Instant::now() + DECLINE_TRIED_FOR;
        let mut wait = Duration::from_millis(500);
        loop {
            let sent = async {
                let room = self.room(room_id)?;
                room.send(RtcDeclineEventContent::new(event_id.clone()))
                    .await?;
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
                    until: on.until.max(now_ms() + ANSWER_JOINS_WITHIN_MS),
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
    use super::*;

    #[test]
    fn only_a_ringing_reference_identifies_which_membership_to_answer() {
        let mut content =
            serde_json::json!({"m.relates_to":{"rel_type":"m.reference","event_id":"$join"}});
        assert_eq!(
            ring_membership(&content, Some(Kind::Ring))
                .unwrap()
                .as_str(),
            "$join"
        );
        assert_eq!(ring_membership(&content, Some(Kind::Notification)), None);
        content["m.relates_to"]["rel_type"] = serde_json::json!("m.replace");
        assert_eq!(ring_membership(&content, Some(Kind::Ring)), None);
        content["m.relates_to"] = serde_json::json!({"rel_type":"m.reference"});
        assert_eq!(ring_membership(&content, Some(Kind::Ring)), None);
    }
}
