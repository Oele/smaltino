//! Rooms the user has left (or was banned from), which the room list leaves out: listed as
//! this device knows them, to join again where that is allowed, or to forget, which asks the
//! server to let go of the room for the user, history and all (as Element offers it).
//!
//! Forgetting is the SDK's: it tells the server, and the device lets go of the room too, its
//! state and the conversation it kept. A room joined again later is set up anew. (Before
//! matrix-org/matrix-rust-sdk#7511, in matrix-sdk 0.21, such a room had no conversation until
//! the app started anew, so from 2026-11-19 to 2026-12-01 forgetting only told the server and
//! marked the room on the device. The rooms marked then stay out of the list of rooms left
//! until the user is in them again.)

use std::{collections::BTreeSet, time::Duration};

use matrix_sdk::{
    Room, RoomState,
    ruma::{api::client::membership::leave_room, events::room::member::MembershipState},
    sleep::sleep,
};
use matrix_sdk_ui::room_list_service::State;
use serde::Serialize;

use crate::{App, Error, Result, Subscription, stickers::hidden};

/// A room the user is no longer in.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LeftRoom {
    pub room_id: String,
    pub name: String,
    /// `mxc://` URI of its picture.
    pub avatar_url: Option<String>,
    pub is_direct: bool,
    /// Whether the user was banned from it, rather than left it.
    pub banned: bool,
}

/// Where the rooms forgotten by the versions that only marked them are kept, by ID.
const STORE_KEY: &[u8] = b"smaltino.forgotten";

impl App {
    pub(crate) fn check_restored_memberships(&self) -> Option<Subscription> {
        let rooms: Vec<_> = self
            .client
            .joined_rooms()
            .iter()
            .map(|r| r.room_id().to_owned())
            .collect();
        if rooms.is_empty() {
            return None;
        }
        let client = self.client.clone();
        let mut listing = self.sync.room_list_service().state();
        Some(Subscription::spawn(async move {
            // Leave the cached list available offline. Retry a failed check when sync recovers.
            while let Some(state) = listing.next().await {
                if matches!(state, State::SettingUp | State::Recovering | State::Running) {
                    match client.reconcile_restored_joined_rooms(&rooms).await {
                        Ok(()) => break,
                        Err(error) => {
                            tracing::warn!(%error, "could not check restored room memberships");
                            if error.as_client_api_error().is_some_and(|api| {
                                api.status_code.is_client_error()
                                    && !matches!(api.status_code.as_u16(), 408 | 429)
                            }) {
                                break;
                            }
                            sleep(Duration::from_secs(30)).await;
                        }
                    }
                }
            }
        }))
    }

    async fn forgotten(&self) -> BTreeSet<String> {
        match self.client.state_store().get_custom_value(STORE_KEY).await {
            Ok(Some(bytes)) => serde_json::from_slice(&bytes).unwrap_or_default(),
            _ => BTreeSet::new(),
        }
    }

    async fn keep_forgotten(&self, forgotten: &BTreeSet<String>) -> Result<()> {
        self.client
            .state_store()
            .set_custom_value(STORE_KEY, serde_json::to_vec(forgotten)?)
            .await
            .map_err(matrix_sdk::Error::from)?;
        Ok(())
    }

    /// The rooms the user has left or was banned from, as this device knows them, by name;
    /// not those forgotten.
    pub async fn left_rooms(&self) -> Result<Vec<LeftRoom>> {
        let mut forgotten = self.forgotten().await;
        // A forgotten room the user is in again is no longer forgotten: left once more, it
        // is listed again.
        let before = forgotten.len();
        forgotten.retain(|id| {
            <&matrix_sdk::ruma::RoomId>::try_from(id.as_str())
                .ok()
                .and_then(|id| self.client.get_room(id))
                .is_some_and(|room| matches!(room.state(), RoomState::Left | RoomState::Banned))
        });
        if forgotten.len() != before {
            self.keep_forgotten(&forgotten).await?;
        }
        let mut left = Vec::new();
        for room in self.client.rooms().into_iter().filter(|room| {
            matches!(room.state(), RoomState::Left | RoomState::Banned)
                && !forgotten.contains(room.room_id().as_str())
                && !hidden(room)
        }) {
            let name = match room.display_name().await {
                Ok(name) => name.to_string(),
                Err(_) => room.room_id().to_string(),
            };
            left.push(LeftRoom {
                room_id: room.room_id().to_string(),
                name,
                avatar_url: room.avatar_url().map(|url| url.to_string()),
                is_direct: room.is_direct().await.unwrap_or(false),
                banned: room.state() == RoomState::Banned,
            });
        }
        left.sort_by_key(|room| room.name.to_lowercase());
        Ok(left)
    }

    /// Forgets a room the user is no longer in: the server lets go of it for them, and so
    /// does this device, which no longer lists it among the rooms left nor keeps what it
    /// held of it.
    pub async fn forget_room(&self, room_id: &str) -> Result<()> {
        let room = self.room(room_id)?;
        if !matches!(room.state(), RoomState::Left | RoomState::Banned) {
            return Err(Error::NotLeft);
        }
        told_of_the_leave(&room).await;
        room.forget().await?;
        crate::rooms::note_gone(&room);
        Ok(())
    }
}

/// How often, and how long apart, a room left a moment ago is looked at until sync has said
/// so too, before it is forgotten: ten seconds in all.
const LEAVE_CHECKS: u32 = 200;
const LEAVE_CHECK_INTERVAL: Duration = Duration::from_millis(50);

/// Returns once sync has told this device that the user is out of `room`.
///
/// The SDK marks a room as left when the server accepts the leave, before sync brings the
/// leave. A sync answer that brings it after the room was forgotten here sets the room up on
/// the device again: the SDK takes a room it does not know for joined while it takes the
/// answer in (a second forgetting then failed with "not left"), and for left once it has.
/// The room the user had forgotten was back among the rooms left, on Synapse every time it
/// was forgotten right after leaving it, on asaroton when the answer crossed the forgetting
/// (3 runs in 4, 2026-12-19). The user's own leave arriving through sync is the sign that the
/// answer has come. After ten seconds the room is forgotten as it is: sync is only late.
async fn told_of_the_leave(room: &Room) {
    for _ in 0..LEAVE_CHECKS {
        match room.get_member_no_sync(room.own_user_id()).await {
            Ok(Some(own))
                if matches!(
                    own.membership(),
                    MembershipState::Join | MembershipState::Invite | MembershipState::Knock
                ) => {}
            _ => return,
        }
        sleep(LEAVE_CHECK_INTERVAL).await;
    }
    tracing::warn!(
        room = %room.room_id(),
        "sync has not told of the leave after ten seconds; forgotten all the same"
    );
}

/// Declines the invitation to `room`, and forgets the room once sync has brought the decline.
///
/// The SDK's `Room::leave` forgets an invitation it declines as soon as the server has taken
/// the decline, before sync brings it, and the sync answer that brings it sets the room up on
/// the device again, as for a room forgotten right after leaving it ([`told_of_the_leave`]):
/// the declined invitation was back among the rooms left, after 6 declines in 6 against
/// Synapse and 6 in 6 against asaroton (2026-12-19). So the decline is sent here, the room
/// stays as it is until sync has brought the decline, and is forgotten then
/// (`docs/upstream/sdk-forgotten-room-comes-back-with-the-leave.md`).
///
/// Where the server refuses the decline, or sync has not brought it within ten seconds, the
/// SDK declines as it does: it knows which refusals mean that the user is out already, and
/// it marks the room left and forgets it at once.
pub(crate) async fn decline(room: &Room) -> Result<()> {
    let request = leave_room::v3::Request::new(room.room_id().to_owned());
    if let Err(error) = room.client().send(request).await {
        tracing::debug!(room = %room.room_id(), %error, "the decline refused; the SDK's own");
        room.leave().await?;
        return Ok(());
    }
    // As the SDK's leave does: the rooms this one replaced are left too.
    if let Some(earlier) = room
        .predecessor_room()
        .and_then(|earlier| room.client().get_room(&earlier.room_id))
        && let Err(error) = earlier.leave().await
    {
        tracing::warn!(room = %earlier.room_id(), %error, "could not leave a room replaced");
    }
    for _ in 0..LEAVE_CHECKS {
        match room.state() {
            RoomState::Invited => sleep(LEAVE_CHECK_INTERVAL).await,
            RoomState::Left | RoomState::Banned => {
                // Declined all the same where the server does not forget it now; as the
                // SDK's own decline has it.
                if let Err(error) = room.forget().await {
                    tracing::warn!(room = %room.room_id(), %error, "a decline not forgotten");
                }
                return Ok(());
            }
            // In again (accepted on another device meanwhile): nothing to forget.
            RoomState::Joined | RoomState::Knocked => return Ok(()),
        }
    }
    tracing::warn!(
        room = %room.room_id(),
        "sync has not told of the decline after ten seconds; forgotten all the same"
    );
    if let Err(error) = room.leave().await {
        tracing::warn!(room = %room.room_id(), %error, "a decline not forgotten");
    }
    Ok(())
}
