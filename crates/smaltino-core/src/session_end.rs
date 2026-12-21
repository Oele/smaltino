//! The server no longer takes this device's sign-in: a request was answered with 401
//! `M_UNKNOWN_TOKEN`, and no renewal of the tokens could mend that. (A tester, 7 December
//! 2026: the web app went on asking with the refused token, and showed errors, until the
//! browser's storage was cleared by hand.)
//!
//! What the server says with it decides what follows ([`SessionEnd`]):
//!
//! - **Signed out** (`soft_logout` false or missing): the device is gone at the server,
//!   signed out from another one or by the server's admin. The app forgets the account
//!   here, its store with it, and shows the sign-in form; other accounts stay as they are.
//! - **Sign in again** (`soft_logout: true`, a "soft logout"): the server ended the sign-in
//!   but kept the device. The user signs in again, as the same account on the same device
//!   ([`App::login_again`], [`App::begin_oauth_again`], [`App::begin_sso_again`]), and the
//!   device keeps its keys and what its store holds. The app keeps both until then.
//!
//! Either way nothing more is asked with the refused tokens: the client gives the access
//! token up (`Client::give_up_access_token`, our change to the SDK, vendor/README.md), so
//! that what is still under way in it asks nothing more, the sync is stopped at once
//! (it would go on trying a soft logout forever, as if it were offline), and it is not
//! started again ([`App::start_sync`] does nothing from then on). What the SDK does by itself
//! went on asking before: a device deleted while the SDK was still setting up its
//! encryption after the sign-in, as on a slow network, asked for the recovery's account data
//! twice more, refused both times (`tests/faults.rs`,
//! `session_end_device_deleted_is_signed_out_and_asks_nothing_more`). And the end is kept: a
//! listener that comes later hears of it too (`App::subscribe_sync_state`), such as the
//! web app's, which listens only once it is on screen, after the first requests of a
//! restored session may have been refused already.
//!
//! Only the server's word counts. A network that fails, a server that answers 5xx or 429,
//! or one that cannot be reached for a while signs nobody out: the sync waits, offline,
//! and goes on (`tests/faults.rs`, the tests named `session_end_*`).

use std::sync::Arc;

use matrix_sdk::{Client, SessionChange, sleep::sleep};
use matrix_sdk_ui::sync_service::SyncService;
use tokio::sync::{broadcast, broadcast::error::RecvError, watch};

use crate::{Subscription, SyncState, renewals::Shared};

/// How the server ended this device's sign-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SessionEnd {
    /// The device is gone at the server.
    SignedOut,
    /// The device is kept at the server; the user is to sign in again as it.
    SignInAgain,
}

impl From<SessionEnd> for SyncState {
    fn from(end: SessionEnd) -> Self {
        match end {
            SessionEnd::SignedOut => SyncState::SignedOut,
            SessionEnd::SignInAgain => SyncState::SignInAgain,
        }
    }
}

/// How often a sync that does not come back from being stopped is told again: see
/// [`stop`].
const TELL_AGAIN_EVERY: std::time::Duration = std::time::Duration::from_millis(50);

/// Waits for the server to refuse the session, and then notes how it ended it in `end` and
/// stops `sync`. `changes` is subscribed to before anything of the session asks the server
/// anything, so that no refusal comes before it. Not for a refusal of what this process
/// holds while another process kept newer tokens since (`renewals.rs`): that is no end of
/// the session, and `App::subscribe_sync_state` says what it is.
pub(crate) fn watch(
    client: Client,
    mut changes: broadcast::Receiver<SessionChange>,
    sync: Arc<SyncService>,
    shared: Option<Arc<Shared>>,
    end: watch::Sender<Option<SessionEnd>>,
) -> Subscription {
    Subscription::spawn(async move {
        let ended = loop {
            match changes.recv().await {
                Ok(SessionChange::UnknownToken(token)) => {
                    if !token.soft_logout
                        && shared
                            .as_ref()
                            .is_some_and(|shared| shared.renewed_elsewhere(&client))
                    {
                        continue;
                    }
                    break if token.soft_logout {
                        SessionEnd::SignInAgain
                    } else {
                        SessionEnd::SignedOut
                    };
                }
                Ok(SessionChange::TokensRefreshed) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            }
        };
        tracing::warn!(?ended, "the server refused this device's session");
        client.give_up_access_token();
        end.send_replace(Some(ended));
        // Nothing waiting to be sent goes out with the refused tokens either.
        client.send_queue().set_enabled(false).await;
        stop(&sync).await;
    })
}

/// Stops `sync` for good. Told to stop in the moment it started, the SDK's sync service
/// does not come back from it, until the sync of the rooms is told again (`pause.rs`, where
/// the same is done when the app is paused).
async fn stop(sync: &SyncService) {
    let stopped = sync.stop();
    tokio::pin!(stopped);
    loop {
        tokio::select! {
            () = &mut stopped => break,
            () = sleep(TELL_AGAIN_EVERY) => {
                // (Refused where nothing listens: then there is nothing to stop.)
                let _ = sync.room_list_service().stop_sync();
            }
        }
    }
}
