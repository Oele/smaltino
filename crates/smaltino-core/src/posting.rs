//! Whether the user may write in a room, said before they try, as Element X says it: an
//! announcement room, or one where a member was muted by their power level, has no box to
//! write in, but a line that says only some members write there. Before this the box was
//! everywhere, and what was written there was refused by the server.
//!
//! It goes by the room's power levels for the kind of event that a message actually goes
//! out as: `m.room.encrypted` in an encrypted room, `m.room.message` in another. A level
//! the room names for that kind (`events`) stands above the one for all messages
//! (`events_default`), as the specification has it; the user's own level is the one the
//! room names for them (`users`), else the one for everyone (`users_default`), and the
//! creators of a room of a newer kind stand above every level. Reactions go out as
//! `m.reaction` in every room (the SDK does not encrypt them), and have their own answer.
//!
//! Nor may they where somebody they had verified has another identity since, until they have
//! settled that (`held.rs`), whatever the power levels say.
//!
//! The answer is said again whenever the room's power levels change, the user's own level
//! among them, when the room is encrypted (which changes the kind of event), and when somebody's
//! identity changes or that is settled.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use matrix_sdk::{
    Room,
    ruma::{
        UserId,
        events::{
            MessageLikeEventType,
            room::power_levels::{RoomPowerLevels, SyncRoomPowerLevelsEvent},
        },
    },
};
use serde::Serialize;
use tokio::sync::Notify;

use crate::{App, Callback, IdentityChange, Result, Subscription, identities::follow};

/// What the user may add to a room's conversation, by the room's power levels.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Posting {
    /// Whether the user may write here: messages, and with them answers, corrections,
    /// files, polls and places. Where not, the apps show a line in the box's place.
    pub may_post: bool,
    /// Whether the user may react to messages here.
    pub may_react: bool,
    /// Whether it is somebody's changed identity that holds back what is sent (`held.rs`), and
    /// neither is possible for that: in the box's place is what happened, and the ways to settle
    /// it ([`crate::IdentityChange::holds_back`]).
    pub held_back: bool,
}

/// The kind of event a message to a room goes out as.
pub(crate) fn message_type(encrypted: bool) -> MessageLikeEventType {
    if encrypted {
        MessageLikeEventType::RoomEncrypted
    } else {
        MessageLikeEventType::RoomMessage
    }
}

/// What `user` may add to a room with these power levels, encrypted or not.
pub(crate) fn posting_of(levels: &RoomPowerLevels, user: &UserId, encrypted: bool) -> Posting {
    Posting {
        may_post: levels.user_can_send_message(user, message_type(encrypted)),
        may_react: levels.user_can_send_message(user, MessageLikeEventType::Reaction),
        held_back: false,
    }
}

impl Posting {
    /// The same, where somebody's changed identity holds back what is sent, if it does.
    fn unless(self, held_back: bool) -> Self {
        if held_back {
            Self {
                may_post: false,
                may_react: false,
                held_back,
            }
        } else {
            self
        }
    }
}

/// What the user may add to the room by its power levels, as this device knows its state. Those
/// that are not known yet are the default ones, where everyone may write.
async fn posting_in(room: &Room) -> Posting {
    let levels = room.power_levels_or_default().await;
    posting_of(
        &levels,
        room.own_user_id(),
        room.encryption_state().is_encrypted(),
    )
}

impl App {
    /// What the user may add to a room's conversation now.
    pub async fn posting(&self, room_id: &str) -> Result<Posting> {
        let room = self.room(room_id)?;
        let held_back = !room.members_with_changed_identities().await?.is_empty();
        Ok(posting_in(&room).await.unless(held_back))
    }

    /// Calls `on_update` with what the user may add to a room's conversation, now and
    /// whenever that changes: when the room's power levels change, the user's own level
    /// among them, the room is encrypted, or somebody's identity changes that holds it back.
    pub fn subscribe_posting(
        &self,
        room_id: &str,
        on_update: Callback<Posting>,
    ) -> Result<Subscription> {
        let room = self.room(room_id)?;
        let client = self.client.clone();
        Ok(Subscription::spawn(async move {
            // The power levels come as an event of the room (whether in its state or in
            // its timeline); whether it is encrypted is part of what sync keeps about it.
            let changed = Arc::new(Notify::new());
            let _power_levels =
                client.event_handler_drop_guard(client.add_room_event_handler(room.room_id(), {
                    let changed = changed.clone();
                    move |_: SyncRoomPowerLevelsEvent| {
                        changed.notify_one();
                        async {}
                    }
                }));
            // Whose identity changed, as the notice in the room follows it.
            let held_back = Arc::new(AtomicBool::new(
                room.members_with_changed_identities()
                    .await
                    .is_ok_and(|changed| !changed.is_empty()),
            ));
            let _identities = Subscription::spawn({
                let (room, changed, held_back) = (room.clone(), changed.clone(), held_back.clone());
                let told: Callback<Vec<IdentityChange>> = Box::new(move |identities| {
                    held_back.store(identities.iter().any(|i| i.holds_back), Ordering::SeqCst);
                    changed.notify_one();
                });
                async move {
                    if let Err(e) = follow(&room, true, &told).await {
                        tracing::warn!("identities in {} not followed: {e}", room.room_id());
                    }
                }
            });
            let mut info = room.subscribe_info();
            let mut last = None;
            loop {
                let now = posting_in(&room)
                    .await
                    .unless(held_back.load(Ordering::SeqCst));
                if last != Some(now) {
                    last = Some(now);
                    on_update(now);
                }
                tokio::select! {
                    () = changed.notified() => {}
                    next = info.next() => if next.is_none() { break },
                }
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::{
        RoomVersionId,
        events::room::power_levels::{
            RoomPowerLevels, RoomPowerLevelsEventContent, RoomPowerLevelsSource,
        },
        owned_user_id, user_id,
    };

    use super::{Posting, posting_of};

    /// The power levels of a room of version 11 made by `@creator:lab`, from their JSON.
    fn levels(json: &serde_json::Value) -> RoomPowerLevels {
        let content: RoomPowerLevelsEventContent = serde_json::from_value(json.clone()).unwrap();
        let rules = RoomVersionId::V11.rules().unwrap();
        RoomPowerLevels::new(
            RoomPowerLevelsSource::Original(content),
            &rules.authorization,
            [owned_user_id!("@creator:lab")],
        )
    }

    const BOTH: Posting = Posting {
        may_post: true,
        may_react: true,
        held_back: false,
    };

    #[test]
    fn what_it_takes_to_write_is_read_for_the_kind_of_event_sent() {
        let member = user_id!("@member:lab");
        let moderator = user_id!("@moderator:lab");
        let users = serde_json::json!({ "@moderator:lab": 50 });

        // Everything takes 50: a member may neither write nor react.
        let all = levels(&serde_json::json!({ "events_default": 50, "users": users }));
        for encrypted in [false, true] {
            assert_eq!(
                posting_of(&all, member, encrypted),
                Posting {
                    may_post: false,
                    may_react: false,
                    held_back: false,
                }
            );
            assert_eq!(posting_of(&all, moderator, encrypted), BOTH);
        }

        // Plain messages take 50 by name: not in an unencrypted room; in an encrypted one,
        // where what goes out is `m.room.encrypted`, yes. Reactions are free either way.
        let plain = levels(&serde_json::json!({
            "events": { "m.room.message": 50 }, "users": users
        }));
        assert_eq!(
            posting_of(&plain, member, false),
            Posting {
                may_post: false,
                may_react: true,
                held_back: false,
            }
        );
        assert_eq!(posting_of(&plain, member, true), BOTH);
        assert_eq!(posting_of(&plain, moderator, false), BOTH);

        // Encrypted messages take 50 by name: the other way round.
        let sealed = levels(&serde_json::json!({
            "events": { "m.room.encrypted": 50 }, "users": users
        }));
        assert_eq!(posting_of(&sealed, member, false), BOTH);
        assert_eq!(
            posting_of(&sealed, member, true),
            Posting {
                may_post: false,
                may_react: true,
                held_back: false,
            }
        );
        assert_eq!(posting_of(&sealed, moderator, true), BOTH);

        // A level named for the kind stands above the default, downwards too.
        let open = levels(&serde_json::json!({
            "events_default": 50, "events": { "m.room.message": 0, "m.reaction": 0 }
        }));
        assert_eq!(posting_of(&open, member, false), BOTH);
        assert_eq!(
            posting_of(&open, member, true),
            Posting {
                may_post: false,
                may_react: true,
                held_back: false,
            }
        );
    }

    #[test]
    fn the_users_own_level_is_theirs_or_everyones() {
        let member = user_id!("@member:lab");
        // Everyone at 10, what it takes 10: all may write; one held at 0 may not.
        let raised = levels(&serde_json::json!({
            "events_default": 10, "users_default": 10, "users": { "@muted:lab": 0 }
        }));
        assert_eq!(posting_of(&raised, member, true), BOTH);
        assert!(!posting_of(&raised, user_id!("@muted:lab"), true).may_post);
        // A member at -1 where writing takes 0: muted.
        let muted = levels(&serde_json::json!({ "users": { "@member:lab": -1 } }));
        assert!(!posting_of(&muted, member, false).may_post);
    }
    #[test]
    fn a_changed_identity_holds_back_both_whatever_the_levels_say() {
        let nothing = Posting {
            may_post: false,
            may_react: false,
            held_back: true,
        };
        assert_eq!(BOTH.unless(false), BOTH);
        assert_eq!(BOTH.unless(true), nothing);
        let muted = Posting {
            may_post: false,
            ..BOTH
        };
        assert_eq!(muted.unless(false), muted);
        assert_eq!(muted.unless(true), nothing);
    }
}
