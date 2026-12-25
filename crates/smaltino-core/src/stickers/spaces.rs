//! The packs of the space a room belongs to, offered in the room as well (MSC2545, in Matrix
//! since 1.19: "Space image packs").
//!
//! Which space that is, is what the room itself says: its canonical one (`m.space.parent`),
//! where the user is in that space too; and then the canonical one of that space, and so on
//! upwards, no further than [`SPACES_AT_MOST`]. One that names a space whose people did not
//! put it there ([`belongs`]) gets nothing from it, as Matrix has it for `m.space.parent`.
//!
//! Most rooms that were added to a space later name none: a room says so to all its people,
//! also those outside the space, and few apps have it do that. Such a room gets the packs of
//! a space the user is in that lists it, which is where they see the room as well (our own
//! addition: MSC2545 speaks of the canonical space only).
//!
//! All of that this device knows by itself: sync brings both links of every room. What the
//! packs hold is asked of the server, as a room's own are, in one request for all those
//! spaces together, however many rooms and people they have: it brings the packs alone, and
//! not the state they are part of. (Sync brings packs under the name that lasts, but not
//! under the one from before, which most of those made until 2026 have.)

use std::{collections::BTreeMap, time::Duration};

use matrix_sdk::{
    Room, RoomState,
    deserialized_responses::SyncOrStrippedState,
    ruma::{
        OwnedRoomId, OwnedUserId, RoomId, UInt,
        api::client::sync::sync_events::{
            msc4186,
            v4::{self, request},
        },
        events::{
            StateEventType, SyncStateEvent,
            space::{child::SpaceChildEventContent, parent::SpaceParentEventContent},
        },
        presence::PresenceState,
    },
    sliding_sync::Version,
    timeout::timeout,
};
use serde_json::Value;

use super::{ImagePack, NAME_CHARS, PACK, PACK_BEFORE, Packs, packs_among, read_pack, shown_line};
use crate::{App, Result};

/// How many spaces above a room are looked at, the nearest first.
const SPACES_AT_MOST: usize = 5;

/// How long the server is given for the packs of those spaces: a message waits for them, and
/// so does the picker.
const ASKED_WITHIN: Duration = Duration::from_secs(5);

/// The name of the connection that asks for them: one of its own, beside those of sync.
const CONNECTION: &str = "packs-of-spaces";

/// The spaces a room says are its canonical one, with who said so, the lowest ID first: the
/// one that counts where there are several.
async fn canonical_spaces(room: &Room) -> Vec<(OwnedRoomId, OwnedUserId)> {
    let mut named: Vec<_> = room
        .get_state_events_static::<SpaceParentEventContent>()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|raw| match raw.deserialize() {
            Ok(SyncOrStrippedState::Sync(SyncStateEvent::Original(event)))
                if event.content.canonical && !event.content.via.is_empty() =>
            {
                Some((event.state_key, event.sender))
            }
            _ => None,
        })
        .collect();
    named.sort();
    named
}

/// Whether `space` has `room` among its rooms. A link without servers is one taken away.
async fn lists(space: &Room, room: &RoomId) -> bool {
    space
        .get_state_event_static_for_key::<SpaceChildEventContent, _>(room)
        .await
        .ok()
        .flatten()
        .and_then(|raw| raw.deserialize().ok())
        .is_some_and(|link| match link {
            SyncOrStrippedState::Sync(SyncStateEvent::Original(link)) => {
                !link.content.via.is_empty()
            }
            _ => false,
        })
}

/// Whether a room that names `space` belongs there: the space lists it, or `sender`, who had
/// the room name it, may have the space do so.
async fn belongs(room: &RoomId, space: &Room, sender: &OwnedUserId) -> bool {
    lists(space, room).await
        || space
            .power_levels_or_default()
            .await
            .user_can_send_state(sender, StateEventType::SpaceChild)
}

/// The spaces whose packs count in a room, the nearest first.
async fn spaces_above(room: &Room) -> Vec<Room> {
    let mut above: Vec<Room> = Vec::new();
    let mut at = room.clone();
    'up: while above.len() < SPACES_AT_MOST {
        // (In a circle: every space of it has been looked at.)
        let seen = |id: &RoomId, above: &[Room]| {
            id == room.room_id() || above.iter().any(|space| space.room_id() == id)
        };
        let named = canonical_spaces(&at).await;
        for (id, sender) in &named {
            if seen(id, &above) {
                continue;
            }
            if let Some(space) = room.client().get_room(id)
                && space.state() == RoomState::Joined
                && space.is_space()
                && belongs(at.room_id(), &space, sender).await
            {
                above.push(space.clone());
                at = space;
                continue 'up;
            }
        }
        // One that names a space has said where it belongs, also where the user is not.
        if named.is_empty() {
            let mut joined = room.client().joined_space_rooms();
            joined.sort_by(|a, b| a.room_id().cmp(b.room_id()));
            for space in joined {
                if !seen(space.room_id(), &above) && lists(&space, at.room_id()).await {
                    above.push(space.clone());
                    at = space;
                    continue 'up;
                }
            }
        }
        break;
    }
    above
}

/// One request for the packs of these rooms, and nothing else of them.
fn question(spaces: &[Room]) -> v4::Request {
    let mut wanted = request::RequiredState::new();
    wanted.include = [PACK, PACK_BEFORE]
        .map(|kind| request::RequiredStateElement::new().with_event_type(kind.into()))
        .into();
    let mut question = v4::Request::new();
    question.conn_id = Some(CONNECTION.to_owned());
    // (Not a sign that the user is there: sync gives that, where they want it given.)
    question.set_presence = PresenceState::Offline;
    question.room_subscriptions = spaces
        .iter()
        .map(|space| {
            let packs = request::RoomSubscription::new(wanted.clone(), UInt::MIN);
            (space.room_id().to_owned(), packs)
        })
        .collect();
    question
}

impl Packs<'_> {
    /// The packs a space holds itself, by key, and whether the user may change them: as
    /// `Packs::held` has it for a room, without the rest of its state, which grows with its
    /// rooms and its people.
    pub(super) async fn held_by_space(
        &self,
        space: Room,
    ) -> Result<(BTreeMap<String, Value>, Option<bool>)> {
        let may_change = self.may_change_packs(space.room_id()).await;
        let mut held = self.held_by_spaces(std::slice::from_ref(&space)).await?;
        let own = held.remove(space.room_id()).unwrap_or_default();
        Ok((own, Some(may_change)))
    }

    /// The packs each of `spaces` holds, by key.
    async fn held_by_spaces(
        &self,
        spaces: &[Room],
    ) -> Result<BTreeMap<OwnedRoomId, BTreeMap<String, Value>>> {
        let question = question(spaces);
        let answer: msc4186::Response = match self.0.sliding_sync_version() {
            Version::Stable => self.0.send(question).await?.into(),
            _ => self.0.send(msc4186::Request::from(question)).await?,
        };
        Ok(answer
            .rooms
            .into_iter()
            .map(|(space, told)| (space, packs_among(&told.required_state)))
            .collect())
    }

    /// The packs offered in the room `here` because a space it belongs to holds them, the
    /// nearest space first: those with a picture for `usage` that the user does not have
    /// `everywhere` already. None where the server does not say in time: the room's own do
    /// not wait for that.
    pub(super) async fn of_spaces(
        &self,
        here: &RoomId,
        usage: &str,
        everywhere: &[(String, String)],
    ) -> Vec<ImagePack> {
        let Some(room) = self.0.get_room(here) else {
            return Vec::new();
        };
        let spaces = spaces_above(&room).await;
        if spaces.is_empty() {
            return Vec::new();
        }
        let mut held = match timeout(self.held_by_spaces(&spaces), ASKED_WITHIN).await {
            Ok(Ok(held)) => held,
            Ok(Err(e)) => {
                tracing::warn!("the packs of the spaces of {here} could not be read: {e}");
                return Vec::new();
            }
            Err(_) => {
                tracing::warn!("no answer in time about the packs of the spaces of {here}");
                return Vec::new();
            }
        };
        let mut packs = Vec::new();
        for space in &spaces {
            let id = space.room_id();
            let may_change = self.may_change_packs(id).await;
            let name = shown_line(&self.room_name(id), NAME_CHARS).unwrap_or_default();
            for (key, content) in held.remove(id).unwrap_or_default() {
                if everywhere.iter().any(|(r, k)| r == id && *k == key) {
                    continue;
                }
                if let Some(read) = read_pack(&content, usage)
                    && !read.images.is_empty()
                {
                    packs.push(ImagePack {
                        attribution: None,
                        space: Some(name.clone()),
                        ..read.into_pack(Some(id), &key, || name.clone(), false, may_change)
                    });
                }
            }
        }
        packs
    }
}

impl App {
    /// `packs` without those of a space that parental control keeps the user out of.
    pub(super) fn of_open_spaces(&self, mut packs: Vec<ImagePack>) -> Vec<ImagePack> {
        packs.retain(|pack| {
            pack.space.is_none()
                || pack
                    .room_id
                    .as_deref()
                    .and_then(|space| self.room(space).ok())
                    .is_some_and(|space| self.parental.check_room(&space).is_ok())
        });
        packs
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::{Client, config::SyncSettings, ruma::RoomId};
    use serde_json::{Value, json};
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{method, path_regex},
    };

    use super::{SPACES_AT_MOST, spaces_above};
    use crate::stickers::{EMOTICON, EVERYWHERE, Packs, STICKER, tests::signed_in};

    const HERE: &str = "!shelf:example.org";

    /// State as sync has it, each kind with a sender who is not the user.
    fn event(kind: &str, key: &str, content: &Value) -> Value {
        json!({"type": kind, "state_key": key, "sender": "@keeper:example.org",
               "event_id": format!("${}{}", kind.len(), key.len()), "origin_server_ts": 1, "content": content})
    }

    fn created(space: bool) -> Value {
        let kind = space.then_some("m.space");
        event(
            "m.room.create",
            "",
            &json!({"room_version": "11", "type": kind}),
        )
    }

    fn parent(space: &str) -> Value {
        event(
            "m.space.parent",
            space,
            &json!({"via": ["example.org"], "canonical": true}),
        )
    }

    fn child(room: &str) -> Value {
        event("m.space.child", room, &json!({"via": ["example.org"]}))
    }

    fn pack(kind: &str, key: &str, picture: &str) -> Value {
        event(
            kind,
            key,
            &json!({"images": {picture: {"url": format!("mxc://example.org/{picture}")}}}),
        )
    }

    /// Has the client in these rooms, with this state, and this account data.
    async fn sync(server: &MockServer, client: &Client, rooms: &Value, account: &Value) {
        let _sync = Mock::given(method("GET"))
            .and(path_regex("/v3/sync$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                // (An answer with a token it had already is not read.)
                "next_batch": rooms.to_string().len().to_string(),
                "rooms": rooms, "account_data": {"events": account},
            })))
            .mount_as_scoped(server)
            .await;
        client.sync_once(SyncSettings::default()).await.unwrap();
    }

    fn joined(rooms: &[(&str, Vec<Value>)]) -> Value {
        let rooms: serde_json::Map<String, Value> = rooms
            .iter()
            .map(|(id, state)| ((*id).to_owned(), json!({"state": {"events": state}})))
            .collect();
        json!({ "join": rooms })
    }

    async fn above(client: &Client) -> Vec<String> {
        spaces_above(&client.get_room(<&RoomId>::try_from(HERE).unwrap()).unwrap())
            .await
            .iter()
            .map(|space| space.room_id().to_string())
            .collect()
    }

    #[tokio::test]
    async fn the_spaces_of_a_room_are_its_canonical_ones_upwards() {
        let (server, client) = signed_in().await;
        // The room names the kiln, which lists it; the kiln the guild, and that the kiln.
        let rooms = joined(&[
            (
                "!shelf:example.org",
                vec![
                    created(false),
                    parent("!kiln:example.org"),
                    // Not its own word that it is the main one, or no way there: neither counts.
                    event(
                        "m.space.parent",
                        "!attic:example.org",
                        &json!({"via": ["example.org"]}),
                    ),
                    event(
                        "m.space.parent",
                        "!barn:example.org",
                        &json!({"canonical": true}),
                    ),
                ],
            ),
            (
                "!kiln:example.org",
                vec![
                    created(true),
                    child("!shelf:example.org"),
                    parent("!guild:example.org"),
                ],
            ),
            (
                "!guild:example.org",
                vec![
                    created(true),
                    child("!kiln:example.org"),
                    parent("!kiln:example.org"),
                ],
            ),
            (
                "!attic:example.org",
                vec![created(true), child("!shelf:example.org")],
            ),
            (
                "!barn:example.org",
                vec![created(true), child("!shelf:example.org")],
            ),
        ]);
        sync(&server, &client, &rooms, &json!([])).await;
        assert_eq!(
            above(&client).await,
            ["!kiln:example.org", "!guild:example.org"]
        );
    }

    #[tokio::test]
    async fn a_space_that_does_not_name_the_room_counts_only_if_its_keepers_said_so() {
        let (server, client) = signed_in().await;
        let levels = |content: Value| event("m.room.power_levels", "", &content);
        // Who had the room name them may do nothing in the first two; in the last they may.
        let rooms = joined(&[
            (
                "!shelf:example.org",
                vec![
                    created(false),
                    parent("!a:example.org"),
                    parent("!b:example.org"),
                    parent("!c:example.org"),
                    parent("!d:example.org"),
                ],
            ),
            (
                "!a:example.org",
                vec![created(true), levels(json!({"state_default": 50}))],
            ),
            // A link that was taken away again says nothing.
            (
                "!b:example.org",
                vec![
                    created(true),
                    levels(json!({"state_default": 50})),
                    event("m.space.child", "!shelf:example.org", &json!({})),
                ],
            ),
            // No space at all.
            (
                "!c:example.org",
                vec![created(false), child("!shelf:example.org")],
            ),
            (
                "!d:example.org",
                vec![
                    created(true),
                    levels(json!({"users": {"@keeper:example.org": 50}})),
                ],
            ),
        ]);
        sync(&server, &client, &rooms, &json!([])).await;
        assert_eq!(above(&client).await, ["!d:example.org"]);

        // A space the user is no longer in does not count.
        let rooms = json!({"leave": {"!d:example.org": {"state": {"events": []}}}});
        sync(&server, &client, &rooms, &json!([])).await;
        assert_eq!(above(&client).await, [""; 0]);
    }

    #[tokio::test]
    async fn a_room_that_names_no_space_belongs_to_one_that_lists_it() {
        let (server, client) = signed_in().await;
        // Two list the room: the lower ID counts. The guild lists the kiln, and the kiln the
        // guild: a circle ends.
        let kiln = |shelf: Value| {
            (
                "!kiln:example.org",
                vec![created(true), shelf, child("!guild:example.org")],
            )
        };
        let guild = (
            "!guild:example.org",
            vec![created(true), child("!kiln:example.org")],
        );
        let attic = (
            "!workshop:example.org",
            vec![created(true), child("!shelf:example.org")],
        );
        let shelf = |more: Vec<Value>| {
            let mut state = vec![created(false)];
            state.extend(more);
            ("!shelf:example.org", state)
        };
        let rooms = [
            shelf(vec![]),
            kiln(child("!shelf:example.org")),
            guild.clone(),
            attic.clone(),
        ];
        sync(&server, &client, &joined(&rooms), &json!([])).await;
        assert_eq!(
            above(&client).await,
            ["!kiln:example.org", "!guild:example.org"]
        );

        // Taken out of the kiln: the workshop is left.
        let gone = event("m.space.child", "!shelf:example.org", &json!({}));
        let rooms = [shelf(vec![]), kiln(gone), guild.clone(), attic.clone()];
        sync(&server, &client, &joined(&rooms), &json!([])).await;
        assert_eq!(above(&client).await, ["!workshop:example.org"]);

        // Named by the room, a space the user is not in: that is where it belongs.
        let named = shelf(vec![parent("!elsewhere:example.org")]);
        let rooms = [named, attic];
        sync(&server, &client, &joined(&rooms), &json!([])).await;
        assert_eq!(above(&client).await, [""; 0]);
    }

    #[tokio::test]
    async fn a_long_way_up_is_not_walked_to_its_end() {
        let (server, client) = signed_in().await;
        let id = |n: usize| match n {
            0 => HERE.to_owned(),
            n => format!("!space{n}:example.org"),
        };
        let rooms: Vec<_> = (0..=SPACES_AT_MOST + 2)
            .map(|n| {
                let mut state = vec![created(n > 0), parent(&id(n + 1))];
                if n > 0 {
                    state.push(child(&id(n - 1)));
                }
                (id(n), state)
            })
            .collect();
        let rooms: Vec<_> = rooms
            .iter()
            .map(|(id, state)| (id.as_str(), state.clone()))
            .collect();
        sync(&server, &client, &joined(&rooms), &json!([])).await;
        let expected: Vec<_> = (1..=SPACES_AT_MOST).map(id).collect();
        assert_eq!(above(&client).await, expected);
    }

    /// Two spaces, a pack taken along, and the room's own: in that order, each once, and
    /// asked in one request for the spaces, which names no room but them.
    #[tokio::test]
    #[allow(clippy::too_many_lines)] // one story, told in order
    async fn packs_of_the_spaces_come_after_the_rooms_own_in_one_request() {
        let (server, client) = signed_in().await;
        let mut kiln = vec![
            created(true),
            child("!shelf:example.org"),
            parent("!guild:example.org"),
            event("m.room.name", "", &json!({"name": "The\nkiln"})),
        ];
        // (A hundred rooms in the space ask nothing more.)
        kiln.extend((0..100).map(|n| child(&format!("!room{n}:example.org"))));
        let rooms = joined(&[
            (
                "!shelf:example.org",
                vec![created(false), parent("!kiln:example.org")],
            ),
            ("!kiln:example.org", kiln),
            (
                "!guild:example.org",
                vec![
                    created(true),
                    child("!kiln:example.org"),
                    event("m.room.name", "", &json!({"name": "The guild"})),
                ],
            ),
        ]);
        let everywhere = json!([{"type": EVERYWHERE, "content": {"rooms": {
            "!guild:example.org": {"along": {}}, "!shelf:example.org": {"mine": {}},
        }}}]);
        sync(&server, &client, &rooms, &everywhere).await;

        let state = json!([
            created(false),
            pack("m.room.image_pack", "mine", "bowl"),
            pack("m.room.image_pack", "ours", "vase"),
        ]);
        Mock::given(method("GET"))
            .and(path_regex("/rooms/!shelf:example.org/state$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(state))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path_regex("/state/m.room.image_pack/along$"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"images": {"seal": {"url": "mxc://example.org/seal"}}})),
            )
            .mount(&server)
            .await;
        let spaces = json!({"pos": "1", "rooms": {
            "!kiln:example.org": {"initial": true, "required_state": [
                pack("im.ponies.room_emotes", "old", "flame"),
                // Deleted under the name that lasts.
                pack("im.ponies.room_emotes", "gone", "ash"),
                event("m.room.image_pack", "gone", &json!({})),
                event("m.room.image_pack", "still", &json!({"images": {}})),
            ]},
            "!guild:example.org": {"initial": true, "required_state": [
                pack("m.room.image_pack", "along", "seal"),
                event("m.room.image_pack", "stamps", &json!({
                    "pack": {"display_name": "Stamps", "usage": ["sticker"]},
                    "images": {"stamp": {"url": "mxc://example.org/stamp"}},
                })),
            ]},
        }});
        Mock::given(method("POST"))
            .and(path_regex("/sync$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(spaces))
            .expect(2)
            .mount(&server)
            .await;

        let packs = Packs(&client);
        let emoji = packs.of_room(HERE, EMOTICON).await.unwrap();
        let shown: Vec<_> = emoji
            .iter()
            .map(|pack| {
                (
                    pack.key.as_str(),
                    pack.space.as_deref(),
                    pack.images[0].name.as_str(),
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("along", None, "seal"),
                ("mine", None, "bowl"),
                ("ours", None, "vase"),
                ("old", Some("The kiln"), "flame"),
            ]
        );
        // A pack without a name of its own goes by its space's.
        assert_eq!(emoji[3].name, "The kiln");
        assert_eq!(emoji[3].room_id.as_deref(), Some("!kiln:example.org"));
        assert!(!emoji[3].everywhere && !emoji[3].may_change);
        let stickers = packs.of_room(HERE, STICKER).await.unwrap();
        let last = stickers.last().unwrap();
        assert_eq!(
            (last.name.as_str(), last.space.as_deref()),
            ("Stamps", Some("The guild"))
        );

        let asked: Vec<Value> = server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .filter(|request| {
                request.method.as_str() == "POST" && request.url.path().ends_with("/sync")
            })
            .map(|request| request.body_json().unwrap())
            .collect();
        let rooms = asked[0]["room_subscriptions"].as_object().unwrap();
        assert_eq!(
            rooms.keys().collect::<Vec<_>>(),
            ["!guild:example.org", "!kiln:example.org"]
        );
        assert_eq!(
            rooms["!kiln:example.org"],
            json!({"required_state": [["m.room.image_pack", "*"], ["im.ponies.room_emotes", "*"]],
                   "timeline_limit": 0})
        );
        assert!(asked[0].get("lists").is_none() && asked[0].get("extensions").is_none());
    }

    #[tokio::test]
    async fn a_rooms_own_packs_are_there_when_its_spaces_do_not_answer() {
        let (server, client) = signed_in().await;
        let rooms = joined(&[
            (
                "!shelf:example.org",
                vec![created(false), parent("!kiln:example.org")],
            ),
            (
                "!kiln:example.org",
                vec![created(true), child("!shelf:example.org")],
            ),
        ]);
        sync(&server, &client, &rooms, &json!([])).await;
        let state = json!([created(false), pack("m.room.image_pack", "ours", "vase")]);
        Mock::given(method("GET"))
            .and(path_regex("/state$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(state))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path_regex("/sync$"))
            .respond_with(
                ResponseTemplate::new(403)
                    .set_body_json(json!({"errcode": "M_FORBIDDEN", "error": "no"})),
            )
            .expect(1)
            .mount(&server)
            .await;
        let packs = Packs(&client).of_room(HERE, EMOTICON).await.unwrap();
        assert_eq!(packs.len(), 1);
        assert_eq!(packs[0].key, "ours");
    }
}
