//! Calling one person, by voice or by video: from their page, or from the conversation with
//! them. Such a call goes to an encrypted conversation with just that person and nowhere else.
//!
//! What the user's account data names as the conversation with someone (`m.direct`) can point
//! at a room that has become a group since, or at one that others were invited to: who is in it
//! is asked of the homeserver, those invited too, before a call is joined there (`calls.rs`).

use matrix_sdk::{
    EncryptionState, Room, RoomState,
    ruma::{
        UserId, api::client::membership::get_member_events, events::room::member::MembershipState,
    },
};

use crate::{
    App, Error, Result,
    rooms::{confirm_encrypted, confirm_joined, has_joined_successor},
};

/// Whether `room`, a conversation of the user's with `person`, is with them alone: nobody else is
/// in it or invited, as far as this device knows.
pub(crate) fn alone_with(room: &Room, person: &UserId) -> bool {
    person != room.own_user_id()
        && !room.is_space()
        && room.state() == RoomState::Joined
        && room.active_members_count() == 2
}

/// Whether `person` can be called in `room`, a conversation of the user's with them alone, as
/// far as this device knows: for the interface to offer it.
pub(crate) fn callable(room: &Room, person: &UserId) -> bool {
    alone_with(room, person)
        && matches!(room.encryption_state(), EncryptionState::Encrypted)
        && !has_joined_successor(room)
}

impl App {
    /// The encrypted conversation with just this person, for a call to them. Where there is
    /// none: `None`, or with `make` a new one, which they are invited to. (So that the
    /// interface can say so before anyone is invited.)
    pub async fn direct_call_room(&self, user_id: &str, make: bool) -> Result<Option<String>> {
        let person = <&UserId>::try_from(user_id)?;
        if self.client.user_id().ok_or(Error::NotSignedIn)? == person {
            return Err(Error::NotAPersonCall);
        }
        for room in self.client.get_dm_rooms(person) {
            if self.parental.check_room(&room).is_ok() && self.only_with(&room, person).await? {
                return Ok(Some(room.room_id().to_string()));
            }
        }
        // Parental control: no new conversations while it holds.
        self.parental.check()?;
        if !make {
            return Ok(None);
        }
        let room = self.client.create_dm(person).await?;
        confirm_encrypted(&room).await?;
        confirm_joined(&room).await;
        Ok(Some(room.room_id().to_string()))
    }

    /// Refuses a call to `person` in `room` unless it is (still) a conversation with just them.
    pub(crate) async fn check_person(&self, room: &Room, person: &UserId) -> Result<()> {
        // Their conversation, by the account data as it is once the homeserver has answered:
        // sync may have brought another meanwhile.
        if self.only_with(room, person).await?
            && !has_joined_successor(room)
            && self
                .client
                .get_dm_rooms(person)
                .any(|dm| dm.room_id() == room.room_id())
        {
            Ok(())
        } else {
            Err(Error::NotAPersonCall)
        }
    }

    /// Whether `room` is encrypted and has nobody in it or invited but the user and `person`, by
    /// the homeserver's list at one moment: sync can be behind, and the number of people joined
    /// says nothing of a third who was invited.
    async fn only_with(&self, room: &Room, person: &UserId) -> Result<bool> {
        let own = room.own_user_id();
        if own == person
            || room.is_space()
            || room.state() != RoomState::Joined
            || has_joined_successor(room)
            // (A large room, once a conversation with them, is not asked for everyone in it.)
            || room.joined_members_count() > 2
            || !room.latest_encryption_state().await?.is_encrypted()
        {
            return Ok(false);
        }
        let request = get_member_events::v3::Request::new(room.room_id().to_owned());
        let members = self.client.send(request).await?;
        let (mut me, mut other) = (false, false);
        for raw in members.chunk {
            let member = raw.deserialize().map_err(|_| Error::NotAPersonCall)?;
            match member.membership() {
                MembershipState::Join if member.state_key() == own => me = true,
                MembershipState::Join | MembershipState::Invite if member.state_key() == person => {
                    other = true;
                }
                MembershipState::Join | MembershipState::Invite => return Ok(false),
                _ => {}
            }
        }
        Ok(me && other)
    }
}
