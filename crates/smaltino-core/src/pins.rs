//! Messages that a room keeps pinned: the few that everyone should be able to find again.
//! Which ones is part of the room's state, and those who may change that may pin and
//! unpin.

use std::{
    collections::{HashMap, HashSet},
    future,
};

use futures_util::{StreamExt, stream};
use matrix_sdk::{
    Room,
    deserialized_responses::TimelineEvent,
    ruma::{
        EventId, OwnedEventId,
        events::{
            AnyMessageLikeEventContent, AnySyncMessageLikeEvent, AnySyncTimelineEvent,
            StateEventType, SyncMessageLikeEvent, relation::RelationType,
            room::pinned_events::RoomPinnedEventsEventContent,
        },
    },
    send_queue::LocalEchoContent,
};
use serde::Serialize;

use crate::{
    App, Result,
    announcements::{correction, correction_in, preview},
    ignored::Ignored,
};

/// How many pinned messages are fetched to be listed: the latest pinned ones.
const LISTED: usize = 50;
/// How many of them are fetched at the same time.
const AT_ONCE: usize = 8;

/// A pinned message, as much of it as a list needs.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Pinned {
    pub event_id: String,
    /// Who wrote it, by name or else by ID; absent when the message could not be fetched.
    pub sender: Option<String>,
    /// One line of it, as it reads now: after the latest correction its sender made, as
    /// in the conversation. Absent when the message could not be fetched.
    pub text: Option<String>,
    /// Whether its sender corrected it since it was sent.
    pub edited: bool,
    /// When it was written, in milliseconds since the Unix epoch, if known.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub timestamp: Option<u64>,
}

/// What the server said a room keeps pinned (`App::pinned_at_server`).
#[derive(Debug)]
pub(crate) struct Said {
    ids: Vec<OwnedEventId>,
    /// This device was asked to change them since the SDK last held what the server says:
    /// the server is asked again each time, until the SDK holds the same.
    changed_here: bool,
    /// How many changes of the room's pins this device has made, each in the room's turn
    /// for its pins (`set_pinned`): what a read finds is kept only while this is what it
    /// was when the read was asked.
    changes: u64,
}

/// What a room keeps pinned.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Pins {
    /// Whether the user may pin and unpin here.
    pub may_change: bool,
    /// The pinned messages, the one pinned last first; not those deleted since, which say
    /// nothing any more.
    pub messages: Vec<Pinned>,
}

impl App {
    /// The event IDs a room keeps pinned, in the order they were pinned. What the SDK holds
    /// comes with sync, and can be behind the server in two ways. It holds nothing for a
    /// room whose pinned state sync has not brought yet, which for a room just opened can be
    /// after the room is on screen (the room's own subscription asks for more state than the
    /// room list): then the server is asked instead, once a room, and what it said is told
    /// until sync has brought the state. And it holds an older list for a moment after a
    /// change, where sync brought the room up to before it (pinned twice in a row, the
    /// first pin came alone): after a change made here, the server is asked each time,
    /// until the SDK holds what the server says.
    ///
    /// A read does not wait for the room's turn for its pins, as a change does: a slow
    /// answer would hold up a pin. So a change made here can be answered while a read
    /// asked before it is still on its way, and what that read finds can be from before
    /// the change (an answer held up on the way came after the change, and was told and
    /// kept for the next look, without the new pin). A read that a change made here
    /// overtook tells what is known since instead, and keeps nothing.
    async fn pinned_ids(&self, room_id: &str) -> Result<Vec<OwnedEventId>> {
        let room = self.room(room_id)?;
        let held = room.pinned_event_ids();
        let (said, changed_here, changes) =
            match self.pinned_at_server.lock().unwrap().get(room.room_id()) {
                Some(said) => (Some(said.ids.clone()), said.changed_here, said.changes),
                None => (None, false, 0),
            };
        if !changed_here {
            if let Some(held) = held {
                return Ok(held);
            }
            if let Some(said) = said {
                return Ok(said);
            }
        }
        let answer = room.load_pinned_events().await;
        let mut known = self.pinned_at_server.lock().unwrap();
        if let Some(since) = known.get(room.room_id())
            && since.changes != changes
        {
            return Ok(since.ids.clone());
        }
        match answer {
            Ok(now) => {
                let now = now.unwrap_or_default();
                let caught_up = held.as_ref() == Some(&now);
                known.insert(
                    room.room_id().to_owned(),
                    Said {
                        ids: now.clone(),
                        changed_here: changed_here && !caught_up,
                        changes,
                    },
                );
                Ok(now)
            }
            // Out of reach after a change made here: what the change made.
            Err(_) if changed_here => Ok(said.unwrap_or_default()),
            Err(e) => Err(e.into()),
        }
    }

    /// What a room keeps pinned, and whether the user may change that. Each message is
    /// fetched if this device does not hold it, with its corrections, those on their way
    /// to the server too; one that cannot be is listed without its words, and one that was
    /// deleted is not listed.
    pub async fn pins(&self, room_id: &str) -> Result<Pins> {
        let room = self.room(room_id)?;
        // (Asked first: a correction or a deletion that leaves the queue after this is in what
        // it says, and one that left before has reached the server.)
        let on_their_way = on_their_way(&room).await;
        let may_change = room
            .power_levels_or_default()
            .await
            .user_can_send_state(room.own_user_id(), StateEventType::RoomPinnedEvents);
        // Where the server cannot be asked, as far as this device knows nothing is pinned.
        let pinned = self.pinned_ids(room_id).await.unwrap_or_default();
        let left = (pinned.into_iter().rev()).filter(|id| !on_their_way.deleted.contains(id));
        let messages = stream::iter(left.take(LISTED))
            .map(|id| listed(&room, id, &on_their_way.corrections, &self.ignored))
            .buffered(AT_ONCE)
            .filter_map(future::ready)
            .collect()
            .await;
        Ok(Pins {
            may_change,
            messages,
        })
    }

    /// Pins a message of a room, or takes it off the pinned ones. For those who may
    /// change the room's pinned messages; everyone in the room sees the change.
    ///
    /// One change of a room's pins at a time, in the order asked for: each reads the list
    /// from the server and writes it whole, so a change that read it before the one ahead
    /// of it had written it would write that one away (fast touches in an app, three pins
    /// asked for at once and one of them kept). A change waits until the one ahead of it is
    /// answered, or has failed, or was dropped by an app that no longer waits for it.
    pub async fn set_pinned(&self, room_id: &str, event_id: &str, pinned: bool) -> Result<()> {
        let event = <&EventId>::try_from(event_id)?;
        let room = self.room(room_id)?;
        let _turn = self.pin_turns.of(room.room_id()).hold().await;
        // The list as the server has it, not as this device holds it, which can be older
        // (see `pinned_ids`): a change made to an older list undoes what was changed
        // since, or does nothing at all (an unpin of what this device does not hold as
        // pinned yet). Nor "none" for "not known yet": that leaves out what was pinned.
        let mut now = room.load_pinned_events().await?.unwrap_or_default();
        if now.iter().any(|id| id == event) != pinned {
            if pinned {
                now.push(event.to_owned());
            } else {
                now.retain(|id| id != event);
            }
            room.send_state_event(RoomPinnedEventsEventContent::new(now.clone()))
                .await?;
        }
        // The change comes back with sync, in its own time; until it has, what this device
        // holds would still tell the old story. (Counted even where the server had it
        // already: what a read asked before this found can be from before that.)
        let mut known = self.pinned_at_server.lock().unwrap();
        let changes = known.get(room.room_id()).map_or(0, |said| said.changes);
        known.insert(
            room.room_id().to_owned(),
            Said {
                ids: now,
                changed_here: true,
                changes: changes.wrapping_add(1),
            },
        );
        Ok(())
    }
}

/// A pinned message as the list shows it: what it says after the latest correction, as in
/// the conversation. The message
/// and its corrections are those this device holds, or else the server's; a correction of
/// the user's own that is still `on_their_way` goes before those, as it does in the
/// conversation. `None` for a message that was deleted.
async fn listed(
    room: &Room,
    id: OwnedEventId,
    on_their_way: &Corrections,
    ignored: &Ignored,
) -> Option<Pinned> {
    let fetched = room
        .load_or_fetch_event_with_relations(&id, Some(vec![RelationType::Replacement]), None)
        .await
        .ok();
    let Some((event, corrections)) = fetched.and_then(|(event, corrections)| {
        let event: AnySyncTimelineEvent = event.raw().deserialize().ok()?;
        // The event endpoint can return a message the timeline hides. Keep only the
        // pin itself, so someone allowed to remove it can still do so.
        ignored.shows(&event).then_some((event, corrections))
    }) else {
        return Some(Pinned {
            event_id: id.to_string(),
            sender: None,
            text: None,
            timestamp: None,
            edited: false,
        });
    };
    if event.is_redacted() {
        return None;
    }
    let sender = match room.get_member_no_sync(event.sender()).await {
        Ok(Some(member)) => member.name().to_owned(),
        _ => event.sender().to_string(),
    };
    let on_its_way = (event.sender() == room.own_user_id())
        .then(|| on_their_way.get(&id))
        .flatten();
    let now = said_now(&event, &corrections, on_its_way.map(String::as_str));
    Some(Pinned {
        event_id: id.to_string(),
        sender: Some(sender),
        edited: now.is_some(),
        text: Some(now.unwrap_or_else(|| preview(&event))),
        timestamp: Some(event.origin_server_ts().0.into()),
    })
}

/// What a message says after the latest of `corrections`, in one line, where its sender
/// corrected it: a correction by anyone else is none. What a correction `on_its_way` says
/// where there is one: it came after them. Nothing for a message never corrected, or
/// deleted since.
fn said_now(
    event: &AnySyncTimelineEvent,
    corrections: &[TimelineEvent],
    on_its_way: Option<&str>,
) -> Option<String> {
    let AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomMessage(
        SyncMessageLikeEvent::Original(_),
    )) = event
    else {
        return None;
    };
    if let Some(words) = on_its_way {
        return Some(words.to_owned());
    }
    corrections
        .iter()
        .filter_map(|found| found.raw().deserialize().ok())
        .filter(|found: &AnySyncTimelineEvent| found.sender() == event.sender())
        .filter_map(|found| {
            let (corrected, text) = correction(&found)?;
            (corrected == event.event_id()).then(|| (found.origin_server_ts(), text))
        })
        .max_by_key(|(at, _)| *at)
        .map(|(_, text)| text)
}

/// What messages say after a correction, by the message it corrects.
type Corrections = HashMap<OwnedEventId, String>;

/// What the user changed in a room that the server does not have yet.
#[derive(Default)]
struct OnTheirWay {
    /// What each message corrected says after the latest of its corrections.
    corrections: Corrections,
    /// The messages deleted.
    deleted: HashSet<OwnedEventId>,
}

/// The user's corrections and deletions in `room` that are still on their way to the server.
/// The conversation shows them at once, from the queue they are sent from; the server has one
/// only once it is sent, and what this device holds of the room a moment after that, which on a
/// slow server was after the list was asked (the web's list, asked again as the conversation
/// showed the correction, kept the words from before). One the server refused for good is left
/// out: the message still says what the server has.
async fn on_their_way(room: &Room) -> OnTheirWay {
    let mut found = OnTheirWay::default();
    let Ok((queued, _)) = room.send_queue().subscribe().await else {
        return found;
    };
    // (In the order they were queued in: a later correction goes over an earlier.)
    for echo in queued {
        match echo.content {
            LocalEchoContent::Event {
                serialized_event,
                send_error: None,
                ..
            } => {
                if let Ok(AnyMessageLikeEventContent::RoomMessage(content)) =
                    serialized_event.deserialize()
                {
                    found.corrections.extend(correction_in(&content));
                }
            }
            LocalEchoContent::Redaction {
                redacts,
                send_error: None,
                ..
            } => {
                found.deleted.insert(redacts);
            }
            _ => {}
        }
    }
    found
}
