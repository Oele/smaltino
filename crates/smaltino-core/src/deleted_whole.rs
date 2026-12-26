//! A message deleted with its corrections.
//!
//! To correct a message is to send another one, which says that it replaces the first
//! (`m.replace`). Deleting the first takes its words away, and leaves those that it was
//! corrected to in the room's history, in events of their own. So deleting a message here
//! deletes its corrections too, each as an event of its own: the specification knows no
//! other way.
//!
//! What a server keeps of a deleted correction does not say that it was one. An app that
//! loads the history later takes it for a message of its own, and shows one more line that
//! says a message was deleted. This one says in the deletion what it was
//! ([`CORRECTION_OF`]), and shows no line for it ([`went_along`]).

use std::{collections::BTreeSet, time::Duration};

use matrix_sdk::{
    Room,
    deserialized_responses::TimelineEvent,
    room::{IncludeRelations, RelationsOptions, redact_correction::CORRECTION_OF},
    ruma::{
        EventId, OwnedEventId, TransactionId, UInt, UserId,
        events::{
            AnySyncMessageLikeEvent, AnySyncTimelineEvent, SyncMessageLikeEvent,
            relation::RelationType,
        },
        serde::Raw,
    },
    timeout::timeout,
};
use matrix_sdk_ui::timeline::{
    EventTimelineItem, MsgLikeKind, SendTarget, TimelineEventItemId, TimelineItemContent,
};

use crate::{
    Result,
    deleted_files::{Begun, files_of_message},
    timeline::TimelineHandle,
};

/// How long the server is waited for: the message itself goes only after its answer, as some
/// servers (Synapse) tell of no corrections any more once a message is deleted.
const ASKED_WITHIN: Duration = Duration::from_secs(5);

/// How many corrections are asked for at once.
const A_PAGE: u32 = 100;

impl TimelineHandle {
    /// Deletes a sent message, and what it was corrected to. The message goes first, so that
    /// nobody sees its older words come back; what is on its way is sent also when there is
    /// no connection now.
    pub(crate) async fn delete_whole(
        &self,
        item: &EventTimelineItem,
        id: &EventId,
        reason: Option<&str>,
    ) -> Result<()> {
        let timeline = self.timeline();
        // A correction that has not gone out yet need not go.
        if let Err(e) = timeline
            .abort_send(&item.identifier(), SendTarget::Edit)
            .await
        {
            tracing::warn!("a correction on its way could not be held back: {e}");
        }
        let room = timeline.room();
        let events = corrections(room, item, id).await;
        let corrections = ids(&events, item.sender());
        // What it was sent for goes after it (kept before the deletion is queued, as the app
        // can end at any moment).
        let _begun = self.note_files(room, item, id, events, &corrections).await;
        // (Not behind what waits in the room's queue for a changed identity to be settled, which
        // a deletion does not wait for: `held.rs`.)
        let past_the_queue = !room.members_with_changed_identities().await?.is_empty();
        if past_the_queue {
            room.redact(id, reason, None)
                .await
                .map_err(matrix_sdk::Error::from)?;
        } else {
            timeline.redact(&item.identifier(), reason).await?;
        }
        let queue = room.send_queue();
        for correction in corrections {
            if past_the_queue {
                let txn_id = TransactionId::new();
                match room
                    .redact_correction(&correction, reason, txn_id, id.to_owned())
                    .await
                {
                    Ok(_) => continue,
                    // The message is gone; this one goes when it can, from the queue.
                    Err(e) => tracing::warn!("a correction was not deleted at once: {e}"),
                }
            }
            queue
                .redact_correction(correction, reason, id.to_owned())
                .await
                .map_err(matrix_sdk_ui::timeline::Error::from)?;
        }
        Ok(())
    }

    /// Takes back a message that was not sent yet. Where its files went up already, and it was
    /// the message that was refused, they are of nothing now, and go too.
    pub(crate) async fn take_back(&self, item: &EventTimelineItem) -> Result<()> {
        let timeline = self.timeline();
        let room = timeline.room();
        timeline.redact(&item.identifier(), None).await?;
        if let TimelineEventItemId::TransactionId(unsent) = item.identifier() {
            let files = files_of_message(&room.client(), item, &[]);
            self.deleted_files
                .of_an_unsent(room.room_id(), unsent, files)
                .await;
        }
        Ok(())
    }

    /// Has the files of the message `id` deleted, those of its `corrections` among `events` too,
    /// once all of it is gone: what is given back is let go of when that is under way.
    async fn note_files(
        &self,
        room: &Room,
        item: &EventTimelineItem,
        id: &EventId,
        mut events: Vec<TimelineEvent>,
        corrections: &[OwnedEventId],
    ) -> Option<Begun> {
        events.retain(|event| {
            event
                .event_id()
                .is_some_and(|id| corrections.iter().any(|c| c == id))
        });
        // (The conversation does not hold a message as it was sent until the server gives it
        // back.)
        if let Ok((cache, _kept)) = crate::rooms::event_cache(room).await
            && let Ok(Some(held)) = cache.find_event(id).await
        {
            events.push(held);
        }
        let files = files_of_message(&room.client(), item, &events);
        let all = std::iter::once(id.to_owned()).chain(corrections.iter().cloned());
        self.deleted_files
            .of_a_message(room.room_id(), all.collect(), files)
            .await
    }
}

/// The corrections of the message `id`: those this device holds, and, where there is a sign that
/// it was ever corrected, those the server knows of. ([`ids`] picks those that count.)
async fn corrections(room: &Room, item: &EventTimelineItem, id: &EventId) -> Vec<TimelineEvent> {
    let mut found = Vec::new();
    match crate::rooms::event_cache(room).await {
        Ok((cache, _kept)) => {
            let only = Some(vec![RelationType::Replacement]);
            match cache.find_event_relations(id, only).await {
                Ok(held) => found = held,
                Err(e) => tracing::warn!("the corrections held here could not be read: {e}"),
            }
        }
        Err(e) => tracing::warn!("the corrections held here could not be read: {e}"),
    }
    if !found.is_empty() || shows_a_correction(item) || corrected_in_a_gap(room, id).await {
        match timeout(asked_of_the_server(room, id), ASKED_WITHIN).await {
            Ok(Ok(said)) => found.extend(said),
            Ok(Err(e)) => tracing::warn!("the server did not say how it was corrected: {e}"),
            Err(_) => tracing::warn!("the server did not say in time how it was corrected"),
        }
    }
    found
}

/// The IDs of those events that `sender` sent and that are still whole, each once.
fn ids(events: &[TimelineEvent], sender: &UserId) -> Vec<OwnedEventId> {
    let mut seen = BTreeSet::new();
    events
        .iter()
        .filter_map(|event| {
            let event: AnySyncTimelineEvent = event.raw().deserialize().ok()?;
            (event.sender() == sender && !event.is_redacted())
                .then(|| event.event_id().to_owned())
                .filter(|id| seen.insert(id.clone()))
        })
        .collect()
}

/// Whether the conversation shows the message as corrected.
fn shows_a_correction(item: &EventTimelineItem) -> bool {
    match item.content() {
        TimelineItemContent::MsgLike(content) => match &content.kind {
            MsgLikeKind::Message(message) => message.is_edited(),
            MsgLikeKind::Poll(poll) => poll.is_edit(),
            _ => false,
        },
        _ => false,
    }
}

/// Whether the message was corrected in a stretch that sync did not bring.
async fn corrected_in_a_gap(room: &Room, id: &EventId) -> bool {
    match room.load_or_fetch_event_as_it_is(id, true).await {
        Ok((event, corrections)) => !corrections.is_empty() || bundled(event.raw()),
        Err(e) => {
            tracing::warn!("whether the message was corrected is not known: {e}");
            false
        }
    }
}

/// Whether the server gave a correction along with an event.
fn bundled(event: &Raw<AnySyncTimelineEvent>) -> bool {
    event
        .get_field::<serde_json::Value>("unsigned")
        .ok()
        .flatten()
        .is_some_and(|unsigned| !unsigned["m.relations"]["m.replace"].is_null())
}

async fn asked_of_the_server(room: &Room, id: &EventId) -> Result<Vec<TimelineEvent>> {
    let mut found = Vec::new();
    let mut from = None;
    loop {
        let options = RelationsOptions {
            from,
            limit: Some(UInt::from(A_PAGE)),
            include_relations: IncludeRelations::RelationsOfType(RelationType::Replacement),
            ..RelationsOptions::default()
        };
        let page = room.relations(id.to_owned(), options).await?;
        let more = !page.chunk.is_empty();
        found.extend(page.chunk);
        from = page.next_batch_token;
        if from.is_none() || !more {
            return Ok(found);
        }
    }
}

/// Whether `event` is what is left of a correction that was deleted along with its message.
/// (By the word of who deleted it: one who wants no trace of a message they delete can have
/// this app show none.)
pub(crate) fn went_along(event: &AnySyncTimelineEvent) -> bool {
    use AnySyncMessageLikeEvent::{PollStart, RoomEncrypted, RoomMessage, UnstablePollStart};

    let AnySyncTimelineEvent::MessageLike(event) = event else {
        return false;
    };
    let because = match event {
        RoomMessage(SyncMessageLikeEvent::Redacted(left)) => &left.unsigned.redacted_because,
        RoomEncrypted(SyncMessageLikeEvent::Redacted(left)) => &left.unsigned.redacted_because,
        PollStart(SyncMessageLikeEvent::Redacted(left)) => &left.unsigned.redacted_because,
        UnstablePollStart(SyncMessageLikeEvent::Redacted(left)) => &left.unsigned.redacted_because,
        _ => return false,
    };
    because
        .get_field::<serde_json::Value>("content")
        .ok()
        .flatten()
        .is_some_and(|content| {
            content[CORRECTION_OF]
                .as_str()
                .is_some_and(|id| <&EventId>::try_from(id).is_ok())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(json: &serde_json::Value) -> AnySyncTimelineEvent {
        serde_json::from_value(json.clone()).unwrap()
    }

    /// What is left of a message of this type, deleted with this content.
    fn left(event_type: &str, content: &serde_json::Value) -> AnySyncTimelineEvent {
        event(&serde_json::json!({
            "type": event_type,
            "event_id": "$left",
            "sender": "@ada:lab",
            "origin_server_ts": 1,
            "content": {},
            "unsigned": { "redacted_because": {
                "type": "m.room.redaction",
                "event_id": "$gone",
                "sender": "@ada:lab",
                "origin_server_ts": 2,
                "redacts": "$left",
                "content": content,
                "unsigned": {},
            }},
        }))
    }

    #[test]
    fn a_correction_deleted_with_its_message_is_known() {
        let along = serde_json::json!({ CORRECTION_OF: "$first", "redacts": "$left" });
        for event_type in [
            "m.room.message",
            "m.room.encrypted",
            "m.poll.start",
            "org.matrix.msc3381.poll.start",
        ] {
            assert!(went_along(&left(event_type, &along)), "{event_type}");
            assert!(
                !went_along(&left(
                    event_type,
                    &serde_json::json!({ "redacts": "$left" })
                )),
                "{event_type}, deleted by itself"
            );
        }
        for not_an_id in [
            serde_json::json!({ CORRECTION_OF: "first" }),
            serde_json::json!({ CORRECTION_OF: ["$first"] }),
            serde_json::json!({ CORRECTION_OF: null }),
        ] {
            assert!(
                !went_along(&left("m.room.message", &not_an_id)),
                "{not_an_id}"
            );
        }
        assert!(!went_along(&event(&serde_json::json!({
            "type": "m.room.message",
            "event_id": "$whole",
            "sender": "@ada:lab",
            "origin_server_ts": 1,
            "content": { "msgtype": "m.text", "body": "words", CORRECTION_OF: "$first" },
        }))));
    }

    #[test]
    fn only_the_senders_own_whole_corrections_go_each_once() {
        let correction = |id: &str, sender: &str, content: serde_json::Value| {
            TimelineEvent::from_plaintext(
                Raw::new(&serde_json::json!({
                    "type": "m.room.message",
                    "event_id": id,
                    "sender": sender,
                    "origin_server_ts": 1,
                    "content": content,
                }))
                .unwrap()
                .cast_unchecked(),
            )
        };
        let words = serde_json::json!({ "msgtype": "m.text", "body": "* words" });
        let events = [
            correction("$one", "@ada:lab", words.clone()),
            correction("$two", "@ben:lab", words.clone()),
            correction("$three", "@ada:lab", words.clone()),
            correction("$one", "@ada:lab", words),
        ];
        let ada = <&UserId>::try_from("@ada:lab").unwrap();
        assert_eq!(ids(&events, ada), ["$one", "$three"]);
    }
}
