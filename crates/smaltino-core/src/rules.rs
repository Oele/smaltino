//! The community rules, agreed to once per account before the app is used: no tolerance for
//! objectionable content or abusive users, and how to report and ignore (what both app
//! stores ask of an app where people write to each other). The agreement is kept in the
//! account's data (`net.oele.smaltino.rules`), so that the account's other devices do not
//! ask again, and on this device (`smaltino.rules` in the store), so that a start without
//! the server does not ask again either.
//!
//! The rules are the server's and its community's: only the store builds ask for them
//! (iOS, and Android's Google Play build, by its `Built.asksRules`). The web app and
//! Android's website build do not, and the web's bindings leave these calls out.
//!
//! An agreement made while the account's data could not be written (offline) is kept on the
//! device at once, and reaches the account later by itself, once and quietly: tried again
//! while the app runs, and at every start until it is there (`smaltino.rules.account` notes
//! that it is).
//!
//! [`RULES_VERSION`] counts the rules: a later version with something new in it is asked
//! again of everyone who agreed to an older one.

use std::time::Duration;

use matrix_sdk::{
    Client,
    ruma::{events::GlobalAccountDataEventType, serde::Raw},
    timeout::timeout,
};
use serde::{Deserialize, Serialize};

use crate::{App, Result, subscription::Subscription};

/// The version of the rules the apps show now.
const RULES_VERSION: u32 = 1;

/// The type of the account data the agreement is kept in.
const RULES_EVENT_TYPE: &str = "net.oele.smaltino.rules";

/// Where this device keeps the version agreed to.
const STORE_KEY: &[u8] = b"smaltino.rules";

/// Where this device notes the version the account's data is known to have.
const ACCOUNT_KEY: &[u8] = b"smaltino.rules.account";

/// How long the server is asked whether the account agreed on another device, before the
/// rules are shown all the same.
const ASKED_WAIT: Duration = Duration::from_secs(10);

/// How long agreeing waits for the account's data to be written, before it goes on without
/// (the SDK would try for a quarter of an hour where the server cannot be reached); the
/// agreement then follows later.
const AGREEING_WAIT: Duration = Duration::from_secs(5);

/// How long one later try to bring the agreement to the account's data may take.
const TRY_WAIT: Duration = Duration::from_secs(10);

/// The pauses between later tries, the last repeated for as long as the app runs.
const TRY_AGAIN_AFTER: [Duration; 4] = [
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(60),
    Duration::from_secs(300),
];

/// The account data as it is kept.
#[derive(Clone, Debug, Deserialize, Serialize)]
struct RulesContent {
    /// The version of the rules agreed to.
    version: u32,
    /// When, in milliseconds since 1970 (for the user, should they read their account's
    /// data; nothing goes by it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agreed_at: Option<u64>,
}

fn agreed_in<T>(raw: Option<&Raw<T>>) -> bool {
    raw.and_then(|raw| raw.deserialize_as_unchecked::<RulesContent>().ok())
        .is_some_and(|kept| kept.version >= RULES_VERSION)
}

impl App {
    /// Whether the user has agreed to the community rules on this account: as this device
    /// keeps it, else as the account's data says (as this device has it, or asked of the
    /// server, for an account that agreed on another device and was just signed in here).
    /// Not known from the server in time (offline, say): not agreed, and the rules are
    /// shown, which agreeing again answers. Agreed here, but not known to be in the account's
    /// data yet: it is brought there, in the background.
    pub async fn rules_agreed(&self) -> bool {
        if noted(&self.client, STORE_KEY).await {
            if !noted(&self.client, ACCOUNT_KEY).await {
                self.bring_rules_to_account();
            }
            return true;
        }
        let account = self.client.account();
        let event_type = GlobalAccountDataEventType::from(RULES_EVENT_TYPE);
        let agreed = match account.account_data_raw(event_type.clone()).await {
            Ok(Some(raw)) if agreed_in(Some(&raw)) => true,
            _ => matches!(
                timeout(account.fetch_account_data(event_type), ASKED_WAIT).await,
                Ok(Ok(raw)) if agreed_in(raw.as_ref())
            ),
        };
        if agreed {
            note(&self.client, STORE_KEY).await;
            note(&self.client, ACCOUNT_KEY).await;
        }
        agreed
    }

    /// Agrees to the community rules: kept on this device at once, and in the account's
    /// data for its other devices. That the account's data could not be written (offline)
    /// does not hold the user up: this device knows, and the agreement follows to the
    /// account later.
    pub async fn agree_to_rules(&self) -> Result<()> {
        note(&self.client, STORE_KEY).await;
        if matches!(timeout(write(&self.client), AGREEING_WAIT).await, Ok(true)) {
            note(&self.client, ACCOUNT_KEY).await;
        } else {
            self.bring_rules_to_account();
        }
        Ok(())
    }

    /// Brings the agreement kept here to the account's data, in the background, trying again
    /// until it is there (or the app is gone, or its sign-in ended); one such at a time.
    fn bring_rules_to_account(&self) {
        let mut on_their_way = self
            .rules_on_their_way
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if on_their_way.is_some() {
            return;
        }
        let client = self.client.clone();
        let ended = self.ended.subscribe();
        *on_their_way = Some(Subscription::spawn(async move {
            for tried in 0usize.. {
                if tried > 0 {
                    let pause = TRY_AGAIN_AFTER[(tried - 1).min(TRY_AGAIN_AFTER.len() - 1)];
                    matrix_sdk::sleep::sleep(pause).await;
                }
                if ended.borrow().is_some() {
                    return;
                }
                if matches!(timeout(bring(&client), TRY_WAIT).await, Ok(true)) {
                    note(&client, ACCOUNT_KEY).await;
                    tracing::info!("the agreement to the rules reached the account");
                    return;
                }
            }
        }));
    }
}

/// Whether the account's data has the agreement now, written here if it was not there:
/// false where the server could not be asked or would not take it.
async fn bring(client: &Client) -> bool {
    let event_type = GlobalAccountDataEventType::from(RULES_EVENT_TYPE);
    match client.account().fetch_account_data(event_type).await {
        Ok(raw) if agreed_in(raw.as_ref()) => true,
        Ok(_) => write(client).await,
        Err(e) => {
            tracing::debug!("could not ask whether the account agreed to the rules: {e}");
            false
        }
    }
}

/// Writes the agreement into the account's data; whether that went well.
async fn write(client: &Client) -> bool {
    let content = RulesContent {
        version: RULES_VERSION,
        agreed_at: Some(now_ms()),
    };
    let Ok(raw) = Raw::new(&content) else {
        return false;
    };
    let written = client
        .account()
        .set_account_data_raw(
            GlobalAccountDataEventType::from(RULES_EVENT_TYPE),
            raw.cast_unchecked(),
        )
        .await;
    if let Err(e) = &written {
        tracing::warn!("the agreement to the rules was not kept with the account (yet): {e}");
    }
    written.is_ok()
}

/// Whether this device noted the current version under `key`.
async fn noted(client: &Client, key: &[u8]) -> bool {
    match client.state_store().get_custom_value(key).await {
        Ok(Some(bytes)) => serde_json::from_slice::<u32>(&bytes).is_ok_and(|v| v >= RULES_VERSION),
        _ => false,
    }
}

/// Notes the current version under `key` on this device.
async fn note(client: &Client, key: &[u8]) {
    let kept = client
        .state_store()
        .set_custom_value(key, RULES_VERSION.to_string().into_bytes())
        .await;
    if let Err(e) = kept {
        tracing::warn!("the agreement to the rules was not noted on this device: {e}");
    }
}

/// Milliseconds since 1970, by the device's clock.
fn now_ms() -> u64 {
    matrix_sdk::ruma::MilliSecondsSinceUnixEpoch::now()
        .get()
        .into()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn agreed(value: &serde_json::Value) -> bool {
        agreed_in(Some(&Raw::new(value).unwrap()))
    }

    #[test]
    fn an_agreement_holds_for_its_version_and_older_rules() {
        assert!(agreed(&json!({ "version": RULES_VERSION })));
        assert!(agreed(
            &json!({ "version": RULES_VERSION + 1, "agreed_at": 1 })
        ));
        assert!(!agreed(&json!({ "version": RULES_VERSION - 1 })));
        assert!(!agreed(&json!({ "agreed": true })));
        assert!(!agreed_in(None::<&Raw<serde_json::Value>>));
    }
}
