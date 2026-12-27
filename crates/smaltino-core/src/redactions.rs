//! Which event a redaction takes away, where the app reads redactions itself: a word of a call
//! (`rings.rs`, `ring_end.rs`) and a hand up in one (`gestures.rs`).
//!
//! The event is named beside the content up to room version 10, and in the content from version
//! 11 on. Only there has a homeserver checked that who redacts may take that event away, so the
//! other place says nothing, whatever it names.

use matrix_sdk::{
    Room,
    ruma::{RoomVersionId, room_version_rules::RoomVersionRules},
};
use serde_json::Value;

/// Where redactions name the event they take away in a room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Named {
    Beside,
    InContent,
}

impl Named {
    /// In this room.
    pub(crate) fn of(room: &Room) -> Self {
        Self::by(&room.clone_info().room_version_rules_or_default())
    }

    /// In the room whose state the homeserver lists as `state`. A version not known here is
    /// taken for a newer one.
    pub(crate) fn in_state(state: &Value) -> Self {
        let create = state
            .as_array()
            .into_iter()
            .flatten()
            .find(|event| event["type"] == "m.room.create");
        // (A room whose creation names no version is of version 1.)
        let version =
            create.map(|create| create["content"]["room_version"].as_str().unwrap_or("1"));
        version
            .and_then(|version| RoomVersionId::try_from(version).ok()?.rules())
            .map_or(Self::InContent, |rules| Self::by(&rules))
    }

    fn by(rules: &RoomVersionRules) -> Self {
        if rules.redaction.content_field_redacts {
            Self::InContent
        } else {
            Self::Beside
        }
    }

    /// The event that `redaction` takes away.
    pub(crate) fn event(self, redaction: &Value) -> Option<&str> {
        match self {
            Self::Beside => &redaction["redacts"],
            Self::InContent => &redaction["content"]["redacts"],
        }
        .as_str()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_redaction_goes_by_where_the_room_names_the_event() {
        let beside = json!({ "type": "m.room.redaction", "redacts": "$a", "content": {} });
        let within = json!({ "type": "m.room.redaction", "content": { "redacts": "$a" } });
        let both = json!({ "redacts": "$a", "content": { "redacts": "$b" } });
        assert_eq!(Named::Beside.event(&beside), Some("$a"));
        assert_eq!(Named::Beside.event(&within), None);
        assert_eq!(Named::Beside.event(&both), Some("$a"));
        assert_eq!(Named::InContent.event(&beside), None);
        assert_eq!(Named::InContent.event(&within), Some("$a"));
        assert_eq!(Named::InContent.event(&both), Some("$b"));
    }

    #[test]
    fn the_state_of_a_room_says_where_it_names_the_event() {
        let named = |content: Value| {
            Named::in_state(&json!([
                { "type": "m.room.name", "state_key": "", "content": { "name": "Ten" } },
                { "type": "m.room.create", "state_key": "", "content": content },
            ]))
        };
        assert_eq!(named(json!({})), Named::Beside);
        assert_eq!(named(json!({ "room_version": "10" })), Named::Beside);
        assert_eq!(named(json!({ "room_version": "11" })), Named::InContent);
        assert_eq!(named(json!({ "room_version": "12" })), Named::InContent);
        assert_eq!(
            named(json!({ "room_version": "org.new" })),
            Named::InContent
        );
        assert_eq!(Named::in_state(&json!([])), Named::InContent);
    }
}
