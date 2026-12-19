//! Room upgrades: a room moved to a newer room version, which makes a new room and leaves
//! a note in the old one (`m.room.tombstone`) that leads there; the new one says which room
//! it continues. The room's settings say its version and whether an upgrade is to be had;
//! the room summary says which room replaced it, and which one it replaced.

use std::time::Duration;

use matrix_sdk::{
    RoomMemberships,
    ruma::{
        OwnedRoomId, RoomId, RoomOrAliasId,
        api::client::{discovery::get_capabilities::v3::RoomVersionStability, room::upgrade_room},
        events::room::join_rules::JoinRule,
    },
    sleep::sleep,
};

use crate::{App, Error, Result};

/// How often, and how far apart, a new room is looked for in what sync has brought.
const KNOWN_CHECKS: u32 = 100;
const KNOWN_CHECK_INTERVAL: Duration = Duration::from_millis(100);

impl App {
    /// The version a room would be upgraded to: the server's own choice for new rooms,
    /// where that is another than the room's; or any stable one, where the room's own is
    /// one the server calls unstable. None where there is nothing better to go to.
    pub(crate) async fn upgrade_to(&self, room_id: &RoomId) -> Option<String> {
        let room = self.client.get_room(room_id)?;
        let now = room.version()?;
        let versions = self
            .client
            .homeserver_capabilities()
            .room_versions()
            .await
            .ok()?;
        let unstable = versions.available.get(&now) == Some(&RoomVersionStability::Unstable);
        (versions.default != now
            && (unstable || version_number(&versions.default) > version_number(&now)))
        .then(|| versions.default.to_string())
    }

    /// Upgrades a room to the version the server would make a room of now: a new room,
    /// which the user is in at once, and a note in this one that leads there. A room that
    /// not anyone may join keeps that rule, so its members are invited to the new one, as
    /// Element offers; one who could not be invited can still be later. Returns the new
    /// room's ID, once this device knows it.
    pub async fn upgrade_room(&self, room_id: &str) -> Result<String> {
        let room = self.room(room_id)?;
        let version = self
            .client
            .homeserver_capabilities()
            .room_versions()
            .await?
            .default;
        let request = upgrade_room::v3::Request::new(room.room_id().to_owned(), version);
        let answer = self.client.send(request).await?;
        self.known(&answer.replacement_room).await;
        if room.join_rule() != Some(JoinRule::Public)
            && let Some(new) = self.client.get_room(&answer.replacement_room)
        {
            let own = room.own_user_id().to_owned();
            for member in room.members(RoomMemberships::JOIN).await? {
                if member.user_id() != own
                    && let Err(e) = new.invite_user_by_id(member.user_id()).await
                {
                    tracing::warn!("{} not invited to the upgraded room: {e}", member.user_id());
                }
            }
            // The members read again before the first message there, so that it is
            // encrypted for those invited too: marked under the store's lock, where nothing
            // undoes it.
            crate::rooms::mark_members_missing(&new).await;
        }
        Ok(answer.replacement_room.to_string())
    }

    /// Goes where a room was moved to by an upgrade: joins the new room if the user is
    /// not in it yet. Returns its ID.
    pub async fn follow_upgrade(&self, room_id: &str) -> Result<String> {
        let room = self.room(room_id)?;
        let successor = room.successor_room().ok_or(Error::NotReplaced)?.room_id;
        if let Some(there) = self.client.get_room(&successor)
            && there.state() == matrix_sdk::RoomState::Joined
        {
            return Ok(successor.to_string());
        }
        // The servers that know the old room are the way into the new one.
        let via = room.route().await.unwrap_or_default();
        let joined = self
            .client
            .join_room_by_id_or_alias(<&RoomOrAliasId>::from(&*successor), &via)
            .await?;
        Ok(joined.room_id().to_string())
    }

    /// Waits until this device knows a room from sync, though not for long.
    async fn known(&self, room_id: &OwnedRoomId) {
        for _ in 0..KNOWN_CHECKS {
            if self.client.get_room(room_id).is_some() {
                break;
            }
            sleep(KNOWN_CHECK_INTERVAL).await;
        }
    }
}

/// A room version as a number, where it is one ("10"), for which is newer.
fn version_number(version: &matrix_sdk::ruma::RoomVersionId) -> u32 {
    version.as_str().parse().unwrap_or(0)
}
