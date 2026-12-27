//! A ring that goes on after its caller was gone for a moment.
//!
//! A ring is on for as long as whoever called is in the call ([`crate::rings`]), and they are
//! not once their homeserver has ended their membership of it, as it does when it has not heard
//! from their device for a while (the leave it holds for it, MSC4140). They put it back as soon
//! as they get through again; but by then the ring was over at the other end, a missed call for
//! good, and the one who called went on calling somebody whose device was silent (a homeserver
//! that stood still for some ten seconds, 23 December 2026).
//!
//! So whoever called rings once more, for what is left of the ring's time: the same word again,
//! as a new event that references the membership put back. That reaches a device asleep as well,
//! by a push, and Element X, which takes it for a ring like any other; where the first one still
//! rings, the new one takes its place, as any later ring of a room does. For our own apps it
//! says which ring it goes on from ([`GOES_ON_FROM`]): the "Missed call" said of that one is
//! taken back, and the conversation says once what became of the call (`call_items.rs`).
//!
//! Not when somebody answered or declined meanwhile, nor when too little of the ring's time is
//! left to answer in.

use std::{sync::Arc, time::Duration};

use matrix_sdk::{
    Room,
    config::RequestConfig,
    ruma::{OwnedEventId, TransactionId, time::Instant},
    sleep::sleep,
};
use serde_json::{Value, json};
use vermiculatum::{Member, notification};

use crate::{
    Subscription,
    clock::{self, Clock},
    rings::OwnRing,
    rooms::membership_since,
};

/// In the content of a ring: the event of the ring it goes on from (see the top). Ours, for our
/// own apps; no other client goes by it.
const GOES_ON_FROM: &str = "net.oele.smaltino.goes_on_from";

/// How long after our membership was put back it is decided whether to ring again: what came
/// with it from the homeserver (an answer, a decline) is taken in first.
const SETTLE: Duration = Duration::from_millis(500);

/// Less of the ring's time left than this, and it is not worth ringing again.
const LEAST_LEFT_MS: u64 = 5_000;

/// How long after a ring that could not be sent it is tried again.
const TRY_AGAIN_AFTER: Duration = Duration::from_secs(3);

/// How long one try may take.
const ONE_TRY: Duration = Duration::from_secs(10);

/// Whether the ring of the call this device started is to go out again: from the call's start
/// until somebody answered or declined.
#[derive(Default)]
pub(crate) struct RingAgain {
    /// When our membership of the call began, by the homeserver's clock: a later one is one put
    /// back after the homeserver ended the one before (one sent anew keeps its beginning).
    ours_since: Option<u64>,
    /// When to decide, once it was put back.
    decide_at: Option<Instant>,
    /// The ring going out.
    going_out: Option<Subscription>,
}

impl RingAgain {
    /// The call has our membership as `ours` now.
    pub(crate) fn ours(&mut self, ours: &Member) {
        let before = self.ours_since.replace(ours.created_ts);
        if before.is_some_and(|before| ours.created_ts > before) {
            tracing::info!("our membership of the call was ended, and is back");
            self.going_out = None;
            self.decide_at = Some(Instant::now() + SETTLE);
        }
    }

    /// When to [`decide`](Self::decide), if that is to be done.
    pub(crate) fn decides_at(&self) -> Option<Instant> {
        self.decide_at
    }

    /// Rings again, as the member `ours`, where `first`, the ring last sent for this call, has
    /// time left, and nobody has been in the call since it went out.
    pub(crate) async fn decide(
        &mut self,
        room: &Room,
        ours: Option<&Member>,
        first: Option<OwnRing>,
    ) {
        self.decide_at = None;
        let (Some(ours), Some(first)) = (ours, first) else {
            return;
        };
        let clock = clock::of(&room.client());
        // (One sent with the membership put back, after a first try had failed say, is on.)
        if first.sent >= ours.created_ts || left_of(&first, &clock) < LEAST_LEFT_MS {
            return;
        }
        for user in room.joined_user_ids().await.unwrap_or_default() {
            if user != room.own_user_id()
                && membership_since(room, &user, first.sent).await == Some(true)
            {
                tracing::debug!("not ringing again: it was answered");
                return;
            }
        }
        self.going_out = Some(Subscription::spawn(ring_again(
            room.clone(),
            first,
            ours.event_id.clone(),
            clock,
        )));
    }
}

/// How much of the time of `ring` is left, in milliseconds.
fn left_of(ring: &OwnRing, clock: &Clock) -> u64 {
    ring.until.saturating_sub(clock.here())
}

/// Sends `first` again, referencing our membership `membership`, for what is left of its time;
/// tried again for as long as that is worth it.
async fn ring_again(room: Room, first: OwnRing, membership: String, clock: Arc<Clock>) {
    let txn_id = TransactionId::new();
    loop {
        let left = left_of(&first, &clock);
        if left < LEAST_LEFT_MS {
            tracing::debug!("could not ring again in time");
            return;
        }
        // (Its time runs from then on for whoever gets it: by the homeserver's clock.)
        let now = clock.now();
        let content = again(&first.content, &first.event_id, &membership, now, left);
        let sending = async {
            room.send_raw(notification::EVENT_TYPE, content)
                .with_transaction_id(&txn_id)
                .with_request_config(RequestConfig::new().disable_retry())
                .await
        };
        match matrix_sdk::timeout::timeout(sending, ONE_TRY).await {
            Ok(Ok(_)) => {
                tracing::info!(left, "rang again: the homeserver had ended our membership");
                return;
            }
            Ok(Err(e)) => tracing::debug!("could not ring again: {e}"),
            Err(_) => tracing::debug!("could not ring again: no answer in time"),
        }
        sleep(TRY_AGAIN_AFTER).await;
    }
}

/// The event of the ring that one with `content` goes on from, if it does from any.
pub(crate) fn goes_on_from(content: &Value) -> Option<OwnedEventId> {
    OwnedEventId::try_from(content.get(GOES_ON_FROM)?.as_str()?).ok()
}

/// The content of the ring that goes on from `first`, whose content is `content`, sent at `now`
/// for `left` milliseconds as the member with the membership event `membership`.
fn again(content: &Value, first: &OwnedEventId, membership: &str, now: u64, left: u64) -> Value {
    let mut content = content.clone();
    content["sender_ts"] = now.into();
    content["lifetime"] = left.into();
    content["m.relates_to"] = json!({ "rel_type": "m.reference", "event_id": membership });
    content[GOES_ON_FROM] = first.as_str().into();
    content
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::owned_event_id;

    use super::*;

    #[test]
    fn a_ring_again_is_the_first_for_what_is_left_and_names_it() {
        let slot = vermiculatum::Slot::room_call();
        let first = serde_json::to_value(notification::Notification::new(
            &slot,
            notification::Kind::Ring,
            Some("audio".to_owned()),
            "$joined",
            1_000_000,
        ))
        .unwrap();
        assert_eq!(goes_on_from(&first), None);
        let id = owned_event_id!("$ring:example.org");
        let content = again(&first, &id, "$back", 1_030_000, 60_000);
        assert_eq!(goes_on_from(&content), Some(id));
        let ring = notification::Notification::parse(&content).unwrap();
        assert_eq!(ring.kind(), Some(notification::Kind::Ring));
        assert_eq!(ring.membership_event_id(), Some("$back"));
        assert_eq!(ring.expires_ts(1_030_000, 1_030_000), 1_090_000);
        assert_eq!(ring.intent.as_deref(), Some("audio"));
        assert!(ring.mentions.room);
    }
}
