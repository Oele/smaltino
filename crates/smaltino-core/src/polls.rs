//! The polls of a room: every poll asked in it, latest first, with whether it has ended, as
//! Element X lists them from a room's details.
//!
//! As the files are (`files.rs`), they are asked of the homeserver a page of the room's
//! history at a time. An unencrypted room's history is asked for its polls and their ends
//! only; of an encrypted room the server cannot tell those from a message, so its messages
//! are fetched, decrypted here, and the polls kept. What this device cannot decrypt is left
//! out. The polls are those the conversation shows as polls (MSC3381 as it is sent today).
//!
//! Going back in time, a poll's end, and a change to its question, come before the poll
//! itself, possibly in an earlier call than the poll: what was seen of them goes with `more`
//! to the next call, so that a poll found there is told as ended, and as it reads now.

use std::collections::{HashMap, HashSet};

use matrix_sdk::{
    deserialized_responses::TimelineEvent,
    room::MessagesOptions,
    ruma::{
        OwnedUserId, UserId,
        api::client::filter::RoomEventFilter,
        events::{
            AnySyncMessageLikeEvent, AnySyncTimelineEvent, SyncMessageLikeEvent,
            poll::unstable_start::UnstablePollStartEventContent,
        },
    },
};
use serde::{Deserialize, Serialize};

use crate::{App, Person, Result, search::server_can_read};

/// How many polls one call looks for: it stops at the end of the page that brought it this many.
const WANTED: usize = 24;
/// How many pages of history one call goes through at most, however few polls they held.
const PAGES: usize = 10;
/// How many events are asked for in one page.
const PAGE: u32 = 100;

/// The events of a poll's start and of its end, as polls are sent today (MSC3381).
const POLL_START: &str = "org.matrix.msc3381.poll.start";
const POLL_END: &str = "org.matrix.msc3381.poll.end";

/// A poll that was asked in a room.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RoomPoll {
    /// The message that asked it, to go to in the conversation.
    pub event_id: String,
    pub sender: Person,
    /// Milliseconds since the Unix epoch.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub timestamp: u64,
    /// What it asks, as it reads now.
    pub question: String,
    /// Whether it has ended: no more votes are taken, and what was chosen is shown.
    pub ended: bool,
}

/// Some of a room's polls, latest first.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct RoomPolls {
    pub polls: Vec<RoomPoll>,
    /// What to hand to the next call for older ones; nothing once the room's beginning was
    /// reached. (Not only where the history goes on: also what was seen of the polls there.)
    pub more: Option<String>,
}

/// What `RoomPolls::more` holds: where the history goes on, and what was seen of polls that
/// lie further back.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Further {
    from: String,
    /// The polls whose end was seen, each with who sent it.
    #[serde(default)]
    ended: Vec<(String, String)>,
    /// The polls whose question was changed: by whom, and to what (the latest change).
    #[serde(default)]
    changed: HashMap<String, (String, String)>,
}

/// What an event says about polls.
enum Seen {
    Poll {
        event_id: String,
        sender: OwnedUserId,
        timestamp: u64,
        question: String,
    },
    /// The poll with this ID has ended, says this sender.
    End { poll: String, sender: String },
    /// The poll with this ID asks this now, as changed by this sender.
    Change {
        poll: String,
        sender: String,
        question: String,
    },
}

impl App {
    /// The polls asked in a room, latest first: some of them, and `more` for older ones,
    /// which is handed back here to have those. A call goes through a few pages of history
    /// at most, so it may give few polls, or none, and still have `more`.
    pub async fn room_polls(&self, room_id: &str, more: Option<&str>) -> Result<RoomPolls> {
        let room = self.room(room_id)?;
        let mut types = vec![POLL_START.to_owned(), POLL_END.to_owned()];
        if !server_can_read(&room).await {
            // What was asked before the room was encrypted is among it as it was sent.
            types.push("m.room.encrypted".to_owned());
        }
        let mut filter = RoomEventFilter::default();
        filter.types = Some(types);
        // (A `more` from before it held more than where the history goes on is that alone.)
        let further = more.map(|more| {
            serde_json::from_str::<Further>(more).unwrap_or_else(|_| Further {
                from: more.to_owned(),
                ..Further::default()
            })
        });
        let mut from = further.as_ref().map(|f| f.from.clone());
        let (mut ended, mut changed): (HashSet<(String, String)>, _) =
            further.map_or_default(|f| (f.ended.into_iter().collect(), f.changed));
        let rights = room.power_levels_or_default().await;
        let mut polls = Vec::new();
        let mut people: HashMap<OwnedUserId, Person> = HashMap::new();
        for _ in 0..PAGES {
            let mut options = MessagesOptions::backward();
            options.from.clone_from(&from);
            options.limit = PAGE.into();
            options.filter = filter.clone();
            let page = room.messages(options).await?;
            for event in &page.chunk {
                match seen(event) {
                    Some(Seen::End { poll, sender }) => {
                        ended.insert((poll, sender));
                    }
                    // The latest change counts, and that is the first seen going back.
                    Some(Seen::Change {
                        poll,
                        sender,
                        question,
                    }) => {
                        changed.entry(poll).or_insert((sender, question));
                    }
                    Some(Seen::Poll {
                        event_id,
                        sender,
                        timestamp,
                        question,
                    }) => {
                        // Only the one who asked may change what it asks.
                        let question = match changed.remove(&event_id) {
                            Some((by, now)) if by == sender.as_str() => now,
                            _ => question,
                        };
                        if !people.contains_key(&sender) {
                            let person = Person::in_room(&room, &sender).await;
                            people.insert(sender.clone(), person);
                        }
                        // Only the one who asked it may end it, and who may delete what others
                        // sent.
                        let over = ended.iter().any(|(poll, by)| {
                            *poll == event_id
                                && (by == sender.as_str()
                                    || UserId::parse(by)
                                        .is_ok_and(|by| rights.user_can_redact_event_of_other(&by)))
                        });
                        ended.retain(|(poll, _)| *poll != event_id);
                        polls.push(RoomPoll {
                            ended: over,
                            event_id,
                            sender: people[&sender].clone(),
                            timestamp,
                            question,
                        });
                    }
                    None => {}
                }
            }
            // The end of a page that reached the room's beginning is not given, or is
            // where it began.
            from = page
                .end
                .filter(|end| !page.chunk.is_empty() || Some(end) != from.as_ref());
            if from.is_none() || polls.len() >= WANTED {
                break;
            }
        }
        let more = from.map(|from| {
            serde_json::to_string(&Further {
                from: from.clone(),
                ended: ended.into_iter().collect(),
                changed,
            })
            .unwrap_or(from)
        });
        Ok(RoomPolls { polls, more })
    }
}

/// What an event says about polls, if anything: a poll asked, a poll ended, or a change to
/// what a poll asks. Nothing is left of one that was removed.
fn seen(event: &TimelineEvent) -> Option<Seen> {
    let AnySyncTimelineEvent::MessageLike(event) = event.raw().deserialize().ok()? else {
        return None;
    };
    match event {
        AnySyncMessageLikeEvent::UnstablePollStart(SyncMessageLikeEvent::Original(start)) => {
            match start.content {
                UnstablePollStartEventContent::New(poll) => Some(Seen::Poll {
                    event_id: start.event_id.to_string(),
                    sender: start.sender,
                    timestamp: start.origin_server_ts.0.into(),
                    question: crate::bidi::cleaned(poll.poll_start.question.text),
                }),
                UnstablePollStartEventContent::Replacement(change) => Some(Seen::Change {
                    poll: change.relates_to.event_id.to_string(),
                    sender: start.sender.to_string(),
                    question: crate::bidi::cleaned(
                        change.relates_to.new_content.poll_start.question.text,
                    ),
                }),
                _ => None,
            }
        }
        AnySyncMessageLikeEvent::UnstablePollEnd(SyncMessageLikeEvent::Original(end)) => {
            Some(Seen::End {
                poll: end.content.relates_to.event_id.to_string(),
                sender: end.sender.to_string(),
            })
        }
        _ => None,
    }
}
