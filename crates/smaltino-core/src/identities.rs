//! Warnings about the people in a room whose identity changed: the keys that prove who
//! they are are not the ones this device knew. Mostly that is someone who lost every
//! device and their recovery key and started over; it can also be someone else who took
//! over their account. Either way the user is told, as Element X and Element Web tell it,
//! and says they have seen it, or, for someone they had verified, withdraws that.

use std::collections::BTreeMap;

use futures_util::{StreamExt, pin_mut};
use matrix_sdk::{
    encryption::identities::UserIdentity,
    ruma::{OwnedUserId, UserId},
};
use matrix_sdk_crypto::IdentityState;
use serde::Serialize;

use crate::{App, Callback, Error, Person, Result, Subscription};

/// Someone in a room whose identity changed since this device took note of it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct IdentityChange {
    pub person: Person,
    /// Whether the user had verified them. Then it is a verification that no longer
    /// holds, which the user withdraws ([`App::withdraw_verification`]) or makes again;
    /// otherwise they take note of it ([`App::accept_identity`]).
    pub was_verified: bool,
    /// Whether theirs is the identity the user verified, and it is the user who has another one
    /// since: it did not vouch for them, so that they are to be verified again.
    pub own_is_new: bool,
}

impl App {
    /// Calls `on_update` with the people in a room whose identity changed, the user left
    /// out, whenever that changes; nobody is in question until the first call says
    /// otherwise.
    pub fn subscribe_identity_changes(
        &self,
        room_id: &str,
        on_update: Callback<Vec<IdentityChange>>,
    ) -> Result<Subscription> {
        let room = self.room(room_id)?;
        Ok(Subscription::spawn(async move {
            let changes = match room.subscribe_to_identity_status_changes().await {
                Ok(changes) => changes,
                Err(e) => {
                    tracing::warn!("identity changes in {} not followed: {e}", room.room_id());
                    return;
                }
            };
            pin_mut!(changes);
            // Everyone whose identity is in question, as the latest change left them.
            let mut now = BTreeMap::<OwnedUserId, bool>::new();
            while let Some(batch) = changes.next().await {
                for change in batch {
                    match change.changed_to {
                        IdentityState::PinViolation => now.insert(change.user_id, false),
                        IdentityState::VerificationViolation => now.insert(change.user_id, true),
                        IdentityState::Pinned | IdentityState::Verified => {
                            now.remove(&change.user_id)
                        }
                    };
                }
                let mut listed = Vec::with_capacity(now.len());
                for (user, was_verified) in &now {
                    let encryption = room.client().encryption();
                    let own_is_new = *was_verified
                        && matches!(encryption.get_user_identity(user).await,
                            Ok(Some(identity)) if !identity.has_pin_violation());
                    listed.push(IdentityChange {
                        person: Person::in_room(&room, user).await,
                        was_verified: *was_verified,
                        own_is_new,
                    });
                }
                on_update(listed);
            }
        }))
    }

    /// Takes note of someone's new identity: it is the one known from now on, and the
    /// warning about it goes.
    pub async fn accept_identity(&self, user_id: &str) -> Result<()> {
        self.identity_of(user_id).await?.pin().await?;
        Ok(())
    }

    /// Withdraws the verification of someone whose identity changed after it: they are
    /// no longer shown as verified, and the warning about them goes.
    pub async fn withdraw_verification(&self, user_id: &str) -> Result<()> {
        self.identity_of(user_id)
            .await?
            .withdraw_verification()
            .await?;
        Ok(())
    }

    async fn identity_of(&self, user_id: &str) -> Result<UserIdentity> {
        let user = UserId::parse(user_id)?;
        self.client
            .encryption()
            .get_user_identity(&user)
            .await?
            .ok_or_else(|| Error::NoIdentityOf(user_id.to_owned()))
    }
}
