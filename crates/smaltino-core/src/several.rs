//! Sending one thing to several rooms at once: words or a file shared from another app, or
//! messages forwarded, to the conversations chosen for them (as Element X does since 26.12).
//!
//! Each room has it as if it had been written there: in the room's turn (`turns.rs`), through
//! its send queue, encrypted where the room is, shown there at once, and tried again by the
//! queue where trying again can mend a failure (`resume_sending_after_failures`, app.rs).
//! What is told is how it went in each room, as each one's outcome comes: sent, or why not.
//! The rooms go side by side: one that fails, or is slow, holds up none of the others.
//!
//! A message the server refused for good stays in its room, marked as failed, as one written
//! there does, and holds up what is sent there after it until it is sent or taken away. Where
//! it went wrong says which of it waits, and "Try again" (`App::send_again`) sends just that
//! once more, in its place: nothing goes twice. Where nothing could be queued at all (a room
//! the user is no longer in), nothing waits, and it is sent anew.
//!
//! A file goes up once for each room, as the queue sends it: the queue keeps it, and its
//! small version, until the room has it, through a lost connection and a new start of the
//! app. Sent up once for all, an encrypted room and one that is not would each need their
//! own copy anyway, and the one copy would be outside the queue's keeping.

use futures_util::future::join_all;
use matrix_sdk::{
    Room, RoomState,
    attachment::AttachmentConfig,
    ruma::{OwnedTransactionId, events::room::message::RoomMessageEventContent},
    send_queue::{LocalEchoContent, RoomSendQueueUpdate, SendQueueUpdate},
};
use serde::Serialize;
use tokio::sync::broadcast::{Receiver, error::RecvError};

use crate::{
    App, Attachment, Callback, Error, Result, TimelineHandle,
    rooms::settle,
    timeline::{FileParts, compose, emoticons_for, nameable_for, sent_from_outside},
};

/// What is sent to several rooms at once: words, a file, or a file with words under it.
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Default)]
pub struct Outgoing {
    /// The words: a message of their own, or, with a file that has none, the words under it.
    pub text: Option<String>,
    pub file: Option<Attachment>,
}

/// How sending went in one room.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SentTo {
    pub room_id: String,
    /// Whether the server has all of it.
    pub sent: bool,
    /// Why not, where it has not: in the core's words (`Error::message`), or the server's.
    pub problem: Option<String>,
    /// What of it waits in the room unsent, by the transaction it goes under: what "Try
    /// again" sends (`App::send_again`). Empty where nothing could be queued in the room, and
    /// it is to be sent anew.
    pub waiting: Vec<String>,
}

impl SentTo {
    fn sent(room: &str) -> Self {
        Self {
            room_id: room.to_owned(),
            sent: true,
            problem: None,
            waiting: Vec::new(),
        }
    }

    fn failed(room: &str, problem: String, waiting: &[OwnedTransactionId]) -> Self {
        Self {
            room_id: room.to_owned(),
            sent: false,
            problem: Some(problem),
            waiting: waiting.iter().map(ToString::to_string).collect(),
        }
    }
}

impl App {
    /// Sends `what` to each of the rooms `room_ids`, side by side, and says how it went in
    /// each: `each` as each one's outcome comes, and all of them at the end, in the order of
    /// `room_ids`. A room's outcome comes once the server has what was sent there, or has
    /// refused it for good; a failure that the queue tries again (a lost connection) is waited
    /// out. Words are sent as written in a room's box are, Markdown and all.
    pub async fn send_to_rooms(
        &self,
        room_ids: &[String],
        what: &Outgoing,
        each: Callback<SentTo>,
    ) -> Vec<SentTo> {
        let each = &each;
        join_all(room_ids.iter().map(|room_id| async move {
            let sent = self.send_to_room(room_id, what).await;
            each(sent.clone());
            sent
        }))
        .await
    }

    async fn send_to_room(&self, room_id: &str, what: &Outgoing) -> SentTo {
        let room = match self.room(room_id) {
            Ok(room) => room,
            Err(e) => return SentTo::failed(room_id, e.message(), &[]),
        };
        // (Before it is queued: its outcome can come at once.)
        let updates = room.client().send_queue().subscribe();
        match self.queue_outgoing(&room, what).await {
            Ok(transaction) => outcome(&room, updates, vec![transaction]).await,
            Err(e) => SentTo::failed(room_id, e.message(), &[]),
        }
    }

    /// Queues `what` in `room`, in the room's turn; the transaction it goes under.
    async fn queue_outgoing(&self, room: &Room, what: &Outgoing) -> Result<OwnedTransactionId> {
        let _turn = self.take_turn(room.room_id()).await;
        settle(room).await;
        joined(room)?;
        let text = what
            .text
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty());
        let queue = room.send_queue();
        let queued = if let Some(file) = &what.file {
            let mut file = file.clone();
            if file.caption.as_deref().is_none_or(|c| c.trim().is_empty()) {
                file.caption = text.map(str::to_owned);
            }
            let parts = FileParts::of(file, room).await?;
            let config = AttachmentConfig {
                info: Some(parts.info),
                thumbnail: parts.thumbnail,
                caption: parts.caption,
                mentions: parts.mentions,
                ..Default::default()
            };
            queue
                .send_attachment(parts.filename, parts.mime, parts.bytes, config)
                .await
        } else {
            let text = text.ok_or(Error::NothingToSend)?;
            let emoticons = emoticons_for(text, room).await;
            let people = nameable_for(text, room).await;
            let content = RoomMessageEventContent::from(compose(text, &[], &emoticons, &people)?);
            queue.send(content.into()).await
        };
        let queued = queued.map_err(matrix_sdk_ui::timeline::Error::from)?;
        Ok(queued.transaction_id().to_owned())
    }

    /// "Try again" for a room where sending went wrong (`send_to_rooms`,
    /// `TimelineHandle::forward_to_rooms`): what waits there of it (`SentTo::waiting`) is sent
    /// once more, in its place in the room, and with it what waits behind it. Says how it went,
    /// as those do. What of it the room no longer holds was sent meanwhile, or taken away.
    pub async fn send_again(&self, room_id: &str, waiting: &[String]) -> SentTo {
        let room = match self.room(room_id) {
            Ok(room) => room,
            Err(e) => return SentTo::failed(room_id, e.message(), &[]),
        };
        let updates = room.client().send_queue().subscribe();
        match unwedge(&room, waiting).await {
            Ok(pending) => outcome(&room, updates, pending).await,
            Err(e) => {
                let waiting: Vec<OwnedTransactionId> =
                    waiting.iter().map(|t| t.as_str().into()).collect();
                SentTo::failed(room_id, e.message(), &waiting)
            }
        }
    }
}

impl TimelineHandle {
    /// Forwards the messages with the item IDs `ids`, in that order, to each of the rooms
    /// `room_ids` (each as `forward` does), side by side; says how it went in each room as
    /// `App::send_to_rooms` does. A room has it once the server has every one of them there.
    pub async fn forward_to_rooms(
        &self,
        ids: &[String],
        room_ids: &[String],
        each: Callback<SentTo>,
    ) -> Vec<SentTo> {
        let each = &each;
        join_all(room_ids.iter().map(|room_id| async move {
            let sent = self.forward_to_room(ids, room_id).await;
            each(sent.clone());
            sent
        }))
        .await
    }

    async fn forward_to_room(&self, ids: &[String], room_id: &str) -> SentTo {
        let room = match self.room_to_forward_to(room_id) {
            Ok(room) => room,
            Err(e) => return SentTo::failed(room_id, e.message(), &[]),
        };
        let updates = room.client().send_queue().subscribe();
        let mut queued = Vec::new();
        let mut problem = joined(&room).err();
        for id in ids {
            if problem.is_some() {
                break;
            }
            match self.queue_forward(id, &room).await {
                Ok(transaction) => queued.push(transaction),
                Err(e) => problem = Some(e),
            }
        }
        // What was queued goes all the same; whether it did is said with what did not.
        let sent = outcome(&room, updates, queued).await;
        match problem {
            None => sent,
            Some(e) => SentTo {
                problem: Some(e.message()),
                sent: false,
                ..sent
            },
        }
    }
}

/// Refuses a room the user is not in (any more): its queue would refuse it, in words of the
/// SDK's.
fn joined(room: &Room) -> Result<()> {
    if room.state() == RoomState::Joined {
        Ok(())
    } else {
        Err(Error::NotInRoom)
    }
}

/// Waits until the server has each of `pending` in `room`, or has refused one of them for
/// good; `updates` was subscribed to before they were queued.
async fn outcome(
    room: &Room,
    mut updates: Receiver<SendQueueUpdate>,
    mut pending: Vec<OwnedTransactionId>,
) -> SentTo {
    let room_id = room.room_id().as_str();
    let mut taken_back = false;
    while !pending.is_empty() {
        let update = match updates.recv().await {
            Ok(SendQueueUpdate {
                room_id: of,
                update,
            }) if of == room.room_id() => update,
            Ok(_) => continue,
            Err(RecvError::Lagged(_)) => {
                // What was missed is read from what the room still holds unsent.
                match still_unsent(room, &mut pending).await {
                    Some(refused) => return SentTo::failed(room_id, refused, &pending),
                    None => continue,
                }
            }
            Err(RecvError::Closed) => {
                return SentTo::failed(room_id, "the client has stopped".to_owned(), &pending);
            }
        };
        match update {
            RoomSendQueueUpdate::SentEvent {
                transaction_id,
                event_id,
            } if pending.contains(&transaction_id) => {
                pending.retain(|t| *t != transaction_id);
                sent_from_outside(&event_id);
            }
            RoomSendQueueUpdate::CancelledLocalEvent { transaction_id }
                if pending.contains(&transaction_id) =>
            {
                // Deleted in the room before it went.
                pending.retain(|t| *t != transaction_id);
                taken_back = true;
            }
            RoomSendQueueUpdate::SendError {
                transaction_id,
                error,
                is_recoverable: false,
            } if pending.contains(&transaction_id) => {
                let refused = crate::error::refused_words(&error)
                    .map_or_else(|| error.to_string(), ToOwned::to_owned);
                return SentTo::failed(room_id, refused, &pending);
            }
            // (A failure the queue tries again is waited out.)
            _ => {}
        }
    }
    if taken_back {
        SentTo::failed(room_id, "it was deleted before it was sent".to_owned(), &[])
    } else {
        SentTo::sent(room_id)
    }
}

/// After updates were missed: takes out of `pending` what `room` no longer holds unsent,
/// which the server has, and says why one of the rest was refused for good, if one was.
async fn still_unsent(room: &Room, pending: &mut Vec<OwnedTransactionId>) -> Option<String> {
    let Ok((echoes, _)) = room.send_queue().subscribe().await else {
        return None;
    };
    pending.retain(|t| echoes.iter().any(|echo| echo.transaction_id == *t));
    echoes.iter().find_map(|echo| match &echo.content {
        LocalEchoContent::Event {
            send_error: Some(refused),
            ..
        } if pending.contains(&echo.transaction_id) => Some(refused.to_string()),
        _ => None,
    })
}

/// Sends once more what of `waiting` `room` holds unsent and refused for good, and starts the
/// room's queue, which a failure that can be mended stops: what of `waiting` is still there.
async fn unwedge(room: &Room, waiting: &[String]) -> Result<Vec<OwnedTransactionId>> {
    let (echoes, _) = room
        .send_queue()
        .subscribe()
        .await
        .map_err(matrix_sdk_ui::timeline::Error::from)?;
    let mut pending = Vec::new();
    for echo in &echoes {
        if !waiting.iter().any(|t| *t == echo.transaction_id.as_str()) {
            continue;
        }
        pending.push(echo.transaction_id.clone());
        if let LocalEchoContent::Event {
            send_handle,
            send_error: Some(_),
            ..
        } = &echo.content
        {
            send_handle
                .unwedge()
                .await
                .map_err(matrix_sdk_ui::timeline::Error::from)?;
        }
    }
    room.send_queue().set_enabled(true);
    Ok(pending)
}
