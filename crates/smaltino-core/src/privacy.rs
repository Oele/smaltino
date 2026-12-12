//! What others are told of the user, and what the user is told of others: whether read
//! receipts go out for everyone in the room to see (or privately, `m.read.private`, which
//! only the user's own devices and server see), whether others see the user online
//! and when they were last active, and whether they see the user typing. All three are kept
//! in the account's data
//! (`net.oele.smaltino.privacy`), so that every smaltino device of the account does the same;
//! a change made on one is taken up by the others as it arrives.
//!
//! A change made here counts here from the moment it is made (`ChosenHere`): the device
//! keeps the account's data only as sync brings it back, a moment after it was written, or
//! much later where sync is held up. Before, a receipt sent in between went by the old
//! choice: for everyone in the room to see, right after read receipts were switched off.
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
        OwnedUserId, TransactionId, UserId,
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
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, EventContent)]
#[ruma_event(type = "net.oele.smaltino.privacy", kind = GlobalAccountData)]
struct PrivacyEventContent {
    #[serde(default = "yes")]
    read_receipts: bool,
    #[serde(default = "yes")]
    presence: bool,
    #[serde(default = "yes")]
    typing_notices: bool,
    /// New with every change written here (from December 2026 on), so that the device that
    /// wrote it knows it when sync brings it back, from an earlier change and from the same
    /// choice made on another device (`ChosenHere`). Other apps pass it by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    change: Option<String>,
}

fn yes() -> bool {
    true
}

impl PrivacyEventContent {
    /// What is written for `privacy`, chosen here now.
    fn changed_to(privacy: Privacy) -> Self {
        Self {
            read_receipts: privacy.read_receipts,
            presence: privacy.presence,
            typing_notices: privacy.typing_notices,
            change: Some(TransactionId::new().to_string()),
        }
    }
}

impl From<&PrivacyEventContent> for Privacy {
    fn from(kept: &PrivacyEventContent) -> Self {
        Self {
            read_receipts: kept.read_receipts,
            presence: kept.presence,
            typing_notices: kept.typing_notices,
        }
    }
}

/// No saved setting means the defaults. An unreadable setting is different: never
/// start publishing receipts or presence on a store or decoding error.
async fn held(client: &Client) -> Result<Option<PrivacyEventContent>> {
    Ok(client
        .account()
        .account_data_raw(GlobalAccountDataEventType::from(PRIVACY_EVENT_TYPE))
        .await?
        .map(|raw| raw.deserialize_as_unchecked::<PrivacyEventContent>())
        .transpose()?)
}

const PRIVATE: Privacy = Privacy {
    read_receipts: false,
    presence: false,
    typing_notices: false,
};

/// Shared by the app and all of its open timelines. The account-data store is updated
/// by sync, which may be well behind a settings change on this device.
#[derive(Debug, Default)]
pub(crate) struct ChosenHere {
    choices: tokio::sync::Mutex<Choices>,
    /// Serialize writes and their acknowledgments. A read receipt never waits on the network.
    writing: tokio::sync::Mutex<()>,
}

#[derive(Debug, Default)]
struct Choices {
    /// The latest choice, even if an earlier write is still in progress.
    pending: Option<PrivacyEventContent>,
    /// The last successful write until sync catches up.
    accepted: Option<PrivacyEventContent>,
}

impl Choices {
    fn over(&self, held: Option<&PrivacyEventContent>) -> Privacy {
        let mut current = self
            .accepted
            .as_ref()
            .or(held)
            .map_or_else(Privacy::default, Privacy::from);
        if let Some(pending) = &self.pending {
            // Stop sharing immediately. Do not start sharing again until the server
            // accepts the change: a rejected opt-in must not disclose what was read.
            current.read_receipts &= pending.read_receipts;
            current.presence &= pending.presence;
            current.typing_notices &= pending.typing_notices;
        }
        current
    }

    fn finish(&mut self, choice: PrivacyEventContent, accepted: bool) {
        if self.pending.as_ref() == Some(&choice) {
            self.pending = None;
        }
        if accepted {
            self.accepted = Some(choice);
        }
    }
}

impl ChosenHere {
    pub(crate) async fn now(&self, client: &Client) -> Privacy {
        let choices = self.choices.lock().await;
        if choices.accepted.is_some() {
            return choices.over(None);
        }
        match held(client).await {
            Ok(held) => choices.over(held.as_ref()),
            Err(e) => {
                tracing::warn!("privacy settings could not be read: {e}");
                PRIVATE
            }
        }
    }

    pub(crate) async fn read_receipt(&self, client: &Client) -> ReceiptType {
        if self.now(client).await.read_receipts {
            ReceiptType::Read
        } else {
            ReceiptType::ReadPrivate
        }
    }

    /// Sync may echo an earlier write after a later one, or skip our echo entirely if
    /// another device changed the setting. Only in that conflict ask which value won.
    /// A delayed event from before we switched receipts off must not switch them back on.
    async fn synced(&self, client: &Client) -> Privacy {
        let _turn = self.writing.lock().await;
        let accepted = self.choices.lock().await.accepted.clone();
        if let Some(accepted) = accepted
            && let Ok(Some(local)) = held(client).await
        {
            let caught_up = local == accepted
                || client
                    .account()
                    .fetch_account_data_static::<PrivacyEventContent>()
                    .await
                    .ok()
                    .flatten()
                    .and_then(|raw| raw.deserialize().ok())
                    .as_ref()
                    == Some(&local);
            if caught_up {
                self.choices.lock().await.accepted = None;
            }
        }
        self.now(client).await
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
    /// What the user chose here that the device's copy of the account's data may not say
    /// yet; for the timelines too, which send the receipts.
    pub(crate) chosen: Arc<ChosenHere>,
    _keeping: Subscription,
}

/// Takes up what is kept when the app starts (presence kept to oneself is said to the
/// server at once, before anything counts as being online), and every change that
/// arrives from another device (which told the server itself: presence is the user's,
/// not a device's); and says the user's choice again every [`STILL_HERE`].
/// Only what the user does here, and that, tell the server: a change arriving late from
/// sync cannot undo a later one. The saying again is done only while `sync` runs: a start
/// without the server asks it nothing. Dropped, it stops.
pub(crate) async fn watch(client: &Client, sync: &SyncService) -> Presenting {
    let chosen = Arc::new(ChosenHere::default());
    let privacy = chosen.now(client).await;
    apply_presence(client, privacy, !privacy.presence).await;
    let shown = Arc::new(AtomicBool::new(privacy.presence));
    let told = shown.clone();
    // (The handler lasts as long as the client.)
    client.add_event_handler({
        let chosen = chosen.clone();
        move |_: GlobalAccountDataEvent<PrivacyEventContent>, client: Client| {
            let (told, chosen) = (told.clone(), chosen.clone());
            async move {
                // What the store has now, not what this event said: two changes made in
                // a row can be handled in either order, and the older must not win; nor
                // can one that sync brings back after a later choice made here.
                let privacy = chosen.synced(&client).await;
                told.store(privacy.presence, Ordering::SeqCst);
                apply_presence(&client, privacy, false).await;
            }
        }
    });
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
        chosen,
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
    /// What the user tells others, as this device knows it: also a change made here that
    /// sync has not brought back yet.
    pub async fn privacy(&self) -> Privacy {
        self.presenting.chosen.now(&self.client).await
    }

    /// Stop sharing here immediately. Keep the write alive even if the settings
    /// view closes and its caller stops waiting for the result.
    pub async fn set_privacy(&self, privacy: Privacy) -> Result<()> {
        let written = PrivacyEventContent::changed_to(privacy);
        let raw = Raw::new(&written)?.cast_unchecked();
        let chosen = self.presenting.chosen.clone();
        let shown = self.presenting.shown.clone();
        let client = self.client.clone();
        chosen.choices.lock().await.pending = Some(written.clone());
        matrix_sdk::executor::spawn(async move {
            let _turn = chosen.writing.lock().await;
            if chosen.choices.lock().await.pending.as_ref() != Some(&written) {
                // Superseded while waiting for the previous write.
                return Ok(());
            }
            let result = client
                .account()
                .set_account_data_raw(GlobalAccountDataEventType::from(PRIVACY_EVENT_TYPE), raw)
                .await;
            chosen.choices.lock().await.finish(written, result.is_ok());
            result?;
            let current = chosen.now(&client).await;
            shown.store(current.presence, Ordering::SeqCst);
            apply_presence(&client, current, true).await;
            Ok(())
        })
        .await
        .map_err(|e| matrix_sdk::Error::UnknownError(e.to_string().into()))?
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

#[cfg(test)]
mod tests {
    use super::{Choices, Privacy, PrivacyEventContent};

    const ON: Privacy = Privacy {
        read_receipts: true,
        presence: true,
        typing_notices: true,
    };
    const OFF: Privacy = Privacy {
        read_receipts: false,
        presence: true,
        typing_notices: true,
    };

    /// The account's data saying `privacy`, as written by the change `change`.
    fn kept(privacy: Privacy, change: &str) -> PrivacyEventContent {
        PrivacyEventContent {
            read_receipts: privacy.read_receipts,
            presence: privacy.presence,
            typing_notices: privacy.typing_notices,
            change: Some(change.to_owned()),
        }
    }

    #[test]
    fn opting_out_applies_before_and_after_the_write() {
        let mut choices = Choices::default();
        assert_eq!(choices.over(None), ON);
        let off = kept(OFF, "off");
        choices.pending = Some(off.clone());
        assert_eq!(choices.over(None), OFF);
        choices.finish(off, true);
        assert_eq!(choices.over(None), OFF);
        assert_eq!(choices.over(Some(&kept(ON, "older"))), OFF);
    }

    #[test]
    fn hiding_typing_takes_effect_without_waiting_for_sync_or_changing_receipts() {
        let quiet = Privacy {
            typing_notices: false,
            ..ON
        };
        let write = PrivacyEventContent::changed_to(quiet);
        let mut choices = Choices {
            pending: Some(write.clone()),
            ..Choices::default()
        };
        let older = kept(ON, "older");
        assert_eq!(choices.over(Some(&older)), quiet);
        choices.finish(write, true);
        assert_eq!(choices.over(Some(&older)), quiet);
        choices.pending = Some(kept(ON, "show"));
        assert_eq!(choices.over(Some(&older)), quiet);
    }

    #[test]
    fn a_rejected_opt_in_never_discloses_a_receipt() {
        let mut choices = Choices::default();
        choices.finish(kept(OFF, "off"), true);
        let on = kept(ON, "on");
        choices.pending = Some(on.clone());
        assert_eq!(choices.over(None), OFF);
        choices.finish(on, false);
        assert_eq!(choices.over(None), OFF);
    }

    #[test]
    fn a_refused_first_choice_goes_back_to_the_store() {
        let mut choices = Choices::default();
        let off = kept(OFF, "off");
        choices.pending = Some(off.clone());
        assert_eq!(choices.over(None), OFF);
        choices.finish(off, false);
        assert_eq!(choices.over(None), ON);
    }

    #[test]
    fn earlier_writes_do_not_undo_a_later_choice() {
        for accepted in [false, true] {
            let mut choices = Choices::default();
            let off = kept(OFF, "off");
            choices.pending = Some(off.clone());
            choices.finish(kept(ON, "first"), accepted);
            assert_eq!(choices.over(None), OFF);
            choices.finish(off, true);
            assert_eq!(choices.over(None), OFF);
        }
    }

    #[test]
    fn opting_in_waits_for_the_server() {
        let mut choices = Choices::default();
        let off = kept(OFF, "off");
        let on = kept(ON, "on");
        choices.pending = Some(on.clone());
        assert_eq!(choices.over(Some(&off)), OFF);
        choices.finish(on, true);
        assert_eq!(choices.over(Some(&off)), ON);
    }

    #[test]
    fn what_older_apps_wrote_is_read_and_the_mark_of_a_change_is_written() {
        let older: PrivacyEventContent =
            serde_json::from_value(serde_json::json!({ "read_receipts": false })).unwrap();
        assert_eq!(Privacy::from(&older), OFF);
        assert_eq!(older.change, None);
        let written = serde_json::to_value(PrivacyEventContent::changed_to(OFF)).unwrap();
        assert_eq!(written["read_receipts"], false);
        assert!(written["change"].as_str().is_some_and(|c| !c.is_empty()));
    }
}
