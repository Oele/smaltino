//! Links that lead to something in Matrix rather than to a page: `https://matrix.to/#/…`,
//! the project's own `https://links.smaltino.org/#/…` (the same, on a page that offers the
//! apps: deploy/sign-in-links) and `matrix:…` addresses of people, rooms and messages.
//! An interface follows these itself, to the room or the message, instead of handing them
//! to a browser; the apps also take them from outside (another app, a web page).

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

/// Where matrix.to's links begin.
const MATRIX_TO: &str = "https://matrix.to/#/";

/// The beginnings of the project's own links to the same, which lead to its page when no
/// app takes them (`/#/` and what follows as in matrix.to's).
const OWN_LINKS: [&str; 2] = [
    "https://links.smaltino.org/#/",
    "https://links.smaltino.org#/",
];

/// What a link names in Matrix and the servers it says to go through, if it is such a link.
fn parse(link: &str) -> Option<(MatrixId, Vec<OwnedServerName>)> {
    let link = link.trim();
    let link = match OWN_LINKS.iter().find_map(|own| link.strip_prefix(own)) {
        Some(rest) => format!("{MATRIX_TO}{rest}"),
        None => link.to_owned(),
    };
    // As written; else without what the link says besides the servers (and, for `matrix:`,
    // the action), which the parsers refuse: another app's additions are not a reason to
    // leave a link to a room to a browser.
    [link.clone(), known_query_only(&link)]
        .into_iter()
        .find_map(|link| {
            if let Ok(uri) = MatrixToUri::parse(&link) {
                return Some((uri.id().clone(), uri.via().to_vec()));
            }
            MatrixUri::parse(&link)
                .ok()
                .map(|uri| (uri.id().clone(), uri.via().to_vec()))
        })
}

/// `link` with only the query items a Matrix link is read for: `via`, and `action`.
fn known_query_only(link: &str) -> String {
    let Some((before, query)) = link.split_once('?') else {
        return link.to_owned();
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|item| {
            let key = item.split('=').next().unwrap_or_default();
            key == "via" || (key == "action" && link.starts_with("matrix:"))
        })
        .collect();
    if kept.is_empty() {
        before.to_owned()
    } else {
        format!("{before}?{}", kept.join("&"))
    }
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
        let joined = match &room_id {
            Some(id) => match self.client.get_room(id) {
                Some(known) => known.state() == RoomState::Joined,
                // Not known here: a room the user is not in, or one they are in that has not
                // come yet, right after signing in (a link that opened the app has the sign-in
                // in between). The server knows.
                None => self.joined_on_server(id).await,
            },
            None => false,
        };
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

impl App {
    /// Whether the server has the user in that room; not as far as can be told when it does
    /// not answer.
    pub(crate) async fn joined_on_server(&self, room: &matrix_sdk::ruma::RoomId) -> bool {
        use matrix_sdk::ruma::api::client::membership::joined_rooms;
        self.client
            .send(joined_rooms::v3::Request::new())
            .await
            .is_ok_and(|answer| answer.joined_rooms.iter().any(|id| id == room))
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

    #[test]
    fn the_projects_own_links_are_read_as_matrix_to_links() {
        let (id, via) =
            parse("https://links.smaltino.org/#/%23pottery:example.org?via=example.org").unwrap();
        assert!(matches!(id, MatrixId::RoomAlias(alias) if alias == "#pottery:example.org"));
        assert_eq!(via.len(), 1);
        let (id, _) = parse("https://links.smaltino.org/#/#pottery:example.org").unwrap();
        assert!(matches!(id, MatrixId::RoomAlias(alias) if alias == "#pottery:example.org"));
        let (id, _) = parse("https://links.smaltino.org#/@ada:example.org").unwrap();
        assert!(matches!(id, MatrixId::User(user) if user == "@ada:example.org"));
        let (id, _) = parse("https://links.smaltino.org/#/!kiln:example.org/$fired").unwrap();
        assert!(
            matches!(id, MatrixId::Event(room, event) if room == "!kiln:example.org" && event == "$fired")
        );
        // Only that host, and only with what matrix.to's have after it.
        assert!(parse("https://links.smaltino.org/oauth?code=x").is_none());
        assert!(parse("https://links.smaltino.org/").is_none());
        assert!(parse("https://links.smaltino.org.example/#/@ada:example.org").is_none());
        assert!(parse("http://links.smaltino.org/#/@ada:example.org").is_none());
    }

    #[test]
    fn matrix_uris_as_the_spec_has_them() {
        let (id, via) =
            parse("matrix:roomid/kiln:example.org/e/fired?via=example.org&action=join").unwrap();
        assert!(
            matches!(id, MatrixId::Event(room, event) if room == "!kiln:example.org" && event == "$fired")
        );
        assert_eq!(via.len(), 1);
        let (id, _) = parse("matrix:roomid/kiln:example.org?action=join").unwrap();
        assert!(matches!(id, MatrixId::Room(room) if room == "!kiln:example.org"));
        let (id, _) = parse("matrix:u/ada:example.org?action=chat").unwrap();
        assert!(matches!(id, MatrixId::User(user) if user == "@ada:example.org"));
        // What another app adds is passed over, the servers kept.
        let (id, via) =
            parse("matrix:r/pottery:example.org?via=example.org&utm_source=site").unwrap();
        assert!(matches!(id, MatrixId::RoomAlias(alias) if alias == "#pottery:example.org"));
        assert_eq!(via.len(), 1);
        let (_, via) =
            parse("https://matrix.to/#/%23pottery:example.org?via=example.org&ref=site").unwrap();
        assert_eq!(via.len(), 1);
        assert!(parse("matrix:").is_none());
        assert!(parse("matrix:x/pottery:example.org").is_none());
    }
}
