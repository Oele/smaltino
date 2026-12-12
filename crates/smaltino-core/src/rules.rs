//! The community rules, agreed to once per account before the app is used: no tolerance for
//! objectionable content or abusive users, and how to report and ignore (what both app
//! stores ask of an app where people write to each other). The agreement is kept in the
//! account's data (`net.oele.smaltino.rules`), so that the account's other devices do not
//! ask again, and on this device (`smaltino.rules` in the store), so that a start without
//! the server does not ask again either.
//!
//! [`RULES_VERSION`] counts the rules: a later version with something new in it is asked
//! again of everyone who agreed to an older one.

use std::time::Duration;

use matrix_sdk::{
    ruma::{events::GlobalAccountDataEventType, serde::Raw},
    timeout::timeout,
};
use serde::{Deserialize, Serialize};

use crate::{App, Result};

/// The version of the rules the apps show now.
const RULES_VERSION: u32 = 1;

/// The type of the account data the agreement is kept in.
const RULES_EVENT_TYPE: &str = "net.oele.smaltino.rules";

/// Where this device keeps the version agreed to.
const STORE_KEY: &[u8] = b"smaltino.rules";

/// How long the server is asked whether the account agreed on another device, before the
/// rules are shown all the same.
const ASKED_WAIT: Duration = Duration::from_secs(10);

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
    /// shown, which agreeing again answers.
    pub async fn rules_agreed(&self) -> bool {
        if self.rules_kept_here().await {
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
            self.keep_rules_here().await;
        }
        agreed
    }

    /// Agrees to the community rules: kept on this device at once, and in the account's
    /// data for its other devices. That the account's data could not be written (offline)
    /// does not hold the user up: this device knows, and another device asks once more.
    pub async fn agree_to_rules(&self) -> Result<()> {
        self.keep_rules_here().await;
        let content = RulesContent {
            version: RULES_VERSION,
            agreed_at: Some(now_ms()),
        };
        let written = self
            .client
            .account()
            .set_account_data_raw(
                GlobalAccountDataEventType::from(RULES_EVENT_TYPE),
                Raw::new(&content)?.cast_unchecked(),
            )
            .await;
        if let Err(e) = written {
            tracing::warn!("the agreement to the rules was not kept with the account: {e}");
        }
        Ok(())
    }

    async fn rules_kept_here(&self) -> bool {
        match self.client.state_store().get_custom_value(STORE_KEY).await {
            Ok(Some(bytes)) => {
                serde_json::from_slice::<u32>(&bytes).is_ok_and(|v| v >= RULES_VERSION)
            }
            _ => false,
        }
    }

    async fn keep_rules_here(&self) {
        let kept = self
            .client
            .state_store()
            .set_custom_value(STORE_KEY, RULES_VERSION.to_string().into_bytes())
            .await;
        if let Err(e) = kept {
            tracing::warn!("the agreement to the rules was not kept on this device: {e}");
        }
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
