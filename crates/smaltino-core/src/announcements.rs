use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use matrix_sdk::{
    Client, Room, RoomState,
    deserialized_responses::{RawAnySyncOrStrippedTimelineEvent, TimelineEventKind},
    ruma::{
        MilliSecondsSinceUnixEpoch, OwnedEventId, OwnedRoomId, OwnedUserId, RoomId, UserId,
        events::{
            AnySyncMessageLikeEvent, AnySyncStateEvent, AnySyncTimelineEvent, SyncMessageLikeEvent,
        },
        html::{HtmlSanitizerMode, RemoveReplyFallback},
        push::Action,
        serde::Raw,
        time::Instant,
    },
    sleep::sleep,
    sync::Notification as SdkNotification,
};
use matrix_sdk_ui::html_bounds::drop_unbounded;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::{self, error::RecvError};

use crate::{
    App, Callback, Error, Person, Result, Subscription, rings,
    rooms::confirm_joined,
    timeline::{EventBody, describe_msgtype},
    unread_gaps,
};

/// Something that asks for the user's attention now: a message that their notification
/// settings (push rules) say to announce, or an invitation.
///
/// Only what happens while this device is running is reported. Messages sent before it
/// started, and invitations it already knew, count as unread in the room list and nothing
/// more.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Announcement {
    pub room_id: String,
    /// Empty while the room has no name here (yet).
    pub room_name: String,
    /// `mxc://` URI.
    pub room_avatar: Option<String>,
    pub is_direct: bool,
    /// Absent for an invitation.
    pub event_id: Option<String>,
    pub sender: Person,
    /// One line of plain text: what the message says. Empty for an invitation.
    pub text: String,
    pub is_invitation: bool,
    /// Whether the user's settings single this one out, as they do for a mention.
    pub is_mention: bool,
    /// When it was sent, by the server's clock, in milliseconds since 1970; for an
    /// invitation, when this device heard of it.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub timestamp: u64,
}

/// What an announcement tells of the room it is about.
#[derive(Clone, Debug)]
pub(crate) struct RoomTold {
    pub id: String,
    /// Empty while the room has no name here (yet).
    pub name: String,
    /// `mxc://` URI.
    pub avatar: Option<String>,
    pub is_direct: bool,
}

impl RoomTold {
    async fn of(room: &Room) -> Self {
        Self {
            id: room.room_id().to_string(),
            name: room
                .cached_display_name()
                .map_or_default(|name| name.to_string()),
            avatar: room.avatar_url().map(|url| url.to_string()),
            is_direct: room.is_direct().await.unwrap_or(false),
        }
    }
}

// The one place where an announcement is put together: the app that is running
// (`describe`, below) and the process that is woken for one message (`woken.rs`) both
// come here, so that they say the same of the same message.
impl Announcement {
    /// The announcement of a message, or of whatever else a room's timeline holds; what
    /// the user's settings make of it is in `actions`.
    pub(crate) fn of_event(
        room: RoomTold,
        sender: Person,
        event: &AnySyncTimelineEvent,
        actions: &[Action],
    ) -> Self {
        Self {
            room_id: room.id,
            room_name: room.name,
            room_avatar: room.avatar,
            is_direct: room.is_direct,
            event_id: Some(event.event_id().to_string()),
            sender,
            text: preview(event),
            is_invitation: false,
            is_mention: actions.iter().any(Action::is_highlight),
            timestamp: event.origin_server_ts().get().into(),
        }
    }

    /// The announcement of an invitation into `room`, heard of now.
    pub(crate) fn of_invitation(room: RoomTold, sender: Person, actions: &[Action]) -> Self {
        Self {
            room_id: room.id,
            room_name: room.name,
            room_avatar: room.avatar,
            is_direct: room.is_direct,
            event_id: None,
            sender,
            text: String::new(),
            is_invitation: true,
            is_mention: actions.iter().any(Action::is_highlight),
            timestamp: MilliSecondsSinceUnixEpoch::now().get().into(),
        }
    }
}

/// Whether an event of a room's timeline is never announced, whatever the user's settings
/// say: what they sent themselves, and changes of membership. Once the user has joined,
/// the invitation is part of the room's history and comes by again as such; it was
/// announced, or is to be, as the invitation it was.
pub(crate) fn never_announced(event: &AnySyncTimelineEvent, own_user: &UserId) -> bool {
    event.sender() == own_user
        || matches!(
            event,
            AnySyncTimelineEvent::State(AnySyncStateEvent::RoomMember(_))
        )
}

/// How many announcements may wait for a slow listener before the oldest are dropped.
const WAITING: usize = 64;

/// How long a message is given to become readable when it arrived before its key, which
/// travels on a connection of its own: these waits, one after the other.
const KEY_WAITS: [Duration; 5] = [
    Duration::from_millis(50),
    Duration::from_millis(150),
    Duration::from_millis(400),
    Duration::from_secs(1),
    Duration::from_secs(2),
];

/// How many announced events are remembered, so that none is announced twice.
const REMEMBERED: usize = 500;

/// What must not be announced (again).
#[derive(Debug, Default)]
struct Told {
    /// Rooms with an invitation that was announced, or that this device had in its store
    /// when it started, and that is still open. The server sends an invitation again with
    /// every change to the room and on every new connection; it is news once. A room
    /// leaves this set when the invitation is answered, so that a later one counts again.
    invitations: HashSet<OwnedRoomId>,
    /// The latest events that were announced. The server sends a room's recent events
    /// again when the room is opened, and the SDK reports them again.
    events: VecDeque<OwnedEventId>,
}

/// Turns what the SDK finds worth announcing in each sync response into [`Announcement`]s.
#[derive(Debug)]
pub(crate) struct Announcer {
    sender: broadcast::Sender<Announcement>,
}

impl Announcer {
    pub(crate) async fn new(client: &Client) -> Self {
        let (sender, _) = broadcast::channel(WAITING);
        let started = SessionStart {
            wall: MilliSecondsSinceUnixEpoch::now(),
            monotonic: Instant::now(),
        };
        let waiting = client.invited_rooms();
        let told = Arc::new(Mutex::new(Told {
            invitations: waiting
                .iter()
                .map(|room| room.room_id().to_owned())
                .collect(),
            events: VecDeque::new(),
        }));
        for room in waiting {
            forget_once_answered(room, told.clone());
        }
        // The SDK has no way to take a handler out again, so there is one for the life of
        // the client, and listeners come and go on the channel.
        client
            .register_notification_handler({
                let sender = sender.clone();
                move |reported, room, _| {
                    let (sender, told) = (sender.clone(), told.clone());
                    async move {
                        // The SDK waits for this before it goes on syncing, so whatever
                        // takes time happens on the side.
                        let Some(news) = sift(reported, &room, started, &told) else {
                            return;
                        };
                        matrix_sdk::executor::spawn(async move {
                            if let Some(announcement) = describe(news, &room).await {
                                // Nobody listening is fine.
                                let _ = sender.send(announcement);
                            }
                        });
                    }
                }
            })
            .await;
        Self { sender }
    }
}

/// Takes a room out of the invitations that count as announced once the user is no longer
/// merely invited to it: they joined, declined, or the invitation was withdrawn.
///
/// A join counts when sync has said so too. Before that, an answer the server put
/// together just before the join can still arrive and says "invited" once more: the same
/// invitation, which is not news (see [`confirm_joined`]).
fn forget_once_answered(room: Room, told: Arc<Mutex<Told>>) {
    matrix_sdk::executor::spawn(async move {
        let mut info = room.subscribe_info();
        while room.state() == RoomState::Invited {
            if info.next().await.is_none() {
                break;
            }
        }
        if room.state() == RoomState::Joined {
            confirm_joined(&room).await;
        }
        told.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .invitations
            .remove(room.room_id());
    });
}

/// What a notification of the SDK is about, once it is known to be news.
enum News {
    Event {
        raw: Raw<AnySyncTimelineEvent>,
        event: Box<AnySyncTimelineEvent>,
        actions: Vec<Action>,
    },
    Invitation {
        sender: OwnedUserId,
        actions: Vec<Action>,
    },
}

#[derive(Clone, Copy)]
struct SessionStart {
    wall: MilliSecondsSinceUnixEpoch,
    monotonic: Instant,
}

impl SessionStart {
    fn includes(
        self,
        raw: &Raw<AnySyncTimelineEvent>,
        timestamp: MilliSecondsSinceUnixEpoch,
        is_live: Option<bool>,
        request_started: Option<Instant>,
    ) -> bool {
        #[derive(Deserialize)]
        struct Unsigned {
            age: u64,
        }

        // Each App starts sliding sync without a saved position. Events the server marks
        // live arrived since a position this App has already seen, even on a slow poll.
        if is_live == Some(true) {
            return true;
        }

        // A new connection can bring messages from a pause as history. The server measured
        // their age when it made the response, after our request went out. Comparing this
        // age with the session's duration at *request* time gives a conservative boundary:
        // time in transit, in a long poll or decrypting cannot turn old history into news.
        if let Some(sent) = request_started
            && let Ok(Some(unsigned)) = raw.get_field::<Unsigned>("unsigned")
        {
            return u128::from(unsigned.age)
                < sent.saturating_duration_since(self.monotonic).as_millis();
        }

        // No usable age (including a negative one). Keep explicit history quiet. With
        // neither server signal, older servers retain the original timestamp check.
        is_live.is_none() && timestamp >= self.wall
    }
}

/// Drops what is not news: what the user sent themselves, what was sent before this device
/// started, what was announced before, and invitations the device already had.
fn sift(
    reported: SdkNotification,
    room: &Room,
    started: SessionStart,
    told: &Arc<Mutex<Told>>,
) -> Option<News> {
    let own_user = room.own_user_id();
    let actions = reported.actions;
    match reported.event {
        RawAnySyncOrStrippedTimelineEvent::Sync(raw) => {
            // (An invitation to a call of the newer shape under the older name, which the SDK
            // cannot read, as the `m.rtc.invite` it is: `rings.rs`.)
            let event = rings::readable(&raw)?;
            // (By this device's clock, as when it started.)
            let sent = crate::clock::of(&room.client())
                .ahead()
                .ours(event.origin_server_ts().get().into());
            if never_announced(&event, own_user)
                || !started.includes(
                    &raw,
                    MilliSecondsSinceUnixEpoch(sent.try_into().unwrap_or_default()),
                    reported.is_live,
                    reported.request_started,
                )
            {
                return None;
            }
            // A ring is said by itself (`rings.rs`). Announced as a message too ("Call"),
            // that stood beside "Missed call" once the ring was over (the web, 4 December
            // 2026; Android the same), where a device woken for it shows the ring alone.
            if rings::rings_for(&raw, room) {
                return None;
            }
            let mut told = told.lock().unwrap_or_else(PoisonError::into_inner);
            if told.events.iter().any(|id| id == event.event_id()) {
                return None;
            }
            if told.events.len() == REMEMBERED {
                told.events.pop_front();
            }
            told.events.push_back(event.event_id().to_owned());
            Some(News::Event {
                raw,
                event: Box::new(event),
                actions,
            })
        }
        RawAnySyncOrStrippedTimelineEvent::Stripped(raw) => {
            let event = raw.deserialize().ok()?;
            let first_time = told
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .invitations
                .insert(room.room_id().to_owned());
            if !first_time {
                return None;
            }
            forget_once_answered(room.clone(), told.clone());
            (event.sender() != own_user).then(|| News::Invitation {
                sender: event.sender().to_owned(),
                actions,
            })
        }
    }
}

/// The readable form of an encrypted event whose key was not there when it arrived, as
/// it came and read, with what the user's settings say about it now that it can be read.
/// `None` if it stays unreadable.
async fn decrypted_late(
    room: &Room,
    raw: &Raw<AnySyncTimelineEvent>,
) -> Option<(Raw<AnySyncTimelineEvent>, AnySyncTimelineEvent, Vec<Action>)> {
    let encrypted = raw.clone().cast_unchecked();
    for wait in KEY_WAITS {
        sleep(wait).await;
        let rules = room.push_context().await.ok().flatten();
        let Ok(event) = room.decrypt_event(&encrypted, rules.as_ref()).await else {
            continue;
        };
        if matches!(event.kind, TimelineEventKind::Decrypted(_)) {
            let actions = event.push_actions().unwrap_or_default().to_vec();
            return Some((event.raw().clone(), rings::readable(event.raw())?, actions));
        }
    }
    None
}

/// One line about a message, to announce it with.
pub(crate) fn preview(event: &AnySyncTimelineEvent) -> String {
    match event {
        AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomMessage(
            SyncMessageLikeEvent::Original(message),
        )) => {
            let mut content = message.content.clone();
            // (Reading formatting without end takes the app out of its stack, or its memory.)
            drop_unbounded(&mut content.msgtype);
            content.sanitize(HtmlSanitizerMode::Compat, RemoveReplyFallback::Yes);
            describe_msgtype(&content.msgtype, content.body().to_owned()).preview()
        }
        AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::Sticker(_)) => {
            "Sticker".to_owned()
        }
        AnySyncTimelineEvent::MessageLike(
            AnySyncMessageLikeEvent::CallInvite(_) | AnySyncMessageLikeEvent::RtcNotification(_),
        ) => EventBody::Call {
            standing: crate::CallStanding::Started,
        }
        .preview(),
        // The word of a call in the form MSC4075 has now, which ruma does not know (and that
        // shape under the older name, read as it: `rings::readable`).
        AnySyncTimelineEvent::MessageLike(event)
            if event.event_type().to_string() == rings::INVITE_TYPE =>
        {
            EventBody::Call {
                standing: crate::CallStanding::Started,
            }
            .preview()
        }
        AnySyncTimelineEvent::MessageLike(
            AnySyncMessageLikeEvent::PollStart(_) | AnySyncMessageLikeEvent::UnstablePollStart(_),
        ) => "Poll".to_owned(),
        // Among them a message this device has no key for.
        AnySyncTimelineEvent::MessageLike(_) => "New message".to_owned(),
        AnySyncTimelineEvent::State(_) => "Room updated".to_owned(),
    }
}

async fn describe(news: News, room: &Room) -> Option<Announcement> {
    match news {
        News::Event {
            raw,
            mut event,
            mut actions,
        } => {
            if matches!(
                *event,
                AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomEncrypted(_))
            ) && let Some((read, readable, its_actions)) = decrypted_late(room, &raw).await
            {
                // Now that it can be read it may turn out to be nothing to announce: a
                // reaction, an edit; or a ring, which is said by itself (see `sift`).
                if !its_actions.iter().any(Action::should_notify)
                    || rings::rings_for(&read, room)
                    || rings::ordinary_invite(&read, &room.client()).await
                {
                    return None;
                }
                (*event, actions) = (readable, its_actions);
            }
            // An invitation to a call that counts for nothing here is not told of either.
            if rings::ordinary_invite(&raw, &room.client()).await {
                return None;
            }
            let told = RoomTold::of(room).await;
            let sender = Person::in_room(room, event.sender()).await;
            Some(Announcement::of_event(told, sender, &event, &actions))
        }
        News::Invitation { sender, actions } => {
            let told = RoomTold::of(room).await;
            let sender = Person::in_room(room, &sender).await;
            Some(Announcement::of_invitation(told, sender, &actions))
        }
    }
}

/// Whether an event of a room's timeline is one that waits to be read, as the room list
/// counts them: a message, sticker or poll of someone else's (or one this device cannot
/// read yet), not a correction of one, nor one that was deleted.
fn waits_to_be_read(event: &AnySyncTimelineEvent, own_user: &UserId) -> bool {
    use matrix_sdk::ruma::events::room::{encrypted, message};
    if event.sender() == own_user {
        return false;
    }
    let AnySyncTimelineEvent::MessageLike(event) = event else {
        return false;
    };
    match event {
        AnySyncMessageLikeEvent::RoomMessage(SyncMessageLikeEvent::Original(message)) => !matches!(
            message.content.relates_to,
            Some(message::Relation::Replacement(_))
        ),
        AnySyncMessageLikeEvent::RoomEncrypted(SyncMessageLikeEvent::Original(sealed)) => {
            !matches!(
                sealed.content.relates_to,
                Some(encrypted::Relation::Replacement(_))
            )
        }
        AnySyncMessageLikeEvent::Sticker(SyncMessageLikeEvent::Original(_))
        | AnySyncMessageLikeEvent::PollStart(SyncMessageLikeEvent::Original(_))
        | AnySyncMessageLikeEvent::UnstablePollStart(SyncMessageLikeEvent::Original(_)) => true,
        _ => false,
    }
}

/// The message `event` corrects, and what it says now, where `event` is a correction.
pub(crate) fn correction(event: &AnySyncTimelineEvent) -> Option<(OwnedEventId, String)> {
    let AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomMessage(
        SyncMessageLikeEvent::Original(message),
    )) = event
    else {
        return None;
    };
    correction_in(&message.content)
}

/// The same for a message's content: also for one still on its way to the server
/// (`pins.rs`).
pub(crate) fn correction_in(
    content: &matrix_sdk::ruma::events::room::message::RoomMessageEventContent,
) -> Option<(OwnedEventId, String)> {
    use matrix_sdk::ruma::events::room::message::Relation;
    let Some(Relation::Replacement(replacement)) = &content.relates_to else {
        return None;
    };
    let now = &replacement.new_content.msgtype;
    Some((
        replacement.event_id.clone(),
        describe_msgtype(now, now.body().to_owned()).preview(),
    ))
}

/// A message that waits to be read, with what the user's settings make of it.
type Waiting = (AnySyncTimelineEvent, Vec<Action>);
/// By the message each corrects: who corrected it, and what it says now.
type Corrections = HashMap<OwnedEventId, (OwnedUserId, String)>;

/// What waits to be read among `events` (those after the read receipt), oldest first, with
/// what the user's settings make of each; and the corrections among them: what the message
/// each corrects says now, and who corrected it.
fn waiting_among(
    events: &[matrix_sdk::deserialized_responses::TimelineEvent],
    own_user: &UserId,
) -> (Vec<Waiting>, Corrections) {
    let (mut waiting, mut corrections) = (Vec::new(), HashMap::new());
    for event in events {
        let Ok(parsed) = event.raw().deserialize() else {
            continue;
        };
        if let Some((corrected, words)) = correction(&parsed) {
            // (The last one counts: they come in the order they were made.)
            corrections.insert(corrected, (parsed.sender().to_owned(), words));
        } else if waits_to_be_read(&parsed, own_user) {
            let actions = event.push_actions().unwrap_or_default().to_vec();
            waiting.push((parsed, actions));
        }
    }
    (waiting, corrections)
}

impl App {
    /// What waits to be read in a room: the messages of others after the user's read receipt
    /// (or their own latest message, which counts as one), oldest first, the newest
    /// `at_most` of them; each as it would be announced, with who wrote it and in which room.
    /// For a voice assistant that reads them out (Siri on iOS, in the car too).
    ///
    /// From what this device holds of the room: what the sync brought, which the filling of
    /// gaps (`unread_gaps.rs`) pages back to the receipt where more came at once. Where the
    /// receipt is not among it (the filling has not come to the room yet, or gave up), more
    /// is paged back here, a page at a time, as the filling does: until the receipt's event
    /// is held, or `at_most` messages are (the newest, which come after a receipt not among
    /// them), or the room's start, or as many pages as the filling asks for at most; all that
    /// is held then counts. Where the device knows no receipt in the room, it pages so to the
    /// user's own latest event, which counts as one, as the filling does. A message this
    /// device cannot read (yet) says "New message". Under parental control, only for a room
    /// it allows.
    pub async fn unread_messages(&self, room_id: &str, at_most: u32) -> Result<Vec<Announcement>> {
        let room = self.room(room_id)?;
        self.parental.check_room(&room)?;
        let own_user = self.client.user_id().ok_or(Error::NotSignedIn)?.to_owned();
        let mut pages = 0;
        let (waiting, mut corrections) = loop {
            let events = self
                .pausing
                .through(|| async {
                    let (cache, _handles) = crate::rooms::event_cache(&room)
                        .await
                        .map_err(matrix_sdk::Error::from)?;
                    Ok(cache.events().await.map_err(matrix_sdk::Error::from)?)
                })
                .await?;
            let receipt = room.read_receipts().latest_active.map(|r| r.event_id);
            let held = receipt.and_then(|receipt| {
                events
                    .iter()
                    .rposition(|event| event.event_id() == Some(&*receipt))
            });
            let found = waiting_among(&events[held.map_or(0, |at| at + 1)..], &own_user);
            let enough = held.is_some() || found.0.len() >= at_most as usize;
            if enough || pages == unread_gaps::PAGES {
                break found;
            }
            pages += 1;
            let outcome = self
                .pausing
                .through(|| async {
                    let (cache, _handles) = crate::rooms::event_cache(&room)
                        .await
                        .map_err(matrix_sdk::Error::from)?;
                    unread_gaps::page_back(&cache, unread_gaps::PAGE).await
                })
                .await?;
            if outcome.is_none_or(|outcome| outcome.reached_start) {
                pages = unread_gaps::PAGES;
            }
        };
        let skipped = waiting.len().saturating_sub(at_most as usize);
        let told = RoomTold::of(&room).await;
        let mut unread = Vec::with_capacity(waiting.len() - skipped);
        for (event, actions) in waiting.into_iter().skip(skipped) {
            let sender = Person::in_room(&room, event.sender()).await;
            let mut announcement = Announcement::of_event(told.clone(), sender, &event, &actions);
            // Read out as it stands now, where its writer corrected it (only theirs counts).
            if let Some((by, words)) = corrections.remove(event.event_id())
                && by == event.sender()
            {
                announcement.text = words;
            }
            unread.push(announcement);
        }
        Ok(unread)
    }

    /// Calls `on_announcement` for every message or invitation that should be announced
    /// to the user, from now on. Whether to show one, for instance not while the user is
    /// looking at that very room, is for the interface to decide.
    pub fn subscribe_announcements(&self, on_announcement: Callback<Announcement>) -> Subscription {
        let mut announcements = self.announcer.sender.subscribe();
        // Parental control: while it holds, only what it allows is announced, and no
        // invitation.
        let rules = self.parental.rules();
        let client = self.client.clone();
        Subscription::spawn(async move {
            loop {
                match announcements.recv().await {
                    Ok(announcement) => {
                        let room = <&RoomId>::try_from(announcement.room_id.as_str())
                            .ok()
                            .and_then(|id| client.get_room(id));
                        let allowed = rules
                            .borrow()
                            .announces(room.as_ref(), announcement.is_invitation);
                        if allowed {
                            on_announcement(announcement);
                        }
                    }
                    Err(RecvError::Lagged(missed)) => {
                        tracing::warn!("{missed} announcements were dropped unseen");
                    }
                    Err(RecvError::Closed) => break,
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::uint;
    use serde_json::json;

    use super::*;

    #[test]
    fn spoilers_stay_out_of_previews_including_after_an_edit() {
        let event = |content| -> AnySyncTimelineEvent {
            serde_json::from_value(json!({
                "type": "m.room.message", "sender": "@fin:example.org", "event_id": "$fin",
                "origin_server_ts": 1000, "content": content
            }))
            .unwrap()
        };
        for (html, said) in [
            (
                "The winner is <span data-mx-spoiler>Fin</span>",
                "Message with a spoiler",
            ),
            (
                "The winner is <span DATA-MX-SPOILER='final'>Fin</span>",
                "Message with a spoiler (final)",
            ),
        ] {
            let content = json!({
                "msgtype": "m.text", "body": "The winner is Fin",
                "format": "org.matrix.custom.html", "formatted_body": html
            });
            assert_eq!(preview(&event(content.clone())), said);
            let edited = event(json!({
                "msgtype": "m.text", "body": "* The winner is Fin",
                "m.relates_to": {"rel_type": "m.replace", "event_id": "$first"},
                "m.new_content": content
            }));
            assert_eq!(correction(&edited).unwrap().1, said);
        }
        assert_eq!(
            preview(&event(json!({
                "msgtype": "m.text", "body": "Fin", "format": "org.matrix.custom.html",
                "formatted_body": "<strong>Fin</strong>"
            }))),
            "Fin"
        );
    }

    /// One whose formatting is without end is announced in its plain text (reading it ran the
    /// app out of its stack, or of its memory).
    #[test]
    fn a_message_formatted_without_end_is_announced_in_its_plain_text() {
        let said = crate::timeline::formatted_without_end(|event| {
            correction(event).map_or_else(|| preview(event), |(_, words)| words)
        });
        assert_eq!(said, ["a deep kiln"; 4]);
    }

    /// What is announced, and what a correction makes of it, are the words the message shows,
    /// also where an older app put what it answers before them.
    #[test]
    fn a_formatted_message_is_announced_in_its_words() {
        let event = |content| -> AnySyncTimelineEvent {
            serde_json::from_value(json!({
                "type": "m.room.message", "sender": "@fin:example.org", "event_id": "$fin",
                "origin_server_ts": 1000, "content": content
            }))
            .unwrap()
        };
        let answer = json!({
            "msgtype": "m.text",
            "body": "> <@ann:example.org> `why`?\n\nask [@ann](https://matrix.to/#/@ann:example.org)",
            "format": "org.matrix.custom.html",
            "formatted_body": "<mx-reply><blockquote><code>why</code>?</blockquote></mx-reply>ask <a href=\"https://matrix.to/#/@ann:example.org\">@ann</a>",
            "m.relates_to": {"m.in_reply_to": {"event_id": "$first"}}
        });
        assert_eq!(preview(&event(answer)), "ask @ann");
        let edited = event(json!({
            "msgtype": "m.text", "body": "* ask `ann`",
            "m.relates_to": {"rel_type": "m.replace", "event_id": "$first"},
            "m.new_content": {
                "msgtype": "m.text", "body": "ask `ann`",
                "format": "org.matrix.custom.html", "formatted_body": "ask <code>ann</code>"
            }
        }));
        assert_eq!(correction(&edited).unwrap().1, "ask ann");
    }

    #[test]
    fn a_live_message_does_not_depend_on_the_device_clock() {
        let start = SessionStart {
            wall: MilliSecondsSinceUnixEpoch(uint!(120_000)),
            monotonic: Instant::now(),
        };
        let sent = start.monotonic + Duration::from_millis(10);
        let event = Raw::from_json_string(json!({"unsigned": {"age": 200}}).to_string()).unwrap();

        // The server grouped the event in a live tail of a long poll. Its timestamp is
        // earlier than the fast device's session start, and its age exceeds the time the
        // app had run when this request went out.
        assert!(start.includes(
            &event,
            MilliSecondsSinceUnixEpoch(uint!(118_362)),
            Some(true),
            Some(sent)
        ));
    }

    #[test]
    fn history_uses_age_at_request_time_even_if_the_response_is_slow() {
        let start = SessionStart {
            wall: MilliSecondsSinceUnixEpoch(uint!(1_000)),
            monotonic: Instant::now(),
        };
        let sent = start.monotonic + Duration::from_micros(30_500);
        let stamp = MilliSecondsSinceUnixEpoch(uint!(2_838)); // the phone is behind
        let event =
            |age| Raw::from_json_string(json!({"unsigned": {"age": age}}).to_string()).unwrap();

        for live in [Some(false), None] {
            // Before the initial sync. A late reply or a decryption delay must not make
            // this old event look new when the notification handler eventually runs.
            assert!(!start.includes(&event(31), stamp, live, Some(sent)));
            assert!(!start.includes(&event(30), stamp, live, Some(sent)));
            // A reconnect or an expanded timeline can bring recent messages as history.
            assert!(start.includes(&event(29), stamp, live, Some(sent)));
        }
    }

    #[test]
    fn missing_server_timing_falls_back_only_for_unclassified_events() {
        let start = SessionStart {
            wall: MilliSecondsSinceUnixEpoch(uint!(10)),
            monotonic: Instant::now(),
        };
        let before = MilliSecondsSinceUnixEpoch(uint!(9));
        let after = MilliSecondsSinceUnixEpoch(uint!(11));
        for json in [json!({}), json!({"unsigned": {"age": -1}})] {
            let raw = Raw::from_json_string(json.to_string()).unwrap();
            assert!(start.includes(&raw, before, Some(true), Some(start.monotonic)));
            assert!(!start.includes(&raw, after, Some(false), Some(start.monotonic)));
            assert!(!start.includes(&raw, before, None, None));
            assert!(start.includes(&raw, after, None, None));
        }
    }
}
