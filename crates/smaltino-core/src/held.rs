//! Nothing goes out to a conversation while somebody in it whom the user had verified has
//! another identity since (`identities.rs`): not until the user has verified them again, or
//! withdrawn the verification (chosen on 26 December 2026; before, it was said over the box and
//! sending went on). Whoever verified somebody did so to be sure that what they write goes to
//! them alone, and a new identity is just what somebody else who reads along would have.
//!
//! Not for somebody the user never verified, not where theirs is the identity that was verified
//! and the user has another one since, and not in a room without encryption, which promises
//! nothing about who reads it.
//!
//! It is kept in two places:
//!
//! - **In the SDK in `vendor/`, for whatever is sent in an encrypted room** (its README says what
//!   and why): each event as it is about to be encrypted, once the keys of the members are up to
//!   date, reactions with them, and each file before it is sent up. So there is no way around it,
//!   whoever sends and from where. What verifies them again goes, as it goes by messages in that
//!   same room; so does leaving a call and declining one. The send queue keeps what is refused, in
//!   its place, and the messages behind it.
//!   And what goes encrypted straight to devices leaves out those of whoever has the other
//!   identity: the media key of a call, which vermiculatum hands to every device in it. So a call
//!   that is going on goes on, and whoever comes into it with the new identity hears and sees
//!   nothing of this device until it is settled, and then at once; the call's screen says so
//!   (`call_unheard.rs`).
//! - **Here, at the calls that send**, which are refused before anything is queued
//!   ([`Error::IdentityChanged`]): the box keeps its words, and whoever sent from elsewhere (an
//!   answer in a notification, Siri, a message shared or forwarded) is told why. And for what is
//!   no message of the room: a call, which is not joined ([`Error::CallNotBegun`]), and a place
//!   that is shared as it changes.
//!
//! What waited in the queue, and the latest place, goes out once it is settled ([`Held`]),
//! wherever that was done. Deleting a message, taking back a reaction (which is a deletion too),
//! saying what is read, and the room's own state (its name, who is in it) go on as before.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use futures_util::StreamExt;
use matrix_sdk::{
    Client, Room,
    ruma::{OwnedRoomId, RoomId},
    sleep::sleep,
};
use matrix_sdk_crypto::{OlmError, SessionRecipientCollectionError};
use tokio::sync::{Notify, broadcast::error::RecvError};

use crate::{Error, Person, Place, Result, Subscription, pause::Pausing};

/// How often it is looked at whether something that waits may go, beside whenever an identity
/// changes: the one it waits for can also leave the room.
const LOOK_EVERY: Duration = Duration::from_secs(30);

/// Refuses to send in `room` where somebody's changed identity holds that back, as far as this
/// device knows; it names them (the first, as the apps ask about one after the other).
pub(crate) async fn refuse_where_held(room: &Room) -> Result<()> {
    match room.members_with_changed_identities().await?.first() {
        None => Ok(()),
        Some(user) => {
            let person = Person::in_room(room, user).await;
            let name = person.display_name.unwrap_or(person.user_id);
            Err(Error::IdentityChanged(name))
        }
    }
}

/// As [`refuse_where_held`], for what may be the first this device does after a while: an answer
/// from a notification, a call taken from the lock screen. The server is asked first.
pub(crate) async fn ask_and_refuse_where_held(room: &Room) -> Result<()> {
    room.ask_for_the_keys_of_verified_members().await?;
    refuse_where_held(room).await
}

/// The same refusal, of a call that is not begun: it has words of its own
/// ([`Error::CallNotBegun`]), as nothing ended and it is no message that was not sent.
pub(crate) fn not_begun(refused: Error) -> Error {
    match refused {
        Error::IdentityChanged(name) => Error::CallNotBegun(name),
        other => other,
    }
}

/// Whether the SDK refused to send for somebody's changed identity.
pub(crate) fn held_back(error: &matrix_sdk::Error) -> bool {
    matches!(error, matrix_sdk::Error::OlmError(error)
    if matches!(**error, OlmError::SessionRecipientCollectionError(
        SessionRecipientCollectionError::VerifiedUserChangedIdentity(_)
    )))
}

/// What to say of an `error` of the SDK's in sending something in `room`: who it is that has
/// another identity, where that is why.
pub(crate) async fn told(room: &Room, error: matrix_sdk::Error) -> Error {
    if held_back(&error)
        && let Err(refused) = refuse_where_held(room).await
    {
        return refused;
    }
    error.into()
}

/// What waits, and the task that sends it once it may go.
#[derive(Debug)]
pub(crate) struct Held {
    waiting: Arc<Waiting>,
    _let_go: Subscription,
}

impl Held {
    pub(crate) fn watch(client: &Client, pausing: &Arc<Pausing>) -> Self {
        let waiting = Arc::new(Waiting::default());
        let let_go = Subscription::spawn(follow(client.clone(), waiting.clone(), pausing.clone()));
        Self {
            waiting,
            _let_go: let_go,
        }
    }

    /// `place` was not sent in `room` and waits, in the stead of the one before it.
    pub(crate) fn hold_place(&self, room: &RoomId, place: Place) {
        self.waiting.hold(room.to_owned(), Some(place));
    }

    /// A share of the user's place in `room` is over: the place that waits does not go.
    pub(crate) fn forget_place(&self, room: &RoomId) {
        if let Some(place) = self.waiting.rooms().get_mut(room) {
            *place = None;
        }
    }
}

/// What waits, in the rooms where something does.
#[derive(Debug, Default)]
struct Waiting {
    /// The rooms where a message waits in the queue or a place was not sent, with the latest such
    /// place.
    rooms: Mutex<HashMap<OwnedRoomId, Option<Place>>>,
    /// Told when a room comes in.
    came: Notify,
}

impl Waiting {
    /// Something in `room` waits: a message in its queue, or `place`, in the stead of the one
    /// before it.
    fn hold(&self, room: OwnedRoomId, place: Option<Place>) {
        let mut rooms = self.rooms();
        let held = rooms.entry(room).or_default();
        *held = place.or(*held);
        drop(rooms);
        self.came.notify_one();
    }

    fn rooms(&self) -> std::sync::MutexGuard<'_, HashMap<OwnedRoomId, Option<Place>>> {
        self.rooms.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Lets go what waits in the rooms where nothing holds it back any more.
    async fn let_go(&self, client: &Client) {
        let waiting: Vec<_> = self.rooms().keys().cloned().collect();
        for id in waiting {
            let Some(room) = client.get_room(&id) else {
                self.rooms().remove(&id);
                continue;
            };
            match room.members_with_changed_identities().await {
                Ok(changed) if changed.is_empty() => {
                    let place = self.rooms().remove(&id).flatten();
                    tracing::info!(room = %id, "what waited for a changed identity goes out");
                    room.send_queue().set_enabled(true);
                    if let Some(place) = place
                        && let Err(e) = room.send_location_beacon(place.geo_uri()).await
                    {
                        tracing::info!(room = %id, "the place that waited was not sent: {e}");
                    }
                }
                Ok(_) => {}
                Err(e) => tracing::warn!(room = %id, "whether it may go is not known: {e}"),
            }
        }
    }
}

/// Notes the rooms whose queue stopped for a changed identity, and starts it again once that is
/// settled, until the client goes.
async fn follow(client: Client, waiting: Arc<Waiting>, pausing: Arc<Pausing>) {
    let mut failures = client.send_queue().subscribe_errors();
    let mut identities = None;
    loop {
        if identities.is_none() {
            // (It ends where the stores are opened anew, after a pause: then a new one.)
            identities = client
                .encryption()
                .user_identities_stream()
                .await
                .ok()
                .map(Box::pin);
        }
        // (Also where there is no news of identities, to ask for it again.)
        let looking = identities.is_none() || !waiting.rooms().is_empty();
        let news = async {
            match identities.as_mut() {
                Some(news) => news.next().await.is_some(),
                None => std::future::pending().await,
            }
        };
        let mut over = false;
        tokio::select! {
            failure = failures.recv() => match failure {
                Ok(failure) if held_back(&failure.error) => {
                    waiting.hold(failure.room_id, None);
                    continue;
                }
                Ok(_) | Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => break,
            },
            more = news => over = !more,
            () = waiting.came.notified() => {}
            () = sleep(LOOK_EVERY), if looking => {}
        }
        if over {
            identities = None;
            sleep(Duration::from_secs(1)).await;
        }
        pausing.over().await;
        waiting.let_go(&client).await;
    }
}
