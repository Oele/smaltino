//! What others are told of the user, and what the user is told of others: whether read
//! receipts go out for everyone in the room to see (or privately, `m.read.private`, which
//! only the user's own devices and server see), whether others see the user online
//! and when they were last active, and whether they see the user typing. All three are kept
//! in the account's data
//! (`net.oele.smaltino.privacy`), so that every smaltino device of the account does the same;
//! a change made on one is taken up by the others as it arrives.
//!
//! Presence goes with every sync (`set_presence`): online while the app syncs, or, kept
//! to oneself, offline, which a server does not count as activity (asaroton since its
//! 3fd059e). Synapse (1.165) takes no presence from a sliding sync, so the user's choice
//! is also said outright, every [`STILL_HERE`]: there "online" lasts about a minute
//! without a sync of the older kind, and "offline" said within half a minute of
//! "online" is not taken while a sliding sync runs, only when said again later (both
//! seen in the lab, 19 November). So on Synapse a user who hides goes offline within a
//! minute. Others' presence is asked of the
//! server when it is shown: sliding sync does not carry it.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use matrix_sdk::{
    Client,
    config::RequestConfig,
    ruma::{
        OwnedUserId, UserId,
        api::client::{presence::get_presence, receipt::create_receipt::v3::ReceiptType},
        events::{GlobalAccountDataEvent, GlobalAccountDataEventType, macros::EventContent},
        presence::PresenceState,
        serde::Raw,
    },
    sleep::sleep,
};
use matrix_sdk_ui::sync_service::{State, SyncService};
use serde::{Deserialize, Serialize};

use crate::{App, Error, Result, Subscription};

/// How often the user's presence is said again (see the top of this file).
const STILL_HERE: Duration = Duration::from_secs(45);

/// How often, and how far apart, the change is looked for in what sync has brought.
const KNOWN_CHECKS: u32 = 50;
const KNOWN_CHECK_INTERVAL: Duration = Duration::from_millis(100);

/// The type of the account data it is kept in.
const PRIVACY_EVENT_TYPE: &str = "net.oele.smaltino.privacy";

/// What the user tells others.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Privacy {
    /// Whether others in a room see how far the user has read. Without, the receipts are
    /// private: the user's other devices still know, and unread counts still go down.
    pub read_receipts: bool,
    /// Whether others see the user online, and when they were last active.
    pub presence: bool,
    /// Whether others in a room see the user typing. Without, no typing notice goes out
    /// (`App::set_typing`); the user still sees others typing.
    pub typing_notices: bool,
}

impl Default for Privacy {
    fn default() -> Self {
        Self {
            read_receipts: true,
            presence: true,
            typing_notices: true,
        }
    }
}

/// The account data as it is kept; what it does not say is as it comes.
#[derive(Clone, Debug, Deserialize, Serialize, EventContent)]
#[ruma_event(type = "net.oele.smaltino.privacy", kind = GlobalAccountData)]
struct PrivacyEventContent {
    #[serde(default = "yes")]
    read_receipts: bool,
    #[serde(default = "yes")]
    presence: bool,
    #[serde(default = "yes")]
    typing_notices: bool,
}

fn yes() -> bool {
    true
}

impl From<PrivacyEventContent> for Privacy {
    fn from(kept: PrivacyEventContent) -> Self {
        Self {
            read_receipts: kept.read_receipts,
            presence: kept.presence,
            typing_notices: kept.typing_notices,
        }
    }
}

/// What the account's data says now, as this device has it.
pub(crate) async fn kept(client: &Client) -> Privacy {
    match client
        .account()
        .account_data_raw(GlobalAccountDataEventType::from(PRIVACY_EVENT_TYPE))
        .await
    {
        Ok(Some(raw)) => raw
            .deserialize_as_unchecked::<PrivacyEventContent>()
            .map_or_else(|_| Privacy::default(), Privacy::from),
        _ => Privacy::default(),
    }
}

/// The receipt that says how far the user has read: for everyone, or for the user alone.
pub(crate) async fn read_receipt(client: &Client) -> ReceiptType {
    if kept(client).await.read_receipts {
        ReceiptType::Read
    } else {
        ReceiptType::ReadPrivate
    }
}

/// Has every sync from now on say what `privacy` says of presence; and, with `at_once`,
/// tells the server now as well.
async fn apply_presence(client: &Client, privacy: Privacy, at_once: bool) {
    let state = if privacy.presence {
        PresenceState::Online
    } else {
        PresenceState::Offline
    };
    if let Err(e) = client.set_presence(state, None, at_once).await {
        tracing::warn!("presence not set: {e}");
    }
}

/// Whether the user is shown online, as this device last learnt (from the account's
/// data, or from the user here, which comes first), and the keeping up of it.
pub(crate) struct Presenting {
    shown: Arc<AtomicBool>,
    _keeping: Subscription,
}

impl Presenting {
    fn show(&self, shown: bool) {
        self.shown.store(shown, Ordering::SeqCst);
    }
}

/// Takes up what is kept when the app starts (presence kept to oneself is said to the
/// server at once, before anything counts as being online), and every change that
/// arrives from another device (which told the server itself: presence is the user's,
/// not a device's); and says the user's choice again every [`STILL_HERE`].
/// Only what the user does here, and that, tell the server: a change arriving late from
/// sync cannot undo a later one. The saying again is done only while `sync` runs: a start
/// without the server asks it nothing. Dropped, it stops.
pub(crate) async fn watch(client: &Client, sync: &SyncService) -> Presenting {
    let privacy = kept(client).await;
    apply_presence(client, privacy, !privacy.presence).await;
    let shown = Arc::new(AtomicBool::new(privacy.presence));
    let told = shown.clone();
    // (The handler lasts as long as the client.)
    client.add_event_handler(
        move |_: GlobalAccountDataEvent<PrivacyEventContent>, client: Client| {
            let told = told.clone();
            async move {
                // What the store has now, not what this event said: two changes made in
                // a row can be handled in either order, and the older must not win.
                let privacy = kept(&client).await;
                told.store(privacy.presence, Ordering::SeqCst);
                apply_presence(&client, privacy, false).await;
            }
        },
    );
    let client = client.clone();
    let mut states = sync.state();
    let keeping = {
        let shown = shown.clone();
        Subscription::spawn(async move {
            loop {
                while !matches!(states.get(), State::Running) {
                    if states.next().await.is_none() {
                        return;
                    }
                }
                if client.user_id().is_some() {
                    let now = Privacy {
                        presence: shown.load(Ordering::SeqCst),
                        ..Privacy::default()
                    };
                    apply_presence(&client, now, true).await;
                }
                sleep(STILL_HERE).await;
            }
        })
    };
    Presenting {
        shown,
        _keeping: keeping,
    }
}

/// How present someone is, as their server says.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Presence {
    /// Online now.
    Online,
    /// Online, but not at it for a while.
    Away {
        /// Milliseconds since they were last active, where known.
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        last_active_ago: Option<u64>,
    },
    /// Not online (or keeping it to themselves); when they were last active, where known.
    Offline {
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        last_active_ago: Option<u64>,
    },
}

impl App {
    /// What the user tells others, as this device knows it.
    pub async fn privacy(&self) -> Privacy {
        kept(&self.client).await
    }

    /// Changes what the user tells others, on every smaltino device of the account; this one
    /// takes it up at once.
    pub async fn set_privacy(&self, privacy: Privacy) -> Result<()> {
        let content = PrivacyEventContent {
            read_receipts: privacy.read_receipts,
            presence: privacy.presence,
            typing_notices: privacy.typing_notices,
        };
        self.client
            .account()
            .set_account_data_raw(
                GlobalAccountDataEventType::from(PRIVACY_EVENT_TYPE),
                Raw::new(&content)?.cast_unchecked(),
            )
            .await?;
        self.presenting.show(privacy.presence);
        apply_presence(&self.client, privacy, true).await;
        // The device keeps the account's data as sync brings it back, a moment later; a
        // receipt sent before that would go by the old choice. Not for long, though.
        for _ in 0..KNOWN_CHECKS {
            if kept(&self.client).await == privacy {
                break;
            }
            sleep(KNOWN_CHECK_INTERVAL).await;
        }
        Ok(())
    }

    /// How present someone is; `None` where their server will not say (not in a room with
    /// the user, or not known to it).
    pub async fn presence_of(&self, user_id: &str) -> Result<Option<Presence>> {
        let user: OwnedUserId = <&UserId>::try_from(user_id)?.to_owned();
        let request = get_presence::v3::Request::new(user);
        let answer = match self
            .client
            .send(request)
            .with_request_config(RequestConfig::short_retry())
            .await
        {
            Ok(answer) => answer,
            Err(e) if e.client_api_error_kind().is_some() => return Ok(None),
            Err(e) => return Err(Error::Http(e)),
        };
        let ago = answer
            .last_active_ago
            .map(|ago| u64::try_from(ago.as_millis()).unwrap_or(u64::MAX));
        Ok(Some(match answer.presence {
            PresenceState::Online if answer.currently_active != Some(false) => Presence::Online,
            PresenceState::Online | PresenceState::Unavailable => Presence::Away {
                last_active_ago: ago,
            },
            _ => Presence::Offline {
                last_active_ago: ago,
            },
        }))
    }
}
