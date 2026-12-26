//! The devices of people this device begins to follow are asked for at once, not when the
//! encryption sync next comes back.
//!
//! The SDK follows the devices of everyone in the user's encrypted rooms. It begins to
//! follow someone when it learns that they are in such a room: from the room list's sync
//! (someone joins or is invited, a room becomes encrypted), or from a room's member list when
//! that is loaded (opening a room, joining one). It then asks for their devices (a
//! `/keys/query`) with the next request of the encryption sync, the connection that carries
//! keys and to-device messages, and that request goes out only when the long poll before it
//! returns: after thirty seconds, unless something for the encryption sync comes first.
//! Mostly something does: with a join, the server tells the encryption sync of those in the
//! room that they now share it with the newcomer (`device_lists.changed`), and the SDK asks
//! right after such an answer. But the join itself comes on the other connection, the room
//! list's, and when the word on the encryption sync is first, the SDK passes it over, for
//! someone it does not follow yet. Then those in a room learned the devices of someone who
//! came in without an invitation half a minute later, in four of four runs on Synapse and two
//! of four on asaroton of `those_in_a_room_know_the_device_of_someone_who_joins_within_seconds`
//! (2026-12-02); after accepting an invitation, the one who joined learned those of the
//! others that late (until `App::learn_devices`), and now and then the inviter the joiner's.
//! Meanwhile a request to verify from them waits (the SDK takes one only from a device it
//! knows; `Verifier::learn_who_asks`), and their messages carry a warning of a device unknown.
//!
//! So after anything that can make the SDK follow someone new, every change to what the SDK
//! keeps of a room (which sync answers and loaded member lists make), the people followed are
//! counted, and when there are more than before, the encryption sync is nudged
//! (`Verifier::nudge`): its long poll returns at once, and the SDK sends what it has queued,
//! the queries among it. The SDK stays the one that sends them, so that none goes out twice.
//! A nudge is a to-device message to this very device, which comes back on the encryption
//! sync and changes no room, so it sets nothing off here; and as the SDK never stops
//! following anyone, the count only grows, so there is at most one nudge each time it does.
//! Changes that come in a burst (the first answers after a sign-in) are counted once.
//!
//! A new device of someone followed already is not this: the server says so on the
//! encryption sync, which asks right after the answer (SDK 0.20, #6753), and nothing waits
//! here. When the lab's Synapse is busy it sometimes does not say so until the long poll
//! has ended, and even that answer leaves it out (three of 24 runs of `announcements`, eight
//! at a time, 2026-12-02; none of 32 on asaroton): the device has nothing to ask for then.

use std::sync::Arc;

use matrix_sdk::Client;
use tokio::sync::broadcast::error::{RecvError, TryRecvError};

use crate::{Subscription, verification::Verifier};

/// How many people the SDK follows the devices of, this user among them; `None` where it
/// cannot say (the stores closed for a pause).
async fn followed(client: &Client) -> Option<usize> {
    client
        .encryption()
        .tracked_users()
        .await
        .ok()
        .map(|users| users.len())
}

/// Nudges the encryption sync whenever the SDK has begun to follow someone new: see the top
/// of this file.
pub(crate) fn ask_at_once(client: &Client, verifier: &Arc<Verifier>) -> Subscription {
    let mut changes = client.room_info_notable_update_receiver();
    let (client, verifier) = (client.clone(), verifier.clone());
    Subscription::spawn(async move {
        let mut before = followed(&client).await.unwrap_or(0);
        loop {
            // (Changes missed for being too many at once are changes too.)
            match changes.recv().await {
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            }
            loop {
                match changes.try_recv() {
                    Ok(_) | Err(TryRecvError::Lagged(_)) => {}
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Closed) => return,
                }
            }
            let Some(now) = followed(&client).await else {
                continue;
            };
            if now > before {
                tracing::debug!(
                    user = ?client.user_id(),
                    followed = now,
                    new = now - before,
                    "nudging the encryption sync to ask for the devices of people newly followed"
                );
                verifier.nudge().await;
            }
            before = now;
        }
    })
}
