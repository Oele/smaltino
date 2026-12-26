//! What is sent in a room goes out in the order in which it was sent.
//!
//! The SDK's send queue sends a room's messages one at a time, in the order in which it
//! was given them. But each message passes through the core first: it waits for a pause
//! to be over, for the room to count as joined, finds out who is to have the room's keys,
//! reads the room's own emoji if it names one, finds the message it answers or corrects.
//! That takes longer for one message than for another. Right after a room was made, the
//! first message asks the server who is in it and the next one has nothing to ask: in
//! Google's Chrome on the Mac the second of two messages sent 8 ms apart was queued first,
//! and everyone saw it first (28 November 2026). The apps each send a message on its own,
//! without waiting for the one before (Android launches a coroutine, iOS a task), so the
//! order is kept here, for all of them.
//!
//! A call that sends in a room takes the room's turn as it is made, and holds it until
//! what it sends is queued: a call made after it in the same room waits for that, and
//! rooms do not wait for each other. The turn is given back however the call ends: done,
//! failed, or dropped by an app that no longer waits for it. A call never holds it for
//! ever, as every step before the queue ends: what it asks the server has a time limit.
//! A message that waits behind a slow one would have waited all the same in the queue,
//! which sends nothing of a room's before what was given it earlier.
//!
//! What is sent in a room from outside its conversation goes through the same turn and the
//! same queue: a message forwarded to it, a poll asked with `/poll`, the words of `/msg`, a
//! slap (`queue`). Sent past the queue, each went out at once, before what was waiting in
//! it, and a message written in the room while it was on its way could go out first.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError, Weak},
};

use matrix_sdk::{
    Room,
    ruma::{OwnedRoomId, RoomId, events::AnyMessageLikeEventContent},
};
use tokio::sync::OwnedMutexGuard;

use crate::{App, Result, pause::Pausing, rooms::settle};

/// The turns of the rooms that have a conversation open, for every conversation opened
/// in the same room (its own and its threads') to share, and for whatever else sends in
/// one of them. (On the heap: an app is held in many a future, and these are large enough.)
#[derive(Clone, Debug, Default)]
pub(crate) struct Turns(Arc<Mutex<HashMap<OwnedRoomId, Weak<tokio::sync::Mutex<()>>>>>);

impl Turns {
    /// The turn of `room`: the one already there while a conversation in it is open.
    pub(crate) fn of(&self, room: &RoomId) -> Turn {
        let mut rooms = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(turn) = rooms.get(room).and_then(Weak::upgrade) {
            return Turn(turn, self.clone());
        }
        // Those of rooms whose conversations were all closed go.
        rooms.retain(|_, turn| turn.strong_count() > 0);
        let turn = Arc::new(tokio::sync::Mutex::new(()));
        rooms.insert(room.to_owned(), Arc::downgrade(&turn));
        Turn(turn, self.clone())
    }
}

/// Whose turn it is to send in one room, with the turns of the others. (tokio's lock is
/// fair: those waiting get it in the order in which they asked for it.)
#[derive(Clone, Debug)]
pub(crate) struct Turn(Arc<tokio::sync::Mutex<()>>, Turns);

impl App {
    /// The turn of `room` for a call that sends there from outside a conversation: see
    /// [`Turn::take`].
    pub(crate) async fn take_turn(&self, room: &RoomId) -> OwnedMutexGuard<()> {
        self.turns.of(room).take(&self.pausing).await
    }
}

/// Queues `content` in `room` as a conversation queues a message, where nothing holds that back
/// (`held.rs`): once the room counts as joined (`settle`), behind what was queued there before, shown at once, and sent in the
/// background. For what is sent from outside the room's conversation, with the room's turn
/// taken first.
pub(crate) async fn queue(room: &Room, content: AnyMessageLikeEventContent) -> Result<()> {
    settle(room).await;
    crate::held::refuse_where_held(room).await?;
    room.send_queue()
        .send(content)
        .await
        .map_err(matrix_sdk_ui::timeline::Error::from)?;
    Ok(())
}

impl Turn {
    /// The turn of `room`, for what is sent there from elsewhere: a message forwarded.
    pub(crate) fn of(&self, room: &RoomId) -> Turn {
        self.1.of(room)
    }

    /// Waits until what was sent in the room before this call is queued, or has failed,
    /// and then until a pause is over: the turn is the caller's until it drops what this
    /// returns. To be the first thing a call that sends does, before anything else it
    /// awaits, so that its place is the one it was called in.
    pub(crate) async fn take(&self, pausing: &Pausing) -> OwnedMutexGuard<()> {
        let turn = self.0.clone().lock_owned().await;
        // (After the turn: one that waits for the resume keeps its place.)
        pausing.over().await;
        turn
    }

    /// Waits until what was begun in the room before this call is done, without waiting for
    /// a pause to be over: for what goes one at a time in a room apart from what is sent
    /// there, with turns of its own (`App::pin_turns`).
    pub(crate) async fn hold(&self) -> OwnedMutexGuard<()> {
        self.0.clone().lock_owned().await
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use std::pin::pin;

    use futures_util::poll;
    use matrix_sdk::ruma::RoomId;

    use super::Turns;
    use crate::pause::Pausing;

    #[tokio::test]
    async fn the_turn_goes_round_in_the_order_asked_for() {
        let (turns, pausing) = (Turns::default(), Pausing::new());
        let kiln = <&RoomId>::try_from("!kiln:example.org").unwrap();
        // Two conversations of the same room: the room's and a thread's.
        let (room, thread) = (turns.of(kiln), turns.of(kiln));
        let first = room.take(&pausing).await;
        let mut second = pin!(thread.take(&pausing));
        assert!(poll!(second.as_mut()).is_pending());
        // One that the app stopped waiting for leaves no gap behind.
        {
            let mut dropped = pin!(room.take(&pausing));
            assert!(poll!(dropped.as_mut()).is_pending());
        }
        let mut third = pin!(room.take(&pausing));
        assert!(poll!(third.as_mut()).is_pending());
        // Another room does not wait.
        let studio = turns.of(<&RoomId>::try_from("!studio:example.org").unwrap());
        drop(studio.take(&pausing).await);

        drop(first);
        assert!(
            poll!(third.as_mut()).is_pending(),
            "the third before the second"
        );
        let second = second.await;
        assert!(poll!(third.as_mut()).is_pending());
        drop(second);
        drop(third.await);
    }

    #[test]
    fn a_room_keeps_its_turn_while_a_conversation_in_it_is_open() {
        let turns = Turns::default();
        let kiln = <&RoomId>::try_from("!kiln:example.org").unwrap();
        let open = turns.of(kiln);
        assert!(std::sync::Arc::ptr_eq(&open.0, &turns.of(kiln).0));
        drop(open);
        // Closed, the room's turn goes once another room's is made.
        drop(turns.of(<&RoomId>::try_from("!studio:example.org").unwrap()));
        assert!(turns.of(kiln).0.try_lock().is_ok());
        let rooms = turns.0.lock().unwrap();
        assert_eq!(rooms.len(), 1, "only the room asked for last");
    }
}
