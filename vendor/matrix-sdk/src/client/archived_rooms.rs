// Copyright 2026 The smaltino authors
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// Smaltino's check for rooms left between sliding sync sessions.
// See vendor/README.md and vendor/matrix-sdk.patch.

use std::{
    collections::{BTreeMap, HashSet},
    time::Duration,
};

use matrix_sdk_base::{RoomInfoNotableUpdateReasons, RoomMembersUpdate};
use ruma::{
    OwnedEventId, OwnedRoomId, RoomId, UserId,
    api::client::{
        filter::{FilterDefinition, RoomEventFilter},
        membership::joined_rooms,
        sync::sync_events::v3,
    },
    events::{
        AnySyncStateEvent,
        room::member::{MembershipState, SyncRoomMemberEvent},
    },
    serde::Raw,
};

use crate::{
    Client, Result, RoomState, StateChanges, StateStoreExt, StoreError, config::RequestConfig,
};

impl Client {
    /// Reconcile previously joined rooms after starting a fresh sliding sync connection.
    /// That connection need not include rooms left before its first request.
    pub async fn reconcile_restored_joined_rooms(&self, restored: &[OwnedRoomId]) -> Result<()> {
        let Some(user) = self.user_id() else {
            return Ok(());
        };
        let joined: HashSet<_> = self
            .send(joined_rooms::v3::Request::new())
            .with_request_config(RequestConfig::short_retry())
            .await?
            .joined_rooms
            .into_iter()
            .collect();
        let missing: Vec<_> = restored.iter().filter(|id| !joined.contains(*id)).collect();

        // The inline filter travels in a GET URL. Only ask about missing rooms, in small batches.
        for batch in missing.chunks(8) {
            let mut expected = BTreeMap::new();
            for &id in batch {
                if self
                    .get_room(id)
                    .is_some_and(|room| room.state() == RoomState::Joined)
                {
                    expected.insert(id.clone(), self.cached_own_member_event(id, user).await?);
                }
            }
            if expected.is_empty() {
                continue;
            }
            let mut filter = FilterDefinition::ignore_all();
            filter.room.rooms = Some(expected.keys().cloned().collect());
            filter.room.include_leave = true;
            filter.room.account_data = RoomEventFilter::ignore_all();
            filter.room.ephemeral = RoomEventFilter::ignore_all();
            filter.room.state = RoomEventFilter::with_lazy_loading();
            filter.room.state.types = Some(vec!["m.room.member".into()]);
            filter.room.timeline.types = Some(vec!["m.room.member".into()]);
            filter.room.timeline.limit = Some(1u32.into());
            let mut req = v3::Request::new();
            req.filter = Some(filter.into());
            req.timeout = Some(Duration::ZERO);
            req.set_presence = ruma::presence::PresenceState::Offline;
            let result = self
                .send(req)
                .with_request_config(RequestConfig::short_retry())
                .await?;
            // This is a read of archived memberships, not another sync loop. Never advance the
            // sync token or apply other parts of its response (including to-device events).
            for (id, left) in result.rooms.leave {
                let Some(before) = expected.remove(&id) else {
                    continue;
                };
                let Some((raw, member)) = own_member_at_departure(left, user) else {
                    continue;
                };
                let state = match member.membership() {
                    MembershipState::Leave => RoomState::Left,
                    MembershipState::Ban => RoomState::Banned,
                    _ => continue,
                };
                let guard = self.base_client().state_store_lock().lock().await;
                let Some(room) = self.get_room(&id) else {
                    continue;
                };
                if room.state() != RoomState::Joined
                    || self.cached_own_member_event(&id, user).await? != before
                {
                    continue;
                }
                #[cfg(feature = "e2e-encryption")]
                if let Some(olm) = self.olm_machine().await.as_ref() {
                    olm.store().clear_room_pending_key_bundle(&id).await?;
                }
                let mut info = room.clone_info();
                info.set_state(state);
                info.mark_state_partially_synced();
                info.mark_members_missing();
                let mut changes = StateChanges::default();
                changes.add_state_event(&id, AnySyncStateEvent::RoomMember(member), raw);
                changes.add_room(info.clone());
                self.base_client()
                    .save_state_changes_with_guard(&guard, &changes)
                    .await?;
                room.update_room_info_with_store_guard(&guard, |_| {
                    (info, RoomInfoNotableUpdateReasons::MEMBERSHIP)
                })
                .map_err(StoreError::from)?;
                let _ = room.room_member_updates_sender.send(RoomMembersUpdate::Partial {
                    user_ids: [user.to_owned()].into(),
                    power_levels_changed: false,
                });
            }
        }
        Ok(())
    }

    async fn cached_own_member_event(
        &self,
        room: &RoomId,
        user: &UserId,
    ) -> Result<Option<OwnedEventId>> {
        let stored = self.state_store().get_member_event(room, user).await?;
        let member = stored.map(|raw| raw.deserialize()).transpose()?;
        Ok(member.and_then(|m| m.event_id().map(ToOwned::to_owned)))
    }
}

fn own_member_at_departure(
    left: v3::LeftRoom,
    user: &UserId,
) -> Option<(Raw<AnySyncStateEvent>, SyncRoomMemberEvent)> {
    let events = match left.state {
        v3::State::After(state) => state.events,
        v3::State::Before(state) => {
            let mut events = state.events;
            events.extend(left.timeline.events.into_iter().map(Raw::cast_unchecked));
            events
        }
        _ => return None,
    };
    events.into_iter().rev().find_map(|raw| {
        let AnySyncStateEvent::RoomMember(member) = raw.deserialize().ok()? else {
            return None;
        };
        (member.state_key() == user).then_some((raw, member))
    })
}
