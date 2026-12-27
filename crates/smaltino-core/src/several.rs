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
//! own copy anyway, and the one copy would be outside the queue's keeping. So it is with a
//! file that is forwarded too (`forwarding.rs`), which has to be here first; large ones go to
//! one room after another.
//!
//! What is forwarded can have words of the user's own before it: a message like any other, the
//! first of what goes to each room.

use std::sync::atomic::{AtomicUsize, Ordering};

use futures_util::future::join_all;
use matrix_sdk::{
    Room, RoomState,
    attachment::AttachmentConfig,
    ruma::{
        OwnedTransactionId, api::error::ErrorKind, events::room::message::RoomMessageEventContent,
    },
    send_queue::{LocalEchoContent, RoomSendQueueUpdate, SendQueueUpdate},
    store::QueueWedgeError,
};
use serde::Serialize;
use tokio::sync::broadcast::{Receiver, error::RecvError};

use crate::{
    App, Attachment, Callback, Error, Result, TimelineHandle,
    forwarding::Queued,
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
    /// Why not, where it has not: what each app says of it, in the same words on all of them.
    pub why: Option<NotSent>,
    /// What went wrong, as the core or the server said it: for logs, not to show.
    pub detail: Option<String>,
    /// What of it waits in the room unsent, by the transaction it goes under: what "Try
    /// again" sends (`App::send_again`). Empty where nothing could be queued in the room, and
    /// it is to be sent anew.
    pub waiting: Vec<String>,
}

/// Why something was not sent to a room, in plain words: the kinds the apps tell apart.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NotSent {
    /// The user may not write there (`M_FORBIDDEN`), or is no longer in the room.
    NotAllowed,
    /// Too large for the server: an event over its limit (`M_TOO_LARGE`), or a file over the
    /// size it takes.
    TooLarge,
    /// Too many at once: the server holds the user back for a while (`M_LIMIT_EXCEEDED`).
    TooMany,
    /// The server could not be reached.
    NoConnection,
    /// The room is not there (any more), or it has been upgraded: replaced by a new one.
    RoomGone,
    /// The account is suspended: it can read, but not send (`M_USER_SUSPENDED`).
    Suspended,
    /// Somebody there whom the user had verified has another identity since: nothing is sent there
    /// until the user has settled that, in the conversation (`held.rs`).
    IdentityChanged,
    /// What was to be sent could not be read, a file another app shared: what the apps say
    /// of their own, before the core has it. (Or a picture is not to go: `detail` then says why,
    /// for the user, `NotTaken::Damaged`.)
    Unreadable,
    /// A file to be forwarded could not be fetched: the server does not have it (any more),
    /// or what it gave is not that file.
    NotFetched,
    /// The files to be forwarded are more than this device can hold at once.
    TooLargeHere,
    /// Anything else.
    Other,
}

/// Why something was not sent, from the core's message of it ([`NotSent::of_message`]), and
/// what the server said of it, where it refused it: the app says the first in its own
/// words, and shows the second after them.
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotSentSaid {
    pub why: NotSent,
    pub server_said: Option<String>,
}

impl NotSentSaid {
    /// Why a message in a room's timeline is not sent, from what the send queue failed with
    /// (`EventSendState::SendingFailed`), and what the server said of it where it refused it:
    /// in a room that has been `replaced` by a new one, what it refuses is refused because of
    /// that, as in [`NotSent::in_room`].
    pub(crate) fn of_sending(error: &matrix_sdk::Error, replaced: bool) -> Self {
        let why = match NotSent::of_sdk(error) {
            NotSent::NotAllowed if replaced => NotSent::RoomGone,
            why => why,
        };
        Self {
            why,
            server_said: server_words(error),
        }
    }
}

/// What the server said in refusing what the SDK sent: the words of its Matrix error, also
/// once that is only text (what the send queue keeps across a new start of the app). None
/// for a failure the server did not answer with words of its own.
fn server_words(error: &matrix_sdk::Error) -> Option<String> {
    match error.as_client_api_error() {
        Some(refused) => said_in(refused),
        None => refusal_words(&error.to_string())
            .filter(|words| !words.starts_with('{'))
            .map(|words| words.trim().to_owned())
            .filter(|words| !words.is_empty()),
    }
}

/// What the server said in its own words in a refusal (`refused`), where it said something:
/// the words of its Matrix error, or the "error" of a body of its own shape.
pub(crate) fn said_in(refused: &matrix_sdk::ruma::api::error::Error) -> Option<String> {
    use matrix_sdk::ruma::api::error::ErrorBody;
    let words = match &refused.body {
        ErrorBody::Standard(body) => Some(body.message.clone()),
        // (A body of the server's own shape: its "error", where it has one.)
        ErrorBody::Json(body) => body
            .get("error")
            .and_then(|words| words.as_str())
            .map(ToOwned::to_owned),
        ErrorBody::NotJson { .. } => None,
    };
    words
        .map(|words| words.trim().to_owned())
        .filter(|words| !words.is_empty())
}

/// The server's words in a message with its refusal: what follows `[403 / M_FORBIDDEN]`, or
/// `[413]` where it gave no Matrix error. None where there is no such bracket, or nothing
/// after it.
fn refusal_words(said: &str) -> Option<String> {
    let mut rest = said;
    while let Some(at) = rest.find('[') {
        rest = &rest[at + 1..];
        let Some(end) = rest.find(']') else { break };
        let inside = &rest[..end];
        let (status, code) = inside.split_once(" / ").unwrap_or((inside, ""));
        let is_status = status.len() == 3 && status.bytes().all(|b| b.is_ascii_digit());
        // (M_FORBIDDEN, or a server's own code such as ORG_EXAMPLE_LIMIT.)
        let is_code = code
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_' || b == b'.');
        if is_status && is_code {
            let words = rest[end + 1..].trim();
            return (!words.is_empty()).then(|| words.to_owned());
        }
    }
    None
}

impl NotSent {
    /// What kind of failure the core's `error` is, in `room` where there is one: a room that
    /// has been replaced refuses what is sent to it as one the user may not write in does.
    pub(crate) fn of(error: &Error, room: Option<&Room>) -> Self {
        let kind = match error {
            // (What the server refuses then is the file, not the room or the message.)
            Error::FileNotFetched(e) => match Self::of_sdk(e) {
                kind @ (Self::NoConnection | Self::TooMany) => kind,
                _ => Self::NotFetched,
            },
            Error::TooLargeToForward => Self::TooLargeHere,
            Error::Sdk(e) => Self::of_sdk(e),
            Error::Http(e) => Self::of_http(e),
            Error::Timeline(e) => Self::of_words(&e.to_string()),
            Error::NotInRoom => Self::NotAllowed,
            Error::IdentityChanged(_) => Self::IdentityChanged,
            Error::UnknownRoom(_) => Self::RoomGone,
            _ => Self::Other,
        };
        kind.in_room(room)
    }

    /// The same for a failure the SDK gave, as the send queue does.
    fn of_sdk(error: &matrix_sdk::Error) -> Self {
        use matrix_sdk::media::MediaError;
        match error {
            matrix_sdk::Error::Http(e) => Self::of_http(e),
            matrix_sdk::Error::Media(MediaError::MediaTooLargeToUpload { .. }) => Self::TooLarge,
            matrix_sdk::Error::SendQueueWedgeError(e) => Self::of_wedge(e),
            e if crate::held::held_back(e) => Self::IdentityChanged,
            // (Among them a refusal of the server's that is only text by then: fetching the
            // largest upload it takes, say.)
            e => Self::of_words(&e.to_string()),
        }
    }

    fn of_http(error: &matrix_sdk::HttpError) -> Self {
        use matrix_sdk::HttpError;
        match error {
            HttpError::Reqwest(_) => Self::NoConnection,
            HttpError::Cached(e) => Self::of_http(e),
            e => match e.as_client_api_error() {
                Some(refused) => Self::of_refusal(refused),
                None => Self::of_words(&e.to_string()),
            },
        }
    }

    /// What the server refused it for, by its Matrix error, or else by the HTTP status.
    fn of_refusal(refused: &matrix_sdk::ruma::api::error::Error) -> Self {
        let by_kind = refused.error_kind().and_then(|kind| match kind {
            ErrorKind::Forbidden | ErrorKind::UserLocked => Some(Self::NotAllowed),
            ErrorKind::TooLarge => Some(Self::TooLarge),
            ErrorKind::LimitExceeded(_) => Some(Self::TooMany),
            ErrorKind::NotFound => Some(Self::RoomGone),
            ErrorKind::UserSuspended => Some(Self::Suspended),
            _ => None,
        });
        by_kind.unwrap_or(match refused.status_code.as_u16() {
            403 => Self::NotAllowed,
            413 => Self::TooLarge,
            429 => Self::TooMany,
            _ => Self::Other,
        })
    }

    /// The same for what the send queue keeps of a message it will not send by itself.
    fn of_wedge(error: &QueueWedgeError) -> Self {
        match error {
            QueueWedgeError::GenericApiError { msg } => Self::of_words(msg),
            QueueWedgeError::IdentityViolations { .. } => Self::IdentityChanged,
            _ => Self::Other,
        }
    }

    /// The same where a failure is only text: the Matrix error code in it, or the SDK's words
    /// for a file too large or a server not reached. Kept so, a refusal says
    /// `[403 / M_FORBIDDEN] …`, and one without a Matrix error `[413] …`.
    fn of_words(said: &str) -> Self {
        // (In the app's language, whose identity it is first.)
        if said.contains(&crate::error::nothing_is_sent()) {
            return Self::IdentityChanged;
        }
        Self::of_words_where(said, &crate::words::t("you are not in this room"))
    }

    /// As [`Self::of_words`], with `Error::NotInRoom`'s words as the app's language says them
    /// (`crate::words`) given as `not_in_room`.
    fn of_words_where(said: &str, not_in_room: &str) -> Self {
        const KINDS: &[(&str, NotSent)] = &[
            ("M_USER_SUSPENDED", NotSent::Suspended),
            ("M_USER_LOCKED", NotSent::NotAllowed),
            ("M_FORBIDDEN", NotSent::NotAllowed),
            ("M_TOO_LARGE", NotSent::TooLarge),
            ("M_LIMIT_EXCEEDED", NotSent::TooMany),
            ("M_NOT_FOUND", NotSent::RoomGone),
            ("[403]", NotSent::NotAllowed),
            ("[413]", NotSent::TooLarge),
            ("[429]", NotSent::TooMany),
            ("too large to upload", NotSent::TooLarge),
            ("error sending request", NotSent::NoConnection),
            // A room the user is no longer in, refused before it went out (`Error::NotInRoom`),
            // or by the SDK as the room's state ("expected: Joined, got: Left").
            ("you are not in this room", NotSent::NotAllowed),
            ("wrong room state", NotSent::NotAllowed),
        ];
        // `Error::NotInRoom` speaks the app's language: its words as said, in any.
        if said.contains(not_in_room) {
            return NotSent::NotAllowed;
        }
        KINDS
            .iter()
            .find(|(code, _)| said.contains(code))
            .map_or(Self::Other, |(_, kind)| *kind)
    }

    /// What kind of failure the core's message `said` tells of, and what the server said in
    /// it where it refused (its words after the bracket with the status and the Matrix
    /// error): for what the apps have only as text from the bindings, such as an answer from a
    /// notification that did not go out. A message without a refusal in it (a server not
    /// reached, the app's own words) has no words of the server's.
    #[must_use]
    pub fn of_message(said: &str) -> NotSentSaid {
        NotSentSaid {
            why: Self::of_words(said),
            server_said: refusal_words(said),
        }
    }

    /// Not allowed in a room that has been replaced: because it has.
    fn in_room(self, room: Option<&Room>) -> Self {
        match (self, room) {
            (Self::NotAllowed, Some(room)) if room.is_tombstoned() => Self::RoomGone,
            (kind, _) => kind,
        }
    }
}

impl SentTo {
    fn sent(room: &str) -> Self {
        Self {
            room_id: room.to_owned(),
            sent: true,
            why: None,
            detail: None,
            waiting: Vec::new(),
        }
    }

    fn failed(room: &str, why: NotSent, detail: String, waiting: &[OwnedTransactionId]) -> Self {
        tracing::info!(room, ?why, "not sent: {detail}");
        Self {
            room_id: room.to_owned(),
            sent: false,
            why: Some(why),
            detail: Some(detail),
            waiting: waiting.iter().map(ToString::to_string).collect(),
        }
    }

    /// Not sent to `room` for the core's `error`.
    fn refused(
        room_id: &str,
        error: &Error,
        room: Option<&Room>,
        waiting: &[OwnedTransactionId],
    ) -> Self {
        SentTo::failed(room_id, NotSent::of(error, room), error.message(), waiting)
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
            Err(e) => return SentTo::refused(room_id, &e, None, &[]),
        };
        // (Before it is queued: its outcome can come at once.)
        let updates = room.client().send_queue().subscribe();
        match self.queue_outgoing(&room, what).await {
            Ok(transaction) => outcome(&room, updates, vec![transaction]).await,
            Err(e) => SentTo::refused(room_id, &e, Some(&room), &[]),
        }
    }

    /// Queues `what` in `room`, in the room's turn; the transaction it goes under.
    async fn queue_outgoing(&self, room: &Room, what: &Outgoing) -> Result<OwnedTransactionId> {
        let _turn = self.take_turn(room.room_id()).await;
        settle(room).await;
        joined(room)?;
        crate::held::refuse_where_held(room).await?;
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
            queue.send(written_in(room, text).await?.into()).await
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
            Err(e) => return SentTo::refused(room_id, &e, None, &[]),
        };
        let updates = room.client().send_queue().subscribe();
        match unwedge(&room, waiting).await {
            Ok(pending) => outcome(&room, updates, pending).await,
            Err(e) => {
                let waiting: Vec<OwnedTransactionId> =
                    waiting.iter().map(|t| t.as_str().into()).collect();
                SentTo::refused(room_id, &e, Some(&room), &waiting)
            }
        }
    }
}

/// `text` as the message it is once it was written in `room`'s box: with its Markdown, a command
/// at its start, that room's own emoji, and the people there it names.
pub(crate) async fn written_in(room: &Room, text: &str) -> Result<RoomMessageEventContent> {
    let emoticons = emoticons_for(text, room).await;
    let people = nameable_for(text, room).await;
    Ok(compose(text, &[], &emoticons, &people)?.into())
}

impl TimelineHandle {
    /// Forwards the messages with the item IDs `ids`, in that order, to each of the rooms
    /// `room_ids` (each as `forward` does), side by side, but for large files, which go to one
    /// room after another (`forwarding.rs`); says how it went in each room as
    /// `App::send_to_rooms` does. A room has it once the server has every one of them there.
    /// Where a file of theirs cannot be fetched, or is too large, none goes anywhere.
    pub async fn forward_to_rooms(
        &self,
        ids: &[String],
        room_ids: &[String],
        each: Callback<SentTo>,
    ) -> Vec<SentTo> {
        self.forward_to_rooms_telling(ids, room_ids, None, each, Box::new(|()| {}))
            .await
    }

    /// As `forward_to_rooms`, with `words` of the user's own: they go first, in each room, as a
    /// message written in its box does (Markdown, a command, the room's own emoji, names), and
    /// not where nothing else goes. Blank ones do not go. Calls `queued` once every room has all
    /// of it in its queue, or cannot have it: until then a file that is being fetched is in this
    /// process alone, and from then on nothing is lost where that ends. For the web, whose page
    /// asks before it is closed meanwhile.
    pub async fn forward_to_rooms_telling(
        &self,
        ids: &[String],
        room_ids: &[String],
        words: Option<&str>,
        each: Callback<SentTo>,
        queued: Callback<()>,
    ) -> Vec<SentTo> {
        let refused = |room_id: &String, error: &Error, room: Option<&Room>| {
            Err(SentTo::refused(room_id, error, room, &[]))
        };
        let to: Vec<Result<Room, SentTo>> = room_ids
            .iter()
            .map(|room_id| match self.room_to_forward_to(room_id) {
                Ok(room) => match joined(&room) {
                    Ok(()) => Ok(room),
                    Err(e) => refused(room_id, &e, Some(&room)),
                },
                Err(e) => refused(room_id, &e, None),
            })
            .collect();
        let rooms: Vec<Room> = to.iter().flatten().cloned().collect();
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        let (mut queueing, problem) = match self.forwarding(&ids, words, &rooms).await {
            Ok(queueing) => (queueing.into_iter(), None),
            Err(e) => (Vec::new().into_iter(), Some(e)),
        };
        let (each, queued, problem) = (&each, &queued, problem.as_ref());
        let left = &AtomicUsize::new(queueing.len());
        join_all(to.into_iter().map(|to| {
            let queueing = to.is_ok().then(|| queueing.next()).flatten();
            async move {
                let sent = match (to, queueing, problem) {
                    (Err(refused), ..) => refused,
                    (Ok(room), Some(queueing), _) => {
                        let there = queueing.await.ok();
                        if left.fetch_sub(1, Ordering::Relaxed) == 1 {
                            queued(());
                        }
                        forwarded(&room, there).await
                    }
                    (Ok(room), None, Some(e)) => {
                        SentTo::refused(room.room_id().as_str(), e, Some(&room), &[])
                    }
                    (Ok(room), None, None) => forwarded(&room, None).await,
                };
                each(sent.clone());
                sent
            }
        }))
        .await
    }
}

/// How forwarding went in `room`, once the server has what was `queued` there; none where the
/// queueing ended early, with the client.
async fn forwarded(room: &Room, queued: Option<Queued>) -> SentTo {
    let Some(Queued {
        updates,
        transactions,
        problem,
    }) = queued
    else {
        let stopped = crate::words::t("the client has stopped");
        return SentTo::failed(room.room_id().as_str(), NotSent::Other, stopped, &[]);
    };
    // What was queued goes all the same; whether it did is said with what did not.
    let sent = outcome(room, updates, transactions).await;
    match problem {
        None => sent,
        Some(e) => SentTo {
            waiting: sent.waiting,
            ..SentTo::refused(room.room_id().as_str(), &e, Some(room), &[])
        },
    }
}

/// Refuses a room the user is not in (any more): its queue would refuse it, in words of the
/// SDK's. (Also for an answer from a notification: `App::answer`.)
pub(crate) fn joined(room: &Room) -> Result<()> {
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
                    Some(refused) => {
                        let why = NotSent::of_wedge(&refused).in_room(Some(room));
                        return SentTo::failed(room_id, why, refused.to_string(), &pending);
                    }
                    None => continue,
                }
            }
            Err(RecvError::Closed) => {
                let stopped = crate::words::t("the client has stopped");
                return SentTo::failed(room_id, NotSent::Other, stopped, &pending);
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
                is_recoverable,
            } if pending.contains(&transaction_id)
                // (That one waits for the user, not for the server.)
                && (!is_recoverable || crate::held::held_back(&error)) =>
            {
                let why = NotSent::of_sdk(&error).in_room(Some(room));
                return SentTo::failed(room_id, why, error.to_string(), &pending);
            }
            // (A failure the queue tries again is waited out.)
            _ => {}
        }
    }
    if taken_back {
        let deleted = crate::words::t("it was deleted before it was sent");
        SentTo::failed(room_id, NotSent::Other, deleted, &[])
    } else {
        SentTo::sent(room_id)
    }
}

/// After updates were missed: takes out of `pending` what `room` no longer holds unsent,
/// which the server has, and says why one of the rest was refused for good, if one was.
async fn still_unsent(
    room: &Room,
    pending: &mut Vec<OwnedTransactionId>,
) -> Option<QueueWedgeError> {
    let Ok((echoes, _)) = room.send_queue().subscribe().await else {
        return None;
    };
    pending.retain(|t| echoes.iter().any(|echo| echo.transaction_id == *t));
    echoes.iter().find_map(|echo| match &echo.content {
        LocalEchoContent::Event {
            send_error: Some(refused),
            ..
        } if pending.contains(&echo.transaction_id) => Some(refused.clone()),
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

#[cfg(test)]
mod tests {
    use matrix_sdk::{
        HttpError, RumaApiError,
        media::MediaError,
        ruma::{
            UInt,
            api::error::{
                Error as Refusal, ErrorBody, ErrorKind, FromHttpResponseError,
                LimitExceededErrorData, StandardErrorBody,
            },
            exports::http::StatusCode,
        },
        store::QueueWedgeError,
    };

    use super::{NotSent, NotSentSaid};
    use crate::Error;

    /// The server's refusal with `status` and, where it said one, the Matrix error `kind`.
    fn refused(status: u16, kind: Option<ErrorKind>) -> matrix_sdk::Error {
        let body = match kind {
            Some(kind) => ErrorBody::Standard(StandardErrorBody::new(kind, "no".to_owned())),
            None => ErrorBody::Json(serde_json::json!({ "said": "no" })),
        };
        let refusal = Refusal::new(StatusCode::from_u16(status).unwrap(), body);
        HttpError::Api(Box::new(FromHttpResponseError::Server(
            RumaApiError::MatrixError(refusal),
        )))
        .into()
    }

    #[test]
    fn a_refusal_is_told_by_its_matrix_error() {
        let kinds = [
            (403, ErrorKind::Forbidden, NotSent::NotAllowed),
            (413, ErrorKind::TooLarge, NotSent::TooLarge),
            (
                429,
                ErrorKind::LimitExceeded(LimitExceededErrorData::new()),
                NotSent::TooMany,
            ),
            (404, ErrorKind::NotFound, NotSent::RoomGone),
            (403, ErrorKind::UserSuspended, NotSent::Suspended),
            (401, ErrorKind::UserLocked, NotSent::NotAllowed),
            (400, ErrorKind::Unknown, NotSent::Other),
        ];
        for (status, kind, said) in kinds {
            let error = refused(status, Some(kind.clone()));
            assert_eq!(NotSent::of_sdk(&error), said, "{error}");
            // And as the core passes it on.
            assert_eq!(NotSent::of(&Error::Sdk(error), None), said);
        }
    }

    #[test]
    fn a_refusal_without_a_matrix_error_is_told_by_its_status() {
        for (status, said) in [
            (403, NotSent::NotAllowed),
            (413, NotSent::TooLarge),
            (429, NotSent::TooMany),
            (500, NotSent::Other),
        ] {
            assert_eq!(NotSent::of_sdk(&refused(status, None)), said);
        }
    }

    /// What the send queue keeps of a message refused for good is the refusal as text: across
    /// a new start of the app, or once updates were missed.
    #[test]
    fn a_refusal_kept_as_text_is_told_the_same() {
        for (status, kind) in [
            (403, ErrorKind::Forbidden),
            (413, ErrorKind::TooLarge),
            (429, ErrorKind::LimitExceeded(LimitExceededErrorData::new())),
            (403, ErrorKind::UserSuspended),
        ] {
            let error = refused(status, Some(kind));
            let kept = QueueWedgeError::GenericApiError {
                msg: error.to_string(),
            };
            assert_eq!(NotSent::of_wedge(&kept), NotSent::of_sdk(&error), "{kept}");
            let wedged = matrix_sdk::Error::SendQueueWedgeError(Box::new(kept));
            assert_eq!(NotSent::of_sdk(&wedged), NotSent::of_sdk(&error));
        }
        assert_eq!(
            NotSent::of_wedge(&QueueWedgeError::GenericApiError {
                msg: refused(413, None).to_string(),
            }),
            NotSent::TooLarge
        );
        assert_eq!(
            NotSent::of_wedge(&QueueWedgeError::CrossVerificationRequired),
            NotSent::Other
        );
    }

    /// An answer from a notification that did not go out reaches the app as the core's
    /// message only: the kind is told from it, and the server's words are taken out of it.
    #[test]
    fn a_failure_as_the_apps_have_it_is_told_with_the_servers_words() {
        for (status, kind, why) in [
            (403, ErrorKind::Forbidden, NotSent::NotAllowed),
            (
                429,
                ErrorKind::LimitExceeded(LimitExceededErrorData::new()),
                NotSent::TooMany,
            ),
            (404, ErrorKind::NotFound, NotSent::RoomGone),
        ] {
            let said = Error::Sdk(refused(status, Some(kind))).message();
            let told = NotSent::of_message(&said);
            assert_eq!(told.why, why, "{said}");
            assert_eq!(told.server_said.as_deref(), Some("no"), "{said}");
        }
        let said = Error::Sdk(refused(413, None)).message();
        assert_eq!(NotSent::of_message(&said).why, NotSent::TooLarge, "{said}");
        // A server not reached, or the app's own words: no words of a server's.
        let unreached = NotSent::of_message(
            "error sending request for url (http://localhost:1/_matrix/client/v3/rooms/x/send)",
        );
        assert_eq!(unreached.why, NotSent::NoConnection);
        assert_eq!(unreached.server_said, None);
        let own = NotSent::of_message("This account is not signed in here.");
        assert_eq!((own.why, own.server_said), (NotSent::Other, None));
        // Put out of the room meanwhile: refused before it went out, by the core or the SDK.
        let left = NotSent::of_message(&Error::NotInRoom.message());
        assert_eq!((left.why, left.server_said), (NotSent::NotAllowed, None));
        // In another language too (the table is the process's: given here, not set).
        let dutch = "je bent niet in deze kamer";
        assert_eq!(NotSent::of_words_where(dutch, dutch), NotSent::NotAllowed);
        let state = NotSent::of_message("wrong room state: expected: Joined, got: Left");
        assert_eq!(state.why, NotSent::NotAllowed);
        // A server's own code, and a bracket that is no refusal before the one that is.
        let custom = NotSent::of_message("[see below] [400 / ORG_EXAMPLE_LIMIT] Slow down");
        assert_eq!(custom.server_said.as_deref(), Some("Slow down"));
        assert_eq!(NotSent::of_message("[403 / M_FORBIDDEN]").server_said, None);
    }

    /// A message in a room's timeline that the server refused: why, and what the server said,
    /// also once the refusal is only text; a room that has been replaced is gone.
    #[test]
    fn a_message_in_the_timeline_is_told_with_the_servers_words() {
        for (status, kind, why) in [
            (403, ErrorKind::Forbidden, NotSent::NotAllowed),
            (413, ErrorKind::TooLarge, NotSent::TooLarge),
            (
                429,
                ErrorKind::LimitExceeded(LimitExceededErrorData::new()),
                NotSent::TooMany,
            ),
            (403, ErrorKind::UserSuspended, NotSent::Suspended),
            (500, ErrorKind::Unknown, NotSent::Other),
        ] {
            let error = refused(status, Some(kind));
            let told = NotSentSaid::of_sending(&error, false);
            assert_eq!(told.why, why, "{error}");
            assert_eq!(told.server_said.as_deref(), Some("no"), "{error}");
            let kept = matrix_sdk::Error::SendQueueWedgeError(Box::new(
                QueueWedgeError::GenericApiError {
                    msg: error.to_string(),
                },
            ));
            assert_eq!(NotSentSaid::of_sending(&kept, false), told, "{kept}");
        }
        // Replaced by a new room: refused because of that.
        let forbidden = refused(403, Some(ErrorKind::Forbidden));
        assert_eq!(
            NotSentSaid::of_sending(&forbidden, true).why,
            NotSent::RoomGone
        );
        // A body of the server's own shape: its "error", where it has one; else no words.
        let shaped = |body: serde_json::Value| -> matrix_sdk::Error {
            let refusal = Refusal::new(StatusCode::FORBIDDEN, ErrorBody::Json(body));
            HttpError::Api(Box::new(FromHttpResponseError::Server(
                RumaApiError::MatrixError(refusal),
            )))
            .into()
        };
        let worded =
            NotSentSaid::of_sending(&shaped(serde_json::json!({ "error": " Go away " })), false);
        assert_eq!(
            (worded.why, worded.server_said.as_deref()),
            (NotSent::NotAllowed, Some("Go away"))
        );
        let bare = refused(403, None);
        assert_eq!(NotSentSaid::of_sending(&bare, false).server_said, None);
        let kept =
            matrix_sdk::Error::SendQueueWedgeError(Box::new(QueueWedgeError::GenericApiError {
                msg: bare.to_string(),
            }));
        assert_eq!(
            NotSentSaid::of_sending(&kept, false).server_said,
            None,
            "{kept}"
        );
        // Not refused by the server: none of its words.
        let unreached = NotSentSaid::of_sending(
            &matrix_sdk::Error::Media(MediaError::FetchMaxUploadSizeFailed(
                "error sending request for url (http://localhost:1/)".to_owned(),
            )),
            false,
        );
        assert_eq!(
            (unreached.why, unreached.server_said),
            (NotSent::NoConnection, None)
        );
    }

    #[test]
    fn a_file_over_the_servers_upload_size_is_too_large() {
        let error = matrix_sdk::Error::Media(MediaError::MediaTooLargeToUpload {
            max: UInt::from(100u32),
            current: UInt::from(200u32),
        });
        assert_eq!(NotSent::of_sdk(&error), NotSent::TooLarge);
        let kept = QueueWedgeError::GenericApiError {
            msg: error.to_string(),
        };
        assert_eq!(NotSent::of_wedge(&kept), NotSent::TooLarge);
    }

    #[test]
    fn a_server_not_reached_is_no_connection() {
        // What reqwest says when nothing answers, as the SDK passes it on (the largest upload
        // the server takes, asked for before a file goes up).
        let error = matrix_sdk::Error::Media(MediaError::FetchMaxUploadSizeFailed(
            "error sending request for url (http://localhost:1/_matrix/client/v1/media/config)"
                .to_owned(),
        ));
        assert_eq!(NotSent::of_sdk(&error), NotSent::NoConnection);
    }

    #[tokio::test]
    async fn a_connection_refused_is_no_connection() {
        let refused = reqwest::Client::new()
            .get("http://127.0.0.1:9/")
            .send()
            .await
            .unwrap_err();
        let error = matrix_sdk::Error::Http(Box::new(HttpError::Reqwest(refused)));
        assert_eq!(NotSent::of_sdk(&error), NotSent::NoConnection);
        assert_eq!(NotSent::of(&Error::Sdk(error), None), NotSent::NoConnection);
    }

    #[test]
    fn the_cores_own_reasons() {
        assert_eq!(NotSent::of(&Error::NotInRoom, None), NotSent::NotAllowed);
        assert_eq!(
            NotSent::of(&Error::UnknownRoom("!gone:lab".to_owned()), None),
            NotSent::RoomGone
        );
        assert_eq!(NotSent::of(&Error::NothingToSend, None), NotSent::Other);
        assert_eq!(
            NotSent::of(&Error::TooLargeToForward, None),
            NotSent::TooLargeHere
        );
    }

    /// A file to be forwarded that the server does not have is not a conversation that is gone;
    /// where the server was not reached, that is why.
    #[test]
    fn a_file_that_was_not_fetched_is_told_apart() {
        let refused = |status, kind| {
            let error = refused(status, kind);
            NotSent::of(&Error::FileNotFetched(Box::new(error)), None)
        };
        assert_eq!(refused(404, Some(ErrorKind::NotFound)), NotSent::NotFetched);
        assert_eq!(
            refused(403, Some(ErrorKind::Forbidden)),
            NotSent::NotFetched
        );
        assert_eq!(refused(502, None), NotSent::NotFetched);
        let offline = MediaError::FetchMaxUploadSizeFailed("error sending request".to_owned());
        let offline = Error::FileNotFetched(Box::new(matrix_sdk::Error::Media(offline)));
        assert_eq!(NotSent::of(&offline, None), NotSent::NoConnection);
    }

    #[test]
    fn they_are_named_for_the_apps_in_snake_case() {
        let named = serde_json::to_value([NotSent::NotAllowed, NotSent::NoConnection]).unwrap();
        assert_eq!(named, serde_json::json!(["not_allowed", "no_connection"]));
    }
}
