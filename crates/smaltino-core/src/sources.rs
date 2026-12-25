//! Developer mode: what an event and a room are made of, as JSON, to read and to copy.
//! Read-only: nothing here sends or changes anything.
//!
//! - An event's source ([`TimelineHandle::event_source`]): the event as the server sent it,
//!   and for one this device decrypted, also the decrypted event. The timeline keeps only
//!   the decrypted form of such an event (the SDK replaces the encrypted one with it), so
//!   the encrypted one is asked of the server once more, by its ID.
//! - A room's sources ([`App::room_sources`]): its state and its account data.
//!   - The state is asked of the server (`/rooms/{id}/state`, once, as the page opens): it
//!     answers with all of the room's current state. The store cannot give that: over
//!     sliding sync it holds only the kinds of state the room list asks for
//!     (`required_state`) and the members loaded so far, and it has no way to list the
//!     kinds it holds.
//!   - The account data, the account's and the room's, is what the SDK keeps of it from
//!     sync, read from its store. The store has no way to list the kinds either, so the
//!     core notes each kind that sync brings ([`Seen`]). Every start of the app begins its
//!     sliding sync anew (`app.rs`), and the server's first answer brings all of the
//!     account's account data, and each room's as the room comes into the room list: what
//!     is noted is complete once the app has synced, and stays so with what sync brings
//!     after. Before that, the kinds of the specification and of smaltino are looked for in
//!     the store as well.
//!
//! No secret is shown. The account data of the account's secret storage
//! (`m.secret_storage.key.*`, `m.cross_signing.*`, `m.megolm_backup.v1`) holds its secrets
//! encrypted, as the server holds them: the SDK keeps them in the store as sync brought them,
//! and decrypts a secret only when it is used, into the crypto store, never into the state
//! store this reads. No access token is in any of it.

use std::{
    collections::{BTreeSet, HashMap},
    sync::{Mutex, PoisonError},
};

use matrix_sdk::{
    Client, Room,
    ruma::{
        OwnedRoomId,
        api::client::room::get_room_event,
        api::client::state::get_state_events,
        events::{
            AnyGlobalAccountDataEvent, AnyRoomAccountDataEvent, GlobalAccountDataEventType,
            RoomAccountDataEventType,
        },
        serde::Raw,
    },
};
use serde::Serialize;

use crate::{App, Error, Result, TimelineHandle};

/// An event as it came, for "View source".
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct EventSource {
    pub event_id: String,
    pub sender: String,
    pub room_id: String,
    /// The event as the server sent it, as JSON laid out to be read: for an encrypted
    /// event, still encrypted.
    pub original: String,
    /// For an encrypted event this device could decrypt: the event as decrypted, laid out
    /// the same way. Nothing for any other event.
    pub decrypted: Option<String>,
}

/// One state event of a room: its kind, its state key, and all of it as JSON.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StateSource {
    pub event_type: String,
    pub state_key: String,
    pub json: String,
}

/// One kind of account data, and what is kept of it, as JSON (`type` and `content`, as
/// sync brings it).
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AccountDataSource {
    pub event_type: String,
    pub json: String,
}

/// What a room is made of, for "Developer tools".
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RoomSources {
    pub room_id: String,
    /// The room's version, as its creation says (`1` where it says none).
    pub version: String,
    /// Who created the room: the sender of its creation.
    pub creator: Option<String>,
    /// All of its current state, by kind, then by state key.
    pub state: Vec<StateSource>,
    /// The user's account data in this room, by kind.
    pub room_account_data: Vec<AccountDataSource>,
    /// The account's own account data, by kind.
    pub account_data: Vec<AccountDataSource>,
}

/// The kinds of account data sync has brought, the account's and each room's; see the
/// module's comment.
#[derive(Debug, Default)]
pub(crate) struct Seen {
    global: BTreeSet<String>,
    rooms: HashMap<OwnedRoomId, BTreeSet<String>>,
}

/// Notes, from now on, the kinds of account data that sync brings.
pub(crate) fn note_account_data(client: &Client) -> std::sync::Arc<Mutex<Seen>> {
    let seen = std::sync::Arc::new(Mutex::new(Seen::default()));
    // (The handlers last as long as the client.)
    client.add_event_handler({
        let seen = seen.clone();
        move |event: Raw<AnyGlobalAccountDataEvent>| {
            if let Ok(Some(kind)) = event.get_field::<String>("type") {
                seen.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .global
                    .insert(kind);
            }
            async {}
        }
    });
    client.add_event_handler({
        let seen = seen.clone();
        move |event: Raw<AnyRoomAccountDataEvent>, room: Room| {
            if let Ok(Some(kind)) = event.get_field::<String>("type") {
                seen.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .rooms
                    .entry(room.room_id().to_owned())
                    .or_default()
                    .insert(kind);
            }
            async {}
        }
    });
    seen
}

/// The kinds of the account's account data that are looked for in the store besides those
/// sync was seen to bring: the specification's, and smaltino's own.
const KNOWN_GLOBAL: [&str; 15] = [
    "m.direct",
    "m.ignored_user_list",
    "m.push_rules",
    "m.identity_server",
    "m.accepted_terms",
    "m.secret_storage.default_key",
    "m.cross_signing.master",
    "m.cross_signing.self_signing",
    "m.cross_signing.user_signing",
    "m.megolm_backup.v1",
    "m.recent_emoji",
    "io.element.recent_emoji",
    "net.oele.smaltino.privacy",
    "net.oele.search_filters",
    "net.oele.search_without_words",
];

/// The same for a room's.
const KNOWN_ROOM: [&str; 3] = ["m.fully_read", "m.tag", "m.marked_unread"];

impl TimelineHandle {
    /// The source of the event with the given item `id`: as the server sent it, and for one
    /// this device decrypted, also decrypted. An encrypted one is asked of the server once
    /// more (see the module's comment), so that fails without a connection.
    pub async fn event_source(&self, id: &str) -> Result<EventSource> {
        let item = self.item(id).await?;
        let event_id = item.event_id().ok_or(Error::NotSentYet)?.to_owned();
        let timeline = self.timeline();
        let room = timeline.room();
        // What the timeline holds of it, as it can be read here; for the user's own message
        // that the server has taken but not sent back yet, nothing: then what the event
        // cache or the server has of it, decrypted as the timeline would.
        let (readable, decrypted) = if let Some(raw) = item.original_json() {
            (
                raw.json().get().to_owned(),
                item.encryption_info().is_some(),
            )
        } else {
            let event = room.load_or_fetch_event(&event_id, None).await?;
            (
                event.raw().json().get().to_owned(),
                event.encryption_info().is_some(),
            )
        };
        let original = if decrypted {
            let request =
                get_room_event::v3::Request::new(room.room_id().to_owned(), event_id.clone());
            let response = room.client().send(request).await?;
            pretty(response.event.json().get())
        } else {
            pretty(&readable)
        };
        Ok(EventSource {
            event_id: event_id.to_string(),
            sender: item.sender().to_string(),
            room_id: room.room_id().to_string(),
            original,
            decrypted: decrypted.then(|| pretty(&readable)),
        })
    }
}

impl App {
    /// What a room is made of: its version and creator, all of its current state (asked of
    /// the server), and the account data, the room's and the account's (from the store).
    /// See the module's comment.
    pub async fn room_sources(&self, room_id: &str) -> Result<RoomSources> {
        let room = self.room(room_id)?;
        let request = get_state_events::v3::Request::new(room.room_id().to_owned());
        let response = self.client.send(request).await?;
        let mut state: Vec<StateSource> = response
            .room_state
            .iter()
            .map(|raw| StateSource {
                event_type: raw
                    .get_field::<String>("type")
                    .ok()
                    .flatten()
                    .unwrap_or_default(),
                state_key: raw
                    .get_field::<String>("state_key")
                    .ok()
                    .flatten()
                    .unwrap_or_default(),
                json: pretty(raw.json().get()),
            })
            .collect();
        state.sort_by(|a, b| (&a.event_type, &a.state_key).cmp(&(&b.event_type, &b.state_key)));
        let creation = response.room_state.iter().find(|raw| {
            raw.get_field::<String>("type").ok().flatten().as_deref() == Some("m.room.create")
        });
        let version = creation
            .and_then(|raw| raw.get_field::<serde_json::Value>("content").ok().flatten())
            .and_then(|content| content["room_version"].as_str().map(str::to_owned))
            .unwrap_or_else(|| "1".to_owned());
        let creator = creation.and_then(|raw| raw.get_field::<String>("sender").ok().flatten());

        let (global, in_room) = {
            let seen = self
                .account_data_seen
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            (
                seen.global.clone(),
                seen.rooms.get(room.room_id()).cloned().unwrap_or_default(),
            )
        };
        Ok(RoomSources {
            room_id: room.room_id().to_string(),
            version,
            creator,
            state,
            room_account_data: self.room_account_data(&room, in_room).await?,
            account_data: self.account_data(global).await?,
        })
    }

    /// The account's account data that the store holds, of the kinds sync brought and the
    /// known ones, by kind: each as sync brought it.
    async fn account_data(&self, mut kinds: BTreeSet<String>) -> Result<Vec<AccountDataSource>> {
        let store = self.client.state_store();
        kinds.extend(KNOWN_GLOBAL.iter().map(|&kind| kind.to_owned()));
        // The key of the secret storage, by the name the account's default gives it.
        if let Some(default) = store
            .get_account_data_event(GlobalAccountDataEventType::from(
                "m.secret_storage.default_key",
            ))
            .await
            .map_err(matrix_sdk::Error::from)?
            && let Ok(Some(content)) = default.get_field::<serde_json::Value>("content")
            && let Some(key) = content["key"].as_str()
        {
            kinds.insert(format!("m.secret_storage.key.{key}"));
        }
        let mut found = Vec::new();
        for kind in kinds {
            if let Some(event) = store
                .get_account_data_event(GlobalAccountDataEventType::from(kind.as_str()))
                .await
                .map_err(matrix_sdk::Error::from)?
            {
                found.push(AccountDataSource {
                    json: pretty(event.json().get()),
                    event_type: kind,
                });
            }
        }
        Ok(found)
    }

    /// The same for the user's account data in `room`.
    async fn room_account_data(
        &self,
        room: &Room,
        mut kinds: BTreeSet<String>,
    ) -> Result<Vec<AccountDataSource>> {
        kinds.extend(KNOWN_ROOM.iter().map(|&kind| kind.to_owned()));
        let mut found = Vec::new();
        for kind in kinds {
            if let Some(event) = room
                .account_data(RoomAccountDataEventType::from(kind.as_str()))
                .await?
            {
                found.push(AccountDataSource {
                    json: pretty(event.json().get()),
                    event_type: kind,
                });
            }
        }
        Ok(found)
    }
}

/// JSON laid out to be read: one member or element to a line, indented by two spaces for
/// each level, a space after each colon. Nothing else changes: the members stay in the order
/// in which they came, and every value is written as it was.
pub(crate) fn pretty(json: &str) -> String {
    let mut out = String::with_capacity(json.len() * 2);
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut chars = json.chars().peekable();
    let newline = |out: &mut String, depth: usize| {
        out.push('\n');
        for _ in 0..depth {
            out.push_str("  ");
        }
    };
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            '{' | '[' => {
                out.push(c);
                // An empty one stays on its line.
                while chars.peek().is_some_and(char::is_ascii_whitespace) {
                    chars.next();
                }
                if let Some(&next) = chars.peek()
                    && (next == '}' || next == ']')
                {
                    out.push(next);
                    chars.next();
                } else {
                    depth += 1;
                    newline(&mut out, depth);
                }
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                newline(&mut out, depth);
                out.push(c);
            }
            ',' => {
                out.push(c);
                newline(&mut out, depth);
            }
            ':' => out.push_str(": "),
            c if c.is_ascii_whitespace() => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::pretty;

    #[test]
    fn laid_out_in_the_order_it_came() {
        let json = r#"{"type":"m.room.message","content":{"body":"a, \"b\": {c}","n":[1,2.50,{}],"e":[]},"z":null}"#;
        assert_eq!(
            pretty(json),
            "{\n  \"type\": \"m.room.message\",\n  \"content\": {\n    \"body\": \"a, \\\"b\\\": {c}\",\n    \"n\": [\n      1,\n      2.50,\n      {}\n    ],\n    \"e\": []\n  },\n  \"z\": null\n}"
        );
        // Laid out already, it comes out the same.
        assert_eq!(pretty(&pretty(json)), pretty(json));
    }
}
