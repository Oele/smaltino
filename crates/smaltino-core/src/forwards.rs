//! Forwarded messages: where a message that was sent on from another room was first
//! written (MSC2723, "Forwarded message metadata").
//!
//! A forward is a message of the forwarder's own, with the words or the file of the one it
//! passes on. MSC2723 adds an object to its content that says whose message that was, in
//! which room, which one and when. smaltino writes it under the MSC's unstable name,
//! `com.famedly.app.forwarded`, for as long as the MSC is open, and reads that and the
//! stable `m.forwarded` both. The forwarder's app writes it, so it is their claim, signed
//! by nobody it names: the message stays the forwarder's, and the origin is said over it.
//! Another client shows the forward as an ordinary message, as it did before.
//!
//! Beside what the MSC asks for, the writer's name as the forwarder knew it goes along
//! (`displayname`, the first of the two ways the MSC weighs under "Resolving display
//! name"): a reader who shares no room with the writer has nothing else to call them by.
//! A forward of a forward passes on where the message was first written, not the room it
//! came through.

use std::collections::{HashMap, HashSet};

use matrix_sdk::{
    Room, RoomState,
    ruma::{
        MilliSecondsSinceUnixEpoch, OwnedEventId, OwnedRoomId, OwnedUserId, RoomId, UserId,
        serde::Raw,
    },
};
use matrix_sdk_ui::timeline::{
    EventTimelineItem, MsgLikeKind, TimelineDetails, TimelineItem, TimelineItemContent,
};
use serde::{Deserialize, Serialize};

/// Where MSC2723 puts what a forward says of its origin while the MSC is open; once it
/// is merged, `m.forwarded` (read already, in [`Marks`]).
pub(crate) const UNSTABLE: &str = "com.famedly.app.forwarded";

/// Where a forwarded message was first written, as its forwarder's app says.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ForwardedFrom {
    /// The Matrix ID of who wrote it.
    pub sender: String,
    /// Their name: as a room the user shares with them has it (this one, or the one it
    /// was written in), or else as the forward gives it.
    pub sender_name: Option<String>,
    /// The room it was written in.
    pub room_id: String,
    /// The message itself, where the forward names it.
    pub event_id: Option<String>,
    /// When it was first sent: milliseconds since the Unix epoch.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub timestamp: u64,
    /// A link to it (`matrix.to`), to be followed as any link to a message is: only where
    /// the user is in that room and the forward names the message.
    pub link: Option<String>,
}

/// What a forward's content says of its origin, in MSC2723's words.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Forwarded {
    pub(crate) sender: OwnedUserId,
    pub(crate) room_id: OwnedRoomId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) event_id: Option<OwnedEventId>,
    pub(crate) origin_server_ts: MilliSecondsSinceUnixEpoch,
    /// Of smaltino's own (see above).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) displayname: Option<String>,
}

/// The two places in a content where an origin can stand, each read on its own: one that
/// is not as the MSC has it is not there.
#[derive(Deserialize)]
struct Marks {
    #[serde(rename = "m.forwarded")]
    stable: Option<Raw<Forwarded>>,
    #[serde(rename = "com.famedly.app.forwarded")]
    unstable: Option<Raw<Forwarded>>,
}

/// Where `event` was first written, if it is a forwarded message: as its content says,
/// under the stable name or else the unstable one. Read from the event as it came (an
/// encrypted one as it was decrypted), not from an edit: a correction does not carry it.
pub(crate) fn origin_of(event: &EventTimelineItem) -> Option<Forwarded> {
    let TimelineItemContent::MsgLike(message) = event.content() else {
        return None;
    };
    if !matches!(message.kind, MsgLikeKind::Message(_)) {
        return None;
    }
    origin_in(event.original_json()?)
}

/// The origin an event's content gives, under the stable name or else the unstable one.
fn origin_in<T>(event: &Raw<T>) -> Option<Forwarded> {
    // Read for every message each time a timeline changes: the content is gone through
    // only where its text has the word at all.
    if !event.json().get().contains("forwarded\"") {
        return None;
    }
    let marks = event.get_field::<Marks>("content").ok()??;
    [marks.stable, marks.unstable]
        .into_iter()
        .flatten()
        .find_map(|origin| origin.deserialize().ok())
}

/// The origin to give a forward of `event`, which was written in `room`: where it was
/// first written if it was forwarded itself, with its writer's name as this device knows
/// it; else `event` itself.
pub(crate) async fn origin_for_forward(
    event: &EventTimelineItem,
    room: &Room,
) -> Option<Forwarded> {
    if let Some(origin) = origin_of(event) {
        let name = name_of(room, &origin.sender, &origin.room_id).await;
        return Some(Forwarded {
            displayname: name.or(origin.displayname.clone()),
            ..origin
        });
    }
    let event_id = event.event_id()?.to_owned();
    // As the forwarder sees it over the message, or else as the room has it.
    let displayname = match event.sender_profile() {
        TimelineDetails::Ready(profile) if profile.display_name.is_some() => {
            profile.display_name.clone()
        }
        _ => name_of(room, event.sender(), room.room_id()).await,
    };
    // The time the server gave it, as everyone has it: the timeline's time of one's own
    // message can be its device's own (some milliseconds off, in the lab).
    let origin_server_ts = event
        .original_json()
        .and_then(|raw| raw.get_field("origin_server_ts").ok().flatten())
        .unwrap_or_else(|| event.timestamp());
    Some(Forwarded {
        sender: event.sender().to_owned(),
        room_id: room.room_id().to_owned(),
        event_id: Some(event_id),
        origin_server_ts,
        displayname,
    })
}

/// The name of `user` as a room the user shares with them has it: `room`, or else the
/// room the message was first written in, where the user is in it.
async fn name_of(room: &Room, user: &UserId, written_in: &RoomId) -> Option<String> {
    let mut rooms = vec![room.clone()];
    if let Some(origin) = room.client().get_room(written_in)
        && origin.room_id() != room.room_id()
        && origin.state() == RoomState::Joined
    {
        rooms.push(origin);
    }
    for room in rooms {
        if let Ok(Some(member)) = room.get_member_no_sync(user).await
            && let Some(name) = member.display_name()
        {
            return Some(name.to_owned());
        }
    }
    None
}

/// What a timeline knows of the origins of the forwarded messages in it, beyond what the
/// messages say: the names of their writers, and which of their rooms the user is in.
#[derive(Default)]
pub(crate) struct Origins {
    names: HashMap<OwnedUserId, String>,
    joined: HashSet<OwnedRoomId>,
}

impl Origins {
    /// Learns what it needs of the forwarded messages in `items`, which are of `room`.
    /// Whether the user is in their rooms is looked at anew each time; a name once found
    /// is kept, and one not found is looked for again the next time. Returns whether the
    /// names or joined rooms used to draw an origin changed.
    pub(crate) async fn learn(
        &mut self,
        room: &Room,
        items: &matrix_sdk_ui::eyeball_im::Vector<std::sync::Arc<TimelineItem>>,
    ) -> bool {
        let origins: Vec<Forwarded> = items
            .iter()
            .filter_map(|item| item.as_event())
            .filter_map(origin_of)
            .collect();
        let previous_names = self.names.len();
        let mut joined = HashSet::new();
        for origin in origins {
            if room
                .client()
                .get_room(&origin.room_id)
                .is_some_and(|known| known.state() == RoomState::Joined)
            {
                joined.insert(origin.room_id.clone());
            }
            if !self.names.contains_key(&origin.sender)
                && let Some(name) = name_of(room, &origin.sender, &origin.room_id).await
            {
                self.names.insert(origin.sender.clone(), name);
            }
        }
        let changed = self.names.len() != previous_names || joined != self.joined;
        self.joined = joined;
        changed
    }

    /// Where `event` was first written, for an interface, if it is a forwarded message.
    pub(crate) fn of(&self, event: &EventTimelineItem) -> Option<ForwardedFrom> {
        let origin = origin_of(event)?;
        let link = origin
            .event_id
            .as_ref()
            .filter(|_| self.joined.contains(&origin.room_id))
            .map(|event_id| {
                origin
                    .room_id
                    .matrix_to_event_uri(event_id.clone())
                    .to_string()
            });
        Some(ForwardedFrom {
            sender_name: self
                .names
                .get(&origin.sender)
                .cloned()
                .or(origin.displayname),
            sender: origin.sender.to_string(),
            room_id: origin.room_id.to_string(),
            event_id: origin.event_id.map(|id| id.to_string()),
            timestamp: origin.origin_server_ts.0.into(),
            link,
        })
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::serde::Raw;
    use serde_json::json;

    use super::origin_in;

    fn read(content: &serde_json::Value) -> Option<String> {
        let event = Raw::new(&json!({ "content": content })).unwrap();
        origin_in(&event).map(|origin| origin.sender.to_string())
    }

    #[test]
    fn an_origin_is_read_under_either_name_and_only_when_whole() {
        let origin = |sender: &str| {
            json!({
                "event_id": "$abc:example.org",
                "room_id": "!room:example.org",
                "sender": sender,
                "origin_server_ts": 1_432_735_824_141_u64,
            })
        };
        assert_eq!(
            read(&json!({ "body": "hi", "com.famedly.app.forwarded": origin("@a:example.org") })),
            Some("@a:example.org".to_owned())
        );
        assert_eq!(
            read(&json!({ "body": "hi", "m.forwarded": origin("@b:example.org") })),
            Some("@b:example.org".to_owned())
        );
        // The stable one first, where both are there.
        assert_eq!(
            read(&json!({
                "m.forwarded": origin("@b:example.org"),
                "com.famedly.app.forwarded": origin("@a:example.org"),
            })),
            Some("@b:example.org".to_owned())
        );
        // One that is not as the MSC has it is not there; the other still counts.
        assert_eq!(
            read(&json!({
                "m.forwarded": { "sender": "not an ID" },
                "com.famedly.app.forwarded": origin("@a:example.org"),
            })),
            Some("@a:example.org".to_owned())
        );
        assert_eq!(read(&json!({ "m.forwarded": "yes" })), None);
        assert_eq!(read(&json!({ "body": "forwarded\"" })), None);
        // Without the time, which the MSC asks for: none.
        assert_eq!(
            read(
                &json!({ "m.forwarded": { "sender": "@a:example.org", "room_id": "!r:example.org" } })
            ),
            None
        );
    }
}
