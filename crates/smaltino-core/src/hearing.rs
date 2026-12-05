//! What the user wants to hear of across the whole account, as Element X and Element Web
//! let it be set: every message or only mentions and keywords, apart for conversations of
//! two and for groups; messages to everyone in a room ("@room"); invitations; and words of
//! their own. It is kept on the server as push rules, so it holds on every device and in
//! every app, and a room's own choice (`tending.rs`) goes before it.

use std::time::Duration;

use matrix_sdk::{
    notification_settings::{IsEncrypted, NotificationSettings, RoomNotificationMode},
    ruma::push::{
        Action, PredefinedOverrideRuleId, PredefinedUnderrideRuleId, RuleKind, SoundTweakValue,
        Tweak,
    },
    sleep::sleep,
};
use serde::Serialize;

use crate::{App, Callback, Notifying, Result, Subscription};

/// How long, and how often, a change is looked for in what the device holds.
const KNOWN_CHECKS: u32 = 50;
const KNOWN_CHECK_INTERVAL: Duration = Duration::from_millis(100);

/// What is heard of once `done` holds of it: a change shows in what the device holds at
/// once, but a sync answer under way can bring the server's older rules back for a moment
/// (seen in the checks, under load), and the next one the new. Not waited for long.
async fn settled(settings: &NotificationSettings, done: impl Fn(&Hearing) -> bool) -> Hearing {
    for _ in 0..KNOWN_CHECKS {
        let now = heard(settings).await;
        if done(&now) {
            return now;
        }
        sleep(KNOWN_CHECK_INTERVAL).await;
    }
    heard(settings).await
}

/// What the user hears of across the account, as it stands now.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Hearing {
    /// In conversations of two: every message, or only mentions and keywords.
    pub one_to_one: Notifying,
    /// In larger rooms.
    pub groups: Notifying,
    /// Messages to everyone in a room ("@room").
    pub room_mentions: bool,
    /// Invitations to rooms.
    pub invitations: bool,
    /// Words that are heard of wherever they are said, as a mention is.
    pub keywords: Vec<String>,
}

/// Whether a rule the server keeps for everyone is on; on where the server has no such rule.
async fn rule_on(settings: &NotificationSettings, rule: PredefinedOverrideRuleId) -> bool {
    settings
        .is_push_rule_enabled(RuleKind::Override, rule.as_str())
        .await
        .unwrap_or(true)
}

/// What `settings` say is heard of.
async fn heard(settings: &NotificationSettings) -> Hearing {
    // For encrypted rooms, which are most; the choice is made for both kinds at once.
    let default = async |one_to_one: bool| match settings
        .get_default_room_notification_mode(IsEncrypted::Yes, one_to_one.into())
        .await
    {
        RoomNotificationMode::AllMessages => Notifying::All,
        _ => Notifying::Mentions,
    };
    Hearing {
        one_to_one: default(true).await,
        groups: default(false).await,
        room_mentions: rule_on(settings, PredefinedOverrideRuleId::IsRoomMention).await,
        invitations: rule_on(settings, PredefinedOverrideRuleId::InviteForMe).await,
        keywords: settings.enabled_keywords().await.into_iter().collect(),
    }
}

impl App {
    /// The account's notification settings: one for as long as the app runs, which follows
    /// what sync brings and what is changed here. New ones would read the rules sync brought
    /// last, which do not hold a change made a moment ago.
    pub(crate) async fn notification_settings(&self) -> &NotificationSettings {
        self.notification_settings
            .get_or_init(|| self.client.notification_settings())
            .await
    }

    /// What the user hears of across the account.
    pub async fn hearing(&self) -> Result<Hearing> {
        Ok(heard(self.notification_settings().await).await)
    }

    /// Calls `on_update` with what the user hears of across the account, now and whenever
    /// that changes: from here or from another device, and when this device's first sync
    /// brings what the account holds (a device that has just signed in knows nothing of it
    /// until then, and a screen that asked once showed what it comes with).
    pub async fn subscribe_hearing(&self, on_update: Callback<Hearing>) -> Subscription {
        let settings = self.notification_settings().await.clone();
        let mut changes = settings.subscribe_to_changes();
        on_update(heard(&settings).await);
        Subscription::spawn(async move {
            // (Missed changes are as good as one: what holds now is read either way.)
            while !matches!(
                changes.recv().await,
                Err(tokio::sync::broadcast::error::RecvError::Closed)
            ) {
                on_update(heard(&settings).await);
            }
        })
    }

    /// Chooses what is heard of in conversations of two (`one_to_one`) or in groups, unless
    /// a room has a choice of its own: every message, or only mentions and keywords (nothing
    /// at all is a choice for a room, not for all of them: it is taken as mentions here).
    pub async fn set_default_hearing(&self, one_to_one: bool, how: Notifying) -> Result<Hearing> {
        let settings = self.notification_settings().await;
        let mode = match how {
            Notifying::All => RoomNotificationMode::AllMessages,
            Notifying::Mentions | Notifying::Mute => RoomNotificationMode::MentionsAndKeywordsOnly,
        };
        // The rule for messages of each kind of room, encrypted or not, as the SDK's own
        // `set_default_room_notification_mode` sets them: every message heard with a sound,
        // or nothing but what a mention or keyword brings. (That call also changes the rule
        // for polls, still unstable (MSC3930), which Synapse refuses where it does not keep
        // it; and whether the first change took could then not be told, as sync can bring
        // the server's older rules back in between. So the polls' rule is set apart, and a
        // refusal there let pass.)
        let actions = match mode {
            RoomNotificationMode::AllMessages => vec![
                Action::Notify,
                Action::SetTweak(Tweak::Sound(SoundTweakValue::Default)),
            ],
            _ => Vec::new(),
        };
        let rooms = if one_to_one {
            [
                PredefinedUnderrideRuleId::EncryptedRoomOneToOne,
                PredefinedUnderrideRuleId::RoomOneToOne,
            ]
        } else {
            [
                PredefinedUnderrideRuleId::Encrypted,
                PredefinedUnderrideRuleId::Message,
            ]
        };
        for rule in rooms {
            settings
                .set_underride_push_rule_actions(rule, actions.clone())
                .await?;
        }
        if let Err(e) = settings
            .set_underride_push_rule_actions(
                PredefinedUnderrideRuleId::from(if one_to_one {
                    ".org.matrix.msc3930.rule.poll_start_one_to_one"
                } else {
                    ".org.matrix.msc3930.rule.poll_start"
                }),
                actions,
            )
            .await
        {
            tracing::debug!("the rule for polls was not changed: {e}");
        }
        let wanted = match mode {
            RoomNotificationMode::AllMessages => Notifying::All,
            _ => Notifying::Mentions,
        };
        Ok(settled(settings, |now| {
            (if one_to_one {
                now.one_to_one
            } else {
                now.groups
            }) == wanted
        })
        .await)
    }

    /// Whether messages to everyone in a room ("@room") are heard of.
    pub async fn set_room_mentions_heard(&self, on: bool) -> Result<Hearing> {
        let settings = self.notification_settings().await;
        settings
            .set_push_rule_enabled(
                RuleKind::Override,
                PredefinedOverrideRuleId::IsRoomMention.as_str(),
                on,
            )
            .await?;
        // The older rule for the same, which servers and older apps still keep.
        #[allow(deprecated)]
        let older = PredefinedOverrideRuleId::RoomNotif;
        if let Err(e) = settings
            .set_push_rule_enabled(RuleKind::Override, older.as_str(), on)
            .await
        {
            tracing::debug!("the older @room rule was not changed: {e}");
        }
        Ok(settled(settings, |now| now.room_mentions == on).await)
    }

    /// Whether invitations are heard of.
    pub async fn set_invitations_heard(&self, on: bool) -> Result<Hearing> {
        let settings = self.notification_settings().await;
        settings
            .set_push_rule_enabled(
                RuleKind::Override,
                PredefinedOverrideRuleId::InviteForMe.as_str(),
                on,
            )
            .await?;
        Ok(settled(settings, |now| now.invitations == on).await)
    }

    /// Adds a word that is heard of wherever it is said; one already there, or nothing but
    /// spaces, changes nothing.
    pub async fn add_keyword(&self, keyword: &str) -> Result<Hearing> {
        let keyword = keyword.trim();
        let settings = self.notification_settings().await;
        if !keyword.is_empty() && !settings.enabled_keywords().await.contains(keyword) {
            settings.add_keyword(keyword.to_owned()).await?;
        }
        Ok(settled(settings, |now| {
            keyword.is_empty() || now.keywords.iter().any(|kept| kept == keyword)
        })
        .await)
    }

    /// Takes a word out of those that are heard of.
    pub async fn remove_keyword(&self, keyword: &str) -> Result<Hearing> {
        let settings = self.notification_settings().await;
        settings.remove_keyword(keyword).await?;
        Ok(settled(settings, |now| {
            !now.keywords.iter().any(|kept| kept == keyword)
        })
        .await)
    }
}
