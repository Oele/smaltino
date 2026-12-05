//! A status of one's own (MSC4426): an emoji and a few words ("🌴 On holiday until the
//! 23rd"), kept in one's profile, which those who share a room with one can read. Kept
//! under the MSC's unstable name until it is in the spec (`m.status` after that), and read
//! from either.
//!
//! Others' statuses are asked for when shown; where the server sends profiles along with
//! sync (MSC4262, the SDK's room list asks for it; asaroton since its 889c19e), a change is
//! told of as it happens, and what sync brought stands in while the server cannot be
//! reached. A status is public, never encrypted: the settings say so where it is
//! set.

use matrix_sdk::{
    Client,
    ruma::{
        OwnedUserId, UserId,
        api::error::ErrorKind,
        profile::{ProfileFieldName, ProfileFieldValue},
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};
use tokio::sync::broadcast::error::RecvError;
use unicode_segmentation::UnicodeSegmentation;

use crate::{App, Callback, Error, Result, Subscription};

/// Where a status is kept in a profile, under MSC4426's unstable name; and its stable one.
const STATUS_FIELD: &str = "org.matrix.msc4426.status";
const STABLE_STATUS_FIELD: &str = "m.status";

/// How long its words and its emoji may be, in bytes, as MSC4426 has it.
const MAX_TEXT: usize = 256;
const MAX_EMOJI: usize = 32;

/// Someone's status.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    /// One emoji, or empty where the one given was none (or letters, as one could pose
    /// as someone whose name ends in them).
    pub emoji: String,
    /// The words, on one line; never formatted, nor links.
    pub text: String,
}

impl Status {
    /// The status in a profile field's value, made fit to be shown; none if it says nothing.
    fn from_field(value: &JsonValue) -> Option<Self> {
        let text: String = value
            .get("text")?
            .as_str()?
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let text = text.trim().to_owned();
        let emoji = value
            .get("emoji")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|e| is_one_emoji(e))
            .unwrap_or_default()
            .to_owned();
        (text.len() <= MAX_TEXT && !(text.is_empty() && emoji.is_empty()))
            .then_some(Self { emoji, text })
    }
}

/// Whether `emoji` is one emoji: one grapheme, no letters, not too long.
fn is_one_emoji(emoji: &str) -> bool {
    !emoji.is_empty()
        && emoji.len() <= MAX_EMOJI
        && emoji.graphemes(true).count() == 1
        && !emoji.chars().any(char::is_alphabetic)
        && !emoji.is_ascii()
}

/// A status in someone's profile as the SDK keeps it from sync, if the server sends
/// profiles along; `Some(None)` where it does and they have none.
async fn kept_of(client: &Client, user: &UserId) -> Option<Option<Status>> {
    let profile = client.state_store().get_global_profile(user).await.ok()??;
    Some(
        profile
            .get(STATUS_FIELD)
            .or_else(|| profile.get(STABLE_STATUS_FIELD))
            .and_then(Status::from_field),
    )
}

impl App {
    /// Someone's status (the user's own too), or none. Asked of the server; where it cannot
    /// be reached, as sync last brought it. (Not the other way round: a field taken away
    /// while the app was closed stays in what the SDK keeps, since a new sync connection
    /// sends only the fields that are set. Seen 19 November.)
    pub async fn status_of(&self, user_id: &str) -> Result<Option<Status>> {
        let user: OwnedUserId = <&UserId>::try_from(user_id)?.to_owned();
        match self.asked_status(&user).await {
            Ok(status) => Ok(status),
            Err(e) => match kept_of(&self.client, &user).await {
                Some(kept) => Ok(kept),
                None => Err(e),
            },
        }
    }

    async fn asked_status(&self, user: &UserId) -> Result<Option<Status>> {
        for field in [STATUS_FIELD, STABLE_STATUS_FIELD] {
            match self
                .client
                .account()
                .fetch_profile_field_of(user.to_owned(), ProfileFieldName::from(field))
                .await
            {
                Ok(Some(value)) => {
                    if let Some(status) = Status::from_field(&value.value()) {
                        return Ok(Some(status));
                    }
                }
                Ok(None) => {}
                Err(e)
                    if matches!(
                        e.client_api_error_kind(),
                        Some(ErrorKind::NotFound | ErrorKind::Forbidden)
                    ) => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(None)
    }

    /// Sets the user's own status, or with `None` takes it away. Its emoji is one emoji or
    /// none; its words fit on a line.
    pub async fn set_status(&self, status: Option<Status>) -> Result<()> {
        let account = self.client.account();
        let Some(status) = status else {
            account
                .delete_profile_field(ProfileFieldName::from(STATUS_FIELD))
                .await?;
            return Ok(());
        };
        let text = status.text.trim();
        let emoji = status.emoji.trim();
        if text.len() > MAX_TEXT || (!emoji.is_empty() && !is_one_emoji(emoji)) {
            return Err(Error::StatusShape);
        }
        let value = ProfileFieldValue::new(STATUS_FIELD, json!({ "text": text, "emoji": emoji }))?;
        account.set_profile_field(value).await?;
        Ok(())
    }

    /// Calls `on_change` with the Matrix IDs of those whose profile (and so perhaps their
    /// status) changed, as sync brings it: for the screens that show a status to ask again.
    /// Where the server sends no profiles along, nothing comes.
    pub fn subscribe_profile_changes(&self, on_change: Callback<Vec<String>>) -> Subscription {
        let mut changes = self.client.subscribe_to_global_profile_updates();
        Subscription::spawn(async move {
            loop {
                match changes.recv().await {
                    Ok(users) => on_change(users.iter().map(ToString::to_string).collect()),
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => break,
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_is_read_as_it_may_be_shown() {
        let fine = Status::from_field(&json!({"text": "On holiday", "emoji": "🌴"})).unwrap();
        assert_eq!(
            (fine.emoji.as_str(), fine.text.as_str()),
            ("🌴", "On holiday")
        );
        // One emoji of several code points is one.
        assert_eq!(
            Status::from_field(&json!({"text": "x", "emoji": "🧑‍🚒"}))
                .unwrap()
                .emoji,
            "🧑‍🚒"
        );
        // Letters, two emoji, or nothing: the words without it.
        for emoji in ["Bill", "🌴🌴", "", "é"] {
            let status = Status::from_field(&json!({"text": "away", "emoji": emoji})).unwrap();
            assert_eq!(status.emoji, "", "{emoji}");
        }
        // A line, without what would break it.
        assert_eq!(
            Status::from_field(&json!({"text": " a\nb\t", "emoji": "🏃"}))
                .unwrap()
                .text,
            "a b"
        );
        assert_eq!(Status::from_field(&json!({"text": "", "emoji": "x"})), None);
        assert_eq!(
            Status::from_field(&json!({"text": "a".repeat(300), "emoji": "🏃"})),
            None
        );
        assert_eq!(Status::from_field(&json!({"emoji": "🏃"})), None);
    }
}
