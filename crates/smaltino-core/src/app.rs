use std::{collections::HashMap, future::IntoFuture, sync::Arc, time::Duration};

#[cfg(target_family = "wasm")]
use matrix_sdk::cross_process_lock::CrossProcessLockConfig;
use matrix_sdk::{
    Client, SessionChange,
    authentication::oauth::error::{OAuthError, OAuthTokenRevocationError},
    encryption::{BackupDownloadStrategy, EncryptionSettings},
    ruma::{TransactionId, time::Instant},
    send_queue::{RoomSendQueueUpdate, SendQueueUpdate},
    sliding_sync::VersionBuilder,
    store::RoomLoadSettings,
    timeout::timeout,
};
use matrix_sdk_ui::{
    room_list_service::State as ListState,
    sync_service::{State, SyncService},
};
use serde::Serialize;
use tokio::sync::{broadcast::error::RecvError, watch};

use crate::{
    Callback, Error, Result, Session, SessionKeeper, Subscription,
    announcements::Announcer,
    clock::Learning,
    deleted_files::DeletingFiles,
    devices::DevicesChanged,
    full_rooms::FullRooms,
    ignored::Ignored,
    nudges::Nudging,
    parental::Guard,
    pause::Pausing,
    renewals::{self, Shared},
    restricted::Restrictions,
    rings::Ringer,
    session_end::{self, SessionEnd},
    verification::Verifier,
};

mod sync_log;
use sync_log::SyncLog;

/// Where the local store (keys, room state, event cache) of a device lives.
#[derive(Clone, Debug)]
pub struct StoreConfig {
    /// In the browser, a prefix for the `IndexedDB` databases; natively, a directory. Every
    /// sign-in creates a fresh store below it, because a store belongs to exactly one device.
    pub base: String,
    /// A key of 32 random bytes that encrypts the store at rest, when set; the app keeps it
    /// (on Android, sealed by a key in the system's keystore). A store is opened with the
    /// key it was made with, or with none if it was made without: there is no changing it
    /// afterwards. Used as it is, not stretched as a passphrase someone chose would have to
    /// be, so that opening the store costs nothing.
    pub key: Option<Vec<u8>>,
}

/// Whether the client is keeping up with the server.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SyncState {
    Idle,
    Running,
    Offline,
    Stopped,
    Error {
        message: String,
    },
    /// The server no longer knows this device: it was signed out from another one, or by
    /// the server's administrator. Nothing more will come; the session is to be forgotten
    /// and the user asked to sign in again.
    SignedOut,
    /// The server ended this device's sign-in but kept the device (a "soft logout"). Nothing
    /// more will come with this session. The user is to sign in again as the same account
    /// on this device ([`App::login_again`], [`App::begin_oauth_again`],
    /// [`App::begin_sso_again`]), which keeps its keys and what its store holds: the app
    /// keeps both, and the session, until then (`session_end.rs`).
    SignInAgain,
}

impl From<State> for SyncState {
    fn from(state: State) -> Self {
        match state {
            State::Idle => Self::Idle,
            State::Running => Self::Running,
            State::Offline => Self::Offline,
            State::Terminated => Self::Stopped,
            State::Error(e) => Self::Error {
                message: e.to_string(),
            },
        }
    }
}

/// How long a search that looked too early waits for the server ([`App::caught_up`]).
const CATCHING_UP_MAY_TAKE: Duration = Duration::from_secs(120);
/// What came is taken as put away once no room has been told of for this long.
const PUT_AWAY_AFTER: Duration = Duration::from_millis(400);
/// And after this long in any case: a busy account is told of something all the time.
const PUTTING_AWAY_MAY_TAKE: Duration = Duration::from_secs(5);

/// How long signing out waits for message keys to reach the backup before giving up on it.
const BACKUP_BEFORE_LOGOUT: Duration = Duration::from_secs(20);

/// How long each thing asked of the server on the way out may take, the sign-out itself
/// among them. The SDK gives up at once on a server it cannot connect to, but goes on asking
/// one that answers with a fault (the proxy before a server that is gone: 502) for a quarter
/// of an hour, with the user waiting to be signed out.
const PARTING: Duration = Duration::from_secs(15);

/// What the server says to something asked on the way out, or [`Error::NoAnswer`] once that
/// has taken as long as it may.
pub(crate) async fn while_leaving<T>(asked: impl Future<Output = Result<T>>) -> Result<T> {
    timeout(asked, PARTING)
        .await
        .unwrap_or(Err(Error::NoAnswer))
}

/// One signed-in device: the entry point for a user interface.
pub struct App {
    pub(crate) client: Client,
    /// This device's clock beside the homeserver's (`clock.rs`).
    pub(crate) clock: Learning,
    pub(crate) sync: Arc<SyncService>,
    session: Session,
    _key_backup: Subscription,
    _resend: Subscription,
    sync_log: Arc<SyncLog>,
    restored_memberships: Option<Subscription>,
    _resend_after_failures: Subscription,
    /// What waits for somebody's changed identity to be settled (`held.rs`).
    pub(crate) held: crate::held::Held,
    /// The people the user ignores, for the timelines.
    pub(crate) ignored: Ignored,
    _ignored: Subscription,
    /// What the user tells others, taken up as it changes; their presence kept up.
    pub(crate) presenting: crate::privacy::Presenting,
    /// The theme chosen here, until sync brings it back (`theme_choice.rs`).
    pub(crate) theme_here: Arc<crate::theme_choice::ChosenHere>,
    /// The user's own lists of conversations (`own_lists.rs`).
    pub(crate) own_lists: Arc<crate::own_lists::OwnLists>,
    /// Held while something the user set is read from the account's data, changed and written
    /// back, so that two changes made in a row neither undo one another nor arrive in the
    /// other order: how pictures show, rooms for adults, and sticker packs.
    pub(crate) setting: tokio::sync::Mutex<()>,
    pub(crate) verifier: Arc<Verifier>,
    /// What wakes the encryption sync, for whoever waits for something that comes with it
    /// (`nudges.rs`).
    pub(crate) nudging: Nudging,
    pub(crate) full_rooms: Arc<FullRooms>,
    /// The rooms of `full_rooms` asked for again whenever the sync stops or starts.
    _full_rooms_kept: Subscription,
    /// The rooms of `full_rooms` read before the open one, let go of when their time is up.
    _full_rooms_let_go: Subscription,
    /// The gaps that limited sync answers leave before what is unread, filled so that it is
    /// counted (`unread_gaps.rs`).
    _gaps_filled: Subscription,
    pub(crate) gaps: Arc<crate::unread_gaps::Filling>,
    pub(crate) announcer: Announcer,
    pub(crate) ringer: Ringer,
    pub(crate) parental: Guard,
    /// Whether the invitations are folded away in the list (`invites.rs`).
    pub(crate) invitations: Arc<crate::invites::Invitations>,
    pub(crate) devices_changed: DevicesChanged,
    /// What is known of links: see `previews.rs`.
    pub(crate) previews: std::sync::Mutex<crate::previews::Known>,
    /// Whether the homeserver makes previews of links, once it said (`previews.rs`).
    pub(crate) previews_made: tokio::sync::OnceCell<bool>,
    /// The servers through which rooms that were found can be joined: see `directory.rs`.
    pub(crate) ways_in: std::sync::Mutex<
        std::collections::HashMap<
            matrix_sdk::ruma::OwnedRoomId,
            Vec<matrix_sdk::ruma::OwnedServerName>,
        >,
    >,
    /// The spaces half read, for their next rooms: see `spaces.rs`.
    pub(crate) space_walks: std::sync::Mutex<crate::spaces::Walks>,
    /// A reset of the account's identity that waits for the password or an approval: see
    /// `security.rs`.
    pub(crate) identity_reset:
        std::sync::Mutex<Option<std::sync::Arc<crate::security::WaitingReset>>>,
    /// What is left of one that the server took, but that failed after that
    /// (`reset_left.rs`).
    pub(crate) identity_reset_left: Arc<crate::reset_left::ResetLeft>,
    /// What asks other services than the homeserver, once something is wanted of one
    /// (`outside.rs`).
    pub(crate) outside: std::sync::OnceLock<crate::outside::Outside>,
    /// The pictures of the last ZIP or selection of files that was looked at.
    pub(crate) pictures_looked_at: std::sync::Mutex<crate::stickers::Looked>,
    /// The account's notification settings, made once and kept: they follow what sync
    /// brings and what is changed here (`hearing.rs`).
    pub(crate) notification_settings:
        tokio::sync::OnceCell<matrix_sdk::notification_settings::NotificationSettings>,
    /// Held by a change of how much is heard of a room until it is back (`tending.rs`).
    pub(crate) hearing_changes: tokio::sync::Mutex<()>,
    /// The email addresses on their way onto the account (`emails.rs`).
    pub(crate) mailings: crate::emails::Mailings,
    /// The encrypted rooms whose history this device has loaded back to the start, while
    /// it searched further back (`search.rs`).
    pub(crate) searched_to_start:
        std::sync::Mutex<std::collections::HashSet<matrix_sdk::ruma::OwnedRoomId>>,
    /// What the server said a room keeps pinned, for the rooms whose pinned state this
    /// device did not hold yet when it was asked, and those whose pins it changed
    /// (`pins.rs`).
    pub(crate) pinned_at_server: Arc<
        std::sync::Mutex<
            std::collections::HashMap<matrix_sdk::ruma::OwnedRoomId, crate::pins::Said>,
        >,
    >,
    /// What the server said pinned messages are that this device holds from before a gap in
    /// what sync brought (`pins.rs`).
    pub(crate) pinned_as_said: Arc<crate::pins::AsSaid>,
    /// Whose turn it is to change a room's pinned messages: one change at a time in each
    /// room (`pins.rs`), apart from the turns to send in it.
    pub(crate) pin_turns: crate::turns::Turns,
    /// The emoji picked on this device before the account's list came back with them
    /// (`recent_emoji.rs`).
    pub(crate) emoji_picked_here: crate::recent_emoji::PickedHere,
    /// Whether the server's `/versions` was asked again, past the SDK's day-long cache, for
    /// the search's extension (`search.rs`).
    pub(crate) versions_asked_again: std::sync::atomic::AtomicBool,
    /// The files of deleted messages that the server is still to delete (`deleted_files.rs`).
    pub(crate) deleting_files: DeletingFiles,
    /// Where the app stands between awake and paused (`pause.rs`).
    pub(crate) pausing: Arc<Pausing>,
    /// Whether the server's admin locked or suspended the account (`restricted.rs`).
    pub(crate) restrictions: Restrictions,
    _restrictions: Subscription,
    /// Whose turn it is to send, in each room with a conversation open (`turns.rs`).
    pub(crate) turns: crate::turns::Turns,
    #[cfg(not(target_family = "wasm"))]
    _brought: Subscription,
    /// Renewals of the tokens shared with another process, where the app asked for it
    /// (`renewals.rs`).
    pub(crate) shared: Option<Arc<Shared>>,
    /// The kinds of account data sync has brought, for developer mode (`sources.rs`).
    pub(crate) account_data_seen: Arc<std::sync::Mutex<crate::sources::Seen>>,
    /// The status fields the server said someone does not have (`status.rs`).
    pub(crate) statuses_unset: Arc<crate::status::Unset>,
    _statuses_unset: Subscription,
    /// How the server ended this device's sign-in, once it has (`session_end.rs`).
    pub(crate) ended: watch::Sender<Option<SessionEnd>>,
    _session_end: Subscription,
    /// The agreement to the community rules on its way to the account's data, where it
    /// could not be written when it was made (`rules.rs`).
    pub(crate) rules_on_their_way: std::sync::Mutex<Option<Subscription>>,
}

/// The service that syncs `client`.
///
/// Every start begins its sliding sync anew, and does not go on from where the last one
/// stood. The SDK keeps that position when a sync is answered, and writes the events the
/// answer brought to its store a moment later, by itself: a page loaded again (or an app
/// stopped) in between goes on from after events it never kept, and the server does not send
/// them twice. Seen as a message that was not there after a reload
/// (.lab/findings/room-order-after-reload-2026-11-13). Begun anew, the server says where each
/// conversation stands, and what is missing is fetched.
async fn sync_from_anew(client: &Client) -> Result<SyncService> {
    Ok(SyncService::builder(client.clone())
        .with_offline_mode()
        .with_share_pos(false)
        .build()
        .await?)
}

/// Puts the key of a message into the backup as soon as the message is sent.
///
/// Over sliding sync the SDK uploads new keys only when the next response of its encryption
/// sync arrives, which can be half a minute later. A tab closed or a device lost in that
/// time would leave the message unreadable on a device that signs in afterwards.
fn back_up_keys_after_sending(client: &Client) -> Subscription {
    let mut updates = client.send_queue().subscribe();
    let backups = client.encryption().backups();
    Subscription::spawn(async move {
        loop {
            match updates.recv().await {
                Ok(SendQueueUpdate {
                    update: RoomSendQueueUpdate::SentEvent { .. },
                    ..
                })
                | Err(RecvError::Lagged(_)) => {
                    if backups.are_enabled().await
                        && let Err(e) = backups.wait_for_steady_state().await
                    {
                        tracing::warn!("message keys could not be backed up yet: {e}");
                    }
                }
                Ok(_) => {}
                Err(RecvError::Closed) => break,
            }
        }
    })
}

/// Sends what is still waiting to be sent whenever syncing starts or starts again.
///
/// When a message cannot be sent for lack of a connection, the SDK stops the send queue of
/// that room and leaves it to the application to start it again. Nothing did, so a message
/// written while offline stayed unsent after the connection was back, and so did every
/// later message in that room. Syncing again is the sign that the server can be reached.
fn resume_sending_when_syncing(
    client: &Client,
    sync: &SyncService,
    log: Arc<SyncLog>,
) -> Subscription {
    // Observe transitions once per session, even with multiple UI subscribers.
    let mut states = sync.state();
    log.note(&states.get(), Instant::now());
    let queue = client.send_queue();
    Subscription::spawn(async move {
        while let Some(state) = states.next().await {
            log.note(&state, Instant::now());
            if matches!(state, State::Running) {
                queue.set_enabled(true).await;
            }
        }
    })
}

/// How long after a failed send the room's sending is started again: longer each time
/// in a row, and from the start again once sending has gone well for a while.
const SEND_AGAIN_AFTER: [Duration; 5] = [
    Duration::from_secs(3),
    Duration::from_secs(10),
    Duration::from_secs(30),
    Duration::from_secs(60),
    Duration::from_secs(120),
];
const SENDING_WENT_WELL_FOR: Duration = Duration::from_secs(600);

/// Starts a room's sending again some time after it failed.
///
/// When a message cannot be sent, the SDK stops the send queue of that room and leaves
/// it to the application to start it again. Syncing starting again does that (above), but
/// a send can fail while syncing goes on untroubled: the server is slow to answer just
/// that request, or answers it with an error of its own. Then nothing started the queue
/// again, and the message, with every later one in that room, stayed "not sent" until
/// the app was started anew. A failure that trying again cannot mend is left alone: that
/// one is for the user to send again or to delete. Not while the app is paused
/// (`pause.rs`): a queue started on closed stores only stumbles until they are open.
fn resume_sending_after_failures(
    client: &Client,
    pausing: &Arc<Pausing>,
    ended: watch::Receiver<Option<SessionEnd>>,
) -> Subscription {
    let mut failures = client.send_queue().subscribe_errors();
    let client = client.clone();
    let pausing = pausing.clone();
    Subscription::spawn(async move {
        let mut in_a_row: HashMap<matrix_sdk::ruma::OwnedRoomId, (usize, Instant)> = HashMap::new();
        loop {
            let failure = match failures.recv().await {
                Ok(failure) => failure,
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => break,
            };
            // (What waits for a changed identity goes out once that is settled: `held.rs`.)
            if !failure.is_recoverable || crate::held::held_back(&failure.error) {
                continue;
            }
            let now = Instant::now();
            let tried = match in_a_row.get(&failure.room_id) {
                Some((tried, last)) if now.duration_since(*last) < SENDING_WENT_WELL_FOR => *tried,
                _ => 0,
            };
            in_a_row.insert(failure.room_id.clone(), (tried + 1, now));
            let wait = SEND_AGAIN_AFTER[tried.min(SEND_AGAIN_AFTER.len() - 1)];
            tracing::warn!(
                room = %failure.room_id,
                "a message could not be sent ({}); trying again in {wait:?}",
                failure.error
            );
            let (client, pausing, ended) = (client.clone(), pausing.clone(), ended.clone());
            matrix_sdk::executor::spawn(async move {
                matrix_sdk::sleep::sleep(wait).await;
                pausing.over().await;
                // (Not with tokens the server refused: see `session_end.rs`.)
                if ended.borrow().is_some() {
                    return;
                }
                if let Some(room) = client.get_room(&failure.room_id) {
                    room.send_queue().set_enabled(true);
                }
            });
        }
    })
}

impl std::fmt::Debug for App {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App")
            .field("session", &self.session)
            .finish_non_exhaustive()
    }
}

/// How a client comes by its server's address.
#[derive(Clone, Copy)]
pub(crate) enum Server {
    /// At sign-in: what the user typed is a name or an address, and the server is asked
    /// which it is, where it really lives, and whether it has the sync this core needs.
    AsTyped,
    /// Resuming: the address is the one found at sign-in, and the sync was there then
    /// (without it the sign-in fails). Nothing is asked. A start must not depend on the
    /// server: the app is opened in a tunnel, or started by the phone before it has a
    /// network, and has to show what it holds and connect when it can.
    AsFound,
}

/// A name for the store of a new device, which no other device of this app has.
pub(crate) fn new_store_name(store: &StoreConfig) -> String {
    let unique = TransactionId::new();
    #[cfg(target_family = "wasm")]
    let name = format!("{}-{unique}", store.base);
    #[cfg(not(target_family = "wasm"))]
    let name = format!("{}/{unique}", store.base);
    name
}

pub(crate) async fn build_client(
    homeserver: &str,
    store: &str,
    key: Option<&[u8]>,
    server: Server,
) -> Result<Client> {
    // Not a server on plain HTTP where the app takes HTTPS only (`transport.rs`): not as
    // typed, nor where a name leads, nor as it was kept (a kept session stays as it is).
    match server {
        Server::AsTyped => {
            crate::transport::check_typed(homeserver)?;
            if !crate::transport::plain_http_allowed() {
                crate::transport::check(&where_it_leads(homeserver).await?)?;
            }
        }
        Server::AsFound => crate::transport::check_kept(homeserver)?,
    }
    let builder = match server {
        Server::AsTyped => Client::builder()
            .server_name_or_homeserver_url(homeserver)
            .sliding_sync_version_builder(VersionBuilder::Discover),
        Server::AsFound => Client::builder()
            .homeserver_url(homeserver)
            .sliding_sync_version_builder(VersionBuilder::Unstable),
    };
    let builder = builder
        // Threads are kept apart from the rest of a conversation: what is said in one is
        // read there, and does not count as unread for the room.
        .with_threading_support(matrix_sdk::ThreadingSupport::Enabled {
            with_subscriptions: false,
        })
        // Tokens that run out are renewed, where the server gives the means (a sign-in
        // at the server's own page does).
        .handle_refresh_tokens()
        // A new account gets its identity (cross-signing) and a key backup straight away,
        // and a message this device has no key for is looked up in the backup.
        .with_encryption_settings(EncryptionSettings {
            auto_enable_cross_signing: true,
            auto_enable_backups: true,
            backup_download_strategy: BackupDownloadStrategy::AfterDecryptionFailure,
        });
    #[cfg(not(target_family = "wasm"))]
    let builder = builder.http_client(crate::http::client().map_err(Error::Tls)?);
    // (The browser's store takes nothing but a passphrase: the key is written out as one.)
    // Without the lock between processes that the SDK keeps on it, which would be written
    // twenty times a second for as long as the app syncs: the page opens the store only while
    // the browser's own lock is its alone (web/src/tab.ts, web/src/core/worker.ts), and the
    // service worker only while no page has that (web/public/sw.js).
    #[cfg(target_family = "wasm")]
    let builder = builder
        .cross_process_store_config(CrossProcessLockConfig::SingleProcess)
        .indexeddb_store(
            store,
            key.map(|key| {
                key.iter().fold(String::new(), |mut hex, b| {
                    use std::fmt::Write;
                    let _ = write!(hex, "{b:02x}");
                    hex
                })
            })
            .as_deref(),
        );
    #[cfg(not(target_family = "wasm"))]
    let builder = builder.sqlite_store_with_config_and_cache_path(
        matrix_sdk::SqliteStoreConfig::new(store).key(key),
        None::<&std::path::Path>,
    );
    let client = builder.build().await?;
    // (Where the name led again, which could have changed since it was looked at.)
    crate::transport::check(&client.homeserver())?;
    Ok(client)
}

/// Where the server named `homeserver` (typed, as for [`Server::AsTyped`]) lives: its
/// `.well-known` asked, if it has one, and nothing of the server it leads to, which may be on
/// plain HTTP (`transport.rs`). By a client that keeps nothing, and asks the server nothing
/// more: the client that signs in asks it for its versions straight after finding it.
pub(crate) async fn where_it_leads(homeserver: &str) -> Result<url::Url> {
    let builder = Client::builder()
        .server_name_or_homeserver_url(homeserver)
        .sliding_sync_version_builder(VersionBuilder::None);
    #[cfg(not(target_family = "wasm"))]
    let builder = builder.http_client(crate::http::client().map_err(Error::Tls)?);
    Ok(builder.build().await?.homeserver())
}

/// A client on the store of `session`, as its device: to restore it, or to sign in again as
/// it. Natively, a store that is not there is not made anew (see [`App::restore`]).
pub(crate) async fn client_again(session: &Session, key: Option<&[u8]>) -> Result<Client> {
    // (In a browser a store is a database of the page's, which cannot be looked for like
    // this.)
    #[cfg(not(target_family = "wasm"))]
    if !std::path::Path::new(&session.store)
        .join(matrix_sdk::STATE_STORE_DATABASE_NAME)
        .is_file()
    {
        return Err(Error::StoreGone);
    }
    build_client(&session.homeserver, &session.store, key, Server::AsFound).await
}

impl App {
    /// Signs in with a password as a new device. `homeserver` may be a server name
    /// (`example.org`, resolved through `.well-known`) or a URL.
    pub async fn login(
        store: &StoreConfig,
        homeserver: &str,
        username: &str,
        password: &str,
        device_name: &str,
    ) -> Result<Self> {
        let store_name = new_store_name(store);
        let client = build_client(
            homeserver,
            &store_name,
            store.key.as_deref(),
            Server::AsTyped,
        )
        .await?;
        client
            .matrix_auth()
            .login_username(username, password)
            .initial_device_display_name(device_name)
            .send()
            .await?;
        let matrix = client.matrix_auth().session().ok_or(Error::NotSignedIn)?;
        let session = Session {
            homeserver: client.homeserver().to_string(),
            store: store_name,
            matrix,
            oauth_client: None,
            renewals: 0,
        };
        Self::with_client(client, session, None).await
    }

    /// Signs in again with a password as the device that `session` describes, after the
    /// server ended its sign-in but kept the device ([`SyncState::SignInAgain`]): as the
    /// account of `session` and none other, with its device ID, on the store created at its
    /// sign-in and the key that was made with ([`StoreConfig::key`]). The device keeps its
    /// keys and what its store holds. Natively, a store that is not there fails with
    /// [`Error::StoreGone`], as [`App::restore`] does, and nothing is asked of the server.
    pub async fn login_again(session: Session, key: Option<&[u8]>, password: &str) -> Result<Self> {
        let client = client_again(&session, key).await?;
        client
            .matrix_auth()
            .login_username(session.matrix.meta.user_id.as_str(), password)
            .device_id(session.matrix.meta.device_id.as_str())
            .send()
            .await?;
        let matrix = client.matrix_auth().session().ok_or(Error::NotSignedIn)?;
        Self::signed_in_again(client, &session, matrix, None, None).await
    }

    /// The app of a device that signed in again (`login_again` and its siblings in
    /// `oauth.rs`), once the server has said who signed in: the account and the device of
    /// `before`, or the sign-in fails.
    pub(crate) async fn signed_in_again(
        client: Client,
        before: &Session,
        matrix: matrix_sdk::authentication::matrix::MatrixSession,
        oauth_client: Option<String>,
        shared: Option<Arc<Shared>>,
    ) -> Result<Self> {
        if matrix.meta.user_id != before.matrix.meta.user_id
            || matrix.meta.device_id != before.matrix.meta.device_id
        {
            return Err(Error::SignIn(crate::words::t_with(
                "signed in as {user} ({device}), not again as {before} ({device_before})",
                &[
                    ("user", &matrix.meta.user_id),
                    ("device", &matrix.meta.device_id),
                    ("before", &before.matrix.meta.user_id),
                    ("device_before", &before.matrix.meta.device_id),
                ],
            )));
        }
        let session = Session {
            homeserver: client.homeserver().to_string(),
            store: before.store.clone(),
            matrix,
            oauth_client,
            // (Counted on, so that nothing of the time before is taken for newer.)
            renewals: before.renewals + 1,
        };
        renewals::forget_unkept(&client).await;
        if let Some(shared) = &shared {
            shared.signed_in(&session);
        }
        let mut app = Self::with_client(client, session, shared).await?;
        app.restored_memberships = app.check_restored_memberships();
        Ok(app)
    }

    /// Resumes as the device that `session` describes, using the store created at sign-in,
    /// with the key it was made with ([`StoreConfig::key`]). The server is not needed for
    /// it: see [`Server::AsFound`].
    ///
    /// A store that is not there is not made anew: that would bring back a session whose
    /// device has lost its keys, with nothing said, where the truth is that what was kept
    /// is gone (a folder that was moved and is looked for in the wrong place, say). It
    /// fails with [`Error::StoreGone`], and nothing is written.
    pub async fn restore(session: Session, key: Option<&[u8]>) -> Result<Self> {
        Self::restoring(session, key, None).await
    }

    /// As [`App::restore`], for a session that another process uses too, on the same stores
    /// (iOS: the extension for notifications, `woken.rs`): its tokens are renewed by one
    /// process at a time, kept by `keeper` from inside each renewal, and taken from there
    /// when another process renewed (`renewals.rs`). For a session signed in at the server's
    /// own page; any other has no tokens to renew, and is restored as `restore` does.
    pub async fn restore_shared(
        session: Session,
        key: Option<&[u8]>,
        keeper: Arc<dyn SessionKeeper>,
    ) -> Result<Self> {
        Self::restoring(session, key, Some(keeper)).await
    }

    async fn restoring(
        session: Session,
        key: Option<&[u8]>,
        keeper: Option<Arc<dyn SessionKeeper>>,
    ) -> Result<Self> {
        let client = client_again(&session, key).await?;
        let session = match &keeper {
            Some(_) => renewals::newest(&client, session).await,
            None => session,
        };
        let mut shared = None;
        match &session.oauth_client {
            Some(app_id) => {
                // Before the restore, which takes the lock up and may find a renewal made
                // elsewhere since the session was read.
                if let Some(keeper) = keeper {
                    shared = Some(
                        Shared::begin(&client, renewals::APP, keeper, Some(session.clone()))
                            .await?,
                    );
                }
                crate::oauth::restore(&client, &session, app_id, RoomLoadSettings::default())
                    .await?;
            }
            None => client.restore_session(session.matrix.clone()).await?,
        }
        let mut app = Self::with_client(client, session, shared).await?;
        app.restored_memberships = app.check_restored_memberships();
        Ok(app)
    }

    /// The app of `client`, signed in as `session`; `shared` where its renewals are shared
    /// with another process (`renewals.rs`).
    #[allow(clippy::too_many_lines)] // one part after the other
    pub(crate) async fn with_client(
        client: Client,
        session: Session,
        shared: Option<Arc<Shared>>,
    ) -> Result<Self> {
        // Before anything here asks the server anything: a refusal of the session is not to
        // come before anyone listens for it (`session_end.rs`).
        let session_changes = client.subscribe_to_session_changes();
        // Before what asks it, and before the first answer of the sync, which tells it most.
        let clock = Learning::begin(&client);
        // (Shared with what stops it when the server ends the session, `session_end.rs`. In
        // the browser nothing here is `Send`, and nothing needs to be: one thread.)
        #[allow(clippy::arc_with_non_send_sync)]
        let sync = Arc::new(sync_from_anew(&client).await?);
        let (ended, _) = watch::channel(None);
        let session_end = session_end::watch(
            client.clone(),
            session_changes,
            sync.clone(),
            shared.clone(),
            ended.clone(),
        );
        let pausing = Pausing::new();
        let key_backup = back_up_keys_after_sending(&client);
        let sync_log = Arc::new(SyncLog::default());
        let resend = resume_sending_when_syncing(&client, &sync, sync_log.clone());
        let resend_after_failures =
            resume_sending_after_failures(&client, &pausing, ended.subscribe());
        let held = crate::held::Held::watch(&client, &pausing);
        #[cfg(not(target_family = "wasm"))]
        let brought = pausing.watch(&client, &sync);
        // In the browser nothing here is `Send`, and nothing needs to be: one thread.
        #[allow(clippy::arc_with_non_send_sync)]
        let full_rooms = Arc::new(FullRooms::new(sync.room_list_service()));
        let full_rooms_kept = full_rooms.keep_through_expiries(&sync);
        let full_rooms_let_go = full_rooms.let_go_in_time();
        let (gaps_filled, gaps) = crate::unread_gaps::fill(&client, &pausing);
        let nudging = Nudging::begin(&client, &sync, &pausing);
        let verifier = Verifier::new(&client, &full_rooms, &pausing, &ended, &nudging.nudges);
        let announcer = Announcer::new(&client).await;
        let parental = Guard::load(&client).await;
        let (ignored, ignored_task) = Ignored::watch(&client).await;
        let presence = crate::privacy::watch(&client, &sync).await;
        let ringer = Ringer::new(
            &client,
            parental.rules(),
            full_rooms.clone(),
            clock.clock().clone(),
        );
        let identity_reset_left = crate::reset_left::ResetLeft::load(&client).await;
        let own_lists = Arc::new(crate::own_lists::OwnLists::default());
        own_lists.follow(&client);
        let account_data_seen = crate::sources::note_account_data(&client);
        let (statuses_unset, statuses_unset_task) = crate::status::Unset::watch(&client);
        let (restrictions, restrictions_task) = Restrictions::watch(&client).await;
        Ok(Self {
            invitations: crate::invites::Invitations::load(&client).await,
            clock,
            deleting_files: DeletingFiles::begin(&client, &sync, &pausing, &ended).await,
            client,
            sync,
            session,
            _key_backup: key_backup,
            _resend: resend,
            sync_log,
            restored_memberships: None,
            _resend_after_failures: resend_after_failures,
            held,
            ignored,
            _ignored: ignored_task,
            presenting: presence,
            theme_here: Arc::default(),
            own_lists,
            setting: tokio::sync::Mutex::default(),
            verifier,
            nudging,
            full_rooms,
            _full_rooms_kept: full_rooms_kept,
            _full_rooms_let_go: full_rooms_let_go,
            _gaps_filled: gaps_filled,
            gaps,
            announcer,
            ringer,
            parental,
            devices_changed: DevicesChanged::default(),
            previews: std::sync::Mutex::default(),
            previews_made: tokio::sync::OnceCell::new(),
            ways_in: std::sync::Mutex::default(),
            space_walks: std::sync::Mutex::default(),
            identity_reset: std::sync::Mutex::default(),
            identity_reset_left,
            outside: std::sync::OnceLock::new(),
            pictures_looked_at: std::sync::Mutex::default(),
            notification_settings: tokio::sync::OnceCell::new(),
            hearing_changes: tokio::sync::Mutex::new(()),
            mailings: crate::emails::Mailings::default(),
            searched_to_start: std::sync::Mutex::default(),
            pinned_at_server: Arc::default(),
            pinned_as_said: Arc::default(),
            pin_turns: crate::turns::Turns::default(),
            emoji_picked_here: crate::recent_emoji::PickedHere::default(),
            versions_asked_again: std::sync::atomic::AtomicBool::default(),
            pausing,
            restrictions,
            _restrictions: restrictions_task,
            turns: crate::turns::Turns::default(),
            #[cfg(not(target_family = "wasm"))]
            _brought: brought,
            shared,
            account_data_seen,
            statuses_unset,
            _statuses_unset: statuses_unset_task,
            ended,
            _session_end: session_end,
            rules_on_their_way: std::sync::Mutex::default(),
        })
    }

    /// For the tests: how many limited answers of the sync the filling of gaps before what
    /// is unread has handled, and how many pages of events it asked for (`unread_gaps.rs`).
    #[doc(hidden)]
    pub fn gaps_filled(&self) -> (u64, u64) {
        self.gaps.counts()
    }

    /// What to persist in order to [`App::restore`] later.
    pub fn session(&self) -> &Session {
        &self.session
    }

    pub fn user_id(&self) -> &str {
        self.session.matrix.meta.user_id.as_str()
    }

    pub fn device_id(&self) -> &str {
        self.session.matrix.meta.device_id.as_str()
    }

    /// The underlying SDK client, for tests and for features the core does not wrap yet.
    pub fn client(&self) -> &Client {
        &self.client
    }

    /// Starts syncing in the background; returns at once. Not while a reset of the identity
    /// waits for the password or an approval: sync rests until then (`security.rs`), also
    /// when the app comes back from the browser where the reset was approved. And not while
    /// the app is paused (`pause.rs`): then it starts with the resume. Nor once the server
    /// ended the session ([`SyncState::SignedOut`], [`SyncState::SignInAgain`]).
    pub async fn start_sync(&self) {
        if self.identity_reset_waits() {
            return;
        }
        self.sync_back().await;
    }

    /// Whether the server ended this device's session (`session_end.rs`): nothing is asked
    /// of it with the session from then on.
    pub(crate) fn session_ended(&self) -> bool {
        self.ended.borrow().is_some()
    }

    /// Whether a reset of the identity waits for the password or an approval.
    pub(crate) fn identity_reset_waits(&self) -> bool {
        self.identity_reset
            .lock()
            .expect("identity reset")
            .is_some()
    }

    /// Starts syncing, or has it start with the resume while the app is paused: its stores
    /// are closed until then.
    pub(crate) async fn sync_back(&self) {
        // Not with a session the server ended: the sync would only be refused again.
        if self.session_ended() {
            return;
        }
        #[cfg(not(target_family = "wasm"))]
        let _turn = {
            let turn = self.pausing.turn().await;
            if !self.pausing.is_awake() {
                self.pausing.sync_after(true);
                return;
            }
            turn
        };
        self.sync.start().await;
        #[cfg(not(target_family = "wasm"))]
        self.pausing.sync_started();
    }

    /// Stops syncing. Said while the app is paused, it stays stopped after the resume.
    pub async fn stop_sync(&self) {
        #[cfg(not(target_family = "wasm"))]
        {
            let _turn = self.pausing.turn().await;
            self.pausing.sync_after(false);
            self.stop_syncing().await;
        }
        #[cfg(target_family = "wasm")]
        self.sync.stop().await;
    }

    /// Recent sync status changes in this session for the user to review and copy.
    pub fn diagnostic_log(&self) -> String {
        self.sync_log.text()
    }

    /// Reports the sync state now and on every change. `SignedOut` and `SignInAgain` are the
    /// last there will be: told at once to one who subscribes after the server ended the
    /// session (`session_end.rs`).
    pub fn subscribe_sync_state(&self, on_change: Callback<SyncState>) -> Subscription {
        let mut ended = self.ended.subscribe();
        if let Some(end) = *ended.borrow_and_update() {
            on_change(end.into());
            return Subscription::spawn(async {});
        }
        let mut states = self.sync.state();
        let mut session = self.client.subscribe_to_session_changes();
        let (client, shared) = (self.client.clone(), self.shared.clone());
        on_change(states.get().into());
        Subscription::spawn(async move {
            loop {
                tokio::select! {
                    biased;
                    changed = ended.changed() => {
                        if changed.is_err() {
                            break;
                        }
                        if let Some(end) = *ended.borrow_and_update() {
                            on_change(end.into());
                            break;
                        }
                    }
                    state = states.next() => match state {
                        Some(state) => on_change(state.into()),
                        None => break,
                    },
                    change = session.recv() => match change {
                        // Refused with what this process holds, while another process has
                        // kept newer tokens since (`renewals.rs`): that is no sign-out, and
                        // the app is not to forget the account over it. A start of the app
                        // takes the kept ones up.
                        Ok(SessionChange::UnknownToken(token))
                            if !token.soft_logout
                                && shared
                                    .as_ref()
                                    .is_some_and(|shared| shared.renewed_elsewhere(&client)) =>
                        {
                            tracing::error!(
                                "the server refused the tokens of this process; another one kept newer ones"
                            );
                            on_change(SyncState::Error {
                                message: crate::words::t(
                                    "the sign-in was renewed elsewhere; start the app again",
                                ),
                            });
                        }
                        Ok(_) | Err(RecvError::Lagged(_)) => {}
                        Err(RecvError::Closed) => break,
                    },
                }
            }
        })
    }

    /// Reports whether the app is catching up with the server, now and on every change: it
    /// syncs, and the sync has not yet brought what happened since it started, which it
    /// does at the start of the app, after a pause (`pause.rs`) and after being offline.
    /// Two answers of the server, which come at once unless there is much to bring or the
    /// network is slow. What the device kept is there meanwhile, and shown; this is for
    /// an app to say that more may be on its way. (Offline is not catching up: the sync
    /// state says so, `subscribe_sync_state`.)
    pub fn subscribe_catching_up(&self, on_change: Callback<bool>) -> Subscription {
        Subscription::spawn(watch_catching_up(
            self.sync.state(),
            self.sync.room_list_service().state(),
            on_change,
        ))
    }

    /// Whether this device has yet to hear from the server what happened while it was away:
    /// it is catching up ([`Self::subscribe_catching_up`]), or is not syncing at all.
    pub(crate) fn is_behind(&self) -> bool {
        !heard_all(
            &self.sync.state().get(),
            &self.sync.room_list_service().state().get(),
        )
    }

    /// Returns once this device has caught up with the server and has put away what came, for
    /// a search that looked before that ([`crate::SearchResults::behind`]) to look again:
    /// whether it has, within [`CATCHING_UP_MAY_TAKE`].
    pub async fn caught_up(&self) -> bool {
        // (Heard from before the wait, or what is put away at its end would be missed.)
        let mut put_away = self
            .client
            .event_cache()
            .map(matrix_sdk::event_cache::EventCache::subscribe_to_room_generic_updates);
        let (mut syncing, mut listing) = (self.sync.state(), self.sync.room_list_service().state());
        let heard = async {
            let (mut sync_now, mut list_now) = (syncing.next_now(), listing.next_now());
            while !heard_all(&sync_now, &list_now) {
                tokio::select! {
                    state = syncing.next() => match state {
                        Some(state) => sync_now = state,
                        None => return false,
                    },
                    state = listing.next() => match state {
                        Some(state) => list_now = state,
                        None => return false,
                    },
                }
            }
            true
        };
        if !matches!(timeout(heard, CATCHING_UP_MAY_TAKE).await, Ok(true)) {
            return false;
        }
        // The rooms are gone through one by one after the answer, each told of as it is done.
        if let Some(put_away) = &mut put_away {
            let since = Instant::now();
            while since.elapsed() < PUTTING_AWAY_MAY_TAKE
                && !matches!(
                    timeout(put_away.recv(), PUT_AWAY_AFTER).await,
                    Err(_) | Ok(Err(RecvError::Closed))
                )
            {}
        }
        true
    }

    /// Signs this device out on the server. The local store is left for the platform to
    /// delete; it is useless without the session. Where this fails (the server is gone, the
    /// account was closed there) the platform lets go of the account all the same, or it
    /// could never leave the device; so this does not keep it waiting long.
    pub async fn logout(&self) -> Result<()> {
        // Keys that are not in the backup yet would be gone with this device. (Not for a
        // locked account, which can send none: signing out is all it can do.)
        let backups = self.client.encryption().backups();
        let locked = matches!(self.account_state(), crate::AccountState::Locked { .. });
        if !locked && backups.are_enabled().await {
            let uploaded = backups.wait_for_steady_state().into_future();
            if !matches!(timeout(uploaded, BACKUP_BEFORE_LOGOUT).await, Ok(Ok(()))) {
                tracing::warn!("signing out before all message keys were backed up");
            }
        }
        self.sync.stop().await;
        while_leaving(self.end_session()).await
    }

    /// Has the server end this session, for [`App::logout`].
    async fn end_session(&self) -> Result<()> {
        match self.client.logout().await {
            // The SDK lets a server on plain HTTP (one on this machine, in development, a
            // lab) be used for everything an OAuth 2.0 sign-in needs, but the crate it signs
            // out with refuses to send the token back over HTTP, so such a session could
            // never be signed out. Its tokens travel over HTTP with every request anyway: the
            // revocation is asked for here, as the SDK would ask.
            Err(matrix_sdk::Error::OAuth(error))
                if matches!(
                    *error,
                    OAuthError::Logout(OAuthTokenRevocationError::Url(_))
                ) && self.client.homeserver().scheme() == "http" =>
            {
                self.revoke_over_http().await
            }
            done => Ok(done?),
        }
    }

    /// Takes back this session's tokens at a server on plain HTTP (RFC 7009), for
    /// [`App::logout`].
    async fn revoke_over_http(&self) -> Result<()> {
        let oauth = self.client.oauth();
        let client_id = oauth.client_id().ok_or(Error::NotSignedIn)?.to_string();
        let tokens = self.client.session_tokens().ok_or(Error::NotSignedIn)?;
        let metadata = oauth.server_metadata().await.map_err(|e| {
            Error::Sdk(matrix_sdk::Error::OAuth(Box::new(OAuthError::Discovery(e))))
        })?;
        let body = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("token", &tokens.access_token)
            .append_pair("token_type_hint", "access_token")
            .append_pair("client_id", &client_id)
            .finish();
        let answer = self
            .client
            .http_client()
            .raw()
            .post(metadata.revocation_endpoint)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await
            .map_err(|e| Error::SignOut(e.to_string()))?;
        if !answer.status().is_success() {
            return Err(Error::SignOut(crate::words::t_with(
                "the server did not take the session back: {status}",
                &[("status", &answer.status())],
            )));
        }
        Ok(())
    }
}

/// Whether sync runs and has brought what happened before it ran: the room list's sync is
/// running from its second answer onwards.
fn heard_all(syncing: &State, listing: &ListState) -> bool {
    matches!((syncing, listing), (State::Running, ListState::Running))
}

/// Reports the first value before returning the task that watches for subsequent changes.
fn watch_catching_up(
    mut syncing: eyeball::Subscriber<State>,
    mut listing: eyeball::Subscriber<ListState>,
    on_change: impl Fn(bool),
) -> impl Future<Output = ()> {
    use futures_util::{StreamExt, stream};

    enum Change {
        Sync(State),
        List(ListState),
        Closed,
    }

    let (mut sync_now, mut list_now) = (syncing.next_now(), listing.next_now());
    let catching_up = |syncing: &State, listing: &ListState| {
        matches!(syncing, State::Running) && !heard_all(syncing, listing)
    };
    let mut said = catching_up(&sync_now, &list_now);
    on_change(said);
    async move {
        // Each stream has its own waker. Polling both on every room-list update would
        // register another waker with the silent sync observable (eyeball 0.8).
        let sources = [
            syncing.map(Change::Sync).left_stream(),
            listing.map(Change::List).right_stream(),
        ];
        // When either observable closes the subscription ends.
        let mut changes =
            stream::select_all(sources.map(|s| s.chain(stream::iter([Change::Closed]))));
        while let Some(change) = changes.next().await {
            match change {
                Change::Sync(state) => sync_now = state,
                Change::List(state) => list_now = state,
                Change::Closed => break,
            }
            let now = catching_up(&sync_now, &list_now);
            if now != said {
                said = now;
                on_change(now);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        cell::RefCell,
        sync::atomic::{AtomicUsize, Ordering::Relaxed},
        task::{Context, Poll},
    };

    use eyeball::SharedObservable;
    use futures_util::task::{ArcWake, waker_ref};

    use super::*;

    #[derive(Default)]
    struct WakeCount(AtomicUsize);

    impl ArcWake for WakeCount {
        fn wake_by_ref(this: &Arc<Self>) {
            this.0.fetch_add(1, Relaxed);
        }
    }

    #[test]
    fn list_updates_do_not_poll_an_unchanged_sync_state() {
        let syncing = SharedObservable::new(State::Running);
        let listing = SharedObservable::new(ListState::Init);
        let seen = RefCell::new(Vec::new());
        let mut task = Box::pin(watch_catching_up(
            syncing.subscribe(),
            listing.subscribe(),
            |now| seen.borrow_mut().push(now),
        ));
        assert_eq!(*seen.borrow(), [true]);
        let counter = Arc::new(WakeCount::default());
        let waker = waker_ref(&counter);
        let mut cx = Context::from_waker(&waker);
        assert_eq!(task.as_mut().poll(&mut cx), Poll::Pending);
        for _ in 0..600 {
            listing.set(ListState::Running);
            assert_eq!(task.as_mut().poll(&mut cx), Poll::Pending);
        }
        assert_eq!(*seen.borrow(), [true, false]);

        listing.set(ListState::Recovering);
        assert_eq!(task.as_mut().poll(&mut cx), Poll::Pending);
        counter.0.store(0, Relaxed);
        syncing.set(State::Offline);
        assert_eq!(counter.0.load(Relaxed), 1);
        assert_eq!(task.as_mut().poll(&mut cx), Poll::Pending);
        syncing.set(State::Running);
        assert_eq!(task.as_mut().poll(&mut cx), Poll::Pending);
        assert_eq!(*seen.borrow(), [true, false, true, false, true]);

        drop(syncing);
        assert_eq!(task.as_mut().poll(&mut cx), Poll::Ready(()));
        assert_eq!(listing.subscriber_count(), 0);
    }

    #[test]
    fn cancelling_catching_up_releases_both_subscribers() {
        let syncing = SharedObservable::new(State::Idle);
        let listing = SharedObservable::new(ListState::Init);
        let seen = RefCell::new(Vec::new());
        let mut task = Box::pin(watch_catching_up(
            syncing.subscribe(),
            listing.subscribe(),
            |now| seen.borrow_mut().push(now),
        ));
        assert_eq!(*seen.borrow(), [false]);
        // A restart between the initial callback and the first poll is observed.
        syncing.set(State::Running);
        let mut cx = Context::from_waker(futures_util::task::noop_waker_ref());
        assert_eq!(task.as_mut().poll(&mut cx), Poll::Pending);
        assert_eq!(*seen.borrow(), [false, true]);
        drop(task);
        assert_eq!(syncing.subscriber_count(), 0);
        assert_eq!(listing.subscriber_count(), 0);
    }
}
