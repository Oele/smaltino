//! Which theme the apps are drawn in, kept with the account (`net.oele.smaltino.theme`) so
//! that every device of it shows the same: smaltino's own with one of its accents, or one of
//! the known colour schemes (Solarized, Nord, ...). A change made on one device is taken up
//! by the others as it arrives. Whether a device is light, dark or black is its own choice,
//! kept on the device: the theme is the account's.
//!
//! The core keeps what it is told and hands it on: which names there are, and what each looks
//! like, is the apps' (made by scripts/make-theme.sh). An app that does not know a name shows
//! smaltino's own, with the gold.

use std::time::Duration;

use futures_util::StreamExt;
use matrix_sdk::{
    Client,
    ruma::{
        events::{GlobalAccountDataEvent, GlobalAccountDataEventType, macros::EventContent},
        serde::Raw,
    },
    sleep::sleep,
};
use serde::{Deserialize, Serialize};

use crate::{App, Callback, Result, Subscription};

/// How often, and how far apart, the change is looked for in what sync has brought.
const KNOWN_CHECKS: u32 = 50;
const KNOWN_CHECK_INTERVAL: Duration = Duration::from_millis(100);

/// The type of the account data it is kept in.
const THEME_EVENT_TYPE: &str = "net.oele.smaltino.theme";

/// The theme chosen for the account.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeChoice {
    /// The theme by the apps' name for it: "smaltino", "solarized", "nord", ...
    pub theme: String,
    /// smaltino's accent by the apps' name for it: "gold", "blue", ...; what the other
    /// themes do not use, but keep for when smaltino's is chosen again.
    pub accent: String,
}

impl Default for ThemeChoice {
    fn default() -> Self {
        Self {
            theme: "smaltino".to_owned(),
            accent: "gold".to_owned(),
        }
    }
}

/// The account data as it is kept; what it does not say is as it comes.
#[derive(Clone, Debug, Deserialize, Serialize, EventContent)]
#[ruma_event(type = "net.oele.smaltino.theme", kind = GlobalAccountData)]
struct ThemeEventContent {
    #[serde(default = "smaltino")]
    theme: String,
    #[serde(default = "gold")]
    accent: String,
}

fn smaltino() -> String {
    ThemeChoice::default().theme
}

fn gold() -> String {
    ThemeChoice::default().accent
}

impl From<ThemeEventContent> for ThemeChoice {
    fn from(kept: ThemeEventContent) -> Self {
        Self {
            theme: kept.theme,
            accent: kept.accent,
        }
    }
}

/// What the account's data says now, as this device has it.
async fn kept(client: &Client) -> ThemeChoice {
    match client
        .account()
        .account_data_raw(GlobalAccountDataEventType::from(THEME_EVENT_TYPE))
        .await
    {
        Ok(Some(raw)) => raw
            .deserialize_as_unchecked::<ThemeEventContent>()
            .map_or_else(|_| ThemeChoice::default(), ThemeChoice::from),
        _ => ThemeChoice::default(),
    }
}

impl App {
    /// The theme chosen for the account, as this device knows it.
    pub async fn theme_choice(&self) -> ThemeChoice {
        kept(&self.client).await
    }

    /// Chooses the theme for every device of the account; resolves once this one holds it
    /// (sync brings it back a moment later; not waited for long).
    pub async fn set_theme_choice(&self, choice: ThemeChoice) -> Result<()> {
        let content = ThemeEventContent {
            theme: choice.theme.clone(),
            accent: choice.accent.clone(),
        };
        self.client
            .account()
            .set_account_data_raw(
                GlobalAccountDataEventType::from(THEME_EVENT_TYPE),
                Raw::new(&content)?.cast_unchecked(),
            )
            .await?;
        for _ in 0..KNOWN_CHECKS {
            if kept(&self.client).await == choice {
                break;
            }
            sleep(KNOWN_CHECK_INTERVAL).await;
        }
        Ok(())
    }

    /// Calls `on_change` with the theme chosen for the account, now and whenever that changes
    /// (from any device).
    pub async fn subscribe_theme_choice(
        &self,
        on_change: Callback<ThemeChoice>,
    ) -> Result<Subscription> {
        // Watched before it is read, so that no change falls in between.
        let observer = self
            .client
            .observe_events::<GlobalAccountDataEvent<ThemeEventContent>, ()>();
        let changes = observer.subscribe();
        on_change(kept(&self.client).await);
        let client = self.client.clone();
        Ok(Subscription::spawn(async move {
            let _observer = observer;
            let mut changes = std::pin::pin!(changes);
            while changes.next().await.is_some() {
                // What the store has now, not what this event said: two changes made in a
                // row can be handled in either order, and the older must not win.
                on_change(kept(&client).await);
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_not_said_is_as_it_comes() {
        let read = |json: &str| {
            ThemeChoice::from(serde_json::from_str::<ThemeEventContent>(json).unwrap())
        };
        assert_eq!(read("{}"), ThemeChoice::default());
        assert_eq!(
            read(r#"{"theme":"nord"}"#),
            ThemeChoice {
                theme: "nord".to_owned(),
                accent: "gold".to_owned()
            }
        );
        assert_eq!(
            read(r#"{"theme":"smaltino","accent":"teal","later":1}"#),
            ThemeChoice {
                theme: "smaltino".to_owned(),
                accent: "teal".to_owned()
            }
        );
    }
}
