//! Links that lead to something in Matrix rather than to a page: `https://matrix.to/#/…`
//! and `matrix:…` addresses of people, rooms and messages. An interface follows these
//! itself, to the room or the message, instead of handing them to a browser.

use matrix_sdk::{
    RoomState,
    ruma::{
        MatrixToUri, MatrixUri, OwnedRoomId, OwnedServerName, RoomOrAliasId, matrix_uri::MatrixId,
    },
};
use serde::Serialize;

use crate::{App, Result};

/// Where a Matrix link leads.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct LinkTarget {
    /// The person it names, for a link to a person.
    pub user_id: Option<String>,
    /// The room it leads to, by ID, for a link to a room or to a message: known when
    /// the link gives it, when the user is in a room with that address, or when the
    /// server could say which room the address stands for.
    pub room_id: Option<String>,
    /// What to join the room by (`App::join`) where the user is not in it: its address,
    /// or else its ID.
    pub address: Option<String>,
    /// The message it leads to, for a link to a message.
    pub event_id: Option<String>,
    /// Whether the user is in that room, and it can be gone to as it is.
    pub joined: bool,
}

/// What a link names in Matrix and the servers it says to go through, if it is such a link.
fn parse(link: &str) -> Option<(MatrixId, Vec<OwnedServerName>)> {
    let link = link.trim();
    if let Ok(uri) = MatrixToUri::parse(link) {
        return Some((uri.id().clone(), uri.via().to_vec()));
    }
    MatrixUri::parse(link)
        .ok()
        .map(|uri| (uri.id().clone(), uri.via().to_vec()))
}

impl App {
    /// Where a link leads, if it is a link to a person, a room or a message in Matrix;
    /// nothing for any other link, which is for a browser. The servers such a link says
    /// to go through are remembered, so that the room can be joined by what this gives.
    pub async fn link_target(&self, link: &str) -> Result<Option<LinkTarget>> {
        let Some((id, via)) = parse(link) else {
            return Ok(None);
        };
        let (room, event_id) = match id {
            MatrixId::User(user) => {
                return Ok(Some(LinkTarget {
                    user_id: Some(user.to_string()),
                    ..LinkTarget::default()
                }));
            }
            MatrixId::Room(room) => (<&RoomOrAliasId>::from(&*room).to_owned(), None),
            MatrixId::RoomAlias(alias) => (<&RoomOrAliasId>::from(&*alias).to_owned(), None),
            MatrixId::Event(room, event) => (room, Some(event.to_string())),
            // A kind of link that is newer than this.
            _ => return Ok(None),
        };
        let mut via = via;
        let room_id: Option<OwnedRoomId> = if room.is_room_id() {
            <&matrix_sdk::ruma::RoomId>::try_from(room.as_str())
                .ok()
                .map(ToOwned::to_owned)
        } else {
            let alias = <&matrix_sdk::ruma::RoomAliasId>::try_from(room.as_str())?;
            // One of the user's own rooms may go by that address; else the server is
            // asked which room does, and through which servers it is reached.
            let own = self.client.joined_rooms().into_iter().find(|known| {
                known.canonical_alias().as_deref() == Some(alias)
                    || known.alt_aliases().iter().any(|other| other == alias)
            });
            match own {
                Some(known) => Some(known.room_id().to_owned()),
                None => match self.client.resolve_room_alias(alias).await {
                    Ok(found) => {
                        if via.is_empty() {
                            via = found.servers;
                        }
                        Some(found.room_id)
                    }
                    // An address nobody answers for is still an address to try to join.
                    Err(_) => None,
                },
            }
        };
        let joined = room_id.as_ref().is_some_and(|id| {
            self.client
                .get_room(id)
                .is_some_and(|known| known.state() == RoomState::Joined)
        });
        if let Some(id) = &room_id
            && !via.is_empty()
        {
            self.ways_in.lock().unwrap().insert(id.clone(), via);
        }
        Ok(Some(LinkTarget {
            user_id: None,
            // As the link names it: an address says where to ask, and for an ID the
            // servers to go through were remembered just now.
            address: (!joined).then(|| room.to_string()),
            room_id: room_id.map(|id| id.to_string()),
            event_id,
            joined,
        }))
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::matrix_uri::MatrixId;

    use super::parse;

    #[test]
    fn links_into_matrix_are_told_from_other_links() {
        assert!(parse("https://example.org/#/!room:example.org").is_none());
        assert!(parse("https://matrix.to/").is_none());
        let (id, via) =
            parse("https://matrix.to/#/!kiln:example.org/$fired?via=example.org&via=other.example")
                .unwrap();
        assert!(
            matches!(id, MatrixId::Event(room, event) if room == "!kiln:example.org" && event == "$fired")
        );
        assert_eq!(via.len(), 2);
        let (id, _) = parse("https://matrix.to/#/%23pottery:example.org").unwrap();
        assert!(matches!(id, MatrixId::RoomAlias(alias) if alias == "#pottery:example.org"));
        let (id, _) = parse("matrix:u/ada:example.org").unwrap();
        assert!(matches!(id, MatrixId::User(user) if user == "@ada:example.org"));
        let (id, _) = parse("matrix:r/pottery:example.org").unwrap();
        assert!(matches!(id, MatrixId::RoomAlias(_)));
    }
}
