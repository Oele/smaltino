//! The files of a room: every picture, video, sound and file that was sent into it, latest
//! first, as Element lists them beside a conversation.
//!
//! They are asked of the homeserver, a page of the room's history at a time. An unencrypted
//! room's history is asked for its files only; of an encrypted room the server cannot tell
//! a file from a message, so its messages are fetched, decrypted here, and the files kept.
//! What this device cannot decrypt is left out. A file is listed as its message says it now:
//! the server sends the latest correction of a message (its caption's) along with it.

use std::collections::HashMap;

use matrix_sdk::{
    check_validity_of_replacement_events,
    deserialized_responses::{TimelineEvent, UnsignedDecryptionResult, UnsignedEventLocation},
    room::MessagesOptions,
    ruma::{
        OwnedUserId,
        api::client::filter::{RoomEventFilter, UrlFilter},
        events::{
            AnySyncMessageLikeEvent, AnySyncTimelineEvent, SyncMessageLikeEvent,
            room::message::{MessageType, Relation},
        },
        serde::Raw,
    },
};
use serde::{Deserialize, Serialize};

use crate::{App, EventBody, Person, Result, search::server_can_read, timeline::describe_msgtype};

/// How many files one call looks for: it stops at the end of the page that brought it this many.
const WANTED: usize = 24;
/// How many pages of history one call goes through at most, however few files they held.
const PAGES: usize = 10;
/// How many events are asked for in one page.
const PAGE: u32 = 100;

/// A file that was sent into a room.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RoomFile {
    /// The message it came with, to go to in the conversation.
    pub event_id: String,
    pub sender: Person,
    /// Milliseconds since the Unix epoch.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub timestamp: u64,
    /// What it is and how to fetch it: always an [`EventBody::Media`].
    pub body: EventBody,
    /// Its caption as one line of plain words, where the body's `text` is not that: as `words`
    /// of [`crate::TimelineItem::Event`].
    pub words: Option<String>,
}

/// Some of a room's files, latest first.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct RoomFiles {
    pub files: Vec<RoomFile>,
    /// What to hand to the next call for older ones; nothing once the room's beginning was reached.
    pub more: Option<String>,
}

impl App {
    /// The files sent into a room, latest first: some of them, and `more` for older ones,
    /// which is handed back here to have those. A call goes through a few pages of history
    /// at most, so it may give few files, or none, and still have `more`.
    pub async fn room_files(&self, room_id: &str, more: Option<&str>) -> Result<RoomFiles> {
        let room = self.room(room_id)?;
        let mut filter = RoomEventFilter::default();
        if server_can_read(&room).await {
            filter.types = Some(vec!["m.room.message".to_owned()]);
            filter.url_filter = Some(UrlFilter::EventsWithUrl);
        } else {
            // What was said before the room was encrypted is among it as it was sent.
            filter.types = Some(vec![
                "m.room.message".to_owned(),
                "m.room.encrypted".to_owned(),
            ]);
        }
        let mut from = more.map(ToOwned::to_owned);
        let mut files = Vec::new();
        let mut people: HashMap<OwnedUserId, Person> = HashMap::new();
        for _ in 0..PAGES {
            let mut options = MessagesOptions::backward();
            options.from.clone_from(&from);
            options.limit = PAGE.into();
            options.filter = filter.clone();
            let page = room.messages(options).await?;
            for event in &page.chunk {
                let Some((event_id, sender, timestamp, body)) = file_of(event) else {
                    continue;
                };
                // Each sender looked up once.
                if !people.contains_key(&sender) {
                    let person = Person::in_room(&room, &sender).await;
                    people.insert(sender.clone(), person);
                }
                let sender = people[&sender].clone();
                files.push(RoomFile {
                    event_id,
                    sender,
                    timestamp,
                    words: body.words_unlike_text(),
                    body,
                });
            }
            // The end of a page that reached the room's beginning is not given, or is
            // where it began.
            from = page
                .end
                .filter(|end| !page.chunk.is_empty() || Some(end) != from.as_ref());
            if from.is_none() || files.len() >= WANTED {
                break;
            }
        }
        Ok(RoomFiles { files, more: from })
    }
}

/// The file an event brought, if it brought one: who sent it, when, and what it is. A
/// correction is not a file of its own, and nothing is left of one that was removed.
fn file_of(event: &TimelineEvent) -> Option<(String, OwnedUserId, u64, EventBody)> {
    let AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomMessage(
        SyncMessageLikeEvent::Original(message),
    )) = event.raw().deserialize().ok()?
    else {
        return None;
    };
    if matches!(message.content.relates_to, Some(Relation::Replacement(_))) {
        return None;
    }
    let corrected = corrected(event);
    let msgtype = corrected.as_ref().unwrap_or(&message.content.msgtype);
    if !matches!(
        msgtype,
        MessageType::Image(_)
            | MessageType::Video(_)
            | MessageType::Audio(_)
            | MessageType::File(_)
    ) {
        return None;
    }
    let body = describe_msgtype(msgtype, msgtype.body().to_owned());
    Some((
        message.event_id.to_string(),
        message.sender,
        message.origin_server_ts.0.into(),
        body,
    ))
}

/// What a message says after its latest correction, where one came along with it that counts:
/// its sender's own, and encrypted where the message was. The conversation says it that way.
fn corrected(event: &TimelineEvent) -> Option<MessageType> {
    #[derive(Deserialize)]
    struct Unsigned {
        #[serde(rename = "m.relations")]
        relations: Relations,
    }
    #[derive(Deserialize)]
    struct Relations {
        #[serde(rename = "m.replace")]
        replace: Raw<AnySyncTimelineEvent>,
    }
    let correction = (event.raw().get_field::<Unsigned>("unsigned").ok()??)
        .relations
        .replace;
    let encryption = (event.kind.unsigned_encryption_map())
        .and_then(|along| along.get(&UnsignedEventLocation::RelationsReplace))
        .and_then(UnsignedDecryptionResult::encryption_info);
    check_validity_of_replacement_events(
        event.raw(),
        event.encryption_info().map(|info| &**info),
        &correction,
        encryption.map(|info| &**info),
    )
    .ok()?;
    let AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomMessage(
        SyncMessageLikeEvent::Original(correction),
    )) = correction.deserialize().ok()?
    else {
        return None;
    };
    match correction.content.relates_to {
        Some(Relation::Replacement(replacement)) => Some(replacement.new_content.msgtype),
        _ => None,
    }
}
