//! Whether the invitations are folded away in the list, under their heading.
//!
//! They stand open by themselves: an invitation is a question, and folded away nobody saw who
//! asked (chosen on 26 December 2026; before, the section was folded until the user opened it).
//! Once the user folds them away they stay so, also over a new start of the app, until one comes
//! that was not among them: then they are open again, all of them, until folded anew. The user's
//! own folding always wins, whatever is among them.
//!
//! So an invitation is "new" where it was not there when the user last folded them away. One that
//! was answered is forgotten here, so that being invited to the same room later is new as well.
//! It is kept with what this device holds of the account, as the fold of a list is each device's
//! own; and decided here, so that the three apps do the same ([`crate::RoomList`]).

use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use matrix_sdk::{Client, Room};
use tokio::sync::watch;

use crate::{App, Result};

/// Where it is kept in the store.
const STORE_KEY: &[u8] = b"smaltino.invitations_folded";

/// The invitations as they were folded away: by room, or nothing where they stand open.
type Folded = Option<BTreeSet<String>>;

/// What becomes of `folded` with the invitations `now`: open again where one is new, else without
/// those that were answered.
fn after(folded: &Folded, now: &BTreeSet<String>) -> Folded {
    let folded = folded.as_ref()?;
    now.is_subset(folded).then(|| now.clone())
}

/// The fold of one account's invitations on this device.
#[derive(Debug)]
pub(crate) struct Invitations {
    client: Client,
    folded: Mutex<Folded>,
    /// Those that the list was last told of: what the user folds away. (One that came a moment
    /// ago, and that they have not seen yet, is new after that as well.)
    shown: Mutex<BTreeSet<String>>,
    /// Told when the user folds or unfolds them, for the lists to follow.
    changed: watch::Sender<()>,
}

impl Invitations {
    // In the browser nothing here is `Send`, and nothing needs to be: one thread.
    #[allow(clippy::arc_with_non_send_sync)]
    pub(crate) async fn load(client: &Client) -> Arc<Self> {
        let folded = match client.state_store().get_custom_value(STORE_KEY).await {
            Ok(kept) => kept.and_then(|kept| serde_json::from_slice(&kept).ok()),
            Err(e) => {
                tracing::warn!("whether the invitations are folded away was not read: {e}");
                None
            }
        };
        Arc::new(Self {
            client: client.clone(),
            folded: Mutex::new(folded),
            shown: Mutex::default(),
            changed: watch::Sender::new(()),
        })
    }

    pub(crate) fn changes(&self) -> watch::Receiver<()> {
        self.changed.subscribe()
    }

    fn folded(&self) -> MutexGuard<'_, Folded> {
        self.folded.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn shown(&self) -> MutexGuard<'_, BTreeSet<String>> {
        self.shown.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether they are folded away, with the invitations there are `now`, for the list that is
    /// about to be told of them.
    pub(crate) async fn are_folded(&self, now: BTreeSet<String>) -> bool {
        self.shown().clone_from(&now);
        let (kept, folded) = {
            let mut folded = self.folded();
            let next = after(&folded, &now);
            let changed = *folded != next;
            folded.clone_from(&next);
            (changed.then(|| next.clone()), next.is_some())
        };
        if let Some(next) = kept
            && let Err(e) = self.keep(&next).await
        {
            tracing::warn!("whether the invitations are folded away was not kept: {e}");
        }
        folded
    }

    /// The invitations there are, by room: those `allowed` of them.
    pub(crate) fn here(&self, allowed: impl Fn(&Room) -> bool) -> BTreeSet<String> {
        self.client
            .invited_rooms()
            .iter()
            .filter(|room| crate::rooms::is_invitation(room) && allowed(room))
            .map(|room| room.room_id().to_string())
            .collect()
    }

    async fn keep(&self, folded: &Folded) -> Result<()> {
        self.client
            .state_store()
            .set_custom_value(STORE_KEY, serde_json::to_vec(folded)?)
            .await
            .map_err(matrix_sdk::Error::from)?;
        Ok(())
    }
}

impl App {
    /// Folds the invitations in the list away, as the user asked, or opens them again. Folded away
    /// they stay so until a new one comes; every list says so ([`crate::RoomList`]).
    pub async fn fold_invitations(&self, folded: bool) -> Result<()> {
        let next = folded.then(|| self.invitations.shown().clone());
        self.invitations.folded().clone_from(&next);
        // (At once, whether or not it can be kept.)
        self.invitations.changed.send_replace(());
        self.invitations.keep(&next).await
    }
}

#[cfg(test)]
mod tests {
    use super::{BTreeSet, after};

    fn these(rooms: &[&str]) -> BTreeSet<String> {
        rooms.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn they_stand_open_until_folded_away() {
        assert_eq!(after(&None, &these(&[])), None);
        assert_eq!(after(&None, &these(&["a", "b"])), None);
    }

    #[test]
    fn folded_away_they_stay_so_until_a_new_one_comes() {
        assert_eq!(
            after(&Some(these(&["a", "b"])), &these(&["a", "b"])),
            Some(these(&["a", "b"]))
        );
        assert_eq!(
            after(&Some(these(&["a", "b"])), &these(&["a", "b", "c"])),
            None
        );
        // Folded away with none there: the first that comes is new.
        assert_eq!(after(&Some(these(&[])), &these(&[])), Some(these(&[])));
        assert_eq!(after(&Some(these(&[])), &these(&["a"])), None);
    }

    #[test]
    fn one_that_was_answered_is_new_when_it_comes_again() {
        let left = after(&Some(these(&["a", "b"])), &these(&["a"]));
        assert_eq!(left, Some(these(&["a"])));
        assert_eq!(after(&left, &these(&["a", "b"])), None);
    }
}
