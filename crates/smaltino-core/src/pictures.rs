//! Hiding pictures from strangers, as Element X lets one (MSC4278, kept with the account so
//! that every device and Element hold to it): whether pictures and videos in conversations
//! show by themselves (always, in private rooms only, or never: then each shows when asked),
//! and whether invitations show the pictures of the room and of who invited. Nothing chosen
//! is in private rooms only (see `rules_of`); the apps then offer the choice, by a picture
//! that waits, until it is made (`PictureRules::media_chosen`).
//!
//! Matrix 1.20 made the proposal stable as `m.media_preview_config`. The SDK reads that
//! first and the proposal's `io.element.msc4278.media_preview_config` after it, but writes
//! only the latter; a choice made here is written under both names, with the same content,
//! so that clients of either age read the same (`store`). (The account's one config, not
//! one per room.)

use std::time::Duration;

use futures_util::StreamExt;
use matrix_sdk::{
    ruma::events::media_preview_config::{
        InviteAvatars, MediaPreviewConfigEventContent, MediaPreviews,
        UnstableMediaPreviewConfigEventContent,
    },
    sleep::sleep,
};
use serde::{Deserialize, Serialize};

use crate::{App, Callback, Result, Subscription};

/// When pictures and videos in conversations show by themselves.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShowMedia {
    Always,
    /// Only in rooms not anyone may join.
    PrivateRooms,
    /// Never: each shows when asked.
    Never,
}

/// How the user wants pictures, as the account keeps it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct PictureRules {
    pub media: ShowMedia,
    /// Whether invitations show the pictures of the room and of who invited.
    pub invite_pictures: bool,
    /// Whether the account keeps a choice of when pictures and videos show (made by any
    /// client, under either name of the config). Until there is one, the apps offer it, by
    /// the latest picture or video that waits to be asked for.
    pub media_chosen: bool,
}

/// How long, and how often, a change is looked for in what the device holds.
const KNOWN_CHECKS: u32 = 50;
const KNOWN_CHECK_INTERVAL: Duration = Duration::from_millis(100);

fn rules_of(content: Option<&MediaPreviewConfigEventContent>) -> PictureRules {
    PictureRules {
        media: match content.and_then(|c| c.media_previews.as_ref()) {
            Some(MediaPreviews::Off) => ShowMedia::Never,
            Some(MediaPreviews::On) => ShowMedia::Always,
            // Nothing kept (or something this does not know): in private rooms only, not
            // everywhere as the proposal has it. A stranger's picture in a room anyone may
            // join shows when asked: what both app stores ask of an app where anyone can
            // write (a filter for what may offend). A choice made is kept with the account,
            // where Element reads it too.
            _ => ShowMedia::PrivateRooms,
        },
        invite_pictures: !matches!(
            content.and_then(|c| c.invite_avatars.as_ref()),
            Some(InviteAvatars::Off)
        ),
        // (What invitations show alone is no choice about pictures in conversations.)
        media_chosen: content.is_some_and(|c| c.media_previews.is_some()),
    }
}

impl App {
    /// How the user wants pictures, as this device holds it.
    pub async fn picture_rules(&self) -> Result<PictureRules> {
        let content = self
            .client
            .account()
            .get_media_preview_config_event_content()
            .await?;
        Ok(rules_of(content.as_ref()))
    }

    /// When pictures and videos in conversations show by themselves, for every device.
    pub async fn set_media_shown(&self, media: ShowMedia) -> Result<PictureRules> {
        let policy = match media {
            ShowMedia::Always => MediaPreviews::On,
            ShowMedia::PrivateRooms => MediaPreviews::Private,
            ShowMedia::Never => MediaPreviews::Off,
        };
        self.store(|config| config.media_previews = Some(policy))
            .await?;
        self.settled(|rules| rules.media_chosen && rules.media == media)
            .await
    }

    /// Whether invitations show the pictures of the room and of who invited, for every
    /// device.
    pub async fn set_invite_pictures(&self, shown: bool) -> Result<PictureRules> {
        let policy = if shown {
            InviteAvatars::On
        } else {
            InviteAvatars::Off
        };
        self.store(|config| config.invite_avatars = Some(policy))
            .await?;
        self.settled(|rules| rules.invite_pictures == shown).await
    }

    /// Changes the account's config as `change` does, the rest of it as the server has it
    /// (stable name first, as the SDK reads it), and writes it under both names: Matrix
    /// 1.20's first, which this and newer clients read first, then the proposal's, which
    /// older ones read.
    async fn store(&self, change: impl FnOnce(&mut MediaPreviewConfigEventContent)) -> Result<()> {
        let _turn = self.setting.lock().await;
        let account = self.client.account();
        let mut config = account
            .fetch_media_preview_config_event_content()
            .await?
            .unwrap_or_default();
        change(&mut config);
        account.set_account_data(config.clone()).await?;
        account
            .set_account_data(UnstableMediaPreviewConfigEventContent::from(config))
            .await?;
        Ok(())
    }

    /// The rules once `done` holds of them: what was set shows in what the device holds
    /// once sync brings it back, a moment later. Not waited for long.
    async fn settled(&self, done: impl Fn(&PictureRules) -> bool) -> Result<PictureRules> {
        for _ in 0..KNOWN_CHECKS {
            let now = self.picture_rules().await?;
            if done(&now) {
                return Ok(now);
            }
            sleep(KNOWN_CHECK_INTERVAL).await;
        }
        self.picture_rules().await
    }

    /// Calls `on_update` with how the user wants pictures, now and whenever that changes
    /// (from any device).
    pub async fn subscribe_picture_rules(
        &self,
        on_update: Callback<PictureRules>,
    ) -> Result<Subscription> {
        let (now, changes) = self.client.account().observe_media_preview_config().await?;
        on_update(rules_of(now.as_ref()));
        Ok(Subscription::spawn(async move {
            let mut changes = std::pin::pin!(changes);
            while let Some(content) = changes.next().await {
                on_update(rules_of(Some(&content)));
            }
        }))
    }
}
