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
//!
//! A field the server said someone does not have ("not found") is not asked for again
//! ([`Unset`]): the screens that show a status ask every minute, and the server answered
//! each time with a 404, for each of the two names (seen in the production server's
//! logs, December 2026). Asked again once sync says their profile changed, unless it
//! brings it without a status; where the server does not send their profile along, which
//! would say so, after a while.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

// (ruma's `Instant`: a browser has no clock of the kind the standard library asks.)
use matrix_sdk::{
    Client,
    ruma::{
        OwnedUserId, UserId,
        api::error::ErrorKind,
        profile::{ProfileFieldName, ProfileFieldValue},
        time::Instant,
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
pub(crate) fn is_one_emoji(emoji: &str) -> bool {
    !emoji.is_empty()
        && emoji.len() <= MAX_EMOJI
        && emoji.graphemes(true).count() == 1
        && !emoji.chars().any(char::is_alphabetic)
        && !emoji.is_ascii()
}

/// How long a field that someone does not have is not asked for again, where the server
/// does not send their profile along with sync, which would say when it changed: the
/// screens that show a status ask every minute.
const UNSET_FOR: Duration = Duration::from_mins(10);

/// The status fields that the server said someone does not have, by whom and which name,
/// and since when: not asked for again until sync says that their profile changed (or the
/// user changes their own here), or, where the server does not send their profile along
/// with sync, for [`UNSET_FOR`]. And whose status is being asked for: one at a time for
/// each person, so that screens that ask at once (a conversation and the person's page
/// opened together) ask the server once.
#[derive(Debug, Default)]
pub(crate) struct Unset {
    fields: Mutex<HashMap<(OwnedUserId, &'static str), Instant>>,
    asking: Mutex<HashMap<OwnedUserId, Arc<tokio::sync::Mutex<()>>>>,
}

impl Unset {
    /// Keeps up with what sync says of profiles that changed, for as long as the
    /// subscription is kept. A profile that sync brings without a status leaves the fields
    /// not there: that is what it says (and sync brings every profile again after each
    /// start of the app, in the middle of the first asks).
    pub(crate) fn watch(client: &Client) -> (Arc<Self>, Subscription) {
        let unset = Arc::new(Self::default());
        let mut changes = client.subscribe_to_global_profile_updates();
        let watching = unset.clone();
        let client = client.clone();
        let task = Subscription::spawn(async move {
            loop {
                match changes.recv().await {
                    Ok(users) => {
                        for user in &users {
                            if kept_of(&client, user).await != Some(None) {
                                watching.forget(user);
                            }
                        }
                    }
                    // Some went by unheard: any of them may have changed.
                    Err(RecvError::Lagged(_)) => watching.lock().clear(),
                    Err(RecvError::Closed) => break,
                }
            }
        });
        (unset, task)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<(OwnedUserId, &'static str), Instant>> {
        self.fields.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Held while `user`'s status is asked for.
    async fn asking(&self, user: &UserId) -> tokio::sync::OwnedMutexGuard<()> {
        let one = self
            .asking
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(user.to_owned())
            .or_default()
            .clone();
        one.lock_owned().await
    }

    /// Whether `field` of `user` is known not to be there, `now`; `told`: whether sync
    /// would say when their profile changed.
    fn holds(&self, user: &UserId, field: &'static str, told: bool, now: Instant) -> bool {
        let mut unset = self.lock();
        let key = (user.to_owned(), field);
        match unset.get(&key) {
            Some(&since) if told || now.saturating_duration_since(since) < UNSET_FOR => true,
            Some(_) => {
                unset.remove(&key);
                false
            }
            None => false,
        }
    }

    fn note(&self, user: &UserId, field: &'static str, now: Instant) {
        self.lock().insert((user.to_owned(), field), now);
    }

    /// Asks for `user`'s fields again from now on: their profile changed.
    fn forget(&self, user: &UserId) {
        self.lock().retain(|(whose, _), _| whose != user);
    }
}

/// Whether the server sends `user`'s profile along with sync (MSC4262), and so says when
/// it changes.
async fn told_of(client: &Client, user: &UserId) -> bool {
    matches!(
        client.state_store().get_global_profile(user).await,
        Ok(Some(_))
    )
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
        let _one_at_a_time = self.statuses_unset.asking(user).await;
        let told = told_of(&self.client, user).await;
        for field in [STATUS_FIELD, STABLE_STATUS_FIELD] {
            // (Said not to be there, and not changed since as far as is known.)
            if self.statuses_unset.holds(user, field, told, Instant::now()) {
                continue;
            }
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
                Err(e) if matches!(e.client_api_error_kind(), Some(ErrorKind::NotFound)) => {
                    self.statuses_unset.note(user, field, Instant::now());
                }
                Err(e) if matches!(e.client_api_error_kind(), Some(ErrorKind::Forbidden)) => {}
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
        // (Its own fields are asked for anew after this.)
        if let Some(own) = self.client.user_id() {
            self.statuses_unset.forget(own);
        }
        Ok(())
    }

    /// For the tests: asks again for every status field that was not there, as once the
    /// while is over where the server does not say when a profile changed.
    #[doc(hidden)]
    pub fn ask_statuses_again(&self) {
        self.statuses_unset.lock().clear();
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
    fn a_field_that_is_not_there_is_not_asked_for_again_until_its_profile_changes() {
        let unset = Unset::default();
        let (ann, bob) = (
            <&UserId>::try_from("@ann:example.org").unwrap(),
            <&UserId>::try_from("@bob:example.org").unwrap(),
        );
        let now = Instant::now();
        assert!(!unset.holds(ann, STATUS_FIELD, true, now));
        unset.note(ann, STATUS_FIELD, now);
        unset.note(bob, STATUS_FIELD, now);
        assert!(unset.holds(ann, STATUS_FIELD, true, now));
        assert!(!unset.holds(ann, STABLE_STATUS_FIELD, true, now));
        // Where sync tells of changes, until one is told; elsewhere for a while.
        let later = now + UNSET_FOR + Duration::from_secs(1);
        assert!(unset.holds(ann, STATUS_FIELD, true, later));
        assert!(unset.holds(ann, STATUS_FIELD, false, now + UNSET_FOR / 2));
        assert!(!unset.holds(ann, STATUS_FIELD, false, later));
        // (Asked again then, and not there again.)
        assert!(!unset.holds(ann, STATUS_FIELD, true, later));
        unset.note(ann, STATUS_FIELD, later);
        unset.forget(ann);
        assert!(!unset.holds(ann, STATUS_FIELD, true, later));
        assert!(unset.holds(bob, STATUS_FIELD, true, later));
    }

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
