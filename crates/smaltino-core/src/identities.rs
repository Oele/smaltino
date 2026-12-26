//! Warnings about the people in a room whose identity changed: the keys that prove who
//! they are are not the ones this device knew. Mostly that is someone who lost every
//! device and their recovery key and started over; it can also be someone else who took
//! over their account. Either way the user is told, as Element X and Element Web tell it,
//! and says they have seen it, or, for someone they had verified, verifies them again or
//! withdraws that; until then nothing is sent to the conversation (`held.rs`).

use std::collections::BTreeMap;

use futures_util::{FutureExt, StreamExt, future::ready, pin_mut};
use matrix_sdk::{
    Room,
    encryption::identities::UserIdentity,
    ruma::{OwnedUserId, UserId},
};
use matrix_sdk_crypto::IdentityState;
use serde::Serialize;

use crate::{App, Callback, Error, Person, Result, Subscription, replaced::news_of_the_identity};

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
    /// Whether nothing is sent in the room until the user has settled this (`held.rs`): somebody
    /// they had verified has another identity since, and the room is encrypted.
    pub holds_back: bool,
}

/// Tells `on_update` whose identity is in question in `room`, for as long as that is followed:
/// from the first time that somebody's is, or, `always`, how it is now too.
pub(crate) async fn follow(
    room: &Room,
    always: bool,
    on_update: &Callback<Vec<IdentityChange>>,
) -> Result<()> {
    let own_changed = news_of_the_identity(&room.client()).await;
    pin_mut!(own_changed);
    // (Encryption switched on holds back from then on.)
    let encrypted_changes = room
        .subscribe_info()
        .map(|info| info.encryption_state().is_encrypted())
        .scan(room.encryption_state().is_encrypted(), |before, now| {
            let changed = std::mem::replace(before, now) != now;
            ready(Some(changed))
        })
        .filter(|changed| ready(*changed));
    pin_mut!(encrypted_changes);
    let mut told = always;
    loop {
        let changes = room.subscribe_to_identity_status_changes().await?;
        pin_mut!(changes);
        // Everyone whose identity is in question, as the latest change left them. (The first
        // batch is how it is now, and is there at once, unless there is nobody.)
        let mut now = BTreeMap::<OwnedUserId, bool>::new();
        let mut batch = changes.next().now_or_never().flatten().unwrap_or_default();
        loop {
            for change in batch {
                match change.changed_to {
                    IdentityState::PinViolation => now.insert(change.user_id, false),
                    IdentityState::VerificationViolation => now.insert(change.user_id, true),
                    IdentityState::Pinned | IdentityState::Verified => now.remove(&change.user_id),
                };
            }
            if told || !now.is_empty() {
                on_update(listed(room, &now).await);
                told = true;
            }
            tokio::select! {
                next = changes.next() => match next {
                    Some(next) => batch = next,
                    None => return Ok(()),
                },
                // The SDK judges only whose identity came in; and whoever the user verified is
                // verified no longer by a new identity of the user's own.
                Some(()) = own_changed.next() => break,
                Some(_) = encrypted_changes.next() => break,
            }
        }
    }
}

/// What there is to say of those whose identity is in question; with whether the user had
/// verified them.
async fn listed(room: &Room, now: &BTreeMap<OwnedUserId, bool>) -> Vec<IdentityChange> {
    let mut listed = Vec::with_capacity(now.len());
    for (user, was_verified) in now {
        let encryption = room.client().encryption();
        // (As the SDK decides whether something may be sent: `members_with_changed_identities`.)
        let own_is_new = *was_verified
            && matches!(encryption.get_user_identity(user).await,
                Ok(Some(identity)) if !identity.has_pin_violation());
        listed.push(IdentityChange {
            person: Person::in_room(room, user).await,
            was_verified: *was_verified,
            own_is_new,
            holds_back: *was_verified && !own_is_new && room.encryption_state().is_encrypted(),
        });
    }
    // Whoever holds back what is sent first: the apps tell of one at a time.
    listed.sort_by_key(|change| !change.holds_back);
    listed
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
            if let Err(e) = follow(&room, false, &on_update).await {
                tracing::warn!("identity changes in {} not followed: {e}", room.room_id());
            }
        }))
    }

    /// Takes note of someone's new identity: it is the one known from now on, and the
    /// warning about it goes. Not for someone the user had verified, who is verified again or
    /// no longer meant to be ([`App::withdraw_verification`]): that is refused.
    pub async fn accept_identity(&self, user_id: &str) -> Result<()> {
        let identity = self.identity_of(user_id).await?;
        if identity.has_verification_violation() {
            return Err(Error::IdentityChanged(user_id.to_owned()));
        }
        identity.pin().await?;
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
