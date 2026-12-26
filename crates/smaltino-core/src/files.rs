//! The files of a room: every picture, video, sound and file that was sent into it, latest
//! first, as Element lists them beside a conversation.
//!
//! They are asked of the homeserver, a page of the room's history at a time. An unencrypted
//! room's history is asked for its files only; of an encrypted room the server cannot tell
//! a file from a message, so its messages are fetched, decrypted here, and the files kept.
//! What this device cannot decrypt is left out. A file is listed as its message says it now:
//! the server sends the latest correction of a message (its caption's) along with it.
//!
//! Several files sent as one message (a gallery, MSC4274) are listed each by itself. Such a
//! message is not among those a server picks out for having a file: it looks for the address of
//! one at the one place where a message with a single file has it. Rather than to fetch all that
//! was ever said in an unencrypted room for them, they are taken from what this device holds of
//! it: what it received, and what was loaded as the conversation was read.

use std::collections::HashMap;

use matrix_sdk::{
    check_validity_of_replacement_events,
    deserialized_responses::{TimelineEvent, UnsignedDecryptionResult, UnsignedEventLocation},
    room::MessagesOptions,
    ruma::{
        MilliSecondsSinceUnixEpoch, OwnedUserId,
        api::client::filter::{RoomEventFilter, UrlFilter},
        events::{
            AnySyncMessageLikeEvent, AnySyncTimelineEvent, SyncMessageLikeEvent,
            room::message::{MessageType, Relation},
        },
        serde::Raw,
    },
};
use serde::{Deserialize, Serialize};

use crate::{
    App, EventBody, Person, Result,
    search::{as_they_read_now, readable_messages, server_can_read, stored_events},
    timeline::{describe_msgtype, one_of_several},
};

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
    /// What tells it from every other in the list: the message it came with, and where that
    /// brought several, its place among them.
    pub id: String,
    /// The message it came with, to go to in the conversation.
    pub event_id: String,
    pub sender: Person,
    /// Milliseconds since the Unix epoch.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub timestamp: u64,
    /// What it is and how to fetch it: always an [`EventBody::Media`].
    pub body: EventBody,
    /// Its caption as one line of plain words, where the body's `text` is not that: as `words`
    /// of [`crate::TimelineItem::Event`]. Of one of several files sent as one message, always
    /// where it has one.
    pub words: Option<String>,
    /// Of one of several files sent as one message: what was said of them all, as one line of
    /// plain words, where something was.
    pub together: Option<String>,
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
        // Whether the server picks out the messages with a file.
        let picked_out = server_can_read(&room).await;
        if picked_out {
            filter.types = Some(vec!["m.room.message".to_owned()]);
            filter.url_filter = Some(UrlFilter::EventsWithUrl);
        } else {
            // What was said before the room was encrypted is among it as it was sent.
            filter.types = Some(vec![
                "m.room.message".to_owned(),
                "m.room.encrypted".to_owned(),
            ]);
        }
        let Further { before, mut from } = more.map_or_default(Further::read);
        // Until when the messages were looked through, once they were.
        let mut after = before;
        let mut sent = Vec::new();
        let mut files = 0;
        for _ in 0..PAGES {
            let mut options = MessagesOptions::backward();
            options.from.clone_from(&from);
            options.limit = PAGE.into();
            options.filter = filter.clone();
            let page = room.messages(options).await?;
            for event in &page.chunk {
                if let Some(at) = event.timestamp() {
                    after = after.min(at.0.into());
                }
                let Some(message) = files_of(event) else {
                    continue;
                };
                files += message.how_many();
                sent.push(message);
            }
            // The end of a page that reached the room's beginning is not given, or is
            // where it began.
            from = page
                .end
                .filter(|end| !page.chunk.is_empty() || Some(end) != from.as_ref());
            if from.is_none() || files >= WANTED {
                break;
            }
        }
        if from.is_none() {
            after = 0;
        }
        if picked_out {
            // (Without them, where this device cannot look: the rest is there all the same.)
            let held = stored_events(&self.client, room.room_id()).await;
            let held = held.unwrap_or_else(|e| {
                tracing::warn!("no galleries of a room's files: {e}");
                Vec::new()
            });
            for message in as_they_read_now(readable_messages(&held)) {
                let at: u64 = message.timestamp.0.into();
                if (after..before).contains(&at)
                    && matches!(message.said, EventBody::Gallery { .. })
                {
                    let message = Sent {
                        event_id: message.event_id.to_string(),
                        sender: message.sender,
                        timestamp: message.timestamp,
                        body: message.said,
                    };
                    put_in(&mut sent, message);
                }
            }
        }
        let mut files = Vec::new();
        let mut people: HashMap<OwnedUserId, Person> = HashMap::new();
        for message in sent {
            // Each sender looked up once.
            if !people.contains_key(&message.sender) {
                let person = Person::in_room(&room, &message.sender).await;
                people.insert(message.sender.clone(), person);
            }
            let sender = &people[&message.sender];
            files.extend(message.listed(sender));
        }
        Ok(RoomFiles {
            files,
            more: from.map(|from| Further::write(after, &from)),
        })
    }
}

/// Where a call goes on from, as an earlier one gave it for `more`: the server's word for the
/// place, and from when all that was sent was looked through already (milliseconds since the
/// Unix epoch), by which what this device holds is told apart that was listed and was not.
struct Further {
    before: u64,
    from: Option<String>,
}

impl Default for Further {
    fn default() -> Self {
        Self {
            before: u64::MAX,
            from: None,
        }
    }
}

impl Further {
    fn read(more: &str) -> Self {
        match more.split_once(' ') {
            Some((before, from)) => Self {
                before: before.parse().unwrap_or(u64::MAX),
                from: Some(from.to_owned()),
            },
            None => Self::default(),
        }
    }

    fn write(before: u64, from: &str) -> String {
        format!("{before} {from}")
    }
}

/// A message that brought a file, or several.
struct Sent {
    event_id: String,
    sender: OwnedUserId,
    timestamp: MilliSecondsSinceUnixEpoch,
    /// An [`EventBody::Media`] or an [`EventBody::Gallery`].
    body: EventBody,
}

impl Sent {
    fn how_many(&self) -> usize {
        match &self.body {
            EventBody::Gallery { files, .. } => files.len(),
            _ => 1,
        }
    }

    /// Its files as they are listed: several in the order they were sent in.
    fn listed(self, sender: &Person) -> Vec<RoomFile> {
        let words = self.body.words_unlike_text();
        let file = |id: String, body, words, together| RoomFile {
            id,
            event_id: self.event_id.clone(),
            sender: sender.clone(),
            timestamp: self.timestamp.0.into(),
            body,
            words,
            together,
        };
        match self.body {
            EventBody::Gallery { text, files, .. } => {
                let said = Some(words.unwrap_or(text)).filter(|said| !said.is_empty());
                (files.into_iter().enumerate())
                    .map(|(at, body)| {
                        let id = one_of_several(&self.event_id, at);
                        // (What was said under one of them is in plain words already.)
                        let words = match &body {
                            EventBody::Media { text, .. } if !text.is_empty() => Some(text.clone()),
                            _ => None,
                        };
                        file(id, body, words, said.clone())
                    })
                    .collect()
            }
            body => vec![file(self.event_id.clone(), body, words, None)],
        }
    }
}

/// Puts `message` in its place among `sent`, which are the latest first.
fn put_in(sent: &mut Vec<Sent>, message: Sent) {
    let at = (sent.iter())
        .position(|other| other.timestamp < message.timestamp)
        .unwrap_or(sent.len());
    sent.insert(at, message);
}

/// The message an event is, if it brought a file or several. A correction is not a message of
/// its own, and nothing is left of one that was removed.
fn files_of(event: &TimelineEvent) -> Option<Sent> {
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
    let body = describe_msgtype(msgtype, msgtype.body().to_owned());
    matches!(body, EventBody::Media { .. } | EventBody::Gallery { .. }).then(|| Sent {
        event_id: message.event_id.to_string(),
        sender: message.sender,
        timestamp: message.origin_server_ts,
        body,
    })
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

#[cfg(test)]
mod tests {
    use matrix_sdk::{deserialized_responses::TimelineEvent, ruma::serde::Raw};
    use serde_json::{Value, json};

    use super::{Further, RoomFile, Sent, files_of, put_in};
    use crate::{EventBody, Person};

    /// A message as the server gives it, with its latest correction along with it.
    fn sent(id: &str, at: u64, content: &Value, corrected: Option<Value>) -> Option<Sent> {
        let event = |id: &str, content: &Value| {
            json!({
                "type": "m.room.message", "sender": "@hana:example.org", "event_id": id,
                "origin_server_ts": at, "content": content,
            })
        };
        let mut whole = event(id, content);
        if let Some(new) = corrected {
            let mut content = new.clone();
            content["m.new_content"] = new;
            content["m.relates_to"] = json!({ "rel_type": "m.replace", "event_id": id });
            whole["unsigned"] = json!({ "m.relations": { "m.replace": event("$new", &content) } });
        }
        files_of(&TimelineEvent::from_plaintext(
            Raw::new(&whole).unwrap().cast_unchecked(),
        ))
    }

    fn gallery(words: &str) -> Value {
        json!({
            "msgtype": "dm.filament.gallery", "body": words, "itemtypes": [
                { "itemtype": "m.image", "body": "morning.png", "url": "mxc://example.org/a" },
                { "itemtype": "m.file", "body": "gone.pdf" },
                {
                    "itemtype": "m.file", "filename": "tides.pdf", "body": "for the week",
                    "url": "mxc://example.org/b",
                },
            ],
        })
    }

    fn listed(message: Sent) -> Vec<RoomFile> {
        message.listed(&Person {
            user_id: "@hana:example.org".to_owned(),
            display_name: Some("Hana".to_owned()),
            avatar_url: None,
        })
    }

    /// Several files sent as one message are listed each by itself, in their order, with its
    /// message's sender and time, what was said under it, and what was said of them all; not
    /// one that cannot be read.
    #[test]
    fn each_file_of_a_gallery_is_listed_by_itself() {
        let files = listed(sent("$tides", 5, &gallery("the harbour"), None).unwrap());
        let seen: Vec<_> = (files.iter())
            .map(|file| {
                let EventBody::Media { filename, .. } = &file.body else {
                    panic!("not a file: {file:?}");
                };
                assert_eq!(file.event_id, "$tides");
                assert_eq!(file.sender.user_id, "@hana:example.org");
                assert_eq!(file.timestamp, 5);
                assert_eq!(file.together.as_deref(), Some("the harbour"));
                (file.id.as_str(), filename.as_str(), file.words.as_deref())
            })
            .collect();
        assert_eq!(
            seen,
            [
                ("$tides 0", "morning.png", None),
                ("$tides 1", "tides.pdf", Some("for the week")),
            ]
        );
        // Of one without words nothing is said.
        let files = listed(sent("$tides", 5, &gallery(""), None).unwrap());
        assert_eq!(files[0].together, None);
        // One sent alone goes by its message.
        let alone = json!({
            "msgtype": "m.image", "body": "morning.png", "url": "mxc://example.org/a",
        });
        let files = listed(sent("$alone", 5, &alone, None).unwrap());
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].id, "$alone");
        assert_eq!(files[0].together, None);
        assert!(
            sent(
                "$words",
                5,
                &json!({ "msgtype": "m.text", "body": "hi" }),
                None
            )
            .is_none()
        );
    }

    /// A gallery whose words were corrected is listed with those it has now, never with what
    /// they hide; one of which nothing can be read any more is not listed.
    #[test]
    fn a_corrected_gallery_is_listed_as_it_is_now() {
        let mut hides = gallery("the **ferry** sinks");
        hides["format"] = "org.matrix.custom.html".into();
        hides["formatted_body"] = "the <span data-mx-spoiler>ferry sinks</span>".into();
        for (words, said) in [
            (gallery("the harbour at last"), "the harbour at last"),
            (hides, "Message with a spoiler"),
        ] {
            let now = sent("$tides", 5, &gallery("the habour"), Some(words)).unwrap();
            let files = listed(now);
            assert_eq!(files.len(), 2, "{files:?}");
            assert_eq!(files[1].together.as_deref(), Some(said));
        }
        let mut none = gallery("the harbour");
        none["itemtypes"] = json!([{ "itemtype": "m.file", "body": "gone.pdf" }]);
        assert!(sent("$tides", 5, &gallery("the harbour"), Some(none)).is_none());
    }

    /// One that this device holds comes where it was sent among what the server picked out.
    #[test]
    fn a_gallery_held_here_is_put_where_it_was_sent() {
        let at = |id: &str, at| sent(id, at, &gallery(""), None).unwrap();
        let mut all = vec![at("$c", 30), at("$a", 10)];
        for (id, time) in [("$b", 20), ("$d", 40), ("$0", 5)] {
            put_in(&mut all, at(id, time));
        }
        let ids: Vec<_> = all.iter().map(|sent| sent.event_id.as_str()).collect();
        assert_eq!(ids, ["$d", "$c", "$b", "$a", "$0"]);
        let further = Further::read(&Further::write(20, "t4-2 x"));
        assert_eq!(further.before, 20);
        assert_eq!(further.from.as_deref(), Some("t4-2 x"));
    }
}
