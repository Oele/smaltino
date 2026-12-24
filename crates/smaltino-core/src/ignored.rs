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

use std::{collections::HashSet, time::Duration};

use matrix_sdk::{
    Client,
    ruma::{
        OwnedUserId, UserId,
        events::{
            AnySyncTimelineEvent,
            ignored_user_list::{IgnoredUser, IgnoredUserListEventContent},
        },
    },
    sleep::sleep,
};

use tokio::sync::watch;

use crate::{App, Callback, Person, Result, Subscription};

/// How long a change of the list waits at most to come back from the server.
const COMES_BACK: Duration = Duration::from_secs(10);

/// The list, as the last sync brought it.
#[derive(Clone, Debug)]
pub(crate) struct Ignored(watch::Sender<(u32, HashSet<OwnedUserId>)>);

impl Default for Ignored {
    fn default() -> Self {
        Self(watch::Sender::new((0, HashSet::new())))
    }
}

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
        let next = people.into_iter().collect();
        self.0.send_if_modified(|(revision, held)| {
            if *held == next {
                return false;
            }
            *held = next;
            *revision = revision.wrapping_add(1);
            true
        });
    }

    fn has(&self, user: &UserId) -> bool {
        self.0.borrow().1.contains(user)
    }

    /// Whether a timeline shows `event`: not when an ignored person sent it, unless it is
    /// a state event.
    pub(crate) fn shows(&self, event: &AnySyncTimelineEvent) -> bool {
        matches!(event, AnySyncTimelineEvent::State(_)) || !self.has(event.sender())
    }
}

impl App {
    /// Ask for pinned previews again on every change of the ignore list, even if the
    /// room's latest message is unchanged. The first call covers changes during setup.
    pub fn subscribe_pin_visibility(&self, on_update: Callback<u32>) -> Subscription {
        let mut changes = self.ignored.0.subscribe();
        let current = changes.borrow_and_update().0;
        on_update(current);
        Subscription::spawn(async move {
            while changes.changed().await.is_ok() {
                let revision = changes.borrow_and_update().0;
                on_update(revision);
            }
        })
    }

    /// The people the user ignores (`m.ignored_user_list`), as this device holds the list:
    /// with the name and picture each one's server gives, where it gives one, in the order
    /// of their names. To be asked again after `set_ignored`, which waits for the change to
    /// come back, so that what is asked then holds it.
    pub async fn ignored_people(&self) -> Result<Vec<Person>> {
        let ignored: Vec<OwnedUserId> = match self
            .client
            .account()
            .account_data::<IgnoredUserListEventContent>()
            .await?
        {
            Some(raw) => match raw.deserialize() {
                Ok(list) => list.ignored_users.into_keys().collect(),
                Err(e) => {
                    tracing::warn!("the list of ignored people could not be read: {e}");
                    Vec::new()
                }
            },
            // Nobody was ever ignored, or this device has just signed in and the first sync
            // has not brought the list yet: the server knows which. (Where it does not say,
            // the page says so, not that there is nobody.)
            None => on_the_server(&self.client)
                .await?
                .ignored_users
                .into_keys()
                .collect(),
        };
        // Their profiles asked all at once; someone whose server says nothing (or cannot be
        // reached) is still listed, by their Matrix ID, to be stopped ignoring.
        let mut people = futures_util::future::join_all(ignored.iter().map(|user| async move {
            match self.find_person(user.as_str()).await {
                Ok(Some(person)) => Person {
                    display_name: person.display_name.map(crate::bidi::cleaned),
                    ..person
                },
                _ => Person {
                    user_id: user.to_string(),
                    display_name: None,
                    avatar_url: None,
                },
            }
        }))
        .await;
        people.sort_by_cached_key(|person| {
            (
                person
                    .display_name
                    .as_deref()
                    .unwrap_or(person.user_id.trim_start_matches('@'))
                    .to_lowercase(),
                person.user_id.clone(),
            )
        });
        Ok(people)
    }
}

/// The list as the server has it now; an empty one where the account has none.
async fn on_the_server(client: &Client) -> Result<IgnoredUserListEventContent> {
    let list = client
        .account()
        .fetch_account_data_static::<IgnoredUserListEventContent>()
        .await?;
    Ok(match list {
        Some(raw) => raw.deserialize().map_err(matrix_sdk::Error::from)?,
        None => IgnoredUserListEventContent::default(),
    })
}

/// Puts `user` on the account's list, or takes them off it. The list is written whole, so
/// it is the server's that is changed: the SDK (`Account::ignore_user`) changes the one this
/// device holds, and a device that had just signed in, or had been away, wrote a list without
/// the people whom another device had ignored.
pub(crate) async fn change(client: &Client, user: &UserId, ignored: bool) -> Result<()> {
    if client.user_id() == Some(user) {
        return Err(matrix_sdk::Error::CantIgnoreLoggedInUser.into());
    }
    let mut list = on_the_server(client).await?;
    let changed = if ignored {
        list.ignored_users
            .insert(user.to_owned(), IgnoredUser::new())
            .is_none()
    } else {
        list.ignored_users.remove(user).is_some()
    };
    if changed {
        client.account().set_account_data(list).await?;
    }
    Ok(())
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
