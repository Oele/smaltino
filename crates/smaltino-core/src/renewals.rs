//! Renewing a session's tokens where more than one process uses the session: on iOS the
//! app, and the extension that iOS starts for a notification beside it or without it
//! (`woken.rs`), on the same stores.
//!
//! A session signed in at the server's own page (OAuth 2.0) has an access token that runs
//! out, and is renewed with a refresh token; every renewal makes the refresh token it was
//! made with worthless, sooner or later (the lab asaroton: once the new tokens are used).
//! Two processes that each renew with what they hold would each spend the other's refresh
//! token, and the loser's next renewal is refused: refused, the app takes itself for signed
//! out and deletes what it keeps. So, as the SDK means it to be done:
//!
//! - **One renewal at a time, across the processes.** A lock in the key store, which both
//!   open (`enable_cross_process_refresh_lock`, under a name for each process: the app's is
//!   [`APP`], the woken process's its own).
//! - **The newest tokens are kept in one place both reach**, by the platform (the keychain
//!   that the app shares with its extension), through a [`SessionKeeper`]. A renewal keeps
//!   what it got there *while it still holds the lock*: the SDK's save callback, which is
//!   synchronous for that reason. Nothing else writes renewed tokens there; a renewal heard
//!   of afterwards (`App::subscribe_session`) could put older tokens over newer ones that
//!   another process kept meanwhile, and does not, here.
//! - **A process that finds another one renewed takes the kept tokens** instead of renewing
//!   with its own: the SDK keeps a hash of the newest tokens in the key store, and where it
//!   is not the hash of what the process holds, it asks the platform for the kept ones
//!   (the reload callback) before it renews. It asks when it restores the session and
//!   before every renewal of its own; the app also looks when it comes back from a pause
//!   (`App::take_up_renewals_made_elsewhere`).
//!
//! Only where an app asks for it (`App::restore_shared`, and `share_renewals` on a sign-in
//! that is under way): the web and Android have one process, and go on as before.
//!
//! Where it is weak (`tests/qr.rs` did not get it to fail, which is not proof):
//!
//! - A renewal whose answer never comes back (the process suspended or ended between the
//!   server's answer and the keeping, or its lease on the lock lapsing while it is
//!   suspended) leaves tokens only the server knows. What mends that is the server: the
//!   specification has it keep the old refresh token good until the new tokens are used,
//!   and asaroton then hands the same pair out again. A server that hands out a second pair
//!   ends the first, and a process that wakes up with the first and keeps it would put
//!   tokens that no longer work in the keychain.
//!
//! The app's own renewal that the keeper could not keep (a keychain that refuses to be
//! written) leaves the keychain behind, with a refresh token that is spent: presented again,
//! it is refused, and a server may take it for a stolen one and end the session (as RFC 9700,
//! section 4.14.2, has servers do). So what the app renewed is then kept in the account's own
//! store ([`UNKEPT_KEY`]), beside the keys and under the same key as they, and a process that
//! begins with the session looks there for a newer one ([`newest`]); a session counts its
//! renewals for that (`Session::renewals`). At its next renewal or resume the app keeps its
//! own again, under the lock. The extension, in the same case, uses nothing it renewed
//! (`woken.rs`), so the tokens before stay good.
//!
//! A request that set out with the tokens before a renewal, and is refused after it, goes
//! again with the tokens held then, and costs no renewal: the SDK's own requests since
//! 0.21.0 (#7576), and the core's that go past the SDK through [`renewed_since`]
//! (`tests/renewing`). The same for one refused after a take-up, which sets the tokens as a
//! renewal does.

use std::{
    error::Error as StdError,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use matrix_sdk::{
    Client, SessionTokens, authentication::oauth::error::OAuthError, ruma::OwnedDeviceId,
};

use crate::{Error, Result, Session};

/// The name the app holds the lock on renewals by: the SDK's default for its other locks
/// on the stores, which the app holds by it too.
pub(crate) const APP: &str = "main";

/// Where the platform keeps the sessions that more than one process uses (iOS: the
/// keychain shared with the extension for notifications), for the core to read and write
/// from inside a renewal.
///
/// Both are called synchronously, from one of the core's threads, while the core holds
/// locks of its own: an implementation reads or writes what it keeps and does nothing
/// else, and never calls the core.
#[cfg_attr(feature = "uniffi", uniffi::export(with_foreign))]
pub trait SessionKeeper: Send + Sync {
    /// The session kept for the account `user_id` (the string `Client.session()` gave, and
    /// later ones the core handed to `keep`), or none.
    fn kept(&self, user_id: String) -> Option<String>;

    /// Keeps `session` for the account `user_id`, in place of what was kept for it, beside
    /// whatever else is kept with it (the key of the store). Says whether it is kept: where
    /// nothing was kept for that account yet, it is not.
    fn keep(&self, user_id: String, session: String) -> bool;
}

/// Where, in the account's store, the session lies that the app renewed and its keeper could
/// not keep: as [`Session::to_json`] writes it.
const UNKEPT_KEY: &[u8] = b"smaltino.unkept_session";

/// `session`, as the platform kept it, for a process that begins with it: or what the app made
/// of it with a renewal that the platform could not keep, where the account's store has that
/// (see the top of this file).
pub(crate) async fn newest(client: &Client, session: Session) -> Session {
    let left = match client.state_store().get_custom_value(UNKEPT_KEY).await {
        Ok(left) => left,
        Err(e) => {
            tracing::warn!("could not look for a session that was not kept: {e}");
            None
        }
    };
    let left = left
        .and_then(|left| String::from_utf8(left).ok())
        .and_then(|left| Session::from_json(&left).ok());
    match left {
        Some(left)
            if left.renewals > session.renewals
                && left.matrix.meta.user_id == session.matrix.meta.user_id
                && left.matrix.meta.device_id == session.matrix.meta.device_id =>
        {
            tracing::info!("what is kept of this session is behind: going on with the newest");
            let mut newest = session;
            newest.matrix.tokens = left.matrix.tokens;
            newest.renewals = left.renewals;
            newest
        }
        _ => session,
    }
}

/// Lets go of what [`newest`] finds: the session was signed in anew.
pub(crate) async fn forget_unkept(client: &Client) {
    if let Err(e) = client.state_store().remove_custom_value(UNKEPT_KEY).await {
        tracing::warn!("a session that was not kept is still in the store: {e}");
    }
}

/// How often a keeper is asked to keep a renewed session before that is given up.
const KEEPING_TRIES: usize = 3;

/// One client's part in renewals shared with other processes.
pub(crate) struct Shared {
    keeper: Arc<dyn SessionKeeper>,
    /// Whether this process is the app, which uses what it renewed also where that could not be
    /// kept.
    is_app: bool,
    /// What is kept besides the tokens: known once the session is (at a sign-in, after it).
    session: Mutex<Option<Session>>,
    /// A renewal whose tokens could not be kept.
    unkept: AtomicBool,
    /// How often the tokens this process holds were renewed (`Session::renewals`).
    renewals: AtomicU64,
}

type CallbackError = Box<dyn StdError + Send + Sync>;

impl Shared {
    /// Has `client` renew only under the lock that other processes renew under too, by the
    /// name `holder`, and keep what it renews with `keeper`, as described at the top of this
    /// file. Before the session is restored or signed in: the SDK takes the lock up then.
    /// `session` is the session, where it is known already.
    pub(crate) async fn begin(
        client: &Client,
        holder: &str,
        keeper: Arc<dyn SessionKeeper>,
        session: Option<Session>,
    ) -> Result<Arc<Self>> {
        client
            .oauth()
            .enable_cross_process_refresh_lock(holder.to_owned())
            .await
            .map_err(|e: OAuthError| Error::Sdk(matrix_sdk::Error::OAuth(Box::new(e))))?;
        let renewals = session.as_ref().map_or(0, |session| session.renewals);
        let shared = Arc::new(Self {
            keeper,
            is_app: holder == APP,
            session: Mutex::new(session),
            unkept: AtomicBool::new(false),
            renewals: AtomicU64::new(renewals),
        });
        let (reloading, saving) = (shared.clone(), shared.clone());
        client.set_session_callbacks(
            Box::new(move |client| reloading.reload(&client)),
            Box::new(move |client| saving.save(&client)),
        )?;
        Ok(shared)
    }

    /// The session is known now: what a renewal keeps is made of it.
    pub(crate) fn signed_in(&self, session: &Session) {
        *self.session.lock().unwrap_or_else(PoisonError::into_inner) = Some(session.clone());
    }

    /// The tokens kept for `client`'s device, if what is kept is of that device.
    /// What is kept for `client`'s device, if it is of that device.
    fn kept(&self, client: &Client) -> Option<Session> {
        let user_id = client.user_id()?;
        let device_id: OwnedDeviceId = client.device_id()?.to_owned();
        let kept = self.keeper.kept(user_id.to_string())?;
        let kept = Session::from_json(&kept)
            .inspect_err(|e| tracing::warn!("what is kept for this account is no session: {e}"))
            .ok()?;
        (kept.matrix.meta.user_id == user_id && kept.matrix.meta.device_id == device_id)
            .then_some(kept)
    }

    /// The session as `client` holds it now, counted as renewed `renewals` times.
    fn held(&self, client: &Client, renewals: u64) -> Option<Session> {
        let mut session = self
            .session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()?;
        session.matrix.tokens = client.session_tokens()?;
        session.renewals = renewals;
        Some(session)
    }

    /// Hands `session` to the keeper, a few times if it must.
    fn keep(&self, session: &Session) -> bool {
        let (user_id, json) = (session.matrix.meta.user_id.to_string(), session.to_json());
        (0..KEEPING_TRIES).any(|_| self.keeper.keep(user_id.clone(), json.clone()))
    }

    /// The SDK's reload callback, under the lock: the store says another process renewed
    /// since this one last did, and what it kept is the truth. Unless what is kept was
    /// renewed fewer times than what this process holds: then the keeper lost a renewal of
    /// this process's (a keychain that refused to be written), and another process found
    /// only the tokens before it and put them in the store as the newest. Taken up, they
    /// would be refused at the next renewal, and the app signed out. So this process's
    /// tokens are kept again and stay the truth, and the SDK puts them in the store.
    fn reload(&self, client: &Client) -> std::result::Result<SessionTokens, CallbackError> {
        let kept = self
            .kept(client)
            .ok_or("no session is kept for this device")?;
        let own = self.renewals.load(Ordering::SeqCst);
        if kept.renewals < own
            && let Some(held) = self.held(client, own)
        {
            tracing::warn!(
                kept = kept.renewals,
                held = own,
                "what is kept is behind what this process renewed: keeping it again"
            );
            if !self.keep(&held) {
                tracing::error!("the renewed session could still not be kept");
            }
            return Ok(held.matrix.tokens);
        }
        tracing::info!("another process renewed this session's tokens: taking up what it kept");
        self.renewals.store(kept.renewals, Ordering::SeqCst);
        Ok(kept.matrix.tokens)
    }

    /// The SDK's save callback, inside a renewal that still holds the lock.
    fn save(&self, client: &Client) -> std::result::Result<(), CallbackError> {
        let renewals = self.renewals.load(Ordering::SeqCst) + 1;
        // (Counted whether it is kept or not: these are the newest tokens either way.)
        self.renewals.store(renewals, Ordering::SeqCst);
        let session = self
            .held(client, renewals)
            .ok_or("renewed before the sign-in was done")?;
        if self.keep(&session) {
            return Ok(());
        }
        // What the server handed out is in this process alone now. The old refresh token
        // stays good at the server until the new tokens are used (the specification asks
        // for that, for an answer that got lost), so whoever is told of this uses nothing
        // of them: see `woken.rs`.
        self.unkept.store(true, Ordering::SeqCst);
        tracing::error!("renewed tokens could not be kept");
        if self.is_app {
            // The app does use them. (Not awaited: the SDK asks this synchronously.)
            let client = client.clone();
            matrix_sdk::executor::spawn(async move {
                let store = client.state_store();
                let session = session.to_json().into_bytes();
                if let Err(e) = store.set_custom_value(UNKEPT_KEY, session).await {
                    tracing::error!("nor could they be kept in the store: {e}");
                }
            });
        }
        Err("the renewed session could not be kept".into())
    }

    /// Whether a renewal's tokens could not be kept, since this was asked last.
    pub(crate) fn could_not_keep(&self) -> bool {
        self.unkept.swap(false, Ordering::SeqCst)
    }

    /// Whether another process renewed since `client` last renewed or took up a renewal:
    /// what is kept for its device is not what it holds, and no older.
    pub(crate) fn renewed_elsewhere(&self, client: &Client) -> bool {
        match (self.kept(client), client.session_tokens()) {
            (Some(kept), Some(held)) => {
                kept.matrix.tokens != held && kept.renewals >= self.renewals.load(Ordering::SeqCst)
            }
            _ => false,
        }
    }

    /// Whether what is kept for `client`'s device is not what it holds, newer or older.
    #[cfg(not(target_family = "wasm"))]
    fn differs(&self, client: &Client) -> bool {
        match (self.kept(client), client.session_tokens()) {
            (Some(kept), Some(held)) => kept.matrix.tokens != held,
            _ => false,
        }
    }
}

#[cfg(not(target_family = "wasm"))]
impl crate::App {
    /// After a pause, in which another process may have renewed: the tokens it kept are
    /// taken up at once, rather than at the first request that the server refuses. The
    /// SDK's renewal does that without asking the server for new tokens wherever another
    /// process renewed (and renews, under the lock, where what is kept is merely behind).
    /// Then one request, which renews once more if what was taken up has run out too (the
    /// app was away for longer than a token lasts). And where what is kept is behind what
    /// the app holds (a renewal of its own that could not be kept), the same renewal keeps
    /// it again. Off on its own: a resume does not wait for the server.
    pub(crate) fn take_up_renewals_made_elsewhere(&self) {
        let Some(shared) = &self.shared else { return };
        if !shared.differs(&self.client) {
            return;
        }
        let client = self.client.clone();
        matrix_sdk::executor::spawn(async move {
            if let Err(e) = client.oauth().refresh_access_token().await {
                tracing::warn!("what another process renewed was not taken up yet: {e}");
                return;
            }
            match client.whoami().await {
                Ok(_) => tracing::info!("took up what another process renewed"),
                Err(e) => tracing::warn!("took up what another process renewed, and: {e}"),
            }
        });
    }
}

/// For a request that the core sends itself, past the SDK (the server's search with the
/// extension's filters, `search.rs`; the decline of a ring, `rings.rs`), which the server
/// refused with 401 when it was sent with the access token `sent_with`: whether to send it
/// once more, with the tokens the client holds by then. As the SDK has it for its own
/// requests since 0.21.0 (#7576). Where the client holds another access token by now, a
/// renewal came between the request and its answer, and what was refused is the token
/// before it, which that renewal ended: the request goes again with the new one, and is no
/// reason to renew a second time, which would spend the refresh token the first renewal
/// gave. Otherwise the tokens are renewed, once for all the requests refused at the same
/// moment: the SDK renews one at a time, and hands the others what the renewal under way
/// came to. (`tests/renewing`.)
pub(crate) async fn renewed_since(client: &Client, sent_with: &str) -> bool {
    if client.access_token().is_some_and(|held| held != sent_with) {
        return true;
    }
    client.refresh_access_token().await.is_ok()
}
