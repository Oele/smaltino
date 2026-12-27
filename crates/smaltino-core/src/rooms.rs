use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc, LazyLock, Mutex, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use futures_util::{
    StreamExt, pin_mut,
    stream::{BoxStream, SelectAll},
};
use matrix_sdk::{
    Client, EncryptionState, Room, RoomState,
    deserialized_responses::RawAnySyncOrStrippedState,
    event_cache::{EventCacheDropHandles, EventCacheError, RoomEventCache},
    notification_settings::{NotificationSettings, RoomNotificationMode},
    ruma::{
        EventId, MilliSecondsSinceUnixEpoch, OwnedMxcUri, OwnedRoomId, OwnedServerName,
        OwnedUserId, RoomId, UserId,
        api::{
            client::{
                membership::{
                    invite_user::v3::{
                        InvitationRecipient, InviteUserId, Request as InviteUserRequest,
                    },
                    joined_rooms, leave_room,
                },
                room::{
                    Visibility,
                    create_room::v3::{CreationContent, Request as CreateRoomRequest, RoomPreset},
                },
            },
            error::ErrorKind,
        },
        events::{
            InitialStateEvent, StateEventType, TimelineEventType,
            room::{
                encryption::RoomEncryptionEventContent,
                join_rules::{AllowRule, JoinRule, RoomJoinRulesEventContent},
                member::MembershipState,
            },
            space::{child::SpaceChildEventContent, parent::SpaceParentEventContent},
        },
        room::RoomType,
        serde::Raw,
    },
    sleep::sleep,
};
use matrix_sdk_base::RoomInfoNotableUpdateReasons;
use matrix_sdk_ui::{
    eyeball_im::Vector,
    room_list_service::{
        RoomListItem,
        filters::{
            BoxedFilterFn, new_filter_all, new_filter_non_left,
            new_filter_normalized_match_room_name,
        },
    },
    timeline::{LatestEventValue, LatestEventValueLocalState, RoomExt, TimelineDetails},
};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast::error::RecvError, mpsc, watch};

use crate::{
    App, Callback, Error, Person, Result, Subscription,
    joins::Way,
    room_address::new_room_alias,
    stickers::hidden,
    timeline::describe,
    unread_gaps::{Counted, Filling},
};

/// How many rooms the list holds before the interface asks for more.
const PAGE_SIZE: usize = 200;

/// The interface's page as a test set it ([`set_room_page`]); 0 for [`PAGE_SIZE`].
static TEST_PAGE: AtomicUsize = AtomicUsize::new(0);

/// For the tests of the apps: the room lists asked for from now on start with `rooms` rooms
/// and add as many each time more are asked for, so that a test need not make two hundred
/// rooms to reach beyond the first page; 0 for the usual page again. For the whole process.
#[doc(hidden)]
pub fn set_room_page(rooms: usize) {
    TEST_PAGE.store(rooms, Ordering::Relaxed);
}

/// How many rooms the interface's lists hold at first, and add each time more are asked for.
fn interface_page() -> usize {
    match TEST_PAGE.load(Ordering::Relaxed) {
        0 => PAGE_SIZE,
        set => set,
    }
}

/// More rooms than an account has: what the SDK is asked for so that it keeps none back.
const WHOLE_LIST: usize = 1 << 30;

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Membership {
    Joined,
    Invited,
    Knocked,
    Left,
    Banned,
}

/// A quick filter in the conversation list. A space can narrow each of these views.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoomListFilter {
    All,
    Unread,
    Direct,
    Favourites,
    Rooms,
    Mentions,
    Invitations,
}

#[derive(Debug)]
struct ConversationScope {
    filters: Vec<RoomListFilter>,
    room_ids: Option<BTreeSet<String>>,
}

impl ConversationScope {
    fn new(mut filters: Vec<RoomListFilter>, room_ids: Option<Vec<String>>) -> Self {
        filters.retain(|f| *f != RoomListFilter::All);
        Self {
            filters,
            room_ids: room_ids.map(|ids| ids.into_iter().collect()),
        }
    }

    async fn includes(&self, room: &Room, gaps: &Filling) -> bool {
        if self
            .room_ids
            .as_ref()
            .is_some_and(|ids| !ids.contains(room.room_id().as_str()))
        {
            return false;
        }
        if has_joined_successor(room) {
            return false;
        }
        let filters = &self.filters;
        if room.state() == RoomState::Invited && !accepted_lately(room) {
            // With no selection the list includes its invitations section.
            return filters.iter().all(|f| *f == RoomListFilter::Invitations);
        }
        // A space is no conversation: only there where it is asked for by its ID, as its own
        // page does (the rooms of a space are asked for without the spaces inside it).
        if room.is_space() {
            return filters.is_empty() && self.room_ids.is_some();
        }
        if filters.contains(&RoomListFilter::Invitations) {
            return false;
        }
        if filters.contains(&RoomListFilter::Favourites) && !room.is_favourite() {
            return false;
        }
        let direct = filters.contains(&RoomListFilter::Direct);
        let rooms = filters.contains(&RoomListFilter::Rooms);
        if direct && rooms {
            return false;
        }
        if (direct || rooms) && room.is_direct().await.unwrap_or(false) != direct {
            return false;
        }
        // Every mention is unread. Count once even with both chips selected.
        if filters.contains(&RoomListFilter::Mentions) {
            return unread(room, gaps).await.mentions > 0;
        }
        if filters.contains(&RoomListFilter::Unread) && !room.is_marked_unread() {
            let count = unread(room, gaps).await;
            return count.messages > 0 || count.notifications > 0 || count.mentions > 0;
        }
        true
    }
}

// Keep the old room reachable until its successor has actually been joined.
pub(crate) fn has_joined_successor(room: &Room) -> bool {
    room.successor_room()
        .and_then(|next| room.client().get_room(&next.room_id))
        .is_some_and(|next| next.state() == RoomState::Joined)
}

fn name_filter(query: &str) -> BoxedFilterFn {
    let mut filters: Vec<BoxedFilterFn> = vec![Box::new(new_filter_non_left())];
    let query = query.trim();
    if !query.is_empty() {
        filters.push(Box::new(new_filter_normalized_match_room_name(query)));
    }
    Box::new(new_filter_all(filters))
}

/// The most recent event worth showing under a room's name.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LatestEvent {
    /// Display name of the sender, or their user ID.
    pub sender: String,
    pub is_own: bool,
    pub text: String,
    /// Milliseconds since the Unix epoch.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub timestamp: u64,
    // This local message or an earlier one blocking it could not be sent.
    pub is_failed: bool,
}

/// One row of the room list.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
// What a room is and how it stands are separate yes-or-no facts, each shown by itself.
#[allow(clippy::struct_excessive_bools)]
pub struct RoomSummary {
    pub id: String,
    pub name: String,
    /// `mxc://` URI of the room's avatar.
    pub avatar_url: Option<String>,
    /// What the room is about, if anyone said.
    pub topic: Option<String>,
    pub membership: Membership,
    pub is_direct: bool,
    /// For a conversation with one other person: who that is (their presence and status
    /// go with the conversation).
    pub direct_with: Option<String>,
    /// The other one of a conversation of two, with nobody else in it or invited: what either says
    /// there needs no name or picture to tell who said it. (Somebody may have written in it who
    /// has left since; what they wrote does.)
    pub alone_with: Option<String>,
    /// Who can be called here by voice or by video: the other one of an encrypted conversation
    /// of two, with nobody else in it or invited (`person_calls.rs`).
    pub call_partner: Option<String>,
    /// Whether the user may start a call here, or join the one there is: the room's power
    /// levels can keep that to some members. False in a room the user is not in.
    pub may_call: bool,
    /// The room that replaced this one in an upgrade, if one did: this one is no longer used.
    pub replaced_by: Option<String>,
    /// The room this one replaced in an upgrade, where the user is in it: its earlier
    /// messages are there.
    pub replaces: Option<String>,
    pub is_encrypted: bool,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub unread_messages: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub unread_notifications: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub unread_mentions: u64,
    pub marked_unread: bool,
    /// Whether the user keeps the room among their favourites.
    pub is_favourite: bool,
    /// Whether the user put the room aside as of low priority: last in the list. Never a
    /// favourite at the same time.
    pub is_low_priority: bool,
    /// Whether anyone may join the room: then its pictures are strangers' as far as the
    /// rule "pictures in private rooms only" goes (`pictures.rs`).
    pub is_public: bool,
    /// Whether this is a space: not a conversation, but a group of rooms.
    pub is_space: bool,
    /// Whether the user muted the room: nothing of it is heard, as they chose for it (on this
    /// device or another). The list marks it so, as Element X does. Only a room the user is
    /// in can be muted.
    pub is_muted: bool,
    /// How many people have joined.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub member_count: u64,
    /// For an invitation: who sent it.
    pub inviter: Option<Person>,
    /// Who is in a call in this room right now, the one who has been longest first; a
    /// person who is in it on two devices is named once. Empty when there is no call.
    pub in_call: Vec<Person>,
    pub latest: Option<LatestEvent>,
    // Whether the group default applies to notifications, including pending invitations.
    pub group_notifications: bool,
}

/// A room's picture; a conversation with one other person borrows theirs if it has none.
fn avatar_of(room: &Room) -> Option<OwnedMxcUri> {
    room.avatar_url()
        .or_else(|| match room.clone_info().heroes() {
            [only] => only.avatar_url.clone(),
            _ => None,
        })
}

/// The people in the room's call: each says so itself, in an event that runs out by itself
/// if their device goes without taking it back. That event is in the room's state, as
/// smaltino's own calls and most apps send it; or it is a sticky event (MSC4354), as the
/// reference client (Element Call) can send it, and nothing in the state then. Read only
/// from the state, such a caller's ring stopped after six seconds as given up, and the
/// list showed no call (2026-12-01).
///
/// Read with vermiculatum, as a call here is made with it: the SDK's own reading knows one
/// way of saying where a call's media goes, and does not count a device that says another.
/// Who has left the room is not in its call, though their membership of it stays behind
/// until it runs out, as vermiculatum has it in a call too.
pub(crate) async fn in_call(room: &Room) -> Vec<Person> {
    in_call_as_read(room).await.unwrap_or_default()
}

/// As [`in_call`], or nothing where the room's state could not be read: while the app is
/// paused its stores are closed (`pause.rs`), and say nobody is in any call.
pub(crate) async fn in_call_as_read(room: &Room) -> Option<Vec<Person>> {
    let members = call_members_as_read(room).await?;
    let mut people: Vec<Person> = Vec::new();
    for membership in members {
        let Ok(user) = UserId::parse(&membership.user_id) else {
            continue;
        };
        if people.iter().any(|person| person.user_id == user.as_str()) {
            continue;
        }
        // Who they are, as far as this device knows without asking the server.
        let member = room.get_member_no_sync(&user).await.ok().flatten();
        if member
            .as_ref()
            .is_some_and(|m| *m.membership() != MembershipState::Join)
        {
            continue;
        }
        people.push(Person {
            user_id: user.to_string(),
            display_name: member.as_ref().and_then(|m| {
                m.display_name()
                    .map(|name| crate::bidi::cleaned(name.to_owned()))
            }),
            avatar_url: member
                .as_ref()
                .and_then(|m| m.avatar_url().map(ToString::to_string)),
        });
    }
    Some(people)
}

/// Keep the event identity of each device for distinguishing an answer from replayed history.
pub(crate) async fn call_members_as_read(room: &Room) -> Option<Vec<vermiculatum::Member>> {
    let events = vermiculatum_matrix_sdk::member_events(room).await.ok()?;
    let now = crate::clock::of(&room.client()).now();
    let slot = vermiculatum::Slot::room_call();
    let mut members: Vec<vermiculatum::Member> =
        vermiculatum::room_state::memberships(&events, &slot, now)
            .into_iter()
            .map(Into::into)
            .collect();
    members.extend(sticky_members(room, &slot, now).await);
    members.sort_by(|a, b| (a.created_ts, &a.event_id).cmp(&(b.created_ts, &b.event_id)));
    Some(members)
}

/// The devices in the room's call by their memberships in sticky events, longest in it
/// first, `now` by the homeserver's clock. Of the memberships the SDK keeps those that count
/// (MSC4354: of each sender's under one key, the one that runs out last), from what sync brings
/// in the timeline and beside it, decrypted once their key is there, until they run out;
/// vermiculatum says
/// which of them put a device in the call. None do in a slot that the room's state closes
/// (MSC4143), as vermiculatum has it in a call; a room without the slot's event goes by
/// the memberships alone.
///
/// Of a room that is not delivered in full the timeline brings its latest event alone
/// (`full_rooms.rs`): a membership with more after it in the same answer comes in the sticky
/// events extension beside it, in either form of sliding sync. (Before 2026-12-01 the room
/// list did not ask for that extension, matrix-sdk-ui's `unstable-msc4354` being off, nor did
/// the bridge to `/v4/sync` in `vendor/` pass it on: such a membership was not seen here.)
async fn sticky_members(
    room: &Room,
    slot: &vermiculatum::Slot,
    now: u64,
) -> Vec<vermiculatum::Member> {
    let mut roster = vermiculatum::sticky::Roster::default();
    roster.extend(sticky_memberships(room, now));
    let members = roster.members(slot, now);
    if members.is_empty() || slot_state(room, slot).await == vermiculatum::SlotState::Closed {
        return Vec::new();
    }
    members
}

/// The memberships of calls in sticky events that the SDK keeps of the room, as vermiculatum
/// reads them: of each sender's under one key the one that counts (MSC4354), decrypted once
/// its key is there, until it runs out; whatever each says, a leave as well. All by the
/// homeserver's clock, `now` too. (The SDK reckons by this device's when one runs out, from
/// the time the homeserver says is left of it.)
pub(crate) fn sticky_memberships(
    room: &Room,
    now: u64,
) -> impl Iterator<Item = vermiculatum::sticky::StickyEvent> {
    typed_sticky_memberships(room, now).map(|(_, event)| event)
}

pub(crate) fn typed_sticky_memberships(
    room: &Room,
    now: u64,
) -> impl Iterator<Item = (TimelineEventType, vermiculatum::sticky::StickyEvent)> {
    let ahead = crate::clock::of(&room.client()).ahead();
    room.sticky_events()
        .live()
        .into_iter()
        .filter(|event| is_call_membership(&event.key.event_type))
        .filter_map(move |event| {
            let event_type =
                vermiculatum::sticky::EventType::of(&event.key.event_type.to_string())?;
            let read: StickyMembership = event.raw().deserialize_as_unchecked().ok()?;
            let sticky_until = ahead.theirs(event.expires_at.get().into());
            let started = read.origin_server_ts.min(now);
            let membership = vermiculatum::sticky::StickyEvent {
                event_id: event.event_id.to_string(),
                event_type,
                sender: event.key.sender.to_string(),
                origin_server_ts: read.origin_server_ts,
                // How long it asked for, as it came (matrix-sdk-crypto carries the field over
                // from the encrypted envelope into the decrypted event); where it does not say,
                // what was left of it when it came says nearly as much.
                sticky_duration_ms: read.sticky.or(read.msc4354_sticky).map_or_else(
                    || sticky_until.saturating_sub(started),
                    |sticky| sticky.duration_ms,
                ),
                sticky_until,
                content: read.content,
            };
            Some((event.key.event_type, membership))
        })
}

/// Whether `user` sent anything of the room's call that this device can read at `since` or
/// after (milliseconds, the homeserver's clock): a membership in room state or in a sticky
/// event, whatever it says. Asked of someone who is not in the call, it says that they left
/// it since. `None` where the room's state could not be read (the app is paused).
pub(crate) async fn membership_since(room: &Room, user: &UserId, since: u64) -> Option<bool> {
    let events = vermiculatum_matrix_sdk::member_events(room).await.ok()?;
    let in_state = events
        .iter()
        .any(|event| event.sender == user.as_str() && event.origin_server_ts >= since);
    let sticky = room.sticky_events().live().iter().any(|event| {
        event.key.sender == user
            && is_call_membership(&event.key.event_type)
            && event
                .raw()
                .get_field::<u64>("origin_server_ts")
                .ok()
                .flatten()
                .is_some_and(|sent| sent >= since)
    });
    Some(in_state || sticky)
}

/// The room-wide call as Element's apps and Vermiculatum spell it, and as MSC4196 does: in the
/// order in which Vermiculatum looks for the slot's state.
pub(crate) const ROOM_CALL_SLOT_IDS: [&str; 2] = ["m.call#ROOM", "m.call#room"];

/// Read the current room-call slot, including rooms created before MSC4196.
async fn slot_state(room: &Room, slot: &vermiculatum::Slot) -> vermiculatum::SlotState {
    for event_type in [
        vermiculatum::STABLE_SLOT_EVENT_TYPE,
        vermiculatum::SLOT_EVENT_TYPE,
    ] {
        for state_key in ROOM_CALL_SLOT_IDS {
            let event = room
                .get_state_event(StateEventType::from(event_type), state_key)
                .await;
            if let Ok(Some(RawAnySyncOrStrippedState::Sync(raw))) = event {
                let content: Option<serde_json::Value> = raw.get_field("content").ok().flatten();
                return slot.state(content.as_ref());
            }
        }
    }
    vermiculatum::SlotState::Missing
}

/// The slot `slot_id` names (MSC4143), with the state keys its event can have: for the room's
/// call both spellings of its ID, its own first. `None` for an ID that names no application.
pub(crate) fn slot_keys(slot_id: &str) -> Option<(vermiculatum::Slot, Vec<&str>)> {
    let (application, id) = slot_id.split_once('#')?;
    if !ROOM_CALL_SLOT_IDS.contains(&slot_id) {
        let slot = vermiculatum::Slot {
            application: application.to_owned(),
            id: id.to_owned(),
        };
        return Some((slot, vec![slot_id]));
    }
    let other = ROOM_CALL_SLOT_IDS.iter().find(|key| **key != slot_id);
    Some((
        vermiculatum::Slot::room_call(),
        std::iter::once(slot_id).chain(other.copied()).collect(),
    ))
}

/// The names of the slot's state event: MSC4143's stable one, and its unstable one.
pub(crate) const SLOT_EVENT_TYPES: [&str; 2] = [
    vermiculatum::STABLE_SLOT_EVENT_TYPE,
    vermiculatum::SLOT_EVENT_TYPE,
];

/// What the room's state says of the slot `slot_id` (MSC4143), as vermiculatum reads it: under
/// either name of the slot's event (see [`slot_keys`]). `Missing` for an ID that names no
/// application, and where the room's state cannot be read.
pub(crate) async fn slot_state_of(room: &Room, slot_id: &str) -> vermiculatum::SlotState {
    let Some((slot, keys)) = slot_keys(slot_id) else {
        return vermiculatum::SlotState::Missing;
    };
    for event_type in SLOT_EVENT_TYPES {
        for state_key in &keys {
            let event = room
                .get_state_event(StateEventType::from(event_type), state_key)
                .await;
            if let Ok(Some(RawAnySyncOrStrippedState::Sync(raw))) = event {
                let content: Option<serde_json::Value> = raw.get_field("content").ok().flatten();
                return slot.state(content.as_ref());
            }
        }
    }
    vermiculatum::SlotState::Missing
}

/// Whether sticky events of this type say who is in a call (MSC4143).
fn is_call_membership(kind: &TimelineEventType) -> bool {
    let kind = kind.to_string();
    kind == vermiculatum::sticky::EVENT_TYPE || kind == vermiculatum::sticky::STABLE_EVENT_TYPE
}

/// What is read of a sticky membership besides what the SDK says of it.
#[derive(Deserialize)]
struct StickyMembership {
    origin_server_ts: u64,
    content: serde_json::Value,
    sticky: Option<StickyFor>,
    msc4354_sticky: Option<StickyFor>,
}

#[derive(Deserialize)]
struct StickyFor {
    duration_ms: u64,
}

/// Wakes the room list when someone's membership of a call in a sticky event comes, goes or
/// runs out in one of the rooms it shows. Of these the SDK tells the list nothing itself:
/// it takes one that sync brings in a room's timeline in only after it has told the list of
/// the room, and one that is read when its key comes later, or that runs out, comes with
/// nothing at all.
#[derive(Default)]
struct StickyCalls {
    rooms: BTreeSet<OwnedRoomId>,
    changes: SelectAll<BoxStream<'static, ()>>,
}

impl StickyCalls {
    /// Watches `rooms` in place of those before. Only a room the user is in has sticky
    /// events.
    fn watch<'a>(&mut self, rooms: impl IntoIterator<Item = &'a Room>) {
        let rooms: Vec<&Room> = rooms
            .into_iter()
            .filter(|room| room.state() == RoomState::Joined)
            .collect();
        let ids: BTreeSet<OwnedRoomId> =
            rooms.iter().map(|room| room.room_id().to_owned()).collect();
        if ids == self.rooms {
            return;
        }
        self.changes = rooms
            .iter()
            .map(|room| {
                let updates = room.sticky_events().subscribe();
                futures_util::stream::unfold(updates, |mut updates| async move {
                    loop {
                        match updates.recv().await {
                            Ok(update) => {
                                let calls = update
                                    .added
                                    .iter()
                                    .chain(&update.updated)
                                    .map(|event| &event.key)
                                    .chain(update.removed.iter().map(|removal| &removal.key))
                                    .any(|key| is_call_membership(&key.event_type));
                                if calls {
                                    return Some(((), updates));
                                }
                            }
                            // Missed some: one of them may have been.
                            Err(RecvError::Lagged(_)) => return Some(((), updates)),
                            Err(RecvError::Closed) => return None,
                        }
                    }
                })
                .boxed()
            })
            .collect();
        self.rooms = ids;
    }

    /// Returns when a membership of a call in a sticky event changed in a room watched.
    async fn changed(&mut self) {
        if self.changes.next().await.is_none() {
            std::future::pending::<()>().await;
        }
    }
}

/// How much of a room is unread, as the list says it.
///
/// The SDK counts on this device: what follows the user's read receipt among the events it
/// holds of the room. That is all of it only where it holds the receipt's event, and all
/// that came after it, in one piece. Where it does not, it counted only part of what is
/// unread:
///
/// - after a fresh sign-in, which brings one message of each room: a room with five
///   messages, one naming the user, said "1" and no mention (24 November 2026);
/// - after a sync answer that brought a room's newest event alone and said "limited", as
///   the list's sync does for every room in which more than one thing happened since the
///   answer before: after a night away, or a moment without a connection, or two messages
///   at once. The SDK took it in after a gap, counted what followed the receipt's event
///   among what it held (that newest event, one), and then let go of all it held of the
///   room but what came after the gap. Every room said "1" on iOS, where the app is paused
///   whenever it is out of sight (25 November 2026).
///
/// The filling of gaps (`unread_gaps.rs`) pages such a room back until the receipt's event
/// is held again, within its limits, and the SDK's count is exact from then on: it leaves
/// out what it decrypted to be an edit or a reaction, which the server, which cannot read
/// an encrypted room, counts. Until then, and where the receipt lies further back than the
/// filling goes, the server's counts, made from all of it, are the better ones where they
/// are larger: those of the unstable form of sliding sync. (Synapse's says 0 for both, and
/// sliding sync as MSC4186 was accepted, `/v4/sync`, has neither. The filling also pages a
/// room without a receipt back to the user's own latest event, so that the device counts a
/// fresh sign-in's rooms itself.) Where the filling gave up on the receipt, what
/// the device counted then is added once a later gap has made the SDK let go of it, so that
/// a room long unread keeps its count without the server's. Looking at the room's events in
/// memory is done only where the server says more than the device, or the filling gave up.
pub(crate) async fn unread(room: &Room, gaps: &Filling) -> Counted {
    let mut mine = Counted::of(room);
    if let Some(before) = gaps.counted_before_gap(room).await {
        mine.messages += before.messages;
        mine.notifications += before.notifications;
        mine.mentions += before.mentions;
    }
    let server = room.unread_notification_counts();
    let says_more = server.notification_count > mine.messages.min(mine.notifications)
        || server.highlight_count > mine.mentions;
    if !says_more {
        return mine;
    }
    if let Some(receipt) = &room.read_receipts().latest_active
        && counted_from(room, &receipt.event_id).await
    {
        return mine;
    }
    Counted {
        messages: mine.messages.max(server.notification_count),
        notifications: mine.notifications.max(server.notification_count),
        mentions: mine.mentions.max(server.highlight_count),
    }
}

/// The event cache of `room`, and what keeps it, as `Room::event_cache` gave them before
/// matrix-sdk 0.20 (which took that away). Every client of this core has the event cache:
/// a client built without it is answered as if the room had none.
pub(crate) async fn event_cache(
    room: &Room,
) -> matrix_sdk::event_cache::Result<(RoomEventCache, Arc<EventCacheDropHandles>)> {
    match room.client().event_cache() {
        Some(cache) => cache.room(room.room_id()).await,
        None => Err(EventCacheError::RoomNotFound {
            room_id: room.room_id().to_owned(),
        }),
    }
}

/// Whether the device counted what is unread in `room` from the event `receipt`, with all
/// that came after it at hand: it holds that event among the room's events in memory. (The
/// SDK counts from there, and lets go of what came before a gap in what sync brought: what
/// it holds in memory is one piece up to the newest event.) Where the room's events cannot
/// be looked at (the stores are closed for a pause), what the device counted is taken.
async fn counted_from(room: &Room, receipt: &EventId) -> bool {
    let Ok((cache, _handles)) = event_cache(room).await else {
        return true;
    };
    cache
        .rfind_map_event_in_memory_by(|event| (event.event_id() == Some(receipt)).then_some(()))
        .await
        .map_or(true, |found| found.is_some())
}

/// Who invited the user to `room`, as the invitation says.
async fn inviter(room: &Room) -> Option<Person> {
    room.invite_details().await.ok().map(|invite| Person {
        user_id: invite.inviter_id.to_string(),
        display_name: invite.inviter.as_ref().and_then(|m| {
            m.display_name()
                .map(|name| crate::bidi::cleaned(name.to_owned()))
        }),
        avatar_url: invite
            .inviter
            .as_ref()
            .and_then(|m| m.avatar_url().map(ToString::to_string)),
    })
}

/// Whether the user muted `room`, which they are in: their own choice for it, as the account's
/// rules have it (never what their general settings give it: those are never "mute").
async fn muted(room: &Room, state: RoomState, heard: &NotificationSettings) -> bool {
    state == RoomState::Joined
        && heard
            .get_user_defined_room_notification_mode(room.room_id())
            .await
            == Some(RoomNotificationMode::Mute)
}

fn latest_event(value: LatestEventValue) -> Option<LatestEvent> {
    let (timestamp, sender, is_own, profile, content, is_failed) = match value {
        LatestEventValue::Remote {
            timestamp,
            sender,
            is_own,
            profile,
            content,
        } => (timestamp, sender, is_own, profile, content, false),
        LatestEventValue::Local {
            timestamp,
            sender,
            profile,
            content,
            state,
        } => {
            let failed = matches!(state, LatestEventValueLocalState::CannotBeSent);
            (timestamp, sender, true, profile, content, failed)
        }
        LatestEventValue::None | LatestEventValue::RemoteInvite { .. } => return None,
    };
    let name = match profile {
        TimelineDetails::Ready(p) => p.display_name,
        _ => None,
    };
    Some(LatestEvent {
        text: describe(&content, &sender, name.as_deref()).preview(),
        sender: name.unwrap_or_else(|| sender.to_string()),
        is_own,
        timestamp: timestamp.0.into(),
        is_failed,
    })
}

/// Summarizes `rooms`, in the order in which they are shown: what was said last comes first, by the
/// time that is shown beside it. The SDK's own order goes by a count the server keeps, which
/// follows that time closely but not exactly. Rooms in which nothing shows, invitations among them,
/// keep the SDK's order, after the others.
async fn summarize_in_order(
    rooms: &[&RoomListItem],
    gaps: &Filling,
    heard: &NotificationSettings,
) -> Vec<RoomSummary> {
    let mut summaries = Vec::with_capacity(rooms.len());
    for room in rooms {
        summaries.push(summarize(room, gaps, heard).await);
    }
    summaries
        .sort_by_key(|room| std::cmp::Reverse(room.latest.as_ref().map(|latest| latest.timestamp)));
    summaries
}

async fn summarize(room: &Room, gaps: &Filling, heard: &NotificationSettings) -> RoomSummary {
    // Only the name the SDK has worked out itself. Computing it here as well would race
    // with the SDK doing so after each sync, and the older result could be the one that
    // stays. Until the SDK has a name the room has none; an update follows when it does.
    let name = room
        .cached_display_name()
        .map_or_default(|name| crate::bidi::cleaned(name.to_string()));
    let latest = latest_event(RoomExt::latest_event(room).await);
    // What the SDK takes the room for. It can take a room the user is in for an invitation
    // again (see `settle`), and go on doing so until something happens in the room: for a
    // minute and more, on a busy machine.
    let mut state = room.state();
    if state == RoomState::Invited {
        if accepted_lately(room) {
            // Joined through this device moments ago: listed as joined at once.
            mend(room);
            state = RoomState::Joined;
        } else if is_member(room).await {
            // The membership this device holds can be out of date too (removed and
            // invited again while it was away): the server is asked before anything is
            // made of it, and the list follows when the SDK has been put right.
            mend(room);
        }
    }
    let inviter = if state == RoomState::Invited {
        inviter(room).await
    } else {
        None
    };
    let unread = unread(room, gaps).await;
    let direct_with = {
        let targets = room.direct_targets();
        let mut people = targets.iter().filter_map(|target| target.as_user_id());
        match (people.next(), people.next()) {
            (Some(one), None) => Some(one.to_owned()),
            _ => None,
        }
    };
    RoomSummary {
        id: room.room_id().to_string(),
        name,
        avatar_url: avatar_of(room).map(|u| u.to_string()),
        topic: room.topic().filter(|topic| !topic.is_empty()),
        membership: match state {
            RoomState::Joined => Membership::Joined,
            RoomState::Invited => Membership::Invited,
            RoomState::Knocked => Membership::Knocked,
            RoomState::Left => Membership::Left,
            RoomState::Banned => Membership::Banned,
        },
        // For an invitation this reads the invitation's own flag.
        is_direct: room.is_direct().await.unwrap_or(false),
        alone_with: direct_with
            .as_deref()
            .filter(|other| crate::person_calls::alone_with(room, other))
            .map(ToString::to_string),
        call_partner: direct_with
            .as_deref()
            .filter(|other| crate::person_calls::callable(room, other))
            .map(ToString::to_string),
        direct_with: direct_with.map(|other| other.to_string()),
        may_call: state == RoomState::Joined && crate::call_answer::may_call(room).await,
        replaced_by: room.successor_room().map(|s| s.room_id.to_string()),
        // Where the old room says so too: any room can name any other as the one it
        // replaced, and only the old room's admins can say which replaced it.
        replaces: room
            .predecessor_room()
            .filter(|p| {
                room.client().get_room(&p.room_id).is_some_and(|old| {
                    old.state() == RoomState::Joined
                        && old
                            .successor_room()
                            .is_some_and(|s| s.room_id == room.room_id())
                })
            })
            .map(|p| p.room_id.to_string()),
        is_encrypted: matches!(room.encryption_state(), EncryptionState::Encrypted),
        unread_messages: unread.messages,
        unread_notifications: unread.notifications,
        unread_mentions: unread.mentions,
        marked_unread: room.is_marked_unread(),
        is_favourite: room.is_favourite(),
        is_low_priority: room.is_low_priority(),
        is_space: room.is_space(),
        is_muted: muted(room, state, heard).await,
        is_public: matches!(room.join_rule(), Some(JoinRule::Public)),
        member_count: room.joined_members_count(),
        inviter,
        in_call: in_call(room).await,
        latest,
        group_notifications: crate::tending::group_notifications(room),
    }
}

/// Whether the user is in the room, going by their own membership as sync brought it.
async fn is_member(room: &Room) -> bool {
    matches!(
        room.get_member_no_sync(room.own_user_id()).await,
        Ok(Some(own)) if *own.membership() == MembershipState::Join
    )
}

/// A join from another device can reach the server before this device's next sync.
/// Check again after the request in case our local view changed while it was in flight.
async fn still_invited(room: &Room) -> Result<bool> {
    let open = || room.state() == RoomState::Invited && !accepted_lately(room);
    if !open() {
        return Ok(false);
    }
    let joined = room.client().send(joined_rooms::v3::Request::new()).await?;
    Ok(open() && !joined.joined_rooms.iter().any(|id| id == room.room_id()))
}

/// A room, for one of the accounts that this process may hold.
type RoomOf = (OwnedUserId, OwnedRoomId);

fn key_of(room: &Room) -> RoomOf {
    (room.own_user_id().to_owned(), room.room_id().to_owned())
}

/// How long a room that was joined through this device is known as such, in milliseconds:
/// the time in which an older picture of it, as an invitation, has been seen to come back.
const ACCEPTED_FOR: u64 = 120_000;

/// The rooms joined through this device a moment ago, and until when (in milliseconds
/// since the Unix epoch) that counts: at the latest until the user is out of the room again.
static ACCEPTED: Mutex<BTreeMap<RoomOf, u64>> = Mutex::new(BTreeMap::new());

/// Told when a room stops counting as joined through this device a moment ago, which can
/// change its row (from joined to an invitation) where nothing changes in the SDK: the
/// room lists are drawn again then.
static LET_GO: LazyLock<watch::Sender<()>> = LazyLock::new(|| watch::Sender::new(()));

/// How long a joined room may count as an invitation before something is done about it.
const MEND_AFTER: Duration = Duration::from_millis(1500);

/// The rooms that are being put right at this moment.
static MENDING: Mutex<BTreeSet<RoomOf>> = Mutex::new(BTreeSet::new());

fn now() -> u64 {
    MilliSecondsSinceUnixEpoch::now().0.into()
}

/// Notes that the user has just joined the room through this device.
fn note_accepted(room: &Room) {
    let mut accepted = ACCEPTED.lock().unwrap_or_else(PoisonError::into_inner);
    let now = now();
    accepted.retain(|_, until| *until > now);
    accepted.insert(key_of(room), now + ACCEPTED_FOR);
}

/// After someone was invited to `room` (by `App::invite`, by letting in who asked, by an
/// upgrade): its members are read again from the server before the next message, which is
/// then encrypted for the newcomer too, even before the sync brings their invitation.
///
/// The SDK marks this itself, in `Room::invite_user_by_id`, with `Room::mark_members_missing`.
/// But that changes the room's info without the state store's lock, and the SDK's own writers
/// of that info (a sync, the room's latest event, its read receipts) take a copy of it under
/// that lock and set the copy back once they have saved it: a mark made while one of them is
/// under way is undone by it, and the next message, sent before the sync has brought the
/// invitation, is not encrypted for the newcomer. In a room where others talked, beside the
/// whole lab program, that happened in about one invitation in ten against asaroton
/// (2026-12-19, `docs/upstream/sdk-invite-member-reload-mark-lost.md`). Marked under the
/// lock, the mark waits for those writers and stays.
pub(crate) async fn mark_members_missing(room: &Room) {
    room.update_room_info(|mut info| {
        info.mark_members_missing();
        (info, RoomInfoNotableUpdateReasons::empty())
    })
    .await;
}

/// Notes that the user is out of the room again, by leaving or forgetting it here: an
/// invitation back to it, however soon, is an invitation.
pub(crate) fn note_gone(room: &Room) {
    let_go(&key_of(room));
}

/// Lets go of the mark that the user joined a room through this device a moment ago, and
/// has the room lists drawn again if there was one.
fn let_go(key: &RoomOf) {
    let had = ACCEPTED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(key)
        .is_some();
    if had {
        LET_GO.send_replace(());
    }
}

/// Lets go of the marks of the rooms that the user of `client` is no longer in as this
/// device has it: left on another device, removed or banned, or gone from the device. (The
/// room lists are about to be drawn: they need not be told.)
fn let_go_of_rooms_left(client: &Client) {
    let Some(user) = client.user_id() else {
        return;
    };
    let now = now();
    ACCEPTED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .retain(|(owner, room_id), until| {
            *until > now
                && (owner != user
                    || client.get_room(room_id).is_some_and(|room| {
                        !matches!(room.state(), RoomState::Left | RoomState::Banned)
                    }))
        });
}

/// Whether the list shows this room as an invitation.
pub(crate) fn is_invitation(room: &Room) -> bool {
    room.state() == RoomState::Invited && !accepted_lately(room) && !hidden(room)
}

/// Whether the user joined the room through this device a moment ago.
fn accepted_lately(room: &Room) -> bool {
    let accepted = ACCEPTED.lock().unwrap_or_else(PoisonError::into_inner);
    accepted
        .get(&key_of(room))
        .is_some_and(|until| *until > now())
}

/// Puts the SDK right about a room that the user is in and that it takes for an
/// invitation: joining once more, which the server takes as done already, and the SDK
/// as news. Asked first, the server says whether the user is in it: someone removed from
/// a room and invited again within these moments has an invitation, and keeps it.
fn mend(room: &Room) {
    let key = key_of(room);
    let begun = MENDING
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(key.clone());
    if !begun {
        return;
    }
    let room = room.clone();
    matrix_sdk::executor::spawn(async move {
        // Most of the time the next sync answer puts it right, within moments.
        sleep(MEND_AFTER).await;
        let joined = if room.state() == RoomState::Invited {
            room.client()
                .send(joined_rooms::v3::Request::new())
                .await
                .map(|answer| answer.joined_rooms.iter().any(|id| id == room.room_id()))
        } else {
            Ok(false)
        };
        let still = room.state() == RoomState::Invited;
        match joined {
            _ if !still => {}
            Ok(true) => {
                tracing::warn!(
                    room = %room.room_id(),
                    "a room the user is in counts as an invitation; joining it once more"
                );
                if let Err(e) = room.join().await {
                    tracing::warn!(room = %room.room_id(), "could not join it once more: {e}");
                }
            }
            // Out of it, and invited back (removed and invited again in one sync answer, as
            // this device heard of it): an invitation, which the list shows from now on.
            Ok(false) => let_go(&key),
            Err(e) => {
                tracing::warn!(room = %room.room_id(), "could not ask whether the user is in it: {e}");
            }
        }
        // Not again at once, should it not have helped.
        sleep(Duration::from_secs(2)).await;
        MENDING
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&key);
    });
}

/// How often, and how long apart, a new room is looked at until this device knows that
/// it is encrypted: ten seconds in all.
const ENCRYPTION_CHECKS: u32 = 200;
const ENCRYPTION_CHECK_INTERVAL: Duration = Duration::from_millis(50);

/// Returns once this device knows that the room it has just created is encrypted.
///
/// A server builds a room in steps and may show it over sync before the step that turns
/// encryption on. The SDK then takes the room for unencrypted until sync brings the rest,
/// and a message sent in that time goes out in plain text. So the room is not handed to
/// the interface before its encryption is known here.
///
/// Since matrix-sdk 0.20.1 the SDK keeps the encryption that the request to create the
/// room asked for, from the moment the server answers, whatever sync says or keeps back
/// (GHSA-pmx6-3xfv-mh87): this then returns at once, and stays as a check that costs
/// nothing.
pub(crate) async fn confirm_encrypted(room: &Room) -> Result<()> {
    for _ in 0..ENCRYPTION_CHECKS {
        // Asks the server if sync has said nothing about the room yet.
        if room.latest_encryption_state().await?.is_encrypted() {
            return Ok(());
        }
        sleep(ENCRYPTION_CHECK_INTERVAL).await;
    }
    Err(Error::EncryptionUnconfirmed(room.room_id().to_string()))
}

/// How often, and how long apart, a room that was just joined is looked at until sync has
/// said so too: ten seconds in all.
const JOIN_CHECKS: u32 = 200;
const JOIN_CHECK_INTERVAL: Duration = Duration::from_millis(50);

/// Returns once sync has told this device that the user is in the room they just joined.
///
/// The SDK marks the room as joined when the server accepts the join. A sync answer that
/// the server put together just before can still arrive after that and says "invited",
/// and the SDK believes it until the next answer. A call that needs a joined room, such
/// as sending, is refused in between. The user's own membership arriving through sync is
/// the sign that this is over. After ten seconds the join stands as it is: the server
/// accepted it, and sync is only late.
pub(crate) async fn confirm_joined(room: &Room) {
    for _ in 0..JOIN_CHECKS {
        let through_sync = matches!(
            room.get_member_no_sync(room.own_user_id()).await,
            Ok(Some(own)) if *own.membership() == MembershipState::Join
        );
        if through_sync && room.state() == RoomState::Joined {
            return;
        }
        sleep(JOIN_CHECK_INTERVAL).await;
    }
    tracing::warn!(
        room = %room.room_id(),
        "sync has not confirmed a join after ten seconds"
    );
}

/// How often, 50 ms apart, a room is looked at again while it counts as an invitation
/// although the user is in it: five seconds in all.
const SETTLE_CHECKS: u32 = 100;

/// Waits out a moment in which the SDK takes a room the user has joined for an invitation
/// again.
///
/// Seen under load, some hundred milliseconds after a join that sync had confirmed. The
/// server is not the cause: asaroton sent no room as an invitation after sending it as
/// joined in 300 joins (`scripts/probe-invite-after-join.py`), so an older picture of the
/// room is written back inside the SDK. While it lasts, whatever needs a joined room is
/// refused, and a message queued then is marked as failed for good. Callers that are
/// about to do such a thing wait here first.
pub(crate) async fn settle(room: &Room) {
    for check in 0..SETTLE_CHECKS {
        if room.state() != RoomState::Invited {
            if check > 0 {
                tracing::warn!(
                    room = %room.room_id(),
                    "a joined room counted as an invitation again for about {} ms",
                    check * 50
                );
            }
            return;
        }
        sleep(JOIN_CHECK_INTERVAL).await;
    }
    tracing::warn!(room = %room.room_id(), "a room in use still counts as an invitation");
}

/// How often, 20 ms apart, an invitation is looked at for who sent it: one second in all.
const INVITER_CHECKS: u32 = 50;
const INVITER_CHECK_INTERVAL: Duration = Duration::from_millis(20);

/// Who sent the invitation that `room` is, or `None` if it is not one.
///
/// The SDK lists a room as soon as a sync answer names it, and stores what came with the
/// invitation, who sent it among it, some milliseconds later. An invitation accepted in
/// between (a test does that; a person hardly) seemed to come from no one, here and in the
/// SDK's own join, which marks a direct chat as such by it. So it is looked at again for a
/// little while.
async fn who_invited(room: &Room) -> Option<OwnedUserId> {
    for _ in 0..INVITER_CHECKS {
        match room.invite_details().await {
            Ok(invite) => return Some(invite.inviter_id),
            // Not an invitation: a room joined without one, or one joined already.
            Err(matrix_sdk::Error::WrongRoomState(_)) => return None,
            Err(_) => sleep(INVITER_CHECK_INTERVAL).await,
        }
    }
    tracing::warn!(room = %room.room_id(), "an invitation that does not say who sent it");
    None
}

impl App {
    /// Joins a room by ID; this is also how an invitation is accepted. Returns once sync
    /// has caught up with the join, so that the room can be used straight away.
    pub async fn join_room(&self, room_id: &str) -> Result<()> {
        // Parental control: not while it holds.
        self.parental.check()?;
        let id = <&RoomId>::try_from(room_id)?;
        // Whoever invited may have written already, a request to verify among it. The
        // SDK takes such a request only from a device it knows, so their devices are fetched
        // before the room's events come, and it need not wait for them.
        if let Some(room) = self.client.get_room(id)
            && let Some(inviter) = who_invited(&room).await
            && let Err(e) = self
                .client
                .encryption()
                .request_user_identity(&inviter)
                .await
        {
            tracing::warn!("could not fetch the devices of {inviter}: {e}");
        }
        let room = Box::pin(self.join_by(Way::Id(id))).await?;
        note_accepted(&room);
        confirm_joined(&room).await;
        self.learn_devices(&room).await;
        Ok(())
    }

    /// Has this device learn now, and not up to thirty seconds later, the devices of the
    /// people in an encrypted room it has just joined.
    ///
    /// The SDK follows someone's devices once it holds the room's member list, and asks
    /// for them with the next request of the encryption sync. The server says with the
    /// join that the user now shares a room with them, but that comes before the list,
    /// while they are not followed yet; and the next request goes out only when the long
    /// poll after it ends, unless something for the encryption sync comes first: thirty
    /// seconds later on Synapse after a join from an invitation (but for the inviter's
    /// devices, when `join_room` could fetch them before), and on both lab servers after a
    /// join without one (2026-12-02). Meanwhile a request to verify that they send
    /// in the room waits, and their first message carries a shield for a moment (its
    /// key comes by the encryption sync, which then asks). So the list is loaded here; that
    /// the device follows more people then has the encryption sync go round at once
    /// (`key_queries.rs`).
    pub(crate) async fn learn_devices(&self, room: &Room) {
        if !room
            .latest_encryption_state()
            .await
            .is_ok_and(|state| state.is_encrypted())
        {
            return;
        }
        if let Err(e) = room.sync_members().await {
            tracing::warn!(room = %room.room_id(), "could not load the members of a room just joined: {e}");
        }
    }

    pub(crate) fn room(&self, room_id: &str) -> Result<Room> {
        let id = <&RoomId>::try_from(room_id)?;
        self.client
            .get_room(id)
            .ok_or_else(|| Error::UnknownRoom(room_id.to_owned()))
    }

    /// Creates a private room, invites the given people, and returns its ID. Encrypted
    /// unless said otherwise; that cannot be switched off again later. Inside a space when
    /// one is given (one the user may add to, [`App::spaces_to_add_to`]): the space lists
    /// it, and the space's members may join it without being invited, as Element makes a
    /// room in a space.
    pub async fn create_room(
        &self,
        name: Option<&str>,
        invite: &[String],
        encrypted: bool,
        space: Option<&str>,
    ) -> Result<String> {
        self.create_room_with(name, invite, encrypted, space, false, None)
            .await
    }

    /// Creates a room as [`App::create_room`] does; a `public` one anyone may join without
    /// being invited, which the server lists in its room directory (as Element X makes a
    /// public room; where the server lets no one list rooms, it is made unlisted). With an
    /// `address`, the part of one before the colon, which the room then goes by on the
    /// user's own server: `pottery` for `#pottery:example.org` ([`room_address_proposal`]
    /// proposes one from the name). An address that cannot be one is said before the server
    /// is asked ([`Error::RoomAddressInvalid`]); one another room has already, as the
    /// server says it ([`Error::RoomAddressTaken`]). Either way no room is made, and a
    /// client says so beside the address.
    ///
    /// [`room_address_proposal`]: crate::room_address_proposal
    pub async fn create_room_with(
        &self,
        name: Option<&str>,
        invite: &[String],
        encrypted: bool,
        space: Option<&str>,
        public: bool,
        address: Option<&str>,
    ) -> Result<String> {
        // Parental control: not while it holds.
        self.parental.check()?;
        let space = space.map(|id| self.room(id)).transpose()?;
        let alias = match address.map(str::trim).filter(|a| !a.is_empty()) {
            Some(part) => {
                let user = self.client.user_id().ok_or(Error::NotSignedIn)?;
                Some(new_room_alias(part, user.server_name())?)
            }
            None => None,
        };
        let mut request = CreateRoomRequest::new();
        request.name = name.map(str::to_owned).filter(|n| !n.trim().is_empty());
        request.preset = Some(if public {
            RoomPreset::PublicChat
        } else {
            RoomPreset::PrivateChat
        });
        if public {
            request.visibility = Visibility::Public;
        }
        request.room_alias_name = alias.as_ref().map(|alias| alias.alias().to_owned());
        request.invite = invite
            .iter()
            .map(|id| UserId::parse(id.as_str()))
            .collect::<Result<Vec<OwnedUserId>, _>>()?;
        if encrypted {
            let encryption = InitialStateEvent::with_empty_state_key(
                RoomEncryptionEventContent::with_recommended_defaults(),
            );
            request.initial_state.push(encryption.to_raw_any());
        }
        if let Some(space) = &space {
            // The space it belongs to, and who may join: its members (a public room, anyone).
            let mut parent = SpaceParentEventContent::new(self.via()?);
            parent.canonical = true;
            request
                .initial_state
                .push(InitialStateEvent::new(space.room_id().to_owned(), parent).to_raw_any());
            if !public {
                let joining =
                    RoomJoinRulesEventContent::restricted(vec![AllowRule::room_membership(
                        space.room_id().to_owned(),
                    )]);
                request
                    .initial_state
                    .push(InitialStateEvent::with_empty_state_key(joining).to_raw_any());
            }
        }
        // Everyone in the room may be in its call: a device says that it is in one with
        // an event in the room's state, which by default only those who run the room may
        // send. (Given as the whole list of what each kind of event takes, since a list
        // given here stands in place of the server's own: the rest is as servers have it.)
        request.power_level_content_override = Some(matrix_sdk::ruma::serde::Raw::from_json(
            serde_json::value::to_raw_value(&serde_json::json!({
                "events": {
                    "m.room.name": 50,
                    "m.room.avatar": 50,
                    "m.room.canonical_alias": 50,
                    "m.room.power_levels": 100,
                    "m.room.history_visibility": 100,
                    "m.room.encryption": 100,
                    "m.room.server_acl": 100,
                    "m.room.tombstone": 100,
                    "org.matrix.msc3401.call.member": 0,
                    // And anyone may share where they are, as it changes (live location),
                    // which goes in the room's state too.
                    "org.matrix.msc3672.beacon_info": 0,
                    "m.beacon_info": 0,
                },
            }))?,
        ));
        let room = self.client.create_room(request).await.map_err(|e| {
            match (&alias, e.client_api_error_kind()) {
                (Some(alias), Some(ErrorKind::RoomInUse)) => {
                    Error::RoomAddressTaken(alias.to_string())
                }
                (Some(alias), Some(ErrorKind::InvalidParam)) => {
                    Error::RoomAddressInvalid(alias.to_string())
                }
                _ => e.into(),
            }
        })?;
        if encrypted {
            confirm_encrypted(&room).await?;
        }
        // And the space lists it among its rooms.
        if let Some(space) = space {
            space
                .send_state_event_for_key(room.room_id(), SpaceChildEventContent::new(self.via()?))
                .await?;
        }
        Ok(room.room_id().to_string())
    }

    /// Creates a space, a room that holds rooms rather than messages, invites the given
    /// people, and returns its ID. Only those invited may join it. Nothing is said in it:
    /// only who runs it sends anything there, such as the rooms it holds.
    pub async fn create_space(&self, name: &str, invite: &[String]) -> Result<String> {
        // Parental control: not while it holds.
        self.parental.check()?;
        let mut request = CreateRoomRequest::new();
        request.name = Some(name.trim().to_owned()).filter(|n| !n.is_empty());
        request.preset = Some(RoomPreset::PrivateChat);
        request.invite = invite
            .iter()
            .map(|id| UserId::parse(id.as_str()))
            .collect::<Result<Vec<OwnedUserId>, _>>()?;
        let mut creation = CreationContent::new();
        creation.room_type = Some(RoomType::Space);
        request.creation_content = Some(Raw::new(&creation)?);
        request.power_level_content_override = Some(Raw::from_json(
            serde_json::value::to_raw_value(&serde_json::json!({ "events_default": 100 }))?,
        ));
        let space = self.client.create_room(request).await?;
        Ok(space.room_id().to_string())
    }

    /// The spaces the user is in and may put rooms in, by their IDs.
    pub async fn spaces_to_add_to(&self) -> Vec<String> {
        let mut found = Vec::new();
        // Parental control: not while it holds.
        if self.parental.check().is_err() {
            return found;
        }
        for room in self.client.joined_rooms() {
            if room.is_space()
                && !room.is_tombstoned()
                && room
                    .power_levels_or_default()
                    .await
                    .user_can_send_state(room.own_user_id(), StateEventType::SpaceChild)
            {
                found.push(room.room_id().to_string());
            }
        }
        found
    }

    /// Where a room of the user's can be found from elsewhere: their own server.
    pub(crate) fn via(&self) -> Result<Vec<OwnedServerName>> {
        let user = self.client.user_id().ok_or(Error::NotSignedIn)?;
        Ok(vec![user.server_name().to_owned()])
    }

    /// Returns the room for talking to one person: the existing direct chat with them if
    /// there is one, otherwise a new encrypted one to which they are invited.
    pub async fn start_direct_chat(&self, user_id: &str) -> Result<String> {
        // Parental control: not while it holds.
        self.parental.check()?;
        let user_id = <&UserId>::try_from(user_id)?;
        let room = if let Some(room) = self.client.get_dm_room(user_id) {
            room
        } else {
            let room = self.client.create_dm(user_id).await?;
            confirm_encrypted(&room).await?;
            room
        };
        Ok(room.room_id().to_string())
    }

    /// Invites someone to a room.
    pub async fn invite(&self, room_id: &str, user_id: &str) -> Result<()> {
        // Parental control: not while it holds.
        self.parental.check()?;
        let room = self.room_to_manage(room_id)?;
        let user = <&UserId>::try_from(user_id)?;
        // The SDK first hands the newcomer the keys to what was said before (MSC4268), and
        // only then asks them in: where handing the keys over fails, no one is asked in at
        // all. It fails on a device that is not verified yet (the SDK hands the keys only
        // from a verified one), and where the key backup does not answer. Neither is a
        // reason not to ask someone in: then they are asked in without the history, as
        // before there was such a thing.
        if let Err(e) = room.invite_user_by_id(user).await {
            tracing::warn!("asked {user} in without the room's history, which failed: {e}");
            let recipient = InvitationRecipient::UserId(InviteUserId::new(user.to_owned()));
            self.client
                .send(InviteUserRequest::new(room.room_id().to_owned(), recipient))
                .await?;
        }
        // Either way the members are read again before the next message, which is then
        // encrypted for the newcomer too: as the SDK marks it after its invitation, but under
        // the store's lock, where nothing undoes it.
        mark_members_missing(&room).await;
        Ok(())
    }

    /// A link to the room that can be given to others: a `matrix.to` address, by the
    /// room's alias if it has one, else by its ID and servers that can lead to it.
    pub async fn room_link(&self, room_id: &str) -> Result<String> {
        Ok(self.room(room_id)?.matrix_to_permalink().await?.to_string())
    }

    /// Report the room first. A refusal leaves the invitation open. Once the report
    /// was accepted, false means we could not confirm the decline. Do not report again.
    pub async fn report_and_decline(&self, room_id: &str, reason: &str) -> Result<bool> {
        let room = self.room(room_id)?;
        if !still_invited(&room).await? {
            return Err(Error::InvitationClosed);
        }
        self.report_room(room_id, reason).await?;
        // A report may take long enough for the invitation to have been accepted.
        // Room::leave would also leave predecessors and treat a forbidden leave as
        // successful. Only decline this particular room, as in leave_space.
        let Ok(current) = self.room(room_id) else {
            return Ok(false);
        };
        if !still_invited(&current).await.unwrap_or(false)
            || self
                .client
                .send(leave_room::v3::Request::new(current.room_id().to_owned()))
                .await
                .is_err()
        {
            return Ok(false);
        }
        // As with an ordinary decline, forget the invitation once sync shows it
        // as left. A later invitation or a failure to forget cannot undo the decline.
        for _ in 0..SETTLE_CHECKS {
            match current.state() {
                RoomState::Invited => sleep(JOIN_CHECK_INTERVAL).await,
                RoomState::Left => {
                    let _ = current.forget().await;
                    break;
                }
                _ => break,
            }
        }
        Ok(true)
    }

    /// Leaves a room; for a room one is only invited to, this declines the invitation, and
    /// for one asked to join, it withdraws the request. A declined invitation is forgotten
    /// too, as the SDK and Element do it: it is not listed among the rooms left, and a new
    /// invitation to the same room comes as any other. It is forgotten once sync has brought
    /// the decline, which this waits for (see [`crate::left::decline`]).
    pub async fn leave_room(&self, room_id: &str) -> Result<()> {
        // (From 2026-11-06 to 2026-12-01 an invitation was declined with a plain `/leave`,
        // not forgotten: before matrix-org/matrix-rust-sdk#7511, in matrix-sdk 0.21, the SDK
        // could not set up a forgotten room again until the client restarted. And asaroton
        // before its #124 (production 3db7cdad06f7) never sent a new invitation to a room
        // whose invitation was declined and forgotten before its sliding sync connection
        // heard of the leave; before its #125 (da5cf06c2d48) an answer that crossed the
        // decline and the forgetting could bring the invitation back after the SDK forgot
        // it, for good. Both fixed on 2026-12-01.)
        let room = self.room(room_id)?;
        if room.state() == RoomState::Invited {
            crate::left::decline(&room).await?;
        } else {
            room.leave().await?;
        }
        note_gone(&room);
        Ok(())
    }

    /// Calls `on_update` with the room list, most recently active first, now and whenever
    /// anything in it changes. Rooms the user has left are not included, nor is the one that
    /// holds their own emoji (`stickers/own.rs`). The list starts
    /// with the first two hundred rooms; the handle that is returned narrows it down to
    /// the rooms whose name matches a text, and asks for more. Updates stop when the
    /// handle is dropped.
    pub fn subscribe_rooms(&self, on_update: Callback<RoomList>) -> RoomListHandle {
        self.subscribe_rooms_by(interface_page(), on_update)
    }

    /// As `subscribe_rooms`, with another number of rooms to start with and to add each
    /// time more are asked for, so that tests need not create hundreds.
    #[doc(hidden)]
    pub fn subscribe_rooms_by(&self, page: usize, on_update: Callback<RoomList>) -> RoomListHandle {
        self.watch_room_list(page, None, "", on_update)
    }

    /// Applies every selected filter, space and search from the first update.
    /// An empty selection shows all conversations and invitations.
    pub fn subscribe_filtered_rooms(
        &self,
        filters: Vec<RoomListFilter>,
        room_ids: Option<Vec<String>>,
        query: &str,
        on_update: Callback<RoomList>,
    ) -> RoomListHandle {
        self.watch_room_list(
            interface_page(),
            Some(ConversationScope::new(filters, room_ids)),
            query,
            on_update,
        )
    }

    fn watch_room_list(
        &self,
        page: usize,
        mut scope: Option<ConversationScope>,
        query: &str,
        on_update: Callback<RoomList>,
    ) -> RoomListHandle {
        let initial_filter = name_filter(query);
        let service = self.sync.room_list_service();
        let client = self.client.clone();
        let gaps = self.gaps.clone();
        // Parental control: while it holds, only what it allows is listed; and the list
        // is made again when that changes.
        let mut rules = self.parental.rules();
        let invitations = self.invitations.clone();
        let mut folds = invitations.changes();
        let (ask, mut asked) = mpsc::unbounded_channel();
        let updates = Subscription::spawn(async move {
            let room_list = match service.all_rooms().await {
                Ok(list) => list,
                Err(e) => {
                    tracing::error!("room list unavailable: {e}");
                    return;
                }
            };
            // The SDK can cut the list off after so many rooms itself, but it adds more only
            // up to the number of rooms the server last reported, which lags behind the
            // rooms this device already knows: asked for more at such a moment, it adds
            // none. So it hands over the whole list, which costs little, and how much of
            // it is shown is kept here.
            let (updates, controller) = room_list.entries_with_dynamic_adapters(WHOLE_LIST);
            pin_mut!(updates);
            controller.set_filter(initial_filter);
            // What the user chose to hear of each room: the list says which are muted, and
            // follows a choice made here or on another device. (The SDK keeps that choice with
            // each room too, but changes it without telling the list.)
            let heard = client.notification_settings().await;
            let mut choices = heard.subscribe_to_changes();
            let mut unmarked = LET_GO.subscribe();

            let mut rooms: Vector<RoomListItem> = Vector::new();
            let mut pages = 1;
            let mut reported: Option<RoomList> = None;
            let mut sticky_calls = StickyCalls::default();
            loop {
                tokio::select! {
                    () = sticky_calls.changed() => {}
                    // (Missed changes are as good as one: what holds now is read either way.)
                    _ = choices.recv() => {}
                    // (The sender lives as long as the process.)
                    _ = unmarked.changed() => {}
                    // (And this one as long as this task, which holds it.)
                    _ = folds.changed() => {}
                    diffs = updates.next() => {
                        let Some(diffs) = diffs else { break };
                        for diff in diffs {
                            diff.apply(&mut rooms);
                        }
                    }
                    changed = rules.changed() => {
                        // (Gone only with the app, and this task with it.)
                        if changed.is_err() {
                            break;
                        }
                    }
                    wanted = asked.recv() => match wanted {
                        Some(Wanted::Matching(text)) => {
                            controller.set_filter(name_filter(&text));
                            pages = 1;
                            continue;
                        }
                        Some(Wanted::Filter(next)) => {
                            scope = Some(next);
                            pages = 1;
                        }
                        Some(Wanted::More) => pages += 1,
                        // The handle is gone, and this task with it in a moment.
                        None => break,
                    },
                }
                let_go_of_rooms_left(&client);
                let shown = pages * page;
                let allowed: Vec<&RoomListItem> = {
                    let rules = rules.borrow_and_update();
                    rooms
                        .iter()
                        .filter(|room| rules.allows(room) && !hidden(room))
                        .collect()
                };
                // (All there are, whatever is searched for or filtered here.)
                let invited = invitations.here(|room| rules.borrow().allows(room));
                let mut visible = Vec::with_capacity(shown.min(allowed.len()));
                let mut has_more = false;
                for room in allowed {
                    if let Some(scope) = &scope
                        && !scope.includes(room, &gaps).await
                    {
                        continue;
                    }
                    if visible.len() == shown {
                        has_more = true;
                        break;
                    }
                    visible.push(room);
                }
                // Watch before summarizing so a change cannot fall in between.
                sticky_calls.watch(visible.iter().map(|room| &***room));
                let list = RoomList {
                    has_more,
                    rooms: summarize_in_order(&visible, &gaps, &heard).await,
                    invitations_folded: invitations.are_folded(invited).await,
                };
                if reported.as_ref() != Some(&list) {
                    reported = Some(list.clone());
                    on_update(list);
                }
            }
        });
        RoomListHandle {
            ask,
            _updates: updates,
        }
    }
}

/// What a [`RoomListHandle`] passes on to the task that keeps the list.
#[derive(Debug)]
enum Wanted {
    Matching(String),
    Filter(ConversationScope),
    More,
}

/// The room list as it is shown: the rooms, and whether there are more to ask for.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct RoomList {
    pub rooms: Vec<RoomSummary>,
    /// Whether there are more rooms than these; [`RoomListHandle::show_more`] adds the
    /// next ones.
    pub has_more: bool,
    /// Whether the invitations among them are folded away under their heading: only where the
    /// user did that ([`App::fold_invitations`]) and no new one came since.
    pub invitations_folded: bool,
}

/// A room list that is being kept up to date. Updates stop when it is dropped.
#[derive(Debug)]
pub struct RoomListHandle {
    ask: mpsc::UnboundedSender<Wanted>,
    _updates: Subscription,
}

impl RoomListHandle {
    /// Narrows the list down to the rooms whose name contains `text`, whatever its case
    /// and accents, among all rooms this device knows and not only those listed so far.
    /// An empty text brings the whole list back.
    pub fn find(&self, text: &str) {
        // Only fails when the list is no longer kept, and then there is nothing to narrow.
        let _ = self.ask.send(Wanted::Matching(text.to_owned()));
    }

    /// Intersects the selected filters and optional space before applying the page limit.
    pub fn set_filter(&self, filters: Vec<RoomListFilter>, room_ids: Option<Vec<String>>) {
        let _ = self
            .ask
            .send(Wanted::Filter(ConversationScope::new(filters, room_ids)));
    }

    /// Adds the next rooms to the list, if there are any.
    pub fn show_more(&self) {
        let _ = self.ask.send(Wanted::More);
    }
}
