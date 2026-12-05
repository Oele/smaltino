use matrix_sdk::{Room, room::RoomMember, ruma::UserId};
use serde::Serialize;

use crate::{App, Result};

/// Someone on Matrix, as far as their server tells us.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Person {
    pub user_id: String,
    pub display_name: Option<String>,
    /// `mxc://` URI.
    pub avatar_url: Option<String>,
}

impl Person {
    /// Someone as the room they are in knows them.
    pub(crate) fn of(member: &RoomMember) -> Self {
        Self {
            user_id: member.user_id().to_string(),
            display_name: member
                .display_name()
                .map(|name| crate::bidi::cleaned(name.to_owned())),
            avatar_url: member.avatar_url().map(ToString::to_string),
        }
    }

    /// Someone in `room`, with their name and picture there as far as the room's stored
    /// state has them.
    pub(crate) async fn in_room(room: &Room, user_id: &UserId) -> Self {
        match room.get_member_no_sync(user_id).await {
            Ok(Some(member)) => Self::of(&member),
            _ => Self {
                user_id: user_id.to_string(),
                display_name: None,
                avatar_url: None,
            },
        }
    }
}

impl App {
    /// Looks someone up by their full Matrix ID (`@name:server`). `None` means the ID is well
    /// formed but their server knows no such user, or shares no profile with us.
    pub async fn find_person(&self, user_id: &str) -> Result<Option<Person>> {
        let user_id = <&UserId>::try_from(user_id)?;
        match self.client.account().fetch_user_profile_of(user_id).await {
            Ok(profile) => {
                let field = |name: &str| {
                    profile
                        .get(name)
                        .and_then(|v| v.as_str())
                        .map(str::to_owned)
                };
                Ok(Some(Person {
                    user_id: user_id.to_string(),
                    display_name: field("displayname"),
                    avatar_url: field("avatar_url"),
                }))
            }
            // Any 404 counts: Synapse answers with a different error code than the specified one.
            Err(e)
                if e.as_client_api_error()
                    .is_some_and(|api| api.status_code.as_u16() == 404) =>
            {
                Ok(None)
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Searches the homeserver's user directory by a fragment of a name or an ID. What the
    /// directory covers is the server's choice; many list only people you share a room with.
    pub async fn search_people(&self, query: &str, limit: u32) -> Result<Vec<Person>> {
        // Parental control: not while it holds.
        self.parental.check()?;
        let found = self.client.search_users(query, limit.into()).await?;
        let own = self.client.user_id();
        Ok(found
            .results
            .into_iter()
            .filter(|user| Some(&*user.user_id) != own)
            .map(|user| Person {
                user_id: user.user_id.to_string(),
                display_name: user.display_name,
                avatar_url: user.avatar_url.map(|u| u.to_string()),
            })
            .collect())
    }
}
