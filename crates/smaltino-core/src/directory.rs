//! Rooms that anyone may find and join: what a homeserver lists as public, and joining a
//! room by its address.
//!
//! A room of the directory whose name, topic or address marks it as for adults (one of
//! [`ADULT_WORDS`] as a word of its own) is left out, unless the user chose to see those
//! (kept with the account, `net.oele.smaltino.directory`): what both app stores ask of an
//! app where anyone can find rooms. Only the directory is sifted so: a room's address or a
//! link to it still leads to it, and the rooms of a space the user is in are all shown.

use std::time::Duration;

use matrix_sdk::{
    RoomState,
    ruma::{
        RoomId, RoomOrAliasId, ServerName, UInt,
        api::client::{
            directory::get_public_rooms_filtered::v3::Request as PublicRoomsRequest,
            space::get_hierarchy::v1::Request as HierarchyRequest,
        },
        directory::Filter,
        events::GlobalAccountDataEventType,
        room::{JoinRuleSummary, RoomType},
        serde::Raw,
    },
    sleep::sleep,
    timeout::timeout,
};
use serde::{Deserialize, Serialize};

use crate::{App, Error, Result, joins::Way, rooms::confirm_joined};

/// How many public rooms are asked for at once.
const PUBLIC_ROOMS: u32 = 50;

/// How many rooms of a space are asked for.
const SPACE_ROOMS: u32 = 200;

/// How long the server is given to tell of a room before it is joined.
const PREVIEW_WITHIN: Duration = Duration::from_secs(20);

/// The words that mark a room of the directory as for adults, each as a word of its own in
/// its name, topic or address, in capitals or not: "NSFW art" and "#porn:example.org" are
/// marked, "pornography" and "Sussex" are not. Kept short on purpose: the words rooms for
/// adults call themselves by in English, Dutch and Spanish, not words that also name
/// other things ("adult", "sex").
const ADULT_WORDS: [&str; 7] = ["nsfw", "18+", "+18", "porn", "porno", "xxx", "hentai"];

/// The type of the account data that says whether rooms marked for adults are shown.
const DIRECTORY_EVENT_TYPE: &str = "net.oele.smaltino.directory";

/// How often, and how far apart, a change is looked for in what sync has brought.
const KNOWN_CHECKS: u32 = 50;
const KNOWN_CHECK_INTERVAL: Duration = Duration::from_millis(100);

/// The account data as it is kept; nothing kept is the rooms for adults left out.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
struct DirectoryContent {
    #[serde(default)]
    adult_rooms: bool,
}

/// Whether any of `texts` holds one of [`ADULT_WORDS`] as a word of its own. A word is
/// what lies between characters that are neither letters, digits nor `+`.
pub(crate) fn marked_adult(texts: &[Option<&str>]) -> bool {
    texts.iter().flatten().any(|text| {
        text.split(|c: char| !(c.is_alphanumeric() || c == '+'))
            .any(|word| {
                ADULT_WORDS
                    .iter()
                    .any(|adult| word.eq_ignore_ascii_case(adult))
            })
    })
}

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
    /// named, if one did (`link_target`), or for a room one is invited to, through the server
    /// of who invited (its invitation is shown with what the summary tells: how many are in
    /// it, what it is about). A server that has to ask others about the room can take long
    /// over it: after [`PREVIEW_WITHIN`] nothing is told ([`Error::RoomNotTold`]), and the
    /// room can be joined all the same.
    pub async fn room_preview(&self, address: &str) -> Result<RoomPreview> {
        let address = address.trim();
        let target = <&RoomOrAliasId>::try_from(address)
            .map_err(|_| Error::NotARoomAddress(address.to_owned()))?;
        let mut via = <&RoomId>::try_from(address)
            .ok()
            .and_then(|id| self.ways_in.lock().unwrap().get(id).cloned())
            .unwrap_or_default();
        if via.is_empty()
            && let Ok(id) = <&RoomId>::try_from(address)
            && let Some(room) = self.client.get_room(id)
            && room.state() == RoomState::Invited
            && let Ok(invite) = room.invite_details().await
        {
            via.push(invite.inviter_id.server_name().to_owned());
        }
        let seen = timeout(self.client.get_room_preview(target, via), PREVIEW_WITHIN)
            .await
            .map_err(|_| Error::RoomNotTold)??;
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

    /// Whether the directory shows rooms marked for adults, as the account keeps it: not
    /// unless the user chose so.
    pub async fn adult_rooms_shown(&self) -> bool {
        match self
            .client
            .account()
            .account_data_raw(GlobalAccountDataEventType::from(DIRECTORY_EVENT_TYPE))
            .await
        {
            Ok(Some(raw)) => raw
                .deserialize_as_unchecked::<DirectoryContent>()
                .is_ok_and(|kept| kept.adult_rooms),
            _ => false,
        }
    }

    /// Shows rooms marked for adults in the directory, or leaves them out again, on every
    /// smaltino device of the account; a search here right after goes by it.
    pub async fn set_adult_rooms_shown(&self, shown: bool) -> Result<()> {
        let content = DirectoryContent { adult_rooms: shown };
        let turn = self.setting.lock().await;
        self.client
            .account()
            .set_account_data_raw(
                GlobalAccountDataEventType::from(DIRECTORY_EVENT_TYPE),
                Raw::new(&content)?.cast_unchecked(),
            )
            .await?;
        drop(turn);
        // The device holds the account's data as sync brings it back, a moment later.
        for _ in 0..KNOWN_CHECKS {
            if self.adult_rooms_shown().await == shown {
                break;
            }
            sleep(KNOWN_CHECK_INTERVAL).await;
        }
        Ok(())
    }

    /// The rooms a homeserver lists as public, the largest first as the server orders
    /// them: those whose name, topic or address holds `sought`, or the first of all of
    /// them without it. `server` is the name of another homeserver to ask about, such as
    /// `matrix.org`; without it the user's own is asked. Those marked for adults are left
    /// out unless the user chose to see them (see the top of this file).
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
        let adult_shown = self.adult_rooms_shown().await;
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
            .filter(|room| {
                adult_shown
                    || !marked_adult(&[
                        room.name.as_deref(),
                        room.topic.as_deref(),
                        room.canonical_alias.as_ref().map(|alias| alias.as_str()),
                    ])
            })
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
    /// ID once sync has caught up with the join, so that the room can be gone to: minutes
    /// later for a large room on another server (`joins.rs`). A room found before in a space
    /// or on another server is joined through the servers that were named there.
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
        let room = Box::pin(self.join_by(Way::Through(target, &via))).await?;
        confirm_joined(&room).await;
        self.learn_devices(&room).await;
        Ok(room.room_id().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::marked_adult;

    #[test]
    fn rooms_are_marked_for_adults_by_a_word_of_their_own() {
        for marked in [
            "NSFW art",
            "Memes (nsfw)",
            "Chat 18+",
            "Charla +18",
            "#porn:example.org",
            "Porno, XXX",
            "hentai-club",
        ] {
            assert!(marked_adult(&[Some(marked)]), "{marked}");
        }
        for not in [
            "Pottery",
            "Pornography laws, a reading group",
            "Sussex walkers",
            "Adult education",
            "C++ users",
            "Over 18 only",
            "nsfwish",
        ] {
            assert!(!marked_adult(&[Some(not)]), "{not}");
        }
        assert!(marked_adult(&[
            None,
            Some("a quiet room"),
            Some("#nsfw:example.org")
        ]));
        assert!(!marked_adult(&[None, None]));
    }
}
