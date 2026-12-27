//! The rooms that were marked as unread here, and when: before or after a conversation of the
//! room was opened.
//!
//! A mark that was there when the user opens the room goes: the room is read now. One that they
//! set while the conversation is open is to come back to, and an open conversation goes on
//! saying what is read: what comes in and is seen, and as it is left, where the reading stopped.
//! Marked from the room's info, the conversation is left for the list at that moment, and what
//! it still had under way took the mark away again, a tenth of a second after the server had it;
//! marked from the list, beside the open conversation, the next message to come in did. So the
//! core notes when a mark was set, and a conversation takes away none that is newer than itself
//! (`timeline.rs`, `Left::take_mark_away`). It goes when the room is opened again, or marked as
//! read (`tending.rs`).
//!
//! For this device: a mark that comes from another one while the conversation is open here goes
//! with what is read here next, as before.

use std::{
    collections::BTreeMap,
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

use matrix_sdk::{
    Room,
    ruma::{OwnedRoomId, OwnedUserId},
};

/// Where a mark or an opening stands among the others: which came first.
static NEXT: AtomicU64 = AtomicU64::new(0);

/// The marks that were set here, by account and room.
static SET_HERE: Mutex<BTreeMap<(OwnedUserId, OwnedRoomId), u64>> = Mutex::new(BTreeMap::new());

fn next() -> u64 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn set_here() -> MutexGuard<'static, BTreeMap<(OwnedUserId, OwnedRoomId), u64>> {
    SET_HERE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn key(room: &Room) -> (OwnedUserId, OwnedRoomId) {
    (room.own_user_id().to_owned(), room.room_id().to_owned())
}

/// Notes that the user marks `room` as unread now. (Before the server is told: what an open
/// conversation says meanwhile counts as from before.)
pub(crate) fn set(room: &Room) {
    set_here().insert(key(room), next());
}

/// Forgets the mark of `room`: the user marks it as read, or it could not be set.
pub(crate) fn gone(room: &Room) {
    set_here().remove(&key(room));
}

/// When a conversation was opened.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Opened(u64);

impl Opened {
    pub(crate) fn now() -> Self {
        Self(next())
    }

    /// Whether the user marked `room` as unread here since.
    pub(crate) fn before_mark_of(self, room: &Room) -> bool {
        set_here().get(&key(room)).is_some_and(|set| *set > self.0)
    }
}
