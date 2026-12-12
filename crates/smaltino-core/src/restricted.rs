//! An account that the server's admin locked or suspended (Matrix v1.12 and v1.13; the
//! admin's endpoints for it are v1.18, MSC4323), told as such instead of as failures that
//! say nothing.
//!
//! - **Locked**: every request but signing out is answered with 401 `M_USER_LOCKED` (with
//!   `soft_logout`). The server keeps the sessions, and so does the device: its keys and
//!   what it holds are still good once the account is unlocked, and nothing here signs out
//!   by itself. The apps show that the account is locked, the server's words if it gave
//!   any of its own, and a way to sign out, and nothing else.
//! - **Suspended**: the account can still read, sign in, verify its devices, leave rooms
//!   and take back its own messages; what others would see or get (sending, joining,
//!   inviting, a changed profile, an upload; on asaroton also typing) is refused with 403
//!   `M_USER_SUSPENDED`. Which of these a server refuses is up to the server. The apps say
//!   so in a banner and hold back what would be refused.
//!
//! How it is seen: the SDK in `vendor/` tells of every request refused with either code,
//! whichever it was (`Client::subscribe_to_account_restrictions`): the sync is the first to
//! meet a lock; a message, a reaction or a typing notice a suspension. The spec gives an
//! account no way to ask whether it is suspended (the admin's `GET /admin/suspend/{userId}`
//! is for admins; the capabilities say nothing of it), so a suspension is learnt from its
//! first refusal. What was learnt is kept in the device's store, so that the next start
//! shows it at once, and checked there and then.
//!
//! How it is seen to be over, with no new start of the app:
//! - Locked: the sync goes on trying by itself (the SDK's offline mode, at most a minute
//!   apart once it keeps failing), and the core asks `GET /account/whoami` at growing
//!   intervals up to a minute ([`CHECK_AFTER`]), as the spec asks of a client ("rate-limited
//!   requests to /sync and other APIs"). Once that answers, the account is usable again.
//! - Suspended: nothing says so by itself, short of a message that goes out. So the core asks
//!   the server, at the same intervals, for something that every server refuses a suspended
//!   account and that changes nothing for any other: to set the display name of someone on
//!   another server ([`PROBE_USER`]). A suspended account is refused that with
//!   `M_USER_SUSPENDED` before the request is looked at any further (asaroton in its
//!   extractor, Synapse in its servlet, both because a suspended account changes no profile);
//!   any other account is told that the profile is not its own. The answer is only taken for
//!   an end of the suspension once the same question was refused with `M_USER_SUSPENDED`: a
//!   server that lets a suspended account change its profile would otherwise end each
//!   suspension here as soon as it was found. There, a message that goes out ends it, or the
//!   next start of the app.

use matrix_sdk::{
    Client, HttpError,
    ruma::{
        OwnedUserId,
        api::{
            client::profile::set_display_name,
            error::{ErrorBody, ErrorKind},
        },
        time::Instant,
    },
    send_queue::{RoomSendQueueUpdate, SendQueueUpdate},
    sleep::sleep,
};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::sync::{broadcast::error::RecvError, watch};

use crate::{App, Callback, Subscription};

/// What the server lets the account do.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AccountState {
    /// All it lets any account do, as far as this device knows.
    #[default]
    Usable,
    /// Suspended: reading, leaving rooms, taking back its own messages, verifying devices
    /// and signing out still work; sending, reacting, joining, inviting, changing the
    /// profile and uploading do not.
    Suspended,
    /// Locked: nothing but signing out works until it is unlocked. The session is kept.
    Locked {
        /// What the server said of it, where that says more than that the account is
        /// locked.
        reason: Option<String>,
    },
}

/// Where the state is kept in the device's store, for the next start.
const STORE_KEY: &[u8] = b"smaltino.account_state";

/// When the server is asked again whether a lock or a suspension is over: after each of
/// these in turn, and then a minute apart. The first comes at once: for a suspension, that
/// asks the question that is to be trusted later (see the top of this file); for what the
/// store remembered from the last start, it checks that it still holds.
const CHECK_AFTER: [Duration; 6] = [
    Duration::ZERO,
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(10),
    Duration::from_secs(20),
    Duration::from_secs(40),
];
const CHECK_AT_MOST_EVERY: Duration = Duration::from_secs(60);

/// Whose display name a suspended account asks to set, to find out whether it still is:
/// someone on a server that cannot exist (`.invalid`, RFC 2606), so that no server would
/// ever change it, not even for an admin.
const PROBE_USER: &str = "@smaltino-suspension-check:example.invalid";

/// The server's words for a lock that say no more than that the account is locked (the
/// spec's example, asaroton's, Synapse's), compared without case or a full stop.
const SAYS_ONLY_LOCKED: [&str; 3] = [
    "this account has been locked",
    "user account has been locked",
    "account is locked",
];

/// The reason to show for a lock: the server's words, unless they are none or say only
/// that the account is locked.
fn reason(message: &str) -> Option<String> {
    let message = message.trim();
    let plain = message.trim_end_matches('.').to_lowercase();
    (!plain.is_empty() && !SAYS_ONLY_LOCKED.contains(&plain.as_str())).then(|| message.to_owned())
}

/// What an answer says of the account.
#[derive(Debug, PartialEq, Eq)]
enum Said {
    Locked(Option<String>),
    Suspended,
    /// The server answered, and refused for none of these.
    Neither,
    /// No answer of the server's (no connection, or a fault of its own).
    Unknown,
}

fn said<T>(answer: &Result<T, HttpError>) -> Said {
    let Err(error) = answer else {
        return Said::Neither;
    };
    let Some(api) = error.as_client_api_error() else {
        return Said::Unknown;
    };
    if api.status_code.is_server_error() {
        return Said::Unknown;
    }
    match &api.body {
        ErrorBody::Standard(body) if body.kind == ErrorKind::UserLocked => {
            Said::Locked(reason(&body.message))
        }
        ErrorBody::Standard(body) if body.kind == ErrorKind::UserSuspended => Said::Suspended,
        _ => Said::Neither,
    }
}

/// Keeps [`AccountState`] for [`App::subscribe_account_state`].
#[derive(Debug)]
pub(crate) struct Restrictions {
    state: watch::Sender<AccountState>,
}

impl Restrictions {
    /// The state as the store remembers it from the last start, and the task that follows
    /// it from now on (see the top of this file).
    pub(crate) async fn watch(client: &Client) -> (Self, Subscription) {
        let remembered = match client.state_store().get_custom_value(STORE_KEY).await {
            Ok(Some(bytes)) => serde_json::from_slice(&bytes).unwrap_or_default(),
            Ok(None) => AccountState::Usable,
            Err(e) => {
                tracing::warn!("what the store kept of the account's state could not be read: {e}");
                AccountState::Usable
            }
        };
        let state = watch::Sender::new(remembered);
        let task = Subscription::spawn(follow(client.clone(), state.clone()));
        (Self { state }, task)
    }

    pub(crate) fn now(&self) -> AccountState {
        self.state.borrow().clone()
    }
}

/// Follows what the server refuses and checks when that is over, until the client goes.
async fn follow(client: Client, state: watch::Sender<AccountState>) {
    let mut refused = client.subscribe_to_account_restrictions();
    let mut sending = client.send_queue().subscribe();
    // The next check, and how many came before it in a row.
    let mut next: Option<(Instant, usize)> =
        (*state.borrow() != AccountState::Usable).then(|| (Instant::now(), 0));
    // Whether the question for a suspension was refused as one (see the top of this file).
    let mut probe_trusted = false;
    loop {
        let wait = next.map(|(at, _)| at.saturating_duration_since(Instant::now()));
        tokio::select! {
            refusal = refused.recv() => match refusal {
                Ok(refusal) => {
                    let now = if refusal.locked {
                        AccountState::Locked { reason: reason(&refusal.message) }
                    } else if matches!(*state.borrow(), AccountState::Locked { .. }) {
                        // (A lock says more than a suspension: it stays until it is over.)
                        continue;
                    } else {
                        AccountState::Suspended
                    };
                    // Checked at once when it is new; and when the question for a
                    // suspension was not to be trusted before, it may be now.
                    if set(&client, &state, now).await || next.is_none() {
                        next = Some((Instant::now(), 0));
                    }
                }
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => break,
            },
            update = sending.recv() => match update {
                // A message went out: whatever was suspended is over.
                Ok(SendQueueUpdate { update: RoomSendQueueUpdate::SentEvent { .. }, .. })
                    if *state.borrow() == AccountState::Suspended =>
                {
                    set(&client, &state, AccountState::Usable).await;
                    next = None;
                }
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => break,
            },
            () = async {
                match wait {
                    Some(wait) => sleep(wait).await,
                    None => std::future::pending().await,
                }
            } => {
                let Some((_, done)) = next else { continue };
                next = check(&client, &state, &mut probe_trusted).await.then(|| {
                    let after = CHECK_AFTER.get(done + 1).copied().unwrap_or(CHECK_AT_MOST_EVERY);
                    (Instant::now() + after, done + 1)
                });
            }
        }
    }
}

/// Sets the state, and keeps it for the next start; whether it changed.
async fn set(client: &Client, state: &watch::Sender<AccountState>, now: AccountState) -> bool {
    set_kept(state, now, |bytes| async move {
        client
            .state_store()
            .set_custom_value(STORE_KEY, bytes)
            .await
            .map(drop)
            .map_err(|e| e.to_string())
    })
    .await
}

/// [`set`], with `keep` to keep the state for the next start. It is kept first and told
/// after: an app that is ended the moment it shows a lock, and started again, shows the
/// lock from the first moment. Told first, it was kept a moment later or not at all: with
/// the machine busy, a start right after it showed the account usable (2026-12-12). Only
/// [`follow`] sets the state, one change at a time.
async fn set_kept<Kept>(
    state: &watch::Sender<AccountState>,
    now: AccountState,
    keep: impl FnOnce(Vec<u8>) -> Kept,
) -> bool
where
    Kept: Future<Output = Result<(), String>>,
{
    if *state.borrow() == now {
        return false;
    }
    tracing::info!("the account is now {now:?}");
    let kept = match serde_json::to_vec(&now) {
        Ok(bytes) => keep(bytes).await,
        Err(e) => Err(e.to_string()),
    };
    if let Err(e) = kept {
        tracing::warn!("the account's state could not be kept for the next start: {e}");
    }
    state.send_replace(now);
    true
}

/// Asks the server whether the lock or the suspension is over, and sets the state by what it
/// says; whether to ask again later.
async fn check(
    client: &Client,
    state: &watch::Sender<AccountState>,
    probe_trusted: &mut bool,
) -> bool {
    let now = state.borrow().clone();
    match now {
        AccountState::Usable => false,
        AccountState::Locked { .. } => match said(&client.whoami().await) {
            Said::Neither => {
                set(client, state, AccountState::Usable).await;
                false
            }
            Said::Suspended => {
                set(client, state, AccountState::Suspended).await;
                true
            }
            Said::Locked(_) | Said::Unknown => true,
        },
        AccountState::Suspended => match said(&ask_as_if_to_change_a_profile(client).await) {
            Said::Suspended => {
                *probe_trusted = true;
                true
            }
            Said::Neither if *probe_trusted => {
                set(client, state, AccountState::Usable).await;
                false
            }
            // The server lets a suspended account do this: the question says nothing
            // here, and is not asked again until a refusal comes anew.
            Said::Neither => {
                tracing::info!(
                    "the server lets a suspended account change profiles; a message that goes out ends the suspension here"
                );
                false
            }
            Said::Locked(_) | Said::Unknown => true,
        },
    }
}

/// Asks to set [`PROBE_USER`]'s display name: refused with `M_USER_SUSPENDED` for a
/// suspended account, and for any other as a profile not its own; nothing changes either way.
async fn ask_as_if_to_change_a_profile(
    client: &Client,
) -> Result<set_display_name::v3::Response, HttpError> {
    let probe = OwnedUserId::try_from(PROBE_USER).expect("a valid user ID");
    // (The request every server knows, `{"displayname": …}`; ruma would have the same one
    // sent as a profile field, v1.16.)
    #[allow(deprecated)]
    client
        .send(set_display_name::v3::Request::new(
            probe,
            Some(String::new()),
        ))
        .await
}

impl App {
    /// Reports what the server lets the account do (locked, suspended, or all it lets any
    /// account do), now and on every change. See `restricted.rs`.
    pub fn subscribe_account_state(&self, on_change: Callback<AccountState>) -> Subscription {
        let mut state = self.restrictions.state.subscribe();
        on_change(state.borrow_and_update().clone());
        Subscription::spawn(async move {
            while state.changed().await.is_ok() {
                on_change(state.borrow_and_update().clone());
            }
        })
    }

    /// What the server lets the account do, as far as this device knows now.
    pub fn account_state(&self) -> AccountState {
        self.restrictions.now()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_servers_words_for_a_lock_are_shown_where_they_say_more() {
        assert_eq!(reason("This account has been locked"), None);
        assert_eq!(reason("This account has been locked."), None);
        assert_eq!(reason("User account has been locked"), None);
        assert_eq!(reason("  "), None);
        assert_eq!(
            reason("Locked until the 3rd: see the mail we sent."),
            Some("Locked until the 3rd: see the mail we sent.".to_owned())
        );
    }

    #[test]
    fn the_probe_user_is_a_user_id() {
        assert!(OwnedUserId::try_from(PROBE_USER).is_ok());
    }

    /// Whoever is told of a new state finds it kept: the app ended right after it showed a
    /// lock still shows it at the next start (in tests/lab.rs,
    /// `a_suspended_or_locked_account_is_told_so_and_goes_on_after`).
    #[tokio::test]
    async fn a_state_is_told_once_it_is_kept() {
        let state = watch::Sender::new(AccountState::Usable);
        let locked = AccountState::Locked { reason: None };
        let told_while_keeping = std::sync::Mutex::new(None);
        let changed = set_kept(&state, locked.clone(), |bytes| {
            let (state, told) = (&state, &told_while_keeping);
            async move {
                *told.lock().unwrap() = Some((state.borrow().clone(), bytes));
                Ok(())
            }
        })
        .await;
        assert!(changed);
        assert_eq!(
            told_while_keeping.into_inner().unwrap(),
            Some((AccountState::Usable, serde_json::to_vec(&locked).unwrap())),
            "told before it was kept"
        );
        assert_eq!(*state.borrow(), locked);

        // Told also where it could not be kept, and not again where nothing changed.
        let suspended = AccountState::Suspended;
        assert!(
            set_kept(&state, suspended.clone(), |_| async {
                Err("closed".to_owned())
            })
            .await
        );
        assert_eq!(*state.borrow(), suspended);
        assert!(
            !set_kept(
                &state,
                suspended,
                |_| -> std::future::Ready<Result<(), String>> {
                    panic!("kept again though nothing changed")
                }
            )
            .await
        );
    }

    #[test]
    fn the_state_is_kept_and_read_back() {
        for state in [
            AccountState::Usable,
            AccountState::Suspended,
            AccountState::Locked {
                reason: Some("why".to_owned()),
            },
        ] {
            let kept = serde_json::to_vec(&state).unwrap();
            assert_eq!(
                serde_json::from_slice::<AccountState>(&kept).unwrap(),
                state
            );
        }
    }
}
