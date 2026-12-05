//! Rooms that anyone may find and join: what a homeserver lists as public, and joining a
//! room by its address.

use matrix_sdk::{
    RoomState,
    ruma::{
        RoomId, RoomOrAliasId, ServerName, UInt,
        api::client::{
            directory::get_public_rooms_filtered::v3::Request as PublicRoomsRequest,
            space::get_hierarchy::v1::Request as HierarchyRequest,
        },
        directory::Filter,
        room::{JoinRuleSummary, RoomType},
    },
};
use serde::Serialize;

use crate::{App, Error, Result, rooms::confirm_joined};

/// How many public rooms are asked for at once.
const PUBLIC_ROOMS: u32 = 50;

/// How many rooms of a space are asked for.
const SPACE_ROOMS: u32 = 200;

/// A room that a homeserver lists for anyone to find.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PublicRoom {
    pub id: String,
    pub name: Option<String>,
    pub topic: Option<String>,
    /// Its address, such as `#pottery:example.org`, if it has one.
    pub alias: Option<String>,
    /// `mxc://` URI.
    pub avatar_url: Option<String>,
    /// How many people have joined.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub members: u64,
    /// Whether the user is in it already.
    pub joined: bool,
}

/// Who may join a room that is looked at before it is joined.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    /// Anyone.
    Open,
    /// Only those invited.
    Invited,
    /// Those who ask and are let in (knocking).
    Asking,
    /// The members of certain spaces (and those invited).
    SpaceMembers,
    /// Not known: the server did not say.
    Unknown,
}

/// A room looked at before it is joined: what the server can tell of it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RoomPreview {
    pub id: String,
    pub name: Option<String>,
    pub topic: Option<String>,
    /// Its address, such as `#pottery:example.org`, if it has one.
    pub alias: Option<String>,
    /// `mxc://` URI.
    pub avatar_url: Option<String>,
    /// How many people have joined.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub members: u64,
    pub access: Access,
    /// Whether it is a space rather than a conversation.
    pub is_space: bool,
    /// Whether the user is in it already.
    pub joined: bool,
}

impl App {
    /// What can be told of a room before it is joined, by its address or ID: its name,
    /// topic, picture, how many are in it and who may join. Asked of the server's room
    /// summary (MSC3266, in the specification since v1.15), else of its directory, else of
    /// the room's state where that is readable to anyone; through the servers a link to it
    /// named, if one did (`link_target`).
    pub async fn room_preview(&self, address: &str) -> Result<RoomPreview> {
        let address = address.trim();
        let target = <&RoomOrAliasId>::try_from(address)
            .map_err(|_| Error::NotARoomAddress(address.to_owned()))?;
        let via = <&RoomId>::try_from(address)
            .ok()
            .and_then(|id| self.ways_in.lock().unwrap().get(id).cloned())
            .unwrap_or_default();
        let seen = self.client.get_room_preview(target, via).await?;
        Ok(RoomPreview {
            id: seen.room_id.to_string(),
            name: seen.name.filter(|name| !name.trim().is_empty()),
            topic: seen.topic.filter(|topic| !topic.trim().is_empty()),
            alias: seen.canonical_alias.map(|alias| alias.to_string()),
            avatar_url: seen.avatar_url.map(|url| url.to_string()),
            members: seen.num_joined_members,
            access: match seen.join_rule {
                Some(JoinRuleSummary::Public) => Access::Open,
                Some(JoinRuleSummary::Invite | JoinRuleSummary::Private) => Access::Invited,
                Some(JoinRuleSummary::Knock | JoinRuleSummary::KnockRestricted(_)) => {
                    Access::Asking
                }
                Some(JoinRuleSummary::Restricted(_)) => Access::SpaceMembers,
                _ => Access::Unknown,
            },
            is_space: seen.room_type == Some(RoomType::Space),
            joined: seen.state == Some(RoomState::Joined),
        })
    }

    /// The rooms a homeserver lists as public, the largest first as the server orders
    /// them: those whose name, topic or address holds `sought`, or the first of all of
    /// them without it. `server` is the name of another homeserver to ask about, such as
    /// `matrix.org`; without it the user's own is asked.
    pub async fn public_rooms(
        &self,
        sought: Option<&str>,
        server: Option<&str>,
    ) -> Result<Vec<PublicRoom>> {
        let mut filter = Filter::new();
        filter.generic_search_term = sought
            .map(str::trim)
            .filter(|sought| !sought.is_empty())
            .map(str::to_owned);
        let mut request = PublicRoomsRequest::new();
        request.limit = Some(UInt::from(PUBLIC_ROOMS));
        request.filter = filter;
        request.server = match server.map(str::trim).filter(|server| !server.is_empty()) {
            Some(server) => Some(<&ServerName>::try_from(server)?.to_owned()),
            None => None,
        };
        let asked = request.server.clone();
        let listed = self.client.public_rooms_filtered(request).await?;
        // A room found on another server can be joined through that server.
        if let Some(asked) = asked {
            let mut ways_in = self.ways_in.lock().unwrap();
            for room in &listed.chunk {
                ways_in.insert(room.room_id.clone(), vec![asked.clone()]);
            }
        }
        Ok(listed
            .chunk
            .into_iter()
            .map(|room| PublicRoom {
                joined: self
                    .client
                    .get_room(&room.room_id)
                    .is_some_and(|known| known.state() == RoomState::Joined),
                id: room.room_id.to_string(),
                name: room.name.filter(|name| !name.trim().is_empty()),
                topic: room.topic.filter(|topic| !topic.trim().is_empty()),
                alias: room.canonical_alias.map(|alias| alias.to_string()),
                avatar_url: room.avatar_url.map(|url| url.to_string()),
                members: room.num_joined_members.into(),
            })
            .collect())
    }

    /// The rooms of a space, and of the spaces inside it, as the server tells them: also
    /// those the user has not joined, which is how the rooms of a space are found. The
    /// spaces themselves are left out.
    pub async fn space_rooms(&self, space_id: &str) -> Result<Vec<PublicRoom>> {
        let space = <&RoomId>::try_from(space_id)?.to_owned();
        let mut request = HierarchyRequest::new(space.clone());
        request.limit = Some(UInt::from(SPACE_ROOMS));
        let found = self.client.send(request).await?;
        // Each space says through which servers its rooms can be joined; without those a
        // room on another server cannot be found by its ID.
        {
            let mut ways_in = self.ways_in.lock().unwrap();
            for child in found.rooms.iter().flat_map(|chunk| &chunk.children_state) {
                if let Ok(child) = child.deserialize()
                    && !child.content.via.is_empty()
                {
                    ways_in.insert(child.state_key, child.content.via);
                }
            }
        }
        Ok(found
            .rooms
            .into_iter()
            .map(|chunk| chunk.summary)
            .filter(|room| room.room_id != space && room.room_type != Some(RoomType::Space))
            .map(|room| PublicRoom {
                joined: self
                    .client
                    .get_room(&room.room_id)
                    .is_some_and(|known| known.state() == RoomState::Joined),
                id: room.room_id.to_string(),
                name: room.name.filter(|name| !name.trim().is_empty()),
                topic: room.topic.filter(|topic| !topic.trim().is_empty()),
                alias: room.canonical_alias.map(|alias| alias.to_string()),
                avatar_url: room.avatar_url.map(|url| url.to_string()),
                members: room.num_joined_members.into(),
            })
            .collect())
    }

    /// Joins a room by its address (`#pottery:example.org`) or its ID, and returns its
    /// ID once sync has caught up with the join, so that the room can be gone to. A room
    /// found before in a space or on another server is joined through the servers that
    /// were named there.
    pub async fn join(&self, address: &str) -> Result<String> {
        // Parental control: not while it holds.
        self.parental.check()?;
        let address = address.trim();
        let target = <&RoomOrAliasId>::try_from(address)
            .map_err(|_| Error::NotARoomAddress(address.to_owned()))?;
        // An ID alone does not say where the room is; what was learned when it was found does.
        let via = <&RoomId>::try_from(address)
            .ok()
            .and_then(|id| self.ways_in.lock().unwrap().get(id).cloned())
            .unwrap_or_default();
        let room = self.client.join_room_by_id_or_alias(target, &via).await?;
        confirm_joined(&room).await;
        self.learn_devices(&room).await;
        Ok(room.room_id().to_string())
    }
}
