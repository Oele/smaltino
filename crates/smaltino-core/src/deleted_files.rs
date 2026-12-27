//! The files of a message that was deleted.
//!
//! A picture, a video, a voice message or any other file lies on the homeserver by itself: the
//! message only says where. Deleting the message takes those words away, and leaves the file and
//! its small version on the server for good. So where the homeserver lets a user delete what they
//! put up (MSC2278, which it says in `/versions`), it is asked to, for the files of a message of
//! the user's own that they delete here.
//!
//! Not before the message is gone, with what it was corrected to (`deleted_whole.rs`): a server
//! keeps a file that a message still names. That deletion waits in the room's queue for a
//! connection, over a new start of the app, and so what is to be asked is kept in the account's
//! store, from just before the deletion is queued until the server has said yes, or no for good.
//! What it cannot answer now is asked again, after longer each time ([`PAUSES`]), and once the
//! sync is back where the connection was at fault; not for ever ([`TRIED_FOR`]). All of it is
//! in the background: the deletion of the message waits for nothing here, and nobody is told
//! where a file could not be deleted.
//!
//! Not everything is asked for:
//!
//! - Only what the user put up themselves, on their own homeserver, and sent as a file: no
//!   sticker, emoji, map or picture of a link ([`files_of`]).
//! - Not what is still in use as far as this device knows ([`in_use`]): the same file in a
//!   message of any room that is stored here, or that waits to be sent, or in a pack of emoji or
//!   stickers. A server cannot see that in an encrypted room. (This app gives a message that is
//!   forwarded files of its own, `forwarding.rs`; versions before December 2026 did not, nor do
//!   other apps.) What this device cannot know of is a message that it has not loaded or cannot
//!   read.
//!
//! The copy in this device's cache goes at the same moment, whatever the server can do.

use std::{
    collections::{BTreeSet, HashSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError, atomic::AtomicBool},
    time::Duration,
};

use matrix_sdk::{
    Client, HttpError,
    config::RequestConfig,
    deserialized_responses::TimelineEvent,
    ruma::{
        MilliSecondsSinceUnixEpoch, MxcUri, OwnedEventId, OwnedMxcUri, OwnedRoomId,
        OwnedTransactionId, RoomId,
        events::{AnySyncTimelineEvent, room::message::MessageType},
        serde::Raw,
        time::Instant,
    },
    send_queue::{RoomSendQueueUpdate, SendQueueUpdate},
    sleep::sleep,
    store::QueuedRequestKind,
    timeout::timeout,
};
use matrix_sdk_ui::{
    sync_service::{State, SyncService},
    timeline::EventTimelineItem,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tokio::sync::{Notify, broadcast::error::RecvError, watch};

use crate::{
    Subscription, pause::Pausing, renewals::renewed_since, search::server_takes,
    session_end::SessionEnd, stickers::Packs, timeline::GALLERY_TYPES,
};

/// What a homeserver says in `/versions` where a user can delete their files.
const FEATURE: &str = "org.matrix.msc2278";

/// Where the files that are still to be deleted are kept, in the account's store.
const STORE_KEY: &[u8] = b"smaltino.files_of_deleted";

/// How long after something happened it is looked at: a message goes with its corrections, and
/// the cache takes in that it went a moment after the server did.
const SETTLED_AFTER: Duration = Duration::from_secs(1);

/// How long after the sync starts, or starts again: it brings what is new first.
const SYNCED_FOR: Duration = Duration::from_secs(4);

/// How long before a file is asked for again, by how often it was asked for in vain.
const PAUSES: [Duration; 6] = [
    Duration::from_mins(1),
    Duration::from_mins(5),
    Duration::from_mins(30),
    Duration::from_hours(2),
    Duration::from_hours(6),
    Duration::from_hours(24),
];

/// How long after it was first asked for in vain a file is let be.
const TRIED_FOR: Duration = Duration::from_hours(30 * 24);

/// How long the server is given for an answer.
const ANSWERED_WITHIN: Duration = Duration::from_secs(30);

/// Looking through what is stored takes at most one part in this many of the time.
const RESTS: u32 = 10;

/// The files of one message that are still on the server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Left {
    room: OwnedRoomId,
    /// The message, and what it was corrected to: all of it is to be gone first. Nothing for
    /// one that was never sent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    events: Vec<OwnedEventId>,
    /// What a message that was taken back before it was sent went under in the queue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unsent: Option<OwnedTransactionId>,
    files: BTreeSet<OwnedMxcUri>,
    /// How often in a row the server was asked in vain for the same reason, and since when it
    /// was at all (milliseconds since the epoch).
    #[serde(default)]
    tries: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    since: Option<u64>,
    /// Not to be looked at before this time.
    #[serde(default)]
    again: u64,
    /// Whether it was the connection that was at fault the last time.
    #[serde(default)]
    cut_off: bool,
}

impl Left {
    fn new(room: &RoomId, files: BTreeSet<OwnedMxcUri>) -> Self {
        Self {
            room: room.to_owned(),
            events: Vec::new(),
            unsent: None,
            files,
            tries: 0,
            since: None,
            again: 0,
            cut_off: false,
        }
    }

    /// Whether it is of the same message as `other`.
    fn is(&self, other: &Self) -> bool {
        self.room == other.room
            && self.events.first() == other.events.first()
            && self.unsent == other.unsent
    }

    /// Whether it is to be looked at `now`, with the sync just `back` or not. (A time further
    /// off than any pause is from a clock that was wrong.)
    fn is_due(&self, now: u64, back: bool) -> bool {
        self.again <= now || (back && self.cut_off) || self.again > now + ms(PAUSES[5])
    }

    /// It could not be asked for `now`. Whether it is worth another try.
    fn put_off(&mut self, now: u64, cut_off: bool) -> bool {
        let since = *self.since.get_or_insert(now);
        // (An outage says nothing of how busy the server is, nor the other way round.)
        if cut_off != self.cut_off {
            self.tries = 0;
        }
        self.again = now + ms(PAUSES[self.tries.min(PAUSES.len() - 1)]);
        self.tries += 1;
        self.cut_off = cut_off;
        now.saturating_sub(since) < ms(TRIED_FOR)
    }
}

/// Why a file is still there, and what was at fault.
struct NotNow(Fault, String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    /// The server could not be asked; or this device's own store could not, which a pause closes.
    CutOff,
    /// The server was asked and cannot do it now.
    Answered,
    /// The same, and it wants to be left in peace.
    TooMany,
}

impl NotNow {
    fn of(error: &HttpError) -> Self {
        let status = (error.as_client_api_error()).map(|api| api.status_code.as_u16());
        let fault = match status {
            Some(429) => Fault::TooMany,
            Some(_) => Fault::Answered,
            None => Fault::CutOff,
        };
        Self(fault, error.to_string())
    }

    fn cut_off(error: impl std::fmt::Display) -> Self {
        Self(Fault::CutOff, error.to_string())
    }
}

/// The files that are to be deleted, once their messages are.
#[derive(Debug)]
pub(crate) struct DeletedFiles {
    client: Client,
    pausing: Arc<Pausing>,
    /// Whether the server was asked anew what it can do ([`server_takes`]).
    versions_asked_again: AtomicBool,
    left: Mutex<Vec<Left>>,
    /// Those of messages that are being deleted this moment: not to be looked at yet.
    begun: Mutex<Vec<Left>>,
    /// Held while `left` is written down, for the last to be written last.
    writing: tokio::sync::Mutex<()>,
    came: Notify,
}

/// The same, with the task that asks for them for as long as the app runs.
pub(crate) struct DeletingFiles {
    pub(crate) files: Arc<DeletedFiles>,
    _task: Subscription,
}

impl DeletingFiles {
    /// With what the app before this one left.
    pub(crate) async fn begin(
        client: &Client,
        sync: &SyncService,
        pausing: &Arc<Pausing>,
        ended: &watch::Sender<Option<SessionEnd>>,
    ) -> Self {
        let left = match client.state_store().get_custom_value(STORE_KEY).await {
            Ok(bytes) => bytes.and_then(|bytes| serde_json::from_slice(&bytes).ok()),
            Err(e) => {
                tracing::warn!("which files are still to be deleted could not be read: {e}");
                None
            }
        };
        let left = left.unwrap_or_default();
        // (In the browser nothing here is `Send`, and nothing needs to be: one thread.)
        #[allow(clippy::arc_with_non_send_sync)]
        let files = Arc::new(DeletedFiles::new(client, pausing, left));
        let task = files.clone().follow(sync.state(), ended.subscribe());
        Self {
            files,
            _task: Subscription::spawn(task),
        }
    }
}

/// Says that a message is being deleted, for as long as it lives: until then its files are not
/// looked at, as they would be found to be of a message that nobody deletes.
#[derive(Debug)]
pub(crate) struct Begun(Arc<DeletedFiles>, Left);

impl Drop for Begun {
    fn drop(&mut self) {
        lock(&self.0.begun).retain(|begun| !begun.is(&self.1));
        self.0.came.notify_one();
    }
}

impl DeletedFiles {
    fn new(client: &Client, pausing: &Arc<Pausing>, left: Vec<Left>) -> Self {
        Self {
            client: client.clone(),
            pausing: pausing.clone(),
            versions_asked_again: AtomicBool::default(),
            left: Mutex::new(left),
            begun: Mutex::default(),
            writing: tokio::sync::Mutex::default(),
            came: Notify::new(),
        }
    }

    /// The user deletes a message of theirs with these `files`, which is `events` with its
    /// corrections. To be let go of once that is under way.
    pub(crate) async fn of_a_message(
        self: &Arc<Self>,
        room: &RoomId,
        events: Vec<OwnedEventId>,
        files: BTreeSet<OwnedMxcUri>,
    ) -> Option<Begun> {
        if files.is_empty() || events.is_empty() {
            return None;
        }
        let mut left = Left::new(room, files);
        left.events = events;
        let begun = Begun(self.clone(), left.clone());
        lock(&self.begun).push(left.clone());
        self.add(left).await;
        Some(begun)
    }

    /// The user took back a message of theirs that had not been sent, and whose files had gone
    /// up already.
    pub(crate) async fn of_an_unsent(
        &self,
        room: &RoomId,
        unsent: OwnedTransactionId,
        files: BTreeSet<OwnedMxcUri>,
    ) {
        if files.is_empty() {
            return;
        }
        let mut left = Left::new(room, files);
        left.unsent = Some(unsent);
        self.add(left).await;
        self.came.notify_one();
    }

    async fn add(&self, left: Left) {
        {
            let mut all = lock(&self.left);
            all.retain(|other| !other.is(&left));
            all.push(left);
        }
        self.write().await;
    }

    /// Changes what is known of one message, or lets go of it where `change` says so.
    async fn change(&self, of: &Left, change: impl FnOnce(&mut Left) -> bool) {
        {
            let mut all = lock(&self.left);
            if let Some(at) = all.iter().position(|left| left.is(of))
                && !change(&mut all[at])
            {
                all.remove(at);
            }
        }
        self.write().await;
    }

    async fn write(&self) {
        let _writing = self.writing.lock().await;
        let left = lock(&self.left).clone();
        let store = self.client.state_store();
        let written = if left.is_empty() {
            store.remove_custom_value(STORE_KEY).await.map(|_| ())
        } else {
            let bytes = serde_json::to_vec(&left).unwrap_or_default();
            store.set_custom_value_no_read(STORE_KEY, bytes).await
        };
        if let Err(e) = written {
            tracing::warn!("which files are still to be deleted could not be kept: {e}");
        }
    }

    /// Looks at what is left whenever something may have come of it: a deletion went out, the
    /// sync is back, or it is time to ask once more.
    async fn follow(
        self: Arc<Self>,
        mut states: matrix_sdk::Subscriber<State>,
        ended: watch::Receiver<Option<SessionEnd>>,
    ) {
        let mut updates = self.client.send_queue().subscribe();
        let mut rested = Instant::now();
        loop {
            let next = self.next();
            let wait = async {
                match next {
                    Some(next) => sleep(next).await,
                    None => std::future::pending().await,
                }
            };
            let mut back = false;
            tokio::select! {
                () = self.came.notified() => {}
                () = wait => {}
                update = updates.recv() => match update {
                    Ok(SendQueueUpdate {
                        update: RoomSendQueueUpdate::SentEvent { .. }
                            | RoomSendQueueUpdate::CancelledLocalEvent { .. },
                        ..
                    }) | Err(RecvError::Lagged(_)) => {}
                    Ok(_) => continue,
                    Err(RecvError::Closed) => return,
                },
                state = states.next() => match state {
                    Some(State::Running) => back = true,
                    Some(_) => continue,
                    None => return,
                },
            }
            if lock(&self.left).is_empty() {
                continue;
            }
            sleep(if back { SYNCED_FOR } else { SETTLED_AFTER }).await;
            sleep(rested.saturating_duration_since(Instant::now())).await;
            self.pausing.over().await;
            // (Not with tokens the server refused: see `session_end.rs`.)
            if ended.borrow().is_some() || self.pausing.is_put_away() {
                continue;
            }
            updates = updates.resubscribe();
            let took = self.look(back).await;
            rested = Instant::now() + took * RESTS;
        }
    }

    /// How long until the first of what waits for a time of its own is due.
    fn next(&self) -> Option<Duration> {
        let now = now_ms();
        lock(&self.left)
            .iter()
            .filter(|left| left.again > now)
            .map(|left| Duration::from_millis(left.again - now))
            .min()
    }

    /// Has the files deleted whose messages are gone. How long looking through what is stored
    /// here took.
    async fn look(&self, back: bool) -> Duration {
        let now = now_ms();
        let mut due = lock(&self.left).clone();
        {
            let begun = lock(&self.begun);
            due.retain(|left| left.is_due(now, back) && !begun.iter().any(|begun| begun.is(left)));
        }
        let mut gone = Vec::new();
        for left in due {
            // (What is left goes on when the pause is over: the sync starts again then.)
            if !self.pausing.is_awake() {
                return Duration::ZERO;
            }
            match self.fate(&left).await {
                Ok(Fate::Gone) => gone.push(left),
                Ok(Fate::Waits) => {
                    // (Nothing tells when the queue is done with one that was not sent.)
                    if left.unsent.is_some() {
                        let later = now + ms(PAUSES[0]);
                        self.change(&left, |left| {
                            left.again = later;
                            true
                        })
                        .await;
                    }
                }
                Ok(Fate::Stands) => self.change(&left, |_| false).await,
                Err(e) => self.put_off(&left, &e).await,
            }
        }
        if gone.is_empty() {
            return Duration::ZERO;
        }
        match server_takes(&self.client, &self.versions_asked_again, FEATURE).await {
            Ok(true) => {}
            Ok(false) => {
                for left in &gone {
                    for file in &left.files {
                        self.forget(file).await;
                    }
                    self.change(left, |_| false).await;
                }
                return Duration::ZERO;
            }
            Err(e) => {
                for left in &gone {
                    self.put_off(left, &NotNow::cut_off(&e)).await;
                }
                return Duration::ZERO;
            }
        }
        let started = Instant::now();
        let used = in_use(&self.client, &self.pausing, &gone).await;
        let took = started.elapsed();
        tracing::debug!("looked for other messages with a deleted one's files in {took:?}");
        match used {
            Ok(used) => self.delete_all(&gone, &used).await,
            Err(e) => {
                for left in &gone {
                    self.put_off(left, &e).await;
                }
            }
        }
        took
    }

    /// Asks the server to delete the files of messages that are `gone`, but for those `used`
    /// elsewhere.
    async fn delete_all(&self, gone: &[Left], used: &BTreeSet<OwnedMxcUri>) {
        let mut stop = None;
        for left in gone {
            if let Some(why) = &stop {
                self.put_off(left, why).await;
                continue;
            }
            let mut later = None;
            for file in &left.files {
                if !self.pausing.is_awake() {
                    return;
                }
                if used.contains(file) {
                    tracing::debug!("a deleted message's file is in use elsewhere, and stays");
                } else {
                    self.forget(file).await;
                    if let Err(why) = ask(&self.client, file).await {
                        let ends = why.0 != Fault::Answered;
                        later = Some(why);
                        if ends {
                            break;
                        }
                        continue;
                    }
                }
                self.change(left, |left| {
                    left.files.remove(file);
                    !left.files.is_empty()
                })
                .await;
            }
            if let Some(why) = later {
                self.put_off(left, &why).await;
                // What is wrong with one file is not wrong with the next; no connection is.
                if why.0 != Fault::Answered {
                    stop = Some(why);
                }
            }
        }
    }

    async fn put_off(&self, left: &Left, why: &NotNow) {
        let NotNow(fault, why) = why;
        let (cut_off, now) = (*fault == Fault::CutOff, now_ms());
        tracing::info!("the files of a deleted message are asked for later ({fault:?}): {why}");
        self.change(left, |left| left.put_off(now, cut_off)).await;
    }

    /// Takes the file out of this device's cache.
    async fn forget(&self, file: &MxcUri) {
        let media = self.client.media();
        if let Err(e) = media.remove_media_content_for_uri(file).await {
            tracing::warn!("a deleted file is still in the cache: {e}");
        }
    }

    /// What became of the message.
    async fn fate(&self, left: &Left) -> Result<Fate, NotNow> {
        let store = self.client.state_store();
        let queued = store.load_send_queue_requests(&left.room);
        let queued = queued.await.map_err(NotNow::cut_off)?;
        if let Some(unsent) = &left.unsent {
            let more = store.load_dependent_queued_requests(&left.room);
            let more = more.await.map_err(NotNow::cut_off)?;
            let waits = queued.iter().any(|one| one.transaction_id == *unsent)
                || more.iter().any(|one| {
                    one.parent_transaction_id == *unsent || *one.own_transaction_id == **unsent
                });
            return Ok(if waits { Fate::Waits } else { Fate::Gone });
        }
        let waits = queued.iter().any(|one| {
            matches!(&one.kind, QueuedRequestKind::Redaction { redacts, .. }
                if left.events.contains(redacts))
        });
        if waits {
            return Ok(Fate::Waits);
        }
        let Some(room) = self.client.get_room(&left.room) else {
            return Ok(Fate::Stands);
        };
        for id in &left.events {
            let held = match crate::rooms::event_cache(&room).await {
                Ok((cache, _kept)) => cache.find_event(id).await.map_err(NotNow::cut_off)?,
                Err(_) => None,
            };
            if held.as_ref().is_some_and(is_deleted) {
                continue;
            }
            // The cache may not have heard of it yet, or not hold the message at all.
            let once = RequestConfig::new()
                .disable_retry()
                .timeout(ANSWERED_WITHIN);
            match room.event(id, Some(once)).await {
                Ok(event) if is_deleted(&event) => {}
                Ok(_) => return Ok(Fate::Stands),
                Err(matrix_sdk::Error::Http(e)) if !is_for_later(&e) => return Ok(Fate::Stands),
                Err(matrix_sdk::Error::Http(e)) => return Err(NotNow::of(&e)),
                Err(e) => return Err(NotNow::cut_off(e)),
            }
        }
        Ok(Fate::Gone)
    }
}

/// What became of a message whose files are to go.
#[derive(Debug, PartialEq, Eq)]
enum Fate {
    /// The server deleted it, and what it was corrected to; or never had it.
    Gone,
    /// Its deletion waits in the queue.
    Waits,
    /// It was not deleted after all, and nothing is under way that would.
    Stands,
}

fn is_deleted(event: &TimelineEvent) -> bool {
    let event: Result<AnySyncTimelineEvent, _> = event.raw().deserialize();
    event.is_ok_and(|event| event.is_redacted())
}

/// Whether a server that answered so may answer otherwise another time.
fn is_for_later(error: &HttpError) -> bool {
    let Some(api) = error.as_client_api_error() else {
        return true;
    };
    matches!(api.status_code.as_u16(), 401 | 408 | 429 | 500..)
}

/// Asks the server to delete `file`. Fine too where it says no for good: the file is gone, was
/// put up by somebody else, or is in use where this device does not know of.
///
/// Sent past the SDK, which does not know this request, with the session's access token; and once
/// more after a renewal of a token that ran out, or with what a renewal gave while it was on its
/// way (`renewals::renewed_since`).
async fn ask(client: &Client, file: &MxcUri) -> Result<(), NotNow> {
    let Ok((server_name, media_id)) = file.parts() else {
        return Ok(());
    };
    let mut url = client.homeserver();
    url.path_segments_mut()
        .map_err(|()| NotNow::cut_off("an address without a path"))?
        .pop_if_empty()
        .extend(["_matrix", "client", "unstable", FEATURE, "media"])
        .extend([server_name.as_str(), media_id]);
    let mut renewed = false;
    loop {
        let token = client.access_token();
        let token = token.ok_or_else(|| NotNow::cut_off("not signed in"))?;
        let request = client.http_client().raw().delete(url.clone());
        let answered = async {
            let answer = request.bearer_auth(&token).send().await?;
            let status = answer.status().as_u16();
            Ok::<_, matrix_sdk::reqwest::Error>((status, answer.bytes().await?))
        };
        let (status, said) = timeout(answered, ANSWERED_WITHIN)
            .await
            .map_err(|_| NotNow::cut_off("no answer in time"))?
            .map_err(|e| NotNow::cut_off(e.without_url()))?;
        let said: Value = serde_json::from_slice(&said).unwrap_or_default();
        let code = said["errcode"].as_str().unwrap_or_default();
        if status == 401 && code == "M_UNKNOWN_TOKEN" && !renewed {
            renewed = true;
            if renewed_since(client, &token).await {
                continue;
            }
        }
        let why = format!("{status} {code}");
        return match status {
            200..300 => {
                tracing::info!("the server deleted a file of a deleted message");
                Ok(())
            }
            429 => Err(NotNow(Fault::TooMany, why)),
            401 | 408 | 500.. => Err(NotNow(Fault::Answered, why)),
            // (The account can do little for now: the file is not what is refused.)
            403 if code == "M_USER_SUSPENDED" => Err(NotNow(Fault::Answered, why)),
            _ => {
                tracing::info!("the server keeps a file of a deleted message: {why}");
                Ok(())
            }
        };
    }
}

/// The files that the user put up themselves of the message `item`: as it was sent, as it is
/// shown now, and as `events` have it, which are the message as this device holds it and what it
/// was corrected to.
pub(crate) fn files_of_message(
    client: &Client,
    item: &EventTimelineItem,
    events: &[TimelineEvent],
) -> BTreeSet<OwnedMxcUri> {
    let mut files = BTreeSet::new();
    let own = client.user_id();
    if own != Some(item.sender()) {
        return files;
    }
    if let Some(message) = item.content().as_message() {
        files.extend(files_of(&content_of(message.msgtype())));
    }
    let raw = [item.original_json(), item.latest_json()];
    let raw = raw.into_iter().flatten();
    for event in raw.chain(events.iter().map(TimelineEvent::raw)) {
        files.extend(files_of_event(event));
    }
    files.retain(|file| {
        file.server_name()
            .is_ok_and(|at| own.is_some_and(|own| at == own.server_name()))
    });
    files
}

fn content_of(message: &MessageType) -> Value {
    serde_json::to_value(message).unwrap_or_default()
}

fn files_of_event(event: &Raw<AnySyncTimelineEvent>) -> BTreeSet<OwnedMxcUri> {
    let kind = event.get_field::<String>("type").ok().flatten();
    if kind.as_deref() != Some("m.room.message") {
        return BTreeSet::new();
    }
    let content = event.get_field::<Value>("content").ok().flatten();
    content.as_ref().map_or_default(files_of)
}

/// The files that a message with this content was sent for: the one, or each of several, and the
/// small version of each; with those of what it corrects a message to. Of a message of another
/// kind nothing, whatever pictures it names: a place has a map, words have emoji and the pictures
/// of links.
fn files_of(content: &Value) -> BTreeSet<OwnedMxcUri> {
    let mut found = BTreeSet::new();
    for content in [content, &content["m.new_content"]] {
        let kind = content["msgtype"].as_str().unwrap_or_default();
        if matches!(kind, "m.image" | "m.video" | "m.audio" | "m.file") {
            files_at(content, &mut found);
        } else if GALLERY_TYPES.contains(&kind) {
            for one in content["itemtypes"].as_array().into_iter().flatten() {
                files_at(one, &mut found);
            }
        }
    }
    found
}

fn files_at(one: &Value, found: &mut BTreeSet<OwnedMxcUri>) {
    let info = &one["info"];
    let places = [
        &one["url"],
        &one["file"]["url"],
        &info["thumbnail_url"],
        &info["thumbnail_file"]["url"],
    ];
    let files = places.into_iter().filter_map(Value::as_str);
    let files = files.map(OwnedMxcUri::from);
    found.extend(files.filter(|file| file.is_valid()));
}

/// Which of the files of `gone` this device knows to be in use by something else.
///
/// It reads every message stored here, a room at a time, resting between two for as long as the
/// first took. (A store that is encrypted cannot be searched in another way. Measured on a
/// desktop: 200,000 messages in 200 rooms took five seconds to read, spread over ten.)
async fn in_use(
    client: &Client,
    pausing: &Pausing,
    gone: &[Left],
) -> Result<BTreeSet<OwnedMxcUri>, NotNow> {
    let mut wanted = Wanted::of(gone);
    let store = client.state_store();
    let rooms = store.load_rooms_with_unsent_requests().await;
    for room in rooms.map_err(NotNow::cut_off)? {
        let queued = store.load_send_queue_requests(&room).await;
        for one in queued.map_err(NotNow::cut_off)? {
            wanted.look_in(&serde_json::to_value(&one.kind).unwrap_or_default());
        }
        let queued = store.load_dependent_queued_requests(&room).await;
        for one in queued.map_err(NotNow::cut_off)? {
            wanted.look_in(&serde_json::to_value(&one.kind).unwrap_or_default());
        }
    }
    for pack in Packs(client).all_here().await {
        wanted.look_in(&pack);
    }
    for room in client.rooms() {
        if wanted.files.is_empty() {
            break;
        }
        if !pausing.is_awake() {
            return Err(NotNow::cut_off("the app is paused"));
        }
        let started = Instant::now();
        let events = crate::search::stored_events(client, room.room_id()).await;
        let events = events.map_err(NotNow::cut_off)?;
        for event in &events {
            wanted.look_in_event(room.room_id(), event);
        }
        drop(events);
        sleep(started.elapsed().min(Duration::from_secs(1))).await;
    }
    Ok(wanted.used)
}

/// Files that are looked for, and those of them that were found.
struct Wanted {
    /// Each with its ID on the server, which any mention of it has in it, however written.
    files: Vec<(OwnedMxcUri, String)>,
    /// The messages that they were in, which are gone.
    gone: HashSet<(OwnedRoomId, OwnedEventId)>,
    unsent: HashSet<OwnedTransactionId>,
    used: BTreeSet<OwnedMxcUri>,
}

impl Wanted {
    fn of(gone: &[Left]) -> Self {
        let files: BTreeSet<_> = gone.iter().flat_map(|left| &left.files).collect();
        Self {
            files: files
                .into_iter()
                .filter_map(|file| Some((file.clone(), file.media_id().ok()?.to_owned())))
                .collect(),
            gone: gone
                .iter()
                .flat_map(|left| {
                    let events = left.events.iter();
                    events.map(|event| (left.room.clone(), event.clone()))
                })
                .collect(),
            unsent: gone.iter().filter_map(|left| left.unsent.clone()).collect(),
            used: BTreeSet::new(),
        }
    }

    /// Looks in what a stored event says itself. (Not in what the server put beside it: the last
    /// message of a thread is there with the first, as it was.)
    fn look_in_event(&mut self, room: &RoomId, event: &TimelineEvent) {
        let raw = event.raw();
        let json = raw.json().get();
        if !self.files.iter().any(|(_, id)| json.contains(id.as_str())) {
            return;
        }
        if let Some(id) = event.event_id()
            && self.gone.contains(&(room.to_owned(), id.to_owned()))
        {
            return;
        }
        // One that was taken back while it was on its way, and deleted as it arrived: this
        // device may not have heard of that from the server yet.
        if !self.unsent.is_empty()
            && let Ok(Some(unsigned)) = raw.get_field::<Map<String, Value>>("unsigned")
            && let Some(sent) = unsigned.get("transaction_id").and_then(Value::as_str)
            && self.unsent.iter().any(|unsent| unsent.as_str() == sent)
        {
            return;
        }
        if let Ok(Some(content)) = raw.get_field::<Value>("content") {
            self.look_in(&content);
        }
    }

    /// Looks for them anywhere in `value`.
    fn look_in(&mut self, value: &Value) {
        match value {
            Value::String(text) => {
                let used = &mut self.used;
                self.files.retain(|(file, _)| {
                    let found = names(text, file.as_str());
                    if found {
                        used.insert(file.clone());
                    }
                    !found
                });
            }
            Value::Array(values) => values.iter().for_each(|value| self.look_in(value)),
            Value::Object(fields) => fields.values().for_each(|value| self.look_in(value)),
            _ => {}
        }
    }
}

/// Whether `text` is or has in it the address `file`, and not a longer one that begins as it does.
fn names(text: &str, file: &str) -> bool {
    text.match_indices(file).any(|(at, _)| {
        let after = text[at + file.len()..].chars().next();
        !after.is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    })
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now_ms() -> u64 {
    MilliSecondsSinceUnixEpoch::now().0.into()
}

fn ms(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{method, path_regex},
    };

    use super::*;
    use crate::stickers::tests::{signed_in, synced};

    fn files(of: &Value) -> Vec<String> {
        files_of(of).iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_message_has_its_file_and_the_small_version_encrypted_or_not() {
        let plain = json!({
            "msgtype": "m.image", "body": "kiln.png", "url": "mxc://lab/whole",
            "info": { "thumbnail_url": "mxc://lab/small", "w": 3 },
        });
        assert_eq!(files(&plain), ["mxc://lab/small", "mxc://lab/whole"]);
        let sealed = json!({
            "msgtype": "m.video", "body": "turning.mp4",
            "file": { "url": "mxc://lab/whole", "v": "v2", "key": {} },
            "info": { "thumbnail_file": { "url": "mxc://lab/small" } },
        });
        assert_eq!(files(&sealed), ["mxc://lab/small", "mxc://lab/whole"]);
        for kind in ["m.audio", "m.file"] {
            let one = json!({ "msgtype": kind, "body": "tone.ogg", "url": "mxc://lab/tone" });
            assert_eq!(files(&one), ["mxc://lab/tone"], "{kind}");
        }
    }

    #[test]
    fn each_of_several_files_and_those_of_a_correction_count() {
        let several = json!({
            "msgtype": "dm.filament.gallery", "body": "three",
            "itemtypes": [
                { "itemtype": "m.image", "body": "a", "url": "mxc://lab/a",
                  "info": { "thumbnail_url": "mxc://lab/a-small" } },
                { "itemtype": "m.file", "body": "b", "file": { "url": "mxc://lab/b" } },
                // Of a kind that this app does not show: a file all the same.
                { "itemtype": "org.example.drawing", "body": "c", "url": "mxc://lab/c" },
            ],
        });
        assert_eq!(
            files(&several),
            [
                "mxc://lab/a",
                "mxc://lab/a-small",
                "mxc://lab/b",
                "mxc://lab/c"
            ]
        );
        let corrected = json!({
            "msgtype": "m.image", "body": "* new", "url": "mxc://lab/old",
            "m.new_content": { "msgtype": "m.image", "body": "new", "url": "mxc://lab/new" },
            "m.relates_to": { "rel_type": "m.replace", "event_id": "$first" },
        });
        assert_eq!(files(&corrected), ["mxc://lab/new", "mxc://lab/old"]);
    }

    #[test]
    fn what_was_not_sent_as_a_file_is_left_alone() {
        for other in [
            json!({ "msgtype": "m.text", "body": ":kiln:",
                "formatted_body": "<img data-mx-emoticon src=\"mxc://lab/emoji\">" }),
            json!({ "msgtype": "m.text", "body": "https://example.org",
                "com.beeper.linkpreviews": [{ "og:image": "mxc://lab/link" }] }),
            json!({ "msgtype": "m.location", "body": "here", "geo_uri": "geo:1,2",
                "info": { "thumbnail_url": "mxc://lab/map" } }),
            json!({ "body": "a sticker", "url": "mxc://lab/sticker" }),
            json!({ "msgtype": "m.image", "body": "none", "url": "https://example.org/a.png" }),
            json!({ "msgtype": "m.image", "body": "none", "url": "mxc://lab" }),
            json!({}),
        ] {
            assert_eq!(files(&other), Vec::<String>::new(), "{other}");
        }
        // A picture with an emoji and a link in the words under it: the picture alone.
        let both = json!({
            "msgtype": "m.image", "filename": "a.png", "body": ":kiln:", "url": "mxc://lab/a",
            "formatted_body": "<img data-mx-emoticon src=\"mxc://lab/emoji\">",
            "com.beeper.linkpreviews": [{ "og:image": "mxc://lab/link" }],
        });
        assert_eq!(files(&both), ["mxc://lab/a"]);
        let sticker = json!({
            "type": "m.sticker", "event_id": "$a", "sender": "@ada:lab", "origin_server_ts": 1,
            "content": { "msgtype": "m.image", "body": "b", "url": "mxc://lab/sticker" },
        });
        let sticker = Raw::from_json_string(sticker.to_string()).unwrap();
        assert!(files_of_event(&sticker).is_empty());
    }

    fn event(id: &str, content: &Value, unsigned: &Value) -> TimelineEvent {
        TimelineEvent::from_plaintext(
            Raw::from_json_string(
                json!({
                    "type": "m.room.message", "event_id": id, "sender": "@ada:lab",
                    "origin_server_ts": 1, "content": content, "unsigned": unsigned,
                })
                .to_string(),
            )
            .unwrap(),
        )
    }

    fn left(events: &[&str], files: &[&str]) -> Left {
        let room = <&RoomId>::try_from("!kiln:lab").unwrap();
        let mut left = Left::new(room, files.iter().map(|&file| file.into()).collect());
        left.events = events.iter().map(|&id| id.try_into().unwrap()).collect();
        left
    }

    #[test]
    fn a_file_is_in_use_where_another_message_names_it() {
        let gone = left(
            &["$gone", "$correction"],
            &["mxc://lab/one", "mxc://lab/two"],
        );
        let (kiln, studio) = ("!kiln:lab", "!studio:lab");
        let has_one = json!({ "msgtype": "m.image", "body": "a", "url": "mxc://lab/one" });
        let (none, nothing) = (json!({}), Vec::<String>::new());
        let used = |room: &str, event: &TimelineEvent| {
            let mut wanted = Wanted::of(std::slice::from_ref(&gone));
            wanted.look_in_event(room.try_into().unwrap(), event);
            let used = wanted.used.iter().map(ToString::to_string);
            used.collect::<Vec<_>>()
        };
        assert_eq!(
            used(studio, &event("$other", &has_one, &none)),
            ["mxc://lab/one"]
        );
        assert_eq!(
            used(kiln, &event("$other", &has_one, &none)),
            ["mxc://lab/one"]
        );
        // The message itself, which the device may still hold as it was; not one with its ID in
        // another room.
        assert_eq!(used(kiln, &event("$gone", &has_one, &none)), nothing);
        assert_eq!(used(kiln, &event("$correction", &has_one, &none)), nothing);
        assert_eq!(
            used(studio, &event("$gone", &has_one, &none)),
            ["mxc://lab/one"]
        );
        // In the words of a message, as an emoji; with the slashes written otherwise.
        let words = json!({ "msgtype": "m.text", "body": "x",
            "formatted_body": "<img src=\"mxc://lab/two\"> and more" });
        assert_eq!(
            used(kiln, &event("$other", &words, &none)),
            ["mxc://lab/two"]
        );
        let written = event("$other", &has_one, &none)
            .raw()
            .json()
            .get()
            .replace('/', "\\/");
        let written = TimelineEvent::from_plaintext(Raw::from_json_string(written).unwrap());
        assert_eq!(used(kiln, &written), ["mxc://lab/one"]);
        // One with a longer name, or on another server.
        for other in ["mxc://lab/one-more", "mxc://other/one", "mxc://lab/one_2"] {
            let content = json!({ "msgtype": "m.image", "body": "a", "url": other });
            assert!(
                used(kiln, &event("$other", &content, &none)).is_empty(),
                "{other}"
            );
        }
        // Beside the first message of a thread, the server puts the last one of it.
        let thread = json!({ "m.relations": { "m.thread": { "latest_event": {
            "event_id": "$gone", "content": has_one,
        } } } });
        let words = json!({ "msgtype": "m.text", "body": "first" });
        assert_eq!(used(kiln, &event("$root", &words, &thread)), nothing);
    }

    #[test]
    fn one_taken_back_on_its_way_is_not_its_own_use() {
        let mut gone = left(&[], &["mxc://lab/one"]);
        gone.unsent = Some("m1.2".into());
        let content = json!({ "msgtype": "m.image", "body": "a", "url": "mxc://lab/one" });
        for (sent_under, used) in [("m1.2", 0), ("m1.3", 1)] {
            let mut wanted = Wanted::of(std::slice::from_ref(&gone));
            let sent = event("$sent", &content, &json!({ "transaction_id": sent_under }));
            wanted.look_in_event(&gone.room, &sent);
            assert_eq!(wanted.used.len(), used, "{sent_under}");
        }
    }

    #[test]
    fn asked_in_vain_it_waits_longer_each_time_and_not_for_ever() {
        let mut one = left(&["$gone"], &["mxc://lab/one"]);
        let begun = 1_800_000_000_000;
        let mut now = begun;
        assert!(one.is_due(now, false));
        let mut waited = Vec::new();
        for _ in 0..8 {
            assert!(one.put_off(now, false));
            assert!(!one.is_due(now, true), "the server said to wait");
            waited.push((one.again - now) / 60_000);
            now = one.again;
            assert!(one.is_due(now, false));
        }
        assert_eq!(waited, [1, 5, 30, 120, 360, 1440, 1440, 1440]);
        // Cut off, it goes on as soon as there is a connection.
        assert!(one.put_off(now, true));
        assert!(!one.is_due(now, false));
        assert!(one.is_due(now, true));
        assert_eq!(one.again - now, 60_000, "from the start again");
        // The clock was years ahead when it was put off.
        assert!(one.is_due(now - 400 * ms(PAUSES[5]), false));
        assert!(!one.put_off(begun + ms(TRIED_FOR), false));
    }

    #[test]
    fn what_is_kept_is_read_again() {
        let mut one = left(
            &["$gone", "$correction"],
            &["mxc://lab/one", "mxc://lab/two"],
        );
        one.put_off(5, true);
        let mut other = left(&[], &["mxc://lab/three"]);
        other.unsent = Some("m1.2".into());
        let all = vec![one, other];
        let bytes = serde_json::to_vec(&all).unwrap();
        assert_eq!(serde_json::from_slice::<Vec<Left>>(&bytes).unwrap(), all);
        // As little as it can be with.
        let little = r#"[{"room":"!kiln:lab","events":["$gone"],"files":["mxc://lab/one"]}]"#;
        let little: Vec<Left> = serde_json::from_str(little).unwrap();
        assert_eq!(little, [left(&["$gone"], &["mxc://lab/one"])]);
    }

    const ROOM: &str = "!kiln:example.org";

    /// A homeserver that says `event` of the message `$gone` and answers a request to delete a
    /// file with `answer`, if it is one that takes them; and a device that is still to ask for a
    /// file of that message, having the room, with this state.
    async fn asking(
        takes: bool,
        event: Value,
        answer: ResponseTemplate,
        state: Value,
    ) -> (MockServer, DeletedFiles) {
        let (server, client) = signed_in().await;
        synced(&server, &client, &[(ROOM, state)], &json!({})).await;
        let versions = json!({ "versions": ["v1.11"], "unstable_features": { FEATURE: takes } });
        for (asked, at, answer) in [
            (
                "GET",
                "/client/versions$",
                ResponseTemplate::new(200).set_body_json(versions),
            ),
            (
                "GET",
                "/event/",
                ResponseTemplate::new(200).set_body_json(event),
            ),
            (
                "DELETE",
                "/unstable/org.matrix.msc2278/media/example.org/one$",
                answer,
            ),
        ] {
            Mock::given(method(asked))
                .and(path_regex(at))
                .respond_with(answer)
                .mount(&server)
                .await;
        }
        let mut one = left(&["$gone"], &["mxc://example.org/one"]);
        one.room = ROOM.try_into().unwrap();
        let files = DeletedFiles::new(&client, &Pausing::new(), vec![one]);
        (server, files)
    }

    fn message(content: &Value) -> Value {
        json!({
            "type": "m.room.message", "event_id": "$gone", "sender": "@me:example.org",
            "origin_server_ts": 1, "room_id": ROOM, "content": content,
        })
    }

    fn deleted() -> Value {
        let mut message = message(&json!({}));
        message["unsigned"] = json!({ "redacted_because": {
            "type": "m.room.redaction", "event_id": "$why", "sender": "@me:example.org",
            "origin_server_ts": 2, "redacts": "$gone", "content": {},
        } });
        message
    }

    /// How often the server was asked to delete a file.
    async fn asked(server: &MockServer) -> usize {
        let requests = server.received_requests().await.unwrap();
        let asked = requests
            .iter()
            .filter(|one| one.method.as_str() == "DELETE");
        asked.count()
    }

    #[tokio::test]
    async fn an_answer_settles_it_or_it_is_asked_again_later() {
        for (status, code, settled) in [
            (200, "", true),
            (403, "M_FORBIDDEN", true),
            (404, "M_NOT_FOUND", true),
            (409, "NET.OELE.MEDIA_IN_USE", true),
            (403, "M_USER_SUSPENDED", false),
            (429, "M_LIMIT_EXCEEDED", false),
            (500, "M_UNKNOWN", false),
            (502, "", false),
        ] {
            let answer = ResponseTemplate::new(status);
            let answer = answer.set_body_json(json!({ "errcode": code, "error": "why" }));
            let (server, files) = asking(true, deleted(), answer, json!([])).await;
            files.look(false).await;
            assert_eq!(asked(&server).await, 1, "{status} {code}");
            assert_eq!(lock(&files.left).is_empty(), settled, "{status} {code}");
            let store = files.client.state_store();
            let kept = store.get_custom_value(STORE_KEY).await.unwrap();
            assert_eq!(kept.is_none(), settled, "{status} {code}");
            // Not at once, also where the sync comes back.
            files.look(true).await;
            assert_eq!(asked(&server).await, 1, "{status} {code}");
            for left in lock(&files.left).iter_mut() {
                left.again = 0;
            }
            files.look(false).await;
            assert_eq!(
                asked(&server).await,
                if settled { 1 } else { 2 },
                "{status} {code}"
            );
        }
    }

    #[tokio::test]
    async fn nothing_is_asked_of_what_stands_or_where_it_is_not_offered() {
        let yes = || ResponseTemplate::new(200).set_body_json(json!({}));
        // It was not deleted after all: the app ended before that was queued.
        let picture = message(&json!({
            "msgtype": "m.image", "body": "a", "url": "mxc://example.org/one",
        }));
        let (server, files) = asking(true, picture, yes(), json!([])).await;
        files.look(false).await;
        assert_eq!(asked(&server).await, 0);
        assert!(lock(&files.left).is_empty());
        // The server does not take it.
        let (server, files) = asking(false, deleted(), yes(), json!([])).await;
        files.look(false).await;
        assert_eq!(asked(&server).await, 0);
        assert!(lock(&files.left).is_empty());
        // The same picture is in a pack of the room, which another app put there.
        let pack = json!([{
            "type": "m.room.image_pack", "state_key": "clay",
            "content": { "images": { "wave": { "url": "mxc://example.org/one" } } },
        }]);
        let (server, files) = asking(true, deleted(), yes(), pack).await;
        files.look(false).await;
        assert_eq!(asked(&server).await, 0);
        assert!(lock(&files.left).is_empty());
    }

    #[tokio::test]
    async fn one_that_is_being_deleted_is_not_looked_at_yet() {
        let yes = ResponseTemplate::new(200).set_body_json(json!({}));
        let (server, files) = asking(true, message(&json!({})), yes, json!([])).await;
        let files = Arc::new(files);
        let one = lock(&files.left)[0].clone();
        let begun = files.of_a_message(&one.room, one.events.clone(), one.files.clone());
        let begun = begun.await.unwrap();
        files.look(false).await;
        assert_eq!(lock(&files.left).len(), 1, "it would be found to stand");
        drop(begun);
        files.look(false).await;
        assert!(lock(&files.left).is_empty());
        assert_eq!(asked(&server).await, 0);
    }
}
