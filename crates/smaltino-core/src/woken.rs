//! What to say of one message when a device is woken for it and the app is not the one
//! that is asked.
//!
//! On iOS a push is handed to a small process of its own (a notification service
//! extension), beside the app or without it: it has seconds, little memory, and the
//! app's files. All the push says is which room and which event. [`announcement_for`]
//! turns those two into what the app would have announced, an [`Announcement`] put
//! together by the same code as the app's (`announcements.rs`); or into a call, when the
//! event is the word that someone started one and rings for the user, or tells them of it
//! (a [`Ring`], read as the app's `rings.rs` reads it: by whom, where, and until when); or
//! into nothing, when the user is not to be told; or into "unknown", when there is nothing
//! better to show than the words the push came with.
//!
//! It works on the stores the app made, possibly while the app is running on them, and is
//! built the way the SDK means a second process to be built:
//!
//! - A client of its own, which says so: the stores are locked between processes by the
//!   name of who holds them, and a lock held under the app's name ("main", the SDK's
//!   default) would keep nobody out.
//! - Two of the app's four stores, opened small and never made: the state, for the session
//!   and for what the device keeps (parental control), and the keys. Nothing is cached of
//!   events or media. (Only [`pictures_for`], asked after, for the pictures of who wrote
//!   and of the room, opens a third: the app's cache of pictures, where there is one.)
//! - The session restored with the one room loaded, not all of them.
//! - The SDK's `NotificationClient`, told that there are several processes. It asks the
//!   server for the event with a short sync of its own, into a state that lives in memory:
//!   what that sync brings is not written where the app keeps its own. A message whose
//!   key is not on the device yet has it fetch the key with a sync for keys, under the
//!   lock on the key store; while the app holds that lock it leaves the fetching to the
//!   app, and reads the message once the app has put the key in the store. That sync is
//!   on the app's own connection for keys (`encryption`, the SDK's one name for it), which
//!   it begins anew: the app goes on from where it left the connection, which the key
//!   store keeps, and not from where the app stood itself, a position from before that,
//!   which Asaroton refuses (`vendor/README.md`).
//!
//! Tokens that ran out. A session signed in at the server's own page (OAuth 2.0) has an
//! access token that runs out, and renewing it makes the old tokens worthless: renewed
//! here without the app knowing, the app's next renewal would be refused, and a refused
//! renewal is where the app takes itself for signed out and deletes what it keeps. So:
//!
//! - Given no [`SessionKeeper`], nothing is renewed: such a session is used for as long as
//!   its kept access token is good, and is "unknown" after.
//! - Given one (iOS's extension gives the keychain it shares with the app), the renewal is
//!   shared with the app as `renewals.rs` says: under the lock the app renews under too,
//!   kept by the keeper from inside the renewal, and taken from there where the app
//!   renewed first. Only when the server refused the token, and only with time enough left
//!   for it; once begun, a renewal is waited for to its end, even past the deadline (by at
//!   most [`RENEWAL_AT_MOST`]), so that its tokens are kept before the answer is given and
//!   the process perhaps suspended. A renewal whose tokens could not be kept uses none of
//!   them, and the answer is "unknown": the server keeps the old refresh token good until
//!   the new tokens are used, so the app renews with it after.
//!
//! A session signed in with a password or by single sign-on has a token that does not run
//! out, and works fully either way.
//!
//! In a browser ([`answer_in_browser`]) the second process is the site's service worker,
//! started for a push (Web Push) while no page of the site has the stores open. The stores
//! are the browser's databases (`IndexedDB`), which a page's core and the service worker
//! reach alike: that they never have them open at once is the web app's to see to, with a
//! lock of the browser's that a page's core holds for as long as it lives and the service
//! worker for as long as it reads (`web/public/sw.js`). The SDK's locks are taken all the
//! same, under this process's own name. What a service worker keeps is written a moment
//! later, never from inside a renewal: a token that ran out is renewed here all the same,
//! and the renewed session handed back unused. The caller keeps it and asks again with it,
//! as an app that could not keep what it renewed does.
//!
//! What it deliberately does not do:
//!
//! - It is not [`crate::App`]: no syncing that goes on, no room list, none of the tasks
//!   the app runs beside them (sending again, backing keys up, verifying, ringing).
//! - It does not look in the key backup, and does not take in history that someone
//!   shared: both can wait for the app.
//! - It does not choose between accounts. Whose push it is, is for the caller to know.
//!
//! One call at a time in a process: a second one waits for the first, within its own time.
//! Every call makes its client anew and lets go of it, so that nothing is held between
//! calls, in memory or of the stores.
//!
//! Where it is weak, as the SDK's way is (the tests in `tests/lab.rs` did not get it to
//! fail, which is not proof):
//!
//! - What the device's keys stand on (its Olm account) is read into memory when the
//!   session is restored, which is before the lock on the key store is asked for, and the
//!   SDK does not read it again when a process takes that lock for its first time. An
//!   app that wrote there in that moment and then let go of the lock has its change
//!   written over once keys are fetched here. A client per call keeps the moment short.
//! - What the sync for keys brings is taken in here, and the app is not told. The keys it
//!   finds in the store, and it starts its own sync for keys afresh when it next has the
//!   lock (both seen in the tests). What becomes of anything else that arrived here
//!   meanwhile, a request to verify for one, was not looked into.

#[cfg(not(target_family = "wasm"))]
use std::path::Path;
use std::{panic::AssertUnwindSafe, sync::Arc, time::Duration};

use futures_util::FutureExt;
use matrix_sdk::{
    Client, EncryptionState, Room, SessionChange,
    config::StoreConfig as Stores,
    cross_process_lock::CrossProcessLockConfig,
    executor::JoinHandle,
    ruma::{
        EventId,
        RoomId,
        events::{AnySyncMessageLikeEvent, AnySyncTimelineEvent},
        // (A browser has no clock of the kind the standard library asks.)
        time::Instant,
    },
    sliding_sync::VersionBuilder,
    store::RoomLoadSettings,
    timeout::timeout,
};
#[cfg(not(target_family = "wasm"))]
use matrix_sdk::{
    STATE_STORE_DATABASE_NAME, SqliteCryptoStore, SqliteMediaStore, SqliteStateStore,
    SqliteStoreConfig,
    media::{MediaFormat, MediaRequestParameters, MediaThumbnailSettings},
    ruma::{
        OwnedMxcUri, UInt, api::client::media::get_content_thumbnail::v3::Method,
        events::room::MediaSource,
    },
};
use matrix_sdk_ui::notification_client::{
    NotificationClient, NotificationEvent, NotificationItem, NotificationProcessSetup,
    NotificationStatus, RawNotificationEvent,
};
use tokio::sync::{Mutex, broadcast};
use vermiculatum::notification::Received;

use crate::{
    Announcement, Person, Ring, Session, SessionKeeper,
    announcements::{RoomTold, never_announced},
    parental,
    renewals::Shared,
    rings,
};

/// What a process that was woken for one message is to do about it.
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
// (For the browser's service worker: `{"kind": "announce", "announcement": …}`.)
#[serde(tag = "kind", rename_all = "snake_case")]
// One per call, handed straight to whoever asked; boxing the announcement would only
// complicate the generated bindings.
#[allow(clippy::large_enum_variant)]
pub enum Woken {
    /// Tell the user this.
    Announce {
        announcement: Announcement,
        /// Whether the user's settings give it a sound.
        noisy: bool,
    },
    /// Someone started a call: the user is rung for it, as a phone rings, or told of it
    /// (`ring.rings`), until `ring.until`. Woken for it only after that, the user was rung
    /// for a call that they did not answer here: a missed call. Whether they answered
    /// on another device, or the one who called gave up before, is not known here.
    Call {
        ring: Ring,
        /// Whether the user's settings give it a sound. (A ring is heard whatever they
        /// say, as in the app; what this says is for a call the user is only told of.)
        noisy: bool,
    },
    /// Tell the user nothing: their settings say so (a muted room, an edit, a reaction),
    /// the message was deleted, they wrote it themselves, the invitation was taken
    /// already, or parental control does not allow the room. Also when the sender is
    /// ignored, where a server hands such an event over at all; the lab servers do not,
    /// and then it is unknown.
    Nothing,
    /// Nothing is known beyond what the push said: the event was not found, could not be
    /// read in time, or something failed. The words the push came with are the best
    /// there is.
    Unknown,
}

/// The name this process holds the stores' locks by. Any name but the app's.
const HOLDER: &str = "woken";

/// One call at a time: two clients of one process would hold the locks by the same
/// name, and a lock held under one name keeps neither out.
static ONE_AT_A_TIME: Mutex<()> = Mutex::const_new(());

/// Held by a renewal of the tokens for as long as it lasts, also past the call that began
/// it, and waited for by the next call: for the same reason as [`ONE_AT_A_TIME`].
static RENEWING: Mutex<()> = Mutex::const_new(());

/// Less time than this left, and a token that ran out is not renewed here: what comes of
/// it can wait for the app.
const RENEWAL_NEEDS: Duration = Duration::from_secs(4);

/// How long a renewal that is under way when time is up is waited for, past the deadline:
/// iOS gives its extension 30 seconds, of which the extension gives the core 20.
pub const RENEWAL_AT_MOST: Duration = Duration::from_secs(6);

/// Whatever went wrong on the way; it ends as [`Woken::Unknown`] and a line in the log.
#[cfg(not(target_family = "wasm"))]
type Failed = Box<dyn std::error::Error + Send + Sync>;
/// (In the browser the SDK's errors may hold the browser's own, which stay in its thread.)
#[cfg(target_family = "wasm")]
type Failed = Box<dyn std::error::Error>;

/// What to tell the user about the event `event_id` in the room `room_id`, for which this
/// device was woken.
///
/// `session` is what the app kept, with its store where the stores are now
/// ([`Session::below`]), and `key` the key that store was made with, if any. With a
/// `keeper`, a token that ran out is renewed, as the top of this file says, and the
/// renewed session is handed to the keeper to keep; without, nothing is renewed.
///
/// The answer is there within `deadline`, whatever happens: when time is up, when anything
/// fails, when something in it panics, it is [`Woken::Unknown`]. Only a renewal that has
/// begun is waited for past it, by [`RENEWAL_AT_MOST`] at most.
#[cfg(not(target_family = "wasm"))]
pub async fn announcement_for(
    session: Session,
    key: Option<&[u8]>,
    room_id: &str,
    event_id: &str,
    deadline: Duration,
    keeper: Option<Arc<dyn SessionKeeper>>,
) -> Woken {
    answer(&session, key, room_id, event_id, deadline, keeper, false).await
}

/// What [`answer_in_browser`] hands back.
#[cfg(target_family = "wasm")]
#[derive(Debug, serde::Serialize)]
pub struct Answer {
    pub woken: Woken,
    /// The session, as `Session::to_json` writes it, with its tokens renewed on the way
    /// because they had run out. Nothing was asked with them: they are to be kept in place of
    /// what was given, before anything else, and asked with then. (The answer is
    /// [`Woken::Unknown`] then.)
    pub renewed: Option<String>,
}

/// What to tell the user about the event `event_id` in the room `room_id`, for which the
/// browser's service worker was woken, while no page of the site has the stores open: see
/// the top of this file. `session` is what the web app kept (`web/src/core/accounts.ts`),
/// with its stores in this browser's databases; these are not opened, and the answer is
/// [`Woken::Unknown`], where they are not there.
///
/// A session signed in at the server's own page whose token ran out has it renewed, and
/// comes back renewed and unused (`Answer::renewed`). Otherwise as [`announcement_for`]
/// with a keeper: within `deadline`, a renewal under way waited for past it.
#[cfg(target_family = "wasm")]
pub async fn answer_in_browser(
    session: Session,
    room_id: &str,
    event_id: &str,
    deadline: Duration,
) -> Answer {
    let keeper = Arc::new(HandedBack::new(&session));
    let woken = answer(
        &session,
        None,
        room_id,
        event_id,
        deadline,
        Some(keeper.clone()),
        true,
    )
    .await;
    Answer {
        woken,
        renewed: keeper.renewed(),
    }
}

/// The keeper of a session that is kept after the call, by whoever asked: what a renewal
/// would keep is held here, and handed back. Asked for the kept session (the SDK asks where
/// its store says that another process renewed since), it gives what it was given, or what
/// it holds since.
#[cfg(target_family = "wasm")]
struct HandedBack {
    user_id: String,
    given: String,
    renewed: std::sync::Mutex<Option<String>>,
}

#[cfg(target_family = "wasm")]
impl HandedBack {
    fn new(session: &Session) -> Self {
        Self {
            user_id: session.matrix.meta.user_id.to_string(),
            given: session.to_json(),
            renewed: std::sync::Mutex::default(),
        }
    }

    fn renewed(&self) -> Option<String> {
        self.renewed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

#[cfg(target_family = "wasm")]
impl SessionKeeper for HandedBack {
    fn kept(&self, user_id: String) -> Option<String> {
        (user_id == self.user_id).then(|| self.renewed().unwrap_or_else(|| self.given.clone()))
    }

    fn keep(&self, user_id: String, session: String) -> bool {
        if user_id != self.user_id {
            return false;
        }
        *self
            .renewed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(session);
        true
    }
}

/// [`announcement_for`] and [`answer_in_browser`]: with `hands_back`, renewed tokens are
/// not asked with here.
async fn answer(
    session: &Session,
    key: Option<&[u8]>,
    room_id: &str,
    event_id: &str,
    deadline: Duration,
    keeper: Option<Arc<dyn SessionKeeper>>,
    hands_back: bool,
) -> Woken {
    let started = Instant::now();
    let renewal = Renewal::default();
    // (On the heap: the SDK's futures are large, and a thread of the app's that asks
    // has little stack.)
    let looked_up = Box::pin(look_up(
        session,
        key,
        room_id,
        event_id,
        keeper,
        hands_back,
        &renewal,
        started + deadline,
    ));
    let woken = match timeout(AssertUnwindSafe(looked_up).catch_unwind(), deadline).await {
        Ok(Ok(Ok(woken))) => woken,
        Ok(Ok(Err(e))) => {
            tracing::warn!(room_id, event_id, "nothing known of the event: {e}");
            Woken::Unknown
        }
        Ok(Err(_)) => {
            tracing::error!(room_id, event_id, "looking the event up panicked");
            Woken::Unknown
        }
        Err(_) => {
            tracing::warn!(
                room_id,
                event_id,
                "the event was not looked up in {deadline:?}"
            );
            Woken::Unknown
        }
    };
    renewal.over().await;
    let outcome = match &woken {
        Woken::Announce { .. } => "announce",
        Woken::Call { .. } => "call",
        Woken::Nothing => "nothing",
        Woken::Unknown => "unknown",
    };
    tracing::debug!(
        room_id,
        event_id,
        outcome,
        "woken for an event, answered in {:?}",
        started.elapsed()
    );
    woken
}

// (One argument more than the lint allows: each is one of the caller's.)
#[allow(clippy::too_many_arguments)]
async fn look_up(
    session: &Session,
    key: Option<&[u8]>,
    room_id: &str,
    event_id: &str,
    keeper: Option<Arc<dyn SessionKeeper>>,
    hands_back: bool,
    renewal: &Renewal,
    until: Instant,
) -> Result<Woken, Failed> {
    let room_id = <&RoomId>::try_from(room_id)?;
    let event_id = <&EventId>::try_from(event_id)?;
    let _one_at_a_time = ONE_AT_A_TIME.lock().await;
    // (A renewal of an earlier call that was given up on goes first.)
    drop(RENEWING.lock().await);

    let client = client(session, key, false).await?;
    let newest = match &keeper {
        Some(_) => crate::renewals::newest(&client, session.clone()).await,
        None => session.clone(),
    };
    let session = &newest;
    let rooms = RoomLoadSettings::One(room_id.to_owned());
    let mut shared = None;
    match (&session.oauth_client, keeper) {
        (Some(app_id), keeper) => {
            // Before the restore, which takes the lock up and may find that the app has
            // renewed since the session was read.
            if let Some(keeper) = keeper {
                shared = Some(Shared::begin(&client, HOLDER, keeper, Some(session.clone())).await?);
            }
            crate::oauth::restore(&client, session, app_id, rooms).await?;
        }
        (None, _) => {
            client
                .restore_session_with(session.matrix.clone(), rooms)
                .await?;
        }
    }
    let mut changes = client.subscribe_to_session_changes();
    let found = find(&client, session, room_id, event_id).await;
    let Some(shared) = shared else { return found };
    if matches!(
        found,
        Ok(Woken::Announce { .. } | Woken::Call { .. } | Woken::Nothing)
    ) || !ran_out(&mut changes)
    {
        return found;
    }

    // The server refused the access token: it ran out (or the app's renewal ended it, and
    // the app has not kept what it renewed yet, which the renewal finds out under the lock).
    if until.saturating_duration_since(Instant::now()) < RENEWAL_NEEDS {
        tracing::info!("the token ran out, with too little time left to renew it");
        return Ok(Woken::Unknown);
    }
    if !renewal.renew(&client).await {
        return Ok(Woken::Unknown);
    }
    if shared.could_not_keep() {
        // Used here, the new tokens would end the old refresh token, which the app still
        // holds: they are not, and the app renews with it after.
        tracing::warn!("the renewed tokens could not be kept; nothing more is asked with them");
        return Ok(Woken::Unknown);
    }
    if hands_back {
        // The same, for a caller that keeps them after the call, and then asks again.
        tracing::info!("the token ran out and was renewed; handed back to be kept first");
        return Ok(Woken::Unknown);
    }
    find(&client, session, room_id, event_id).await
}

/// Whether the server refused the access token since `changes` began.
fn ran_out(changes: &mut broadcast::Receiver<SessionChange>) -> bool {
    use broadcast::error::TryRecvError;
    loop {
        match changes.try_recv() {
            Ok(SessionChange::UnknownToken(_)) => return true,
            // (Only the newest is kept of what came faster than it was read.)
            Ok(_) | Err(TryRecvError::Lagged(_)) => {}
            Err(TryRecvError::Empty | TryRecvError::Closed) => return false,
        }
    }
}

/// A renewal of the tokens in this call, which outlives the call when time is up before
/// it is done.
#[derive(Default)]
struct Renewal(Mutex<Option<JoinHandle<bool>>>);

impl Renewal {
    /// Renews `client`'s tokens, or takes up those the app renewed and kept: in a task of
    /// its own, so that it is not cut off when the call is. Says whether it went well.
    async fn renew(&self, client: &Client) -> bool {
        let mut slot = self.0.lock().await;
        let renewing = RENEWING.lock().await;
        let client = client.clone();
        let task = slot.insert(matrix_sdk::executor::spawn(async move {
            let _renewing = renewing;
            let started = Instant::now();
            match client.oauth().refresh_access_token().await {
                Ok(()) => {
                    tracing::info!(
                        "the token ran out; renewed, or what the app renewed taken up, in {:?}",
                        started.elapsed()
                    );
                    true
                }
                Err(e) => {
                    tracing::warn!("the token ran out, and was not renewed: {e}");
                    false
                }
            }
        }));
        let renewed = task.await.unwrap_or(false);
        *slot = None;
        renewed
    }

    /// Waits for a renewal still under way after the call was given up on, for
    /// [`RENEWAL_AT_MOST`] at most.
    async fn over(&self) {
        let mut slot = self.0.lock().await;
        if let Some(task) = slot.as_mut() {
            tracing::info!("time is up while the tokens are renewed; waiting for the renewal");
            if timeout(task, RENEWAL_AT_MOST).await.is_err() {
                tracing::warn!("a renewal of the tokens did not end in {RENEWAL_AT_MOST:?}");
            }
        }
    }
}

/// What the server and the device's keys say of the event, with the session as it is now.
async fn find(
    client: &Client,
    session: &Session,
    room_id: &RoomId,
    event_id: &EventId,
) -> Result<Woken, Failed> {
    // Asked of the server and read with the keys on this device; the SDK does the rest
    // (see the top of this file).
    let notifications =
        NotificationClient::new(client.clone(), NotificationProcessSetup::MultipleProcesses)
            .await?;
    let item = match notifications.get_notification(room_id, event_id).await? {
        NotificationStatus::Event(item) => item,
        NotificationStatus::EventFilteredOut => {
            return call_passed_over(client, &notifications, session, room_id, event_id).await;
        }
        NotificationStatus::EventRedacted => return Ok(Woken::Nothing),
        NotificationStatus::EventNotFound => return Ok(Woken::Unknown),
    };
    if let NotificationEvent::Timeline(event) = &item.event {
        if never_announced(event, &session.matrix.meta.user_id) {
            return Ok(Woken::Nothing);
        }
        // Still as it was sent: the key did not come in the time the SDK gives it.
        if matches!(
            **event,
            AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomEncrypted(_))
        ) {
            return Ok(Woken::Unknown);
        }
    }
    // Parental control, which only the app can open: here it holds whenever it is on.
    // The room as the server has it now, or else as the app last kept it.
    let Some(rules) = parental::kept_rules(client).await else {
        return Ok(Woken::Unknown);
    };
    let room = notifications
        .get_room(room_id)
        .or_else(|| client.get_room(room_id));
    let is_invitation = matches!(item.event, NotificationEvent::Invite(_));
    if !rules.announces(room.as_ref(), is_invitation) {
        return Ok(Woken::Nothing);
    }
    // The word that a call has started, for the user: a ring, not a message. (Rung as the
    // room is, where the word does not say: see `rings.rs`.)
    if let RawNotificationEvent::Timeline(raw) = &item.raw_event
        && let Some(heard) = rings::heard_of(
            raw,
            &session.matrix.meta.user_id,
            room.as_ref().is_none_or(rings::in_two),
            crate::clock::of(client).by(raw),
        )
    {
        // An invitation that is an ordinary event here counts for nothing, nor one whose slot
        // is not open (the room's state as the server has it now: MSC4075).
        if !heard.counts(client).await || !slot_open(&heard, room.as_ref()).await {
            return Ok(Woken::Nothing);
        }
        let caller = Person {
            user_id: heard.caller.to_string(),
            display_name: item.sender_display_name.map(crate::bidi::cleaned),
            avatar_url: item.sender_avatar_url,
        };
        return Ok(Woken::Call {
            noisy: item.is_noisy.unwrap_or(false),
            ring: heard.of_one_caller(room.as_ref()).await.ring(
                room_id,
                crate::bidi::cleaned(item.room_computed_display_name),
                item.room_avatar_url,
                caller,
            ),
        });
    }
    // Any other invitation of the newer shape is nothing to tell of: one not for the user;
    // nor is a word of a call taken back.
    if let RawNotificationEvent::Timeline(raw) = &item.raw_event
        && (rings::is_invitation(raw)
            || raw.get_field::<String>("type").ok().flatten().as_deref()
                == Some(rings::INVITE_TYPE)
            || matches!(rings::received_in(raw), Some(Received::Withdrawn { .. })))
    {
        return Ok(Woken::Nothing);
    }
    Ok(Woken::Announce {
        noisy: item.is_noisy.unwrap_or(false),
        announcement: announcement(room_id, *item),
    })
}

/// What an event that the user's settings pass over is after all, where it is the word that
/// a call has started, for the user: a ring, or a call they are told of. The app rings for
/// that whatever the settings say (`rings.rs`), and no server's rules know of it yet
/// (MSC4075): in an encrypted room the server announces it as something encrypted, which
/// in a conversation of two comes with a sound, and the device, once it has read it, finds
/// no rule for it and passes it over. So the event is asked for once more, here, and read.
/// Only in a room that is (or may be) encrypted: in a plain one the server went by the same
/// rules as the device, and a call it passed over was not announced to begin with. Nothing
/// where it is anything else, or cannot be fetched or read.
async fn call_passed_over(
    client: &Client,
    notifications: &NotificationClient,
    session: &Session,
    room_id: &RoomId,
    event_id: &EventId,
) -> Result<Woken, Failed> {
    let Some(room) = notifications
        .get_room(room_id)
        .or_else(|| client.get_room(room_id))
    else {
        return Ok(Woken::Nothing);
    };
    if matches!(room.encryption_state(), EncryptionState::NotEncrypted) {
        return Ok(Woken::Nothing);
    }
    let event = match room.event(event_id, None).await {
        Ok(event) => event,
        Err(e) => {
            tracing::debug!(%event_id, "an event passed over could not be fetched again: {e}");
            return Ok(Woken::Nothing);
        }
    };
    let Some(heard) = rings::heard_of(
        event.raw(),
        &session.matrix.meta.user_id,
        rings::in_two(&room),
        crate::clock::of(client).by(event.raw()),
    ) else {
        return Ok(Woken::Nothing);
    };
    if !heard.counts(client).await || !heard.slot_open(&room).await {
        return Ok(Woken::Nothing);
    }
    // (Where the SDK passed it over for its sender, it stays passed over.)
    if client.is_user_ignored(&heard.caller).await {
        return Ok(Woken::Nothing);
    }
    let Some(rules) = parental::kept_rules(client).await else {
        return Ok(Woken::Unknown);
    };
    if !rules.announces(Some(&room), false) {
        return Ok(Woken::Nothing);
    }
    let caller = Person::in_room(&room, &heard.caller).await;
    let ring = heard.of_one_caller(Some(&room)).await.ring(
        room_id,
        room.cached_display_name()
            .map_or_default(|name| crate::bidi::cleaned(name.to_string())),
        room.avatar_url().map(|url| url.to_string()),
        caller,
    );
    tracing::debug!(%event_id, "a call that the settings pass over, said all the same");
    Ok(Woken::Call { ring, noisy: false })
}

/// Whether the slot of what was heard is open in `room` (`rings::Heard::slot_open`); where the
/// room is not known here, that cannot be told, and it is.
async fn slot_open(heard: &rings::Heard, room: Option<&Room>) -> bool {
    match room {
        Some(room) => heard.slot_open(room).await,
        None => true,
    }
}

/// Small square versions of the pictures `mxc_uris` (of who wrote, of the room), at most
/// `size` pixels wide and high as the homeserver scales them, for a process that was woken
/// for something in the room `room_id` and shows it with them: iOS's extension, which puts
/// them on the notification once [`announcement_for`] has said what it is about. In the
/// order asked, each `None` that could not be had in time, or at all.
///
/// A client of its own, as [`announcement_for`]'s, on the same stores and the app's cache
/// of pictures: a picture the app holds at that size is taken from there, and one fetched
/// is kept there for the app. Nothing is renewed, whatever is given: a token that ran out
/// has no pictures (`announcement_for`, asked first, renews it where it may). Within
/// `deadline`, whatever happens; nothing is held after.
#[cfg(not(target_family = "wasm"))]
pub async fn pictures_for(
    session: Session,
    key: Option<&[u8]>,
    room_id: &str,
    mxc_uris: &[String],
    size: u32,
    deadline: Duration,
) -> Vec<Option<Vec<u8>>> {
    let started = Instant::now();
    // (On the heap, as `answer`'s.)
    let fetched = Box::pin(fetch_pictures(
        &session,
        key,
        room_id,
        mxc_uris,
        size,
        started + deadline,
    ));
    let pictures = match AssertUnwindSafe(fetched).catch_unwind().await {
        Ok(Ok(pictures)) => pictures,
        Ok(Err(e)) => {
            tracing::warn!(room_id, "no pictures: {e}");
            vec![None; mxc_uris.len()]
        }
        Err(_) => {
            tracing::error!(room_id, "fetching pictures panicked");
            vec![None; mxc_uris.len()]
        }
    };
    tracing::debug!(
        room_id,
        "{} of {} pictures in {:?}",
        pictures.iter().flatten().count(),
        mxc_uris.len(),
        started.elapsed()
    );
    pictures
}

/// [`pictures_for`], until `until`.
#[cfg(not(target_family = "wasm"))]
async fn fetch_pictures(
    session: &Session,
    key: Option<&[u8]>,
    room_id: &str,
    mxc_uris: &[String],
    size: u32,
    until: Instant,
) -> Result<Vec<Option<Vec<u8>>>, Failed> {
    let left = || until.saturating_duration_since(Instant::now());
    let room_id = <&RoomId>::try_from(room_id)?;
    let restored = async {
        // As `look_up`: one client at a time, and a renewal under way goes first.
        let one_at_a_time = ONE_AT_A_TIME.lock().await;
        drop(RENEWING.lock().await);
        let client = client(session, key, true).await?;
        let rooms = RoomLoadSettings::One(room_id.to_owned());
        match &session.oauth_client {
            Some(app_id) => crate::oauth::restore(&client, session, app_id, rooms).await?,
            None => {
                client
                    .restore_session_with(session.matrix.clone(), rooms)
                    .await?;
            }
        }
        Ok::<_, Failed>((one_at_a_time, client))
    };
    // (On the heap: the restore of SDK 0.20 is a large future.)
    let (_one_at_a_time, client) = Box::pin(timeout(restored, left()))
        .await
        .map_err(|_| "no client in time")??;
    let size = UInt::from(size);
    let media = client.media();
    let asked = mxc_uris.iter().map(|uri| {
        let request = MediaRequestParameters {
            source: MediaSource::Plain(OwnedMxcUri::from(uri.as_str())),
            // As the app asks for a picture of someone (`App::avatar`), so that what it
            // keeps is found here.
            format: MediaFormat::Thumbnail(MediaThumbnailSettings::with_method(
                Method::Crop,
                size,
                size,
            )),
        };
        let media = &media;
        async move {
            let fetch = media.get_media_content(&request, true).into_future();
            match timeout(fetch, left()).await {
                Ok(Ok(bytes)) => Some(bytes),
                Ok(Err(e)) => {
                    tracing::debug!(uri, "no picture: {e}");
                    None
                }
                Err(_) => {
                    tracing::debug!(uri, "no picture in time");
                    None
                }
            }
        }
    });
    Ok(futures_util::future::join_all(asked).await)
}

/// What the SDK names the app's cache of pictures in its folder of stores (it does not say
/// so outside the crate).
#[cfg(not(target_family = "wasm"))]
const MEDIA_STORE_DATABASE_NAME: &str = "matrix-sdk-media.sqlite3";

/// A client on the app's stores that is fit for a second process: see the top of this
/// file for what it has and what it leaves out. With `cached`, also on the app's cache of
/// pictures where there is one ([`pictures_for`]); never made where there is none.
async fn client(session: &Session, key: Option<&[u8]>, cached: bool) -> Result<Client, Failed> {
    // Not with a server on plain HTTP where the app takes HTTPS only (`transport.rs`): the
    // session stays as it is, as the app leaves it.
    crate::transport::check_kept(&session.homeserver).map_err(|e| e.to_string())?;
    // Opening a store that is not there would make one, empty, and a device with new
    // keys in it. The app's files were moved, or it signed out: nothing to go by.
    #[cfg(not(target_family = "wasm"))]
    let (state, keys, media) = {
        if !Path::new(&session.store)
            .join(STATE_STORE_DATABASE_NAME)
            .is_file()
        {
            return Err(format!("no store at {}", session.store).into());
        }
        let small = SqliteStoreConfig::with_low_memory_config(&session.store).key(key);
        let (state, keys) = tokio::try_join!(
            SqliteStateStore::open_with_config(&small),
            SqliteCryptoStore::open_with_config(&small),
        )?;
        let media = if cached
            && Path::new(&session.store)
                .join(MEDIA_STORE_DATABASE_NAME)
                .is_file()
        {
            Some(SqliteMediaStore::open_with_config(&small).await?)
        } else {
            None
        };
        (state, keys, media)
    };
    // (The browser's: its databases, which the web app makes without a key.)
    #[cfg(target_family = "wasm")]
    let (state, keys) = {
        let _ = (key, cached);
        if !browser_stores_there(&session.store).await? {
            return Err(format!("no store named {}", session.store).into());
        }
        let state = matrix_sdk_indexeddb::IndexeddbStateStore::builder()
            .name(session.store.clone())
            .build()
            .await
            .map_err(|e| e.to_string())?;
        let keys = matrix_sdk_indexeddb::IndexeddbCryptoStore::open_with_name(&session.store)
            .await
            .map_err(|e| e.to_string())?;
        (state, keys)
    };
    let holder = CrossProcessLockConfig::multi_process(HOLDER);
    let stores = Stores::new(holder.clone())
        .state_store(state)
        .crypto_store(keys);
    #[cfg(not(target_family = "wasm"))]
    let stores = match media {
        Some(media) => stores.media_store(media),
        None => stores,
    };
    let builder = Client::builder()
        // As resuming the app: the address found at sign-in, and nothing asked.
        .homeserver_url(&session.homeserver)
        .sliding_sync_version_builder(VersionBuilder::Unstable)
        .store_config(stores)
        .cross_process_store_config(holder)
        // History that someone shared is fetched and taken in by the app.
        .with_enable_share_history_on_invite(false);
    #[cfg(not(target_family = "wasm"))]
    let builder = builder.http_client(crate::http::client()?);
    Ok(builder.build().await?)
}

/// Whether this browser has the databases of the store named `store`: those of the state
/// and of the keys (`matrix-sdk-indexeddb` names them after the store).
#[cfg(target_family = "wasm")]
async fn browser_stores_there(store: &str) -> Result<bool, Failed> {
    use js_sys::{Array, Function, Promise, Reflect};
    use wasm_bindgen::{JsCast, JsValue};

    let failed =
        |e: JsValue| -> Failed { format!("the databases could not be listed: {e:?}").into() };
    let factory = Reflect::get(&js_sys::global(), &"indexedDB".into()).map_err(failed)?;
    let databases: Function = Reflect::get(&factory, &"databases".into())
        .map_err(failed)?
        .dyn_into()
        .map_err(failed)?;
    let listed: Promise = databases
        .call0(&factory)
        .map_err(failed)?
        .dyn_into()
        .map_err(failed)?;
    let listed = wasm_bindgen_futures::JsFuture::from(listed)
        .await
        .map_err(failed)?;
    let names: Vec<String> = Array::from(&listed)
        .iter()
        .filter_map(|database| Reflect::get(&database, &"name".into()).ok()?.as_string())
        .collect();
    Ok(["matrix-sdk-state", "matrix-sdk-crypto"]
        .iter()
        .all(|kind| names.contains(&format!("{store}::{kind}"))))
}

/// What the SDK found, as the app announces it.
fn announcement(room_id: &RoomId, item: NotificationItem) -> Announcement {
    let room = RoomTold {
        id: room_id.to_string(),
        name: crate::bidi::cleaned(item.room_computed_display_name),
        avatar: item.room_avatar_url,
        is_direct: item.is_direct_message_room,
    };
    let sender = Person {
        user_id: item.event.sender().to_string(),
        display_name: item.sender_display_name.map(crate::bidi::cleaned),
        avatar_url: item.sender_avatar_url,
    };
    let actions = item.actions.unwrap_or_default();
    match &item.event {
        NotificationEvent::Timeline(event) => Announcement::of_event(room, sender, event, &actions),
        NotificationEvent::Invite(_) => Announcement::of_invitation(room, sender, &actions),
    }
}
