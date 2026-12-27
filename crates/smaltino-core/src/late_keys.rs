//! Keys that have not come yet, for what is there already: a message, or what somebody in a call
//! says. They travel by themselves, with the encryption sync, and when the server did not wake
//! that sync for them (`nudges.rs`) the message stays unreadable, and the call silent, for up to
//! half a minute. So the sync is nudged for them, [`ASK_AFTER`] says when.
//!
//! Twice at most each time, since there are keys that never come: the other app did not send one,
//! or sent it to devices it trusts alone. Those are told by nothing. So for a message only one
//! that was just sent counts, and not the history of a room, one with the same key as another
//! before it does not count again, and after nudges that brought nothing it is left alone for a
//! while, longer each time ([`IN_VAIN`]). In a call it is once for everybody who joins it.

use std::{
    collections::{BTreeSet, VecDeque},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use matrix_sdk::{
    Client,
    deserialized_responses::{TimelineEvent, TimelineEventKind},
    ruma::{OwnedEventId, OwnedRoomId},
    sleep::sleep,
    sync::RoomUpdates,
};
use tokio::sync::broadcast::error::RecvError;

use crate::{
    Subscription,
    clock::{self, Clock},
    nudges::Nudges,
};

/// When the sync is nudged for a key: this long after what it is for has come, and as long after
/// that. A key comes within a second of it as a rule.
const ASK_AFTER: [Duration; 2] = [Duration::from_secs(3); 2];

/// How long ago a message may have been sent, for its key to be on its way still.
const JUST_SENT: Duration = Duration::from_mins(1);

/// How long no message has the sync nudged after nudges that brought no key; after the next that
/// did not either twice as long, and so on, up to the second of the two.
const IN_VAIN: [Duration; 2] = [Duration::from_secs(30), Duration::from_mins(16)];

/// How many keys that were nudged for are remembered.
const REMEMBERED: usize = 200;

/// The messages that came just now and cannot be read for want of a key, by room.
type Unread = Vec<(OwnedRoomId, OwnedEventId)>;

/// Nudges for the keys to messages that sync brings before them, for as long as the subscription
/// is kept.
pub(crate) fn of_messages(client: &Client, nudges: &Arc<Nudges>) -> Subscription {
    let mut updates = client.subscribe_to_all_room_updates();
    let (client, nudges, clock) = (client.clone(), nudges.clone(), clock::of(client));
    Subscription::spawn(async move {
        let mut asked = VecDeque::new();
        let mut rest = Duration::ZERO;
        loop {
            let unread = match updates.recv().await {
                Ok(updates) => unread_in(&updates, &mut asked, &clock),
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => return,
            };
            if unread.is_empty() {
                continue;
            }
            let is_read = || all_read(&client, &unread);
            nudges.until(ASK_AFTER, is_read).await;
            // (A key that the last nudge brings is there in a moment.)
            sleep(ASK_AFTER[0]).await;
            if is_read().await {
                rest = Duration::ZERO;
            } else {
                rest = (rest * 2).clamp(IN_VAIN[0], IN_VAIN[1]);
                sleep(rest).await;
                // What came meanwhile is not looked at any more.
                updates = updates.resubscribe();
            }
        }
    })
}

/// The messages in `updates` that were sent just now and cannot be read yet, but for those with a
/// key that was nudged for before: those keys are in `asked`, and these join them.
fn unread_in(updates: &RoomUpdates, asked: &mut VecDeque<String>, clock: &Clock) -> Unread {
    let mut unread = Vec::new();
    for (room, update) in &updates.joined {
        for event in &update.timeline.events {
            let Some(key) = lacks(event, clock) else {
                continue;
            };
            if let Some(id) = event.event_id()
                && !asked.contains(key)
            {
                asked.push_back(key.clone());
                if asked.len() > REMEMBERED {
                    asked.pop_front();
                }
                unread.push((room.clone(), id.to_owned()));
            }
        }
    }
    unread
}

/// The key that `event` lacks, where it was sent just now and its key may be on its way.
fn lacks<'a>(event: &'a TimelineEvent, clock: &Clock) -> Option<&'a String> {
    let TimelineEventKind::UnableToDecrypt { utd_info, .. } = &event.kind else {
        return None;
    };
    let sent: u64 = event.timestamp_raw()?.0.into();
    let ago = clock.by(event.raw()).now().saturating_sub(sent);
    let is_new = u128::from(ago) < JUST_SENT.as_millis();
    (is_new && utd_info.reason.is_missing_room_key())
        .then_some(utd_info.session_id.as_ref())
        .flatten()
}

/// Whether all of `unread` can be read by now.
async fn all_read(client: &Client, unread: &Unread) -> bool {
    for (room, event) in unread {
        let Some(room) = client.get_room(room) else {
            continue;
        };
        let Ok((cache, _handles)) = crate::rooms::event_cache(&room).await else {
            continue;
        };
        if let Ok(Some(event)) = cache.find_event(event).await
            && event.kind.is_utd()
        {
            return false;
        }
    }
    true
}

/// A device in a call: its user, and its own ID.
pub(crate) type InCall = (String, String);

/// Who is in a call, and whose media key has come.
#[derive(Default)]
struct Keys {
    /// The other devices in the call.
    here: BTreeSet<InCall>,
    /// The devices whose key has come, which it can before they are seen to be in the call.
    come: BTreeSet<InCall>,
}

impl Keys {
    /// The other devices in the call are `now` these. Whether a key is to be waited for: one of
    /// them is new, and its key has not come.
    fn now(&mut self, now: BTreeSet<InCall>) -> bool {
        let here = std::mem::replace(&mut self.here, now);
        // (Whoever has left makes a new key when they come back.)
        let gone = here.difference(&self.here);
        for who in gone {
            self.come.remove(who);
        }
        self.here
            .difference(&here)
            .any(|who| !self.come.contains(who))
    }

    fn all_there(&self) -> bool {
        self.here.is_subset(&self.come)
    }
}

/// Nudges for the media keys of those in one call.
pub(crate) struct OfACall {
    nudges: Arc<Nudges>,
    keys: Arc<Mutex<Keys>>,
    asking: Option<Subscription>,
}

impl OfACall {
    pub(crate) fn new(nudges: &Arc<Nudges>) -> Self {
        Self {
            nudges: nudges.clone(),
            keys: Arc::default(),
            asking: None,
        }
    }

    /// The other devices in the call are `now` these. Where one of them is new and its key has
    /// not come, the sync is nudged for it.
    pub(crate) fn members(&mut self, now: BTreeSet<InCall>) {
        if !held(&self.keys).now(now) {
            return;
        }
        let (nudges, keys) = (self.nudges.clone(), self.keys.clone());
        self.asking = Some(Subscription::spawn(async move {
            let all_there = || std::future::ready(held(&keys).all_there());
            nudges.until(ASK_AFTER, all_there).await;
        }));
    }

    /// The media key of `who` has come.
    pub(crate) fn came(&self, who: InCall) {
        held(&self.keys).come.insert(who);
    }
}

fn held(keys: &Mutex<Keys>) -> MutexGuard<'_, Keys> {
    keys.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, VecDeque};

    use matrix_sdk::{
        deserialized_responses::{TimelineEvent, UnableToDecryptInfo, UnableToDecryptReason},
        ruma::{MilliSecondsSinceUnixEpoch, RoomId, events::AnySyncTimelineEvent, serde::Raw},
        sync::{JoinedRoomUpdate, RoomUpdates},
    };
    use serde_json::json;

    use super::{Clock, InCall, Keys, unread_in};

    /// An answer of the sync with messages that cannot be read: how many seconds ago each was
    /// sent, and with which key.
    fn brings(messages: &[(u64, &str)], reason: &UnableToDecryptReason) -> RoomUpdates {
        let now: u64 = MilliSecondsSinceUnixEpoch::now().0.into();
        let mut room = JoinedRoomUpdate::default();
        for (n, (ago, key)) in messages.iter().enumerate() {
            let event = json!({
                "type": "m.room.encrypted", "event_id": format!("$message{n}"),
                "sender": "@ada:example.org", "origin_server_ts": now - ago * 1000,
                "content": {},
            });
            let event = serde_json::from_value::<Raw<AnySyncTimelineEvent>>(event).unwrap();
            let lacks = UnableToDecryptInfo {
                session_id: Some((*key).to_owned()),
                reason: reason.clone(),
            };
            room.timeline
                .events
                .push(TimelineEvent::from_utd(event, lacks));
        }
        let mut updates = RoomUpdates::default();
        let id = <&RoomId>::try_from("!studio:example.org").unwrap();
        updates.joined.insert(id.to_owned(), room);
        updates
    }

    #[test]
    fn a_key_is_nudged_for_by_the_age_the_homeserver_gives() {
        // By this device's clock alone, a message of this moment was an old one where that is a
        // minute ahead, and one of a minute ago a new one where it is a minute behind.
        let now: u64 = MilliSecondsSinceUnixEpoch::now().0.into();
        for (said, age, nudged) in [(now - 60_000, 50, true), (now + 60_000, 60_000, false)] {
            let event = json!({
                "type": "m.room.encrypted", "event_id": "$message", "sender": "@ada:example.org",
                "origin_server_ts": said - age, "content": {}, "unsigned": { "age": age },
            });
            let event = serde_json::from_value::<Raw<AnySyncTimelineEvent>>(event).unwrap();
            let lacks = UnableToDecryptInfo {
                session_id: Some("key".to_owned()),
                reason: UnableToDecryptReason::MissingMegolmSession {
                    withheld_code: None,
                },
            };
            let lacks = TimelineEvent::from_utd(event, lacks);
            assert_eq!(super::lacks(&lacks, &Clock::default()).is_some(), nudged);
        }
    }

    #[test]
    fn a_key_is_nudged_for_once_and_not_for_old_messages() {
        let missing = UnableToDecryptReason::MissingMegolmSession {
            withheld_code: None,
        };
        let (mut asked, clock) = (VecDeque::new(), Clock::default());
        let old: Vec<_> = (0..500).map(|n| (3600 + n, "old")).collect();
        assert_eq!(unread_in(&brings(&old, &missing), &mut asked, &clock), []);
        let new = brings(
            &[(2, "one"), (1, "one"), (0, "two"), (3600, "old")],
            &missing,
        );
        assert_eq!(
            unread_in(&new, &mut asked, &clock).len(),
            2,
            "one for each key"
        );
        assert_eq!(unread_in(&new, &mut asked, &clock), [], "asked for before");
        // Nor for one that will not come.
        let refused = UnableToDecryptReason::MegolmDecryptionFailure;
        assert_eq!(
            unread_in(&brings(&[(0, "three")], &refused), &mut asked, &clock),
            []
        );
    }

    fn in_call(devices: &[&str]) -> BTreeSet<InCall> {
        let who = |device: &&str| ("@ada:example.org".to_owned(), (*device).to_owned());
        devices.iter().map(who).collect()
    }

    #[test]
    fn a_media_key_is_waited_for_once_for_who_joins() {
        let mut keys = Keys::default();
        let key_of = |keys: &mut Keys, device| keys.come.extend(in_call(&[device]));
        assert!(!keys.now(in_call(&[])));
        // Two are there; the key of one of them was first.
        key_of(&mut keys, "LAPTOP");
        assert!(!keys.now(in_call(&["LAPTOP"])));
        assert!(keys.all_there());
        assert!(keys.now(in_call(&["LAPTOP", "PHONE"])));
        assert!(!keys.all_there());
        assert!(
            !keys.now(in_call(&["LAPTOP", "PHONE"])),
            "waited for already"
        );
        key_of(&mut keys, "PHONE");
        assert!(keys.all_there());
        // Whoever comes back has a new one.
        assert!(!keys.now(in_call(&["LAPTOP"])));
        assert!(keys.now(in_call(&["LAPTOP", "PHONE"])));
    }
}
