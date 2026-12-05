//! The people the user ignores, at hand for the timelines.
//!
//! Once someone is ignored, the specification has the client hide what they sent before
//! (Ignoring Users, client behaviour), and the server leave out what they send from then
//! on. The SDK leaves both to the server: on a change of the list it empties its cache of
//! events and fetches them again. A server that leaves an ignored person's events out of
//! the sync but not out of `/messages` (asaroton until 2026-11-16) gave them
//! back as soon as a timeline was filled again, a few seconds after they had vanished. So
//! the timelines leave them out here, whatever the server sends: their messages,
//! reactions and the like, never their state events, which the specification keeps
//! visible (a room's name does not change for having ignored who set it).

use std::{
    collections::HashSet,
    sync::{Arc, PoisonError, RwLock},
    time::Duration,
};

use matrix_sdk::{
    Client,
    ruma::{
        OwnedUserId, UserId,
        events::{AnySyncTimelineEvent, ignored_user_list::IgnoredUserListEventContent},
    },
    sleep::sleep,
};

use crate::Subscription;

/// How long a change of the list waits at most to come back from the server.
const COMES_BACK: Duration = Duration::from_secs(10);

/// The list, as the last sync brought it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Ignored(Arc<RwLock<HashSet<OwnedUserId>>>);

impl Ignored {
    /// The list as this device holds it, kept up to date for as long as the subscription
    /// lives.
    pub(crate) async fn watch(client: &Client) -> (Self, Subscription) {
        let ignored = Self::default();
        // The SDK tells of a change only: what holds already is read from its store.
        let mut changes = client.subscribe_to_ignore_user_list_changes();
        match client
            .account()
            .account_data::<IgnoredUserListEventContent>()
            .await
        {
            Ok(Some(raw)) => match raw.deserialize() {
                Ok(list) => ignored.set(list.ignored_users.into_keys()),
                Err(e) => tracing::warn!("the list of ignored people could not be read: {e}"),
            },
            Ok(None) => {}
            Err(e) => tracing::warn!("the list of ignored people could not be read: {e}"),
        }
        let kept = ignored.clone();
        let task = Subscription::spawn(async move {
            while let Some(list) = changes.next().await {
                kept.set(
                    list.iter()
                        .filter_map(|id| <&UserId>::try_from(id.as_str()).ok())
                        .map(ToOwned::to_owned),
                );
            }
        });
        (ignored, task)
    }

    fn set(&self, people: impl IntoIterator<Item = OwnedUserId>) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = people.into_iter().collect();
    }

    fn has(&self, user: &UserId) -> bool {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(user)
    }

    /// Whether a timeline shows `event`: not when an ignored person sent it, unless it is
    /// a state event.
    pub(crate) fn shows(&self, event: &AnySyncTimelineEvent) -> bool {
        matches!(event, AnySyncTimelineEvent::State(_)) || !self.has(event.sender())
    }
}

/// Waits until this device holds the list with `user` in it, or without, as `ignored`
/// says: the server has taken the change by now, and the sync brings it back.
pub(crate) async fn until_synced(client: &Client, user: &UserId, ignored: bool) {
    let step = Duration::from_millis(100);
    let mut waited = Duration::ZERO;
    while client.is_user_ignored(user).await != ignored {
        if waited >= COMES_BACK {
            tracing::warn!(%user, ignored, "a change of the ignore list did not come back");
            return;
        }
        sleep(step).await;
        waited += step;
    }
}
