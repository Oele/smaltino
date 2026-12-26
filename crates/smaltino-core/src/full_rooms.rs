//! Which rooms the sync delivers in full.

use std::{collections::VecDeque, sync::Arc, time::Duration};

use matrix_sdk::{
    ruma::{OwnedRoomId, RoomId, time::Instant},
    sleep::sleep,
};
use matrix_sdk_ui::{room_list_service::RoomListService, sync_service::SyncService};

use crate::Subscription;

/// How many of the rooms read before the one open now are still delivered in full: the
/// ones read last (see [`FullRooms`]).
const READ_BEFORE_KEPT: usize = 3;

/// For how long a room is still delivered in full after another took its place for
/// reading (see [`FullRooms`]).
const READ_BEFORE_FOR: Duration = Duration::from_mins(10);

/// The rooms of which the sync connection delivers every event: the room on screen, the
/// rooms read last before it, for a while, the room in which a verification with another
/// person is going on or has been asked for by somebody whose device is not known here yet,
/// the room of a call this device is in, and a room in which the user is being rung.
///
/// Of any other room the room list asks for the latest event alone. When two arrive
/// between one answer and the next, the first is never delivered, and the answer says
/// "limited". That is no loss for a list of rooms. A verification is a conversation of
/// nine messages, of which several come in pairs (the other's MAC and their `done`): a
/// device that is not looking at the room loses one and waits for it for good. A limited
/// answer also makes the SDK fetch the room's members anew at the next send and start a
/// new room key, and the message after that can arrive before its key (see
/// `Verifier::read_late`). And a request that waits for the keys of who asks
/// (`Verifier::learn_who_asks`) can be called off meanwhile: that is not to be lost behind
/// what was said after it, or the user is asked to verify by somebody who no longer does.
///
/// A call is a conversation of that kind too, in a room that need not be open: who joins
/// it in sticky events (MSC4354, the reference client's way), which came in the timeline
/// only until the room list asked for the sticky events extension too (2026-12-01); a
/// membership sent again for someone who joined after it went out, since only the devices
/// in the room then had its key; the answer that a ring was declined (MSC4310).
/// Someone who joins a call in a conversation of two rings the other, and the other's call
/// sends its membership again for them at the same moment: the two came in one answer, the
/// membership was dropped, and the call looked empty to the one who joined until the
/// membership was renewed, up to an hour on (lab test, 2026-12-01). While a ring is on,
/// its room is delivered in full as well: a decline on another device of the user's is
/// what stops it here, and dropped beside what came after it, the ring went on until the
/// caller gave up, and was then a missed call. Who is already in a call that is answered
/// needs none of this: the call asks for the sticky events the room has when it is joined,
/// with a request of its own, and memberships in room state come with every answer
/// (`required_state`).
///
/// For a room that is not on screen a limited answer costs what it would show: the SDK's
/// event cache takes "limited" for a gap between what it holds and what came, and lets go
/// of all it holds of the room but the newest part, which is then the one event the list
/// asked for. The conversation, opened again, is blank but for that event, and gets the
/// rest back only as far as it is paged back from the server. (The room on screen keeps
/// what it holds, and has the gap filled from the server, as far as a few pages go: our
/// copy of the SDK, `vendor/README.md`, "a room that is open keeps what it holds through a
/// limited answer".)
///
/// So it did for a conversation the user went back to. When another room takes the place
/// for reading (another conversation opened, on its own or beside the list), the room that
/// had it is still delivered in full for ten minutes ([`READ_BEFORE_FOR`]), and so are at
/// most three such rooms ([`READ_BEFORE_KEPT`]), the ones read last. As a room of the list
/// alone, messages that came to it close together came in one answer (asaroton's way),
/// limited to the newest, and back in the conversation the user saw that one alone until
/// they scrolled up (2026-12-02). Paging back to the user's read receipt (`unread_gaps.rs`)
/// fills such a gap, but not where the newest is their own, or was read elsewhere.
/// Going back is mostly within minutes (an answer written elsewhere, a message forwarded,
/// something looked up) and to one of the last few rooms: three, so that going through a
/// few rooms one after another still finds the one before them. Ten minutes is well beyond
/// such a detour; after that the user has moved on, and the room is one of the list again.
/// That way no more than four rooms read are asked for at once, each a few hundred bytes of
/// every request, and what one costs beyond a room of the list is the events of an answer
/// before its newest, which are few but in a burst.
///
/// The SDK forgets the rooms asked for when the sync's session expires: when the server no
/// longer knows where it stood (it was restarted, or the connection was idle too long), and
/// when a resume begins the sync anew (`pause.rs`). Without them, a conversation opened
/// again from a notification after a night away, or left open through a restart of the
/// server, was a room of the list only, and went blank at its first message (seen on iOS,
/// 2026-11-23). Our copy of the SDK keeps them through an expiry, so that the new session
/// asks for them from its first request on: it begins such a session anew at once, without
/// a change of the sync's state, before anything here could ask again (vendor/README.md).
/// They are still asked for again whenever the sync stops or starts, and whenever a room is
/// opened, the same one too ([`FullRooms::keep_through_expiries`]).
pub(crate) struct FullRooms {
    service: Arc<RoomListService>,
    /// Held until the SDK has been told, so that of two changes at once the later one is
    /// the one that holds: a ring that is answered goes as the call it was for begins.
    wanted: tokio::sync::Mutex<Wanted>,
    /// Told when a room left the place for reading to another, for
    /// [`FullRooms::let_go_in_time`].
    left: tokio::sync::Notify,
}

#[derive(Default)]
struct Wanted {
    open: Option<OwnedRoomId>,
    /// The rooms that were open for reading before `open`, the latest first, each with the
    /// moment it is let go of: the latest also lasts longest.
    read_before: VecDeque<(OwnedRoomId, Instant)>,
    verifying: Option<OwnedRoomId>,
    /// The rooms held by a [`HeldRoom`], once for each: those of the calls this device is
    /// in, and of the requests to verify that wait.
    held: Vec<OwnedRoomId>,
    /// The rooms in which the user is being rung.
    rung: Vec<OwnedRoomId>,
}

impl Wanted {
    /// `room` takes the place for reading at `now`, and the room that had it is among those
    /// read before. Whether it had another.
    fn open(&mut self, room: &RoomId, now: Instant) -> bool {
        self.read_before.retain(|(before, _)| before != room);
        match self.open.replace(room.to_owned()) {
            Some(was) if was != room => {
                self.read_before.push_front((was, now + READ_BEFORE_FOR));
                self.read_before.truncate(READ_BEFORE_KEPT);
                true
            }
            _ => false,
        }
    }

    /// Lets go of the rooms read before whose time is up at `now`. Whether there were any,
    /// and when the time of the next one is up.
    fn let_go(&mut self, now: Instant) -> (bool, Option<Instant>) {
        let held = self.read_before.len();
        self.read_before.retain(|(_, until)| *until > now);
        let next = self.read_before.back().map(|(_, until)| *until);
        (self.read_before.len() < held, next)
    }
}

/// What keeps a room delivered in full until it is dropped: a call of this device in it, or a
/// request to verify in it that waits.
pub(crate) struct HeldRoom {
    full_rooms: Arc<FullRooms>,
    room: OwnedRoomId,
}

impl HeldRoom {
    pub(crate) fn id(&self) -> &RoomId {
        &self.room
    }
}

impl Drop for HeldRoom {
    fn drop(&mut self) {
        // (Dropped in a task, also when that is cut short. Where it is not, as when the last to
        // hold the app lets go of it, nothing is delivered any more.)
        #[cfg(not(target_family = "wasm"))]
        if tokio::runtime::Handle::try_current().is_err() {
            return;
        }
        let (full_rooms, room) = (self.full_rooms.clone(), self.room.clone());
        matrix_sdk::executor::spawn(async move {
            full_rooms
                .change(|wanted| {
                    if let Some(at) = wanted.held.iter().position(|held| *held == room) {
                        wanted.held.remove(at);
                    }
                })
                .await;
        });
    }
}

impl FullRooms {
    pub(crate) fn new(service: Arc<RoomListService>) -> Self {
        Self {
            service,
            wanted: tokio::sync::Mutex::default(),
            left: tokio::sync::Notify::new(),
        }
    }

    /// The room that is opened for reading takes the place of the one that was, which is
    /// still delivered in full for a while (see above).
    pub(crate) async fn open(&self, room: &RoomId) {
        if self
            .change(|wanted| wanted.open(room, Instant::now()))
            .await
        {
            self.left.notify_one();
        }
    }

    /// The room a verification goes on in, or `None` when it is over.
    pub(crate) async fn verifying(&self, room: Option<&RoomId>) {
        self.change(|wanted| wanted.verifying = room.map(ToOwned::to_owned))
            .await;
    }

    /// `room` is delivered in full from now on, until what this returns is dropped.
    pub(crate) async fn hold(self: &Arc<Self>, room: &RoomId) -> HeldRoom {
        self.change(|wanted| wanted.held.push(room.to_owned()))
            .await;
        HeldRoom {
            full_rooms: self.clone(),
            room: room.to_owned(),
        }
    }

    /// The rooms in which the user is being rung now, in place of those before.
    pub(crate) async fn rung(&self, rooms: Vec<OwnedRoomId>) {
        let mut wanted = self.wanted.lock().await;
        if wanted.rung != rooms {
            wanted.rung = rooms;
            self.ask(&wanted).await;
        }
    }

    /// Asks for the rooms wanted once more: what an expired session forgot is asked for
    /// again, and what it did not forget stays as it is.
    pub(crate) async fn renew(&self) {
        self.change(|_| {}).await;
    }

    /// Has the rooms asked for again whenever the sync changes state: it stops (also to
    /// go offline), and it starts. (An expired session changes nothing of the state: the
    /// SDK keeps the rooms through it, above.)
    pub(crate) fn keep_through_expiries(self: &Arc<Self>, sync: &SyncService) -> Subscription {
        let mut states = sync.state();
        let full_rooms = self.clone();
        Subscription::spawn(async move {
            // (Asked for while it is stopped, they go with its first request.)
            while states.next().await.is_some() {
                full_rooms.renew().await;
            }
        })
    }

    /// Lets go of each room read before when its time is up ([`READ_BEFORE_FOR`]).
    pub(crate) fn let_go_in_time(self: &Arc<Self>) -> Subscription {
        let full_rooms = self.clone();
        Subscription::spawn(async move {
            loop {
                let next = {
                    let mut wanted = full_rooms.wanted.lock().await;
                    let (let_go, next) = wanted.let_go(Instant::now());
                    if let_go {
                        full_rooms.ask(&wanted).await;
                    }
                    next
                };
                // (The time of a room put among them while this sleeps is up after theirs.)
                match next {
                    Some(at) => sleep(at.saturating_duration_since(Instant::now())).await,
                    None => full_rooms.left.notified().await,
                }
            }
        })
    }

    /// Asks the sync for the rooms wanted after `change`. Also when nothing changed: the
    /// SDK changes nothing then, and does not restart the request that is waiting, unless
    /// it had forgotten them (see above).
    async fn change<T>(&self, change: impl FnOnce(&mut Wanted) -> T) -> T {
        let mut wanted = self.wanted.lock().await;
        let changed = change(&mut wanted);
        self.ask(&wanted).await;
        changed
    }

    async fn ask(&self, wanted: &Wanted) {
        let mut rooms: Vec<&RoomId> = [&wanted.open, &wanted.verifying]
            .into_iter()
            .flatten()
            .chain(wanted.read_before.iter().map(|(room, _)| room))
            .chain(&wanted.held)
            .chain(&wanted.rung)
            .map(|room| &**room)
            .collect();
        rooms.sort_unstable();
        rooms.dedup();
        self.service.set_room_subscriptions(&rooms).await;
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::owned_room_id;

    use super::*;

    fn read_before(wanted: &Wanted) -> Vec<&str> {
        wanted
            .read_before
            .iter()
            .map(|(room, _)| room.as_str())
            .collect()
    }

    #[test]
    fn the_rooms_read_last_are_kept_for_a_while() {
        let rooms: Vec<OwnedRoomId> = ["!a:x", "!b:x", "!c:x", "!d:x", "!e:x"]
            .into_iter()
            .map(|room| room.try_into().unwrap())
            .collect();
        let start = Instant::now();
        let minute = Duration::from_secs(60);
        let mut wanted = Wanted::default();

        // The first room opened takes no other's place; the same one opened again neither.
        assert!(!wanted.open(&rooms[0], start));
        assert!(!wanted.open(&rooms[0], start));
        assert_eq!(read_before(&wanted), Vec::<&str>::new());

        // Each room opened after it puts the one before among those read before, the
        // latest first, and no more than three of them.
        for (n, room) in rooms.iter().enumerate().skip(1) {
            assert!(wanted.open(room, start + minute * u32::try_from(n).unwrap()));
        }
        assert_eq!(wanted.open.as_deref(), Some(&*rooms[4]));
        assert_eq!(read_before(&wanted), ["!d:x", "!c:x", "!b:x"]);

        // One of them opened again is open, and no longer among them.
        assert!(wanted.open(&rooms[2], start + minute * 5));
        assert_eq!(read_before(&wanted), ["!e:x", "!d:x", "!b:x"]);

        // Each is let go of ten minutes after it was left; the next one's time is told.
        let (let_go, next) = wanted.let_go(start + minute * 9);
        assert!(!let_go);
        assert_eq!(next, Some(start + minute * 12));
        let (let_go, next) = wanted.let_go(start + minute * 13);
        assert!(let_go);
        assert_eq!(read_before(&wanted), ["!e:x", "!d:x"]);
        assert_eq!(next, Some(start + minute * 14));
        let (let_go, next) = wanted.let_go(start + minute * 15);
        assert!(let_go);
        assert_eq!(read_before(&wanted), Vec::<&str>::new());
        assert_eq!(next, None);
        assert_eq!(wanted.open, Some(owned_room_id!("!c:x")));
    }
}
