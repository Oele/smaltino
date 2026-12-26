//! Who in a call hears and sees nothing of this device: whoever came into it with another identity
//! than the one the user had verified, as their devices get no media key of ours until that is
//! settled (`held.rs`). The apps are to say so, for as long as it is so.
//!
//! The SDK in `vendor/` tells what it kept from whom as vermiculatum handed out the key
//! (`Encryption::held_back_to_devices`), and it is this that counts, not whose identity changed:
//! whoever was in the call before that has our key, and hears and sees us still, until the key is
//! replaced (when somebody leaves the call, comes in, or it is an hour old).
//!
//! Once it is settled the key goes to them from here, at once. Vermiculatum would do so too, but
//! not on hearing that it may: at the next change of who is in the call, or at its next try, up to
//! a minute later. To vermiculatum they have the key, so that it is replaced when they leave.

use std::{
    collections::{BTreeMap, BTreeSet},
    future::pending,
    sync::Arc,
    time::Duration,
};

use futures_util::StreamExt;
use matrix_sdk::{
    Room,
    encryption::{Encryption, HeldBackToDevices},
    ruma::{DeviceId, OwnedUserId, RoomId, UserId},
    sleep::sleep,
};
use tokio::sync::{
    broadcast::{Receiver, error::RecvError},
    watch,
};
use vermiculatum::{
    Member,
    keys::{EVENT_TYPE, STABLE_EVENT_TYPE},
};

use crate::{Person, Subscription, late_keys::InCall};

/// How often it is looked, while a key is kept from somebody, whether it may go to them, beside
/// whenever an identity changes; and how long after a key that did not get there it is sent again.
const LOOK_EVERY: Duration = Duration::from_secs(5);

/// The longest that is, after some that did not get there: longer each time.
const LOOK_AT_LEAST_EVERY: Duration = Duration::from_mins(1);

/// The devices in one call that our key is kept from.
pub(crate) struct Unheard {
    here: watch::Sender<BTreeSet<InCall>>,
    without: watch::Receiver<BTreeSet<InCall>>,
    _follow: Subscription,
}

impl Unheard {
    /// Those in the call of `room`, from before it is joined: each key is held back only once.
    pub(crate) fn of(room: &Room) -> Self {
        let held_back = room.client().encryption().held_back_to_devices();
        let (here, who) = watch::channel(BTreeSet::new());
        let (tell, without) = watch::channel(BTreeSet::new());
        Self {
            here,
            without,
            _follow: Subscription::spawn(follow(room.clone(), held_back, who, tell)),
        }
    }

    /// The other devices in the call are `now` these: to whoever is not in it, no key goes.
    pub(crate) fn members(&self, now: BTreeSet<InCall>) {
        self.here.send_replace(now);
    }

    /// The devices that our key is kept from, once they are others.
    pub(crate) async fn changed(&mut self) -> BTreeSet<InCall> {
        if self.without.changed().await.is_err() {
            return pending().await;
        }
        self.without.borrow_and_update().clone()
    }
}

/// Keeps what is held back from devices in the call of `room`, tells whose identity is why, and
/// sends it to those in the call (`here`) once that is settled.
async fn follow(
    room: Room,
    mut held_back: Receiver<HeldBackToDevices>,
    mut here: watch::Receiver<BTreeSet<InCall>>,
    tell: watch::Sender<BTreeSet<InCall>>,
) {
    let encryption = room.client().encryption();
    let mut kept = BTreeMap::<InCall, Arc<HeldBackToDevices>>::new();
    let mut identities = None;
    let mut look_in = LOOK_EVERY;
    loop {
        if identities.is_none() {
            identities = encryption.user_identities_stream().await.ok().map(Box::pin);
        }
        let news = async {
            match identities.as_mut() {
                Some(news) => news.next().await.is_some(),
                None => pending().await,
            }
        };
        let mut over = false;
        tokio::select! {
            held = held_back.recv() => match held {
                Ok(held) if is_key_in(&held, room.room_id()) => {
                    look_in = LOOK_EVERY;
                    let held = Arc::new(held);
                    for (user, device) in &held.devices {
                        kept.insert((user.to_string(), device.to_string()), held.clone());
                    }
                }
                Ok(_) => continue,
                Err(RecvError::Lagged(missed)) => {
                    tracing::warn!(missed, "a media key for a changed identity is lost: until the next");
                    continue;
                }
                Err(RecvError::Closed) => return,
            },
            changed = here.changed() => if changed.is_err() {
                return;
            },
            // (It ends where the stores are opened anew, after a pause: then a new one.)
            more = news => over = !more,
            () = sleep(look_in), if !kept.is_empty() => {}
        }
        if over {
            identities = None;
            sleep(Duration::from_secs(1)).await;
        }
        let users: BTreeSet<&String> = kept.keys().map(|(user, _)| user).collect();
        let mut settled = BTreeSet::new();
        for user in users {
            if is_settled(&encryption, user).await {
                settled.insert(user.clone());
            }
        }
        // (Said at once, whatever comes of sending it.)
        let without: BTreeSet<_> = (kept.keys())
            .filter(|(user, _)| !settled.contains(user))
            .cloned()
            .collect();
        tell.send_if_modified(|told| {
            let changed = *told != without;
            *told = without;
            changed
        });
        let present = here.borrow_and_update().clone();
        let mut all_there = true;
        for (who, key) in &kept.clone() {
            if settled.contains(&who.0) && present.contains(who) {
                // (Where it is held back again, that is told as before.)
                if send(&encryption, who, key).await {
                    kept.remove(who);
                } else {
                    all_there = false;
                }
            }
        }
        look_in = if all_there {
            LOOK_EVERY
        } else {
            (look_in * 2).min(LOOK_AT_LEAST_EVERY)
        };
    }
}

/// Whether what was `held` back is a media key of a call in `room`.
fn is_key_in(held: &HeldBackToDevices, room: &RoomId) -> bool {
    [EVENT_TYPE, STABLE_EVENT_TYPE].contains(&held.event_type.as_str())
        && matches!(held.content.get_field::<String>("room_id"), Ok(Some(of)) if of == room.as_str())
}

/// Whether nothing is held back from `user` any more: they are verified again, or the verification
/// is withdrawn. (As the SDK decides it.)
async fn is_settled(encryption: &Encryption, user: &str) -> bool {
    let Ok(user) = <&UserId>::try_from(user) else {
        return false;
    };
    match encryption.get_user_identity(user).await {
        Ok(Some(identity)) => {
            !(identity.has_verification_violation() && identity.has_pin_violation())
        }
        Ok(None) => true,
        Err(_) => false,
    }
}

/// Sends a `key` that was held back to one device; whether it is on its way.
async fn send(encryption: &Encryption, (user, device): &InCall, key: &HeldBackToDevices) -> bool {
    let Ok(user) = <&UserId>::try_from(user.as_str()) else {
        return false;
    };
    let device_id = <&DeviceId>::from(device.as_str());
    let Ok(Some(device)) = encryption.get_device(user, device_id).await else {
        return false;
    };
    let sent = encryption
        .encrypt_and_send_raw_to_device(
            vec![&device],
            &key.event_type,
            key.content.clone(),
            key.share_strategy.clone(),
        )
        .await;
    match sent {
        Ok(failures) if failures.is_empty() => {
            tracing::info!(%user, %device_id, "our media key goes to them, as their identity is settled");
            true
        }
        Ok(_) => false,
        Err(e) => {
            tracing::info!(%user, %device_id, "our media key did not go to them: {e}");
            false
        }
    }
}

/// Whoever of the `members` of a call our key is kept from, longest in it first: `without` are the
/// devices it is kept from, and it is said of nobody who has another in the call that has the key.
pub(crate) fn who<'a>(members: &'a [Member], without: &BTreeSet<InCall>) -> Vec<&'a str> {
    let goes_without = |m: &Member| without.contains(&(m.user_id.clone(), m.device_id.clone()));
    let mut who = Vec::new();
    for member in members {
        let user = member.user_id.as_str();
        if !who.contains(&user)
            && (members.iter())
                .filter(|other| other.user_id == user)
                .all(goes_without)
        {
            who.push(user);
        }
    }
    who
}

/// The same, as `room` knows them.
pub(crate) async fn people(
    room: &Room,
    members: &[Member],
    without: &BTreeSet<InCall>,
) -> Vec<Person> {
    let mut people = Vec::new();
    for user in who(members, without) {
        if let Ok(user) = OwnedUserId::try_from(user) {
            people.push(Person::in_room(room, &user).await);
        }
    }
    people
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use vermiculatum::{Format, Member};

    use super::who;

    fn member(user: &str, device: &str) -> Member {
        Member {
            event_id: format!("${user}{device}"),
            user_id: user.to_owned(),
            device_id: device.to_owned(),
            member_id: format!("{user}:{device}"),
            created_ts: 0,
            expires_ts: u64::MAX,
            transports: Vec::new(),
            format: Format::RoomState,
            event_type: "org.matrix.msc3401.call.member",
        }
    }

    /// Named are those in the call none of whose devices there has the key, once each and in the
    /// order of the list; not who has it on another device, nor who is not in the call (any more).
    #[test]
    fn named_is_who_has_the_key_on_no_device_in_the_call() {
        let without = |devices: &[(&str, &str)]| -> BTreeSet<_> {
            (devices.iter())
                .map(|(user, device)| ((*user).to_owned(), (*device).to_owned()))
                .collect()
        };
        let members = [
            member("@me:x", "A"),
            member("@ugo:x", "B"),
            member("@eli:x", "C"),
            member("@ugo:x", "D"),
        ];
        assert_eq!(who(&members, &without(&[])), Vec::<&str>::new());
        assert_eq!(
            who(&members, &without(&[("@ugo:x", "B")])),
            Vec::<&str>::new()
        );
        let both = without(&[("@eli:x", "C"), ("@ugo:x", "B"), ("@ugo:x", "D")]);
        assert_eq!(who(&members, &both), ["@ugo:x", "@eli:x"]);
        assert_eq!(who(&members[..2], &both), ["@ugo:x"]);
        assert_eq!(who(&members[..1], &both), Vec::<&str>::new());
    }
}
