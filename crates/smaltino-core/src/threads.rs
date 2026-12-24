//! What the server is asked of a room's messages beyond its timeline. A room's threads in a
//! list, as Element has them: each message that answers were given to in a thread of their
//! own, latest first, with how many there are and the latest of them (MSC3856, part of
//! Matrix since v1.4); a thread is opened from there as from its message
//! (`App::open_thread`). And the earlier versions of a corrected message.

use matrix_sdk::{
    room::{IncludeRelations, ListThreadsOptions, RelationsOptions},
    ruma::{
        UInt,
        api::Direction,
        events::{AnySyncTimelineEvent, relation::RelationType},
    },
};
use serde::Serialize;

use crate::{
    App, Error, Person, Result,
    search::{found, found_in},
    timeline::TimelineHandle,
};

/// How many corrections of one message are asked for, at most.
const VERSIONS_AT_MOST: u32 = 100;

/// One version of a message: as it was sent, or as a correction made it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MessageVersion {
    /// In plain text, each paragraph on a line of its own.
    pub text: String,
    /// When it was sent or corrected, in milliseconds since the Unix epoch.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub timestamp: u64,
}

impl TimelineHandle {
    /// Every version of a message with the given item `id`, oldest first: as it was sent,
    /// then each correction its sender made (anyone else's is no correction, nor one not
    /// encrypted of a message that was: `Found::corrected_by`).
    pub async fn edit_history(&self, id: &str) -> Result<Vec<MessageVersion>> {
        let item = self.item(id).await?;
        let event_id = item.event_id().ok_or(Error::NotSentYet)?.to_owned();
        let timeline = self.timeline();
        let room = timeline.room();
        let original = room.event(&event_id, None).await?;
        let Some(first) = found_in(&original) else {
            return Ok(Vec::new());
        };
        let options = RelationsOptions {
            dir: Direction::Forward,
            limit: Some(UInt::from(VERSIONS_AT_MOST)),
            include_relations: IncludeRelations::RelationsOfType(RelationType::Replacement),
            ..RelationsOptions::default()
        };
        let corrections = room.relations(event_id, options).await?;
        let mut versions = vec![MessageVersion {
            text: first.said.in_lines(),
            timestamp: first.timestamp.0.into(),
        }];
        for correction in corrections.chunk {
            if let Some(version) = found_in(&correction)
                && first.corrected_by(&version)
            {
                versions.push(MessageVersion {
                    text: version.said.in_lines(),
                    timestamp: version.timestamp.0.into(),
                });
            }
        }
        versions.sort_by_key(|version| version.timestamp);
        Ok(versions)
    }
}

/// How many threads are asked for at once.
const THREADS_AT_ONCE: u32 = 50;

/// One thread of a room, by the message it hangs under.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RoomThread {
    /// The message it hangs under, for opening it.
    pub root_event_id: String,
    pub sender: Person,
    /// Milliseconds since the Unix epoch.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub timestamp: u64,
    /// The message, in one line of plain text.
    pub text: String,
    /// How many answers it holds.
    pub replies: u32,
    /// The latest answer, where it can be read here (in an encrypted room the server hands
    /// it on encrypted): who gave it, and one line of it.
    pub latest_sender: Option<Person>,
    pub latest_text: Option<String>,
}

impl App {
    /// The threads of a room, those with the latest answers first; up to fifty.
    pub async fn room_threads(&self, room_id: &str) -> Result<Vec<RoomThread>> {
        let room = self.room(room_id)?;
        let options = ListThreadsOptions {
            limit: Some(UInt::from(THREADS_AT_ONCE)),
            ..ListThreadsOptions::default()
        };
        let roots = room.list_threads(options).await?;
        let mut threads = Vec::with_capacity(roots.chunk.len());
        for event in roots.chunk {
            let Some(question) = event.raw().deserialize().ok().as_ref().and_then(found) else {
                continue;
            };
            let latest = event
                .bundled_latest_thread_event()
                .and_then(|latest| latest.raw().deserialize().ok())
                .as_ref()
                .and_then(|latest: &AnySyncTimelineEvent| found(latest));
            let latest_sender = match &latest {
                Some(latest) => Some(Person::in_room(&room, &latest.sender).await),
                None => None,
            };
            threads.push(RoomThread {
                root_event_id: question.event_id.to_string(),
                sender: Person::in_room(&room, &question.sender).await,
                timestamp: question.timestamp.0.into(),
                text: question.text,
                replies: event
                    .thread_summary()
                    .map_or(0, |summary| summary.num_replies),
                latest_sender,
                latest_text: latest.map(|latest| latest.text),
            });
        }
        Ok(threads)
    }
}
