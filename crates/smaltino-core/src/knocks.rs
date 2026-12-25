//! Knocking: asking to join a room whose rule is that anyone may ask and someone in it lets
//! them in (`Joining::Asking`, join rule `knock`), and, in such a room, those who may invite
//! letting in who asked, or refusing them. A request is withdrawn by leaving the room
//! (`App::leave_room`).

use std::sync::Arc;

use matrix_sdk::{
    Room, RoomMemberships,
    ruma::{
        OwnedUserId, RoomId, RoomOrAliasId, UserId,
        events::room::member::{MembershipState, SyncRoomMemberEvent},
    },
    sync::RoomUpdate,
};
use serde::Serialize;
use tokio::sync::{Notify, broadcast::error::RecvError};

use crate::{App, Callback, Error, Result, Subscription};

/// Someone asking to join a room.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct JoinRequest {
    pub user_id: String,
    pub display_name: Option<String>,
    /// `mxc://` URI of their picture.
    pub avatar_url: Option<String>,
    /// Why they ask, in their words, if they said.
    pub reason: Option<String>,
    /// When they asked, in milliseconds since the Unix epoch, where known.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub timestamp: Option<u64>,
}

impl App {
    /// Asks to join the room at `address` (an ID or an alias), with why if `reason` says.
    /// Returns the room's ID; it is in the room list as asked for until someone lets the
    /// user in (an invitation) or refuses.
    pub async fn knock(&self, address: &str, reason: Option<String>) -> Result<String> {
        self.parental.check()?;
        let address = address.trim();
        let target = <&RoomOrAliasId>::try_from(address)
            .map_err(|_| Error::NotARoomAddress(address.to_owned()))?;
        // An ID alone does not say where the room is; what was learned when it was found does.
        let via = <&RoomId>::try_from(address)
            .ok()
            .and_then(|id| self.ways_in.lock().unwrap().get(id).cloned())
            .unwrap_or_default();
        let reason = reason
            .map(|r| r.trim().to_owned())
            .filter(|r| !r.is_empty());
        let room = self.client.knock(target.to_owned(), reason, via).await?;
        Ok(room.room_id().to_string())
    }

    /// Calls `on_update` with those asking to join a room, the earliest first, now and
    /// whenever that changes. Only those who may invite get any: the server tells only them.
    pub fn subscribe_join_requests(
        &self,
        room_id: &str,
        on_update: Callback<Vec<JoinRequest>>,
    ) -> Result<Subscription> {
        let room = self.room(room_id)?;
        // Requests come from membership. The SDK's separate observer for seen requests
        // holds the task's waker after the view closes until a seen flag changes.
        let mut updates = room.subscribe_to_updates();
        let changed = Arc::new(Notify::new());
        let handler = room.add_event_handler({
            let changed = changed.clone();
            move |event: SyncRoomMemberEvent| {
                if may_change_join_requests(&event) {
                    changed.notify_one();
                }
                async {}
            }
        });
        let membership = room.client().event_handler_drop_guard(handler);
        Ok(Subscription::spawn(async move {
            let _membership = membership;
            let mut refresh = true;
            loop {
                if refresh {
                    match join_requests(&room).await {
                        Ok(listed) => on_update(listed),
                        Err(e) => tracing::warn!("could not read requests to join: {e}"),
                    }
                }
                // A gappy sync can invalidate the member list without a membership event.
                refresh = tokio::select! {
                    () = changed.notified() => true,
                    result = updates.recv() => match result {
                        Ok(update) => !room.are_members_synced()
                            || matches!(update, RoomUpdate::Joined { updates, .. } if updates.timeline.limited),
                        Err(RecvError::Lagged(_)) => true,
                        Err(RecvError::Closed) => break,
                    }
                };
            }
        }))
    }

    /// Lets someone who asked into a room (an invitation, which their client takes up), or
    /// refuses them, with why if `reason` says.
    pub async fn answer_join_request(
        &self,
        room_id: &str,
        user_id: &str,
        let_in: bool,
        reason: Option<String>,
    ) -> Result<()> {
        let room = self.room_to_manage(room_id)?;
        let user: OwnedUserId = <&UserId>::try_from(user_id)?.to_owned();
        if let_in {
            room.invite_user_by_id(&user).await?;
            // The members read again before the next message, so that it is encrypted for
            // them too: marked under the store's lock, where nothing undoes it.
            crate::rooms::mark_members_missing(&room).await;
        } else {
            let reason = reason
                .map(|r| r.trim().to_owned())
                .filter(|r| !r.is_empty());
            room.kick_user(&user, reason.as_deref()).await?;
        }
        Ok(())
    }
}

/// A member's unrelated profile change leaves the list alone. When the old membership
/// is missing or redacted, re-read it from the store.
fn may_change_join_requests(event: &SyncRoomMemberEvent) -> bool {
    let Some(event) = event.as_original() else {
        return true;
    };
    event.content.membership == MembershipState::Knock
        || event
            .prev_content()
            .is_none_or(|old| old.membership == MembershipState::Knock)
}

/// Requests shown to the user are the current knocking memberships, earliest first.
async fn join_requests(room: &Room) -> Result<Vec<JoinRequest>> {
    let mut listed = room
        .members(RoomMemberships::KNOCK)
        .await?
        .into_iter()
        .filter_map(|member| {
            let event = member.event();
            // Stripped state from an invitation has no request event to act on.
            event.event_id()?;
            Some(JoinRequest {
                user_id: member.user_id().to_string(),
                display_name: member.display_name().map(ToOwned::to_owned),
                avatar_url: member.avatar_url().map(ToString::to_string),
                reason: event.reason().map(ToOwned::to_owned),
                timestamp: event.timestamp().map(u64::from),
            })
        })
        .collect::<Vec<_>>();
    listed.sort_by_key(|request| request.timestamp);
    Ok(listed)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn membership_changes_refresh_pending_requests() {
        let event = |membership: &str, unsigned: Value| -> SyncRoomMemberEvent {
            serde_json::from_value(json!({
                "type": "m.room.member", "event_id": "$member", "origin_server_ts": 1,
                "sender": "@guest:example.org", "state_key": "@guest:example.org",
                "content": { "membership": membership }, "unsigned": unsigned,
            }))
            .unwrap()
        };
        let previous = |membership: &str| json!({ "prev_content": { "membership": membership } });
        assert!(may_change_join_requests(&event("knock", previous("leave"))));
        assert!(may_change_join_requests(&event("join", previous("knock"))));
        assert!(!may_change_join_requests(&event("join", previous("join"))));
        assert!(may_change_join_requests(&event("leave", json!({}))));
        let redacted = event(
            "leave",
            json!({ "redacted_because": {
                "type": "m.room.redaction", "event_id": "$redact", "origin_server_ts": 2,
                "sender": "@mod:example.org", "content": {}, "redacts": "$member",
            }}),
        );
        assert!(redacted.as_original().is_none());
        assert!(may_change_join_requests(&redacted));
    }
}
