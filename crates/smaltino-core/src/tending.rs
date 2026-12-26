//! How the user keeps a room for themselves: among the favourites, marked as unread, and
//! how much of it they want to hear. None of it is seen by anyone else in the room.

use std::time::Duration;

use matrix_sdk::{
    NotificationSettingsError, Room, RoomState,
    notification_settings::RoomNotificationMode,
    ruma::{
        OwnedEventId, RoomId,
        api::client::push::get_pushrules_all,
        events::{
            push_rules::PushRulesEventContent, receipt::ReceiptThread,
            room::message::RoomMessageEventContent,
        },
        push::{Action, PushCondition, RuleKind},
    },
    timeout::timeout,
};
use matrix_sdk_ui::timeline::RoomExt;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;

use crate::{App, Error, Result, marks};

/// How long the notification settings are waited for when a room's are asked.
const MODE_WAIT: Duration = Duration::from_secs(5);

/// How long a choice of how much to hear is waited for to come back with sync, once the
/// server has it. It comes within a second as a rule, and within a few on a server under load.
const CHOICE_WAIT: Duration = Duration::from_secs(15);

/// How long unmuting waits for the account's rules to come again after a step it took on
/// rules that were behind the server's (`App::unmute_room`).
const RULES_WAIT: Duration = Duration::from_secs(5);

/// Keep the menus in step with the SDK's choice of default. Pending invitations
/// count here, whereas the number shown in the people list counts only joins.
pub(crate) fn group_notifications(room: &Room) -> bool {
    room.active_members_count() > 2
}

/// How much of a room the user is told about.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Notifying {
    /// Every message.
    All,
    /// Only what names the user, or holds one of their keywords.
    Mentions,
    /// Nothing.
    Mute,
}

impl From<RoomNotificationMode> for Notifying {
    fn from(mode: RoomNotificationMode) -> Self {
        match mode {
            RoomNotificationMode::AllMessages => Self::All,
            RoomNotificationMode::MentionsAndKeywordsOnly => Self::Mentions,
            RoomNotificationMode::Mute => Self::Mute,
        }
    }
}

#[derive(Clone, Copy)]
struct RoomNotifications {
    default: Notifying,
    choice: Option<Notifying>,
}

impl RoomNotifications {
    fn effective(self) -> Notifying {
        self.choice.unwrap_or(self.default)
    }
}

#[derive(Clone, Copy)]
enum Restore {
    Default,
    Unmute,
}

impl Restore {
    fn done(self, modes: RoomNotifications) -> bool {
        match self {
            Self::Default => modes.choice.is_none(),
            Self::Unmute => modes.effective() != Notifying::Mute,
        }
    }
}

/// How the user keeps one room, as it stands now.
/// `default_notifying` is the account setting for this kind of room.
/// `room_notifying` is the room's own choice, even when equal to the default.
/// With no such choice, `notifying` follows the default. All three are absent
/// until this device knows the account's rules.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
// (Each stands for something the user chooses for the room, apart from the others.)
#[allow(clippy::struct_excessive_bools)]
pub struct Tending {
    pub favourite: bool,
    /// Whether the room is put aside as of low priority.
    pub low_priority: bool,
    /// Whether the user has marked the room as unread, to come back to it.
    pub marked_unread: bool,
    /// What the user chose for this room, or what their general settings give it. `None` while
    /// this device does not know: before sync has brought the account's rules for what is
    /// heard of (until then the SDK reads those a server gives every new account, which hear
    /// of every message: a room muted elsewhere would be said to be heard of in full), or when
    /// the SDK did not answer in time. The rules' coming is told by `subscribe_hearing`: ask
    /// again then.
    pub notifying: Option<Notifying>,
    /// Whether the user may delete what others wrote here, as those who keep order may.
    pub may_delete_others: bool,
    pub default_notifying: Option<Notifying>,
    pub room_notifying: Option<Notifying>,
}

impl App {
    /// How the user keeps a room: asked when the choices are shown.
    pub async fn tending(&self, room_id: &str) -> Result<Tending> {
        let room = self.room(room_id)?;
        let modes = self.room_notifications(&room).await;
        let power_levels = room.power_levels_or_default().await;
        Ok(Tending {
            favourite: room.is_favourite(),
            low_priority: room.is_low_priority(),
            marked_unread: room.is_marked_unread(),
            notifying: modes.map(RoomNotifications::effective),
            may_delete_others: power_levels.user_can_redact_event_of_other(room.own_user_id()),
            default_notifying: modes.map(|m| m.default),
            room_notifying: modes.and_then(|m| m.choice),
        })
    }

    /// How much is heard of `room`, as the account's rules on this device have it: what the
    /// user chose for the room, or without a choice what their general settings give a room
    /// of its kind. `None` while this device does not know (`Tending::notifying`).
    async fn room_notifications(&self, room: &Room) -> Option<RoomNotifications> {
        let known = async {
            // Only rules that sync brought say anything: until it has, the SDK goes by those
            // a server gives every new account, and so does one that cannot read them.
            let brought = self
                .client
                .account()
                .account_data::<PushRulesEventContent>()
                .await;
            if !matches!(&brought, Ok(Some(rules)) if rules.deserialize().is_ok()) {
                return None;
            }
            // Read both from the rules sync has brought. A choice remains explicit
            // even if it happens to be the same as the current default.
            let settings = self.client.notification_settings().await;
            let choice = if room.state() == RoomState::Joined {
                settings
                    .get_user_defined_room_notification_mode(room.room_id())
                    .await
                    .map(Notifying::from)
            } else {
                None
            };
            let encrypted = room.encryption_state().is_encrypted();
            let one_to_one = !group_notifications(room);
            let default = settings
                .get_default_room_notification_mode(encrypted.into(), one_to_one.into())
                .await
                .into();
            Some(RoomNotifications { default, choice })
        };
        // Not waited for long: the settings are asked of the SDK, which on a slow day keeps
        // them to itself, and the rest of the answer is at hand.
        timeout(known, MODE_WAIT).await.unwrap_or_else(|_| {
            tracing::warn!(
                room = %room.room_id(),
                "the notification settings did not answer in time"
            );
            None
        })
    }

    /// Whether the user may delete what others wrote in a room. Cheap to ask, and asked
    /// again as the conversation moves: the room's rules come with sync, in their own
    /// time, and until they have nobody is taken for someone who keeps order.
    pub async fn may_delete_others(&self, room_id: &str) -> Result<bool> {
        let room = self.room(room_id)?;
        Ok(room
            .power_levels_or_default()
            .await
            .user_can_redact_event_of_other(room.own_user_id()))
    }

    /// Puts a room among the favourites, which stand first in the list, or takes it out.
    /// A favourite is no longer of low priority.
    pub async fn set_favourite(&self, room_id: &str, favourite: bool) -> Result<()> {
        self.room(room_id)?
            .set_is_favourite(favourite, None)
            .await?;
        Ok(())
    }

    /// Puts a room aside as of low priority, last in the list, or takes it back. A room of
    /// low priority is no longer a favourite.
    pub async fn set_low_priority(&self, room_id: &str, low: bool) -> Result<()> {
        self.room(room_id)?.set_is_low_priority(low, None).await?;
        Ok(())
    }

    /// Marks a room as unread, to come back to; or as read, which also tells the server
    /// that everything in it has been read. Marked as unread, it stays so until its
    /// conversation is opened (again) or it is marked as read, whatever a conversation of it
    /// that is open now still says is read (`marks.rs`).
    pub async fn mark_room_unread(&self, room_id: &str, unread: bool) -> Result<()> {
        let room = self.room(room_id)?;
        if unread {
            marks::set(&room);
        } else {
            marks::gone(&room);
        }
        if let Err(e) = room.set_unread_flag(unread).await {
            marks::gone(&room);
            return Err(e.into());
        }
        if !unread {
            let timeline = room.timeline().await?;
            let receipt = self.presenting.chosen.read_receipt(&self.client).await;
            timeline.mark_as_read(receipt).await?;
        }
        Ok(())
    }

    /// Marks the room read through the message shown on a notification.
    pub async fn mark_notification_read(&self, room_id: &str, event_id: &str) -> Result<()> {
        let room = self.room(room_id)?;
        self.mark_read_through(&room, event_id.try_into()?, &[])
            .await
    }

    /// Sends words to a room without its conversation open (an answer typed into a
    /// notification), written as in the box, and waits until the server has them; then the
    /// room is read up to there. A room the user is no longer in (put out of it meanwhile) is
    /// refused as such, `Error::NotInRoom`, which the apps tell as "you may not write in this
    /// conversation" (`NotSent::of_message`). So is one where somebody's changed identity holds
    /// back what is sent (`Error::IdentityChanged`, `held.rs`): the server is asked for that
    /// first, as this can be the first the app does after a long time.
    pub async fn answer(&self, room_id: &str, text: &str) -> Result<()> {
        let room = self.room(room_id)?;
        crate::several::joined(&room)?;
        self.parental.check_room(&room)?;
        crate::held::ask_and_refuse_where_held(&room).await?;
        let emoticons = crate::timeline::emoticons_for(text, &room).await;
        let people = crate::timeline::nameable_for(text, &room).await;
        let content = crate::timeline::compose(text.trim(), &[], &emoticons, &people)?;
        // These receipts necessarily precede an event we have not sent yet, even if
        // the reply is accepted before sync shows where it sits in the room.
        let read = room.read_receipts();
        let before: Vec<_> = read
            .pending
            .iter()
            .cloned()
            .chain(read.latest_active.map(|r| r.event_id))
            .collect();
        let sent = match room.send(RoomMessageEventContent::from(content)).await {
            Ok(sent) => sent,
            Err(e) => return Err(crate::held::told(&room, e).await),
        };
        self.mark_read_through(&room, sent.response.event_id, &before)
            .await
    }

    /// Marks just this event read if that can advance the room's read position.
    async fn mark_read_through(
        &self,
        room: &Room,
        event: OwnedEventId,
        before: &[OwnedEventId],
    ) -> Result<()> {
        marks::gone(room);
        let read = room.read_receipts();
        let known_before = |id: &OwnedEventId| id == &event || before.contains(id);
        // An unmatched receipt arriving during the action might already be further.
        // For a known active receipt the in-memory tail gives the order, newest first.
        let can_advance = if read.pending.iter().any(|id| !known_before(id)) {
            false
        } else if let Some(active) = read.latest_active.filter(|r| !known_before(&r.event_id)) {
            let (cache, _handles) = crate::rooms::event_cache(room)
                .await
                .map_err(matrix_sdk::Error::from)?;
            cache
                .rfind_map_event_in_memory_by(|item| {
                    let id = item.event_id()?;
                    if id == event {
                        Some(true)
                    } else if id == active.event_id {
                        Some(false)
                    } else {
                        None
                    }
                })
                .await
                .map_err(matrix_sdk::Error::from)?
                .unwrap_or(false)
        } else {
            true
        };
        if can_advance {
            let receipt = self.presenting.chosen.read_receipt(&self.client).await;
            room.send_single_receipt(receipt, ReceiptThread::Unthreaded, event)
                .await?;
        } else {
            room.set_unread_flag(false).await?;
        }
        Ok(())
    }

    /// Chooses how much of a room the user is told about. Done once this device has the
    /// choice back from the server: until then the SDK still goes by the old one, and so do
    /// `tending` and the notifications this device lets through. If it has not come back in
    /// time, that is the answer (`Error::ChoiceNotBack`), though the server has it; it shows
    /// once sync brings it, as `subscribe_hearing` tells.
    pub async fn set_notifying(&self, room_id: &str, how: Notifying) -> Result<()> {
        let room = self.room(room_id)?;
        let mode = match how {
            Notifying::All => RoomNotificationMode::AllMessages,
            Notifying::Mentions => RoomNotificationMode::MentionsAndKeywordsOnly,
            Notifying::Mute => RoomNotificationMode::Mute,
        };
        // (Listened to before the change is asked for, so that the rules that bring it back
        // cannot come by unheard.)
        // One change at a time, each until it is back (see `unmute_room`).
        let _turn = self.hearing_changes.lock().await;
        let mut brought = self.notification_settings().await.subscribe_to_changes();
        self.client
            .notification_settings()
            .await
            .set_room_notification_mode(room.room_id(), mode)
            .await?;
        // The SDK reads the choice back from the account's rules as sync brings them, a moment
        // later: each time they come, they are looked at again. (Rules that sync had on their
        // way before the change can come first, without it.)
        let back = timeout(
            async {
                while room.user_defined_notification_mode().await != Some(mode) {
                    if let Err(RecvError::Closed) = brought.recv().await {
                        return false;
                    }
                }
                true
            },
            CHOICE_WAIT,
        )
        .await;
        if matches!(back, Ok(true)) {
            Ok(())
        } else {
            Err(Error::ChoiceNotBack)
        }
    }

    /// Removes this room's own choice, including one equal to the current default.
    /// Returns what the room inherits once sync has brought the change.
    pub async fn reset_notifying(&self, room_id: &str) -> Result<Notifying> {
        self.restore_notifications(room_id, Restore::Default).await
    }

    /// Hears of a muted room again, as Element X's "Unmute" does: as the user's general
    /// settings have a room of its kind, or every message where those mute it too. Returns
    /// how much is heard of it now. Done, as `set_notifying` is, once this device has it back
    /// from the server; a room that is not muted is left as it is.
    pub async fn unmute_room(&self, room_id: &str) -> Result<Notifying> {
        self.restore_notifications(room_id, Restore::Unmute).await
    }

    /// Both SDK settings and `account().push_rules()` read local storage. After a
    /// change timed out waiting for sync, that storage may still show the default.
    /// Check the same room and mute rules as the SDK, directly on the server.
    async fn server_has_room_choice(&self, room_id: &RoomId) -> Result<bool> {
        let rules = self
            .client
            .send(get_pushrules_all::v3::Request::new())
            .await?
            .global;
        Ok(rules.get(RuleKind::Room, room_id).is_some()
            || rules.override_.iter().any(|rule| {
                rule.enabled
                    && !rule.actions.iter().any(Action::should_notify)
                    && rule.conditions.iter().any(|condition| {
                        matches!(condition, PushCondition::EventMatch(data)
                            if data.key == "room_id" && data.pattern == *room_id)
                    })
            }))
    }

    async fn restore_notifications(&self, room_id: &str, action: Restore) -> Result<Notifying> {
        let room = self.room(room_id)?;
        let encrypted = room.encryption_state().is_encrypted();
        let one_to_one = !group_notifications(&room);
        // One change at a time, each until it is back: the SDK decides how to unmute from
        // the rules it has stored, and a choice still on its way is not among them. The room
        // muted from the choice under the room info's head, and Unmute pressed at once in its
        // head, put in a rule to hear every message beside the new rule that mutes it, which
        // wins (the web's test, on Synapse, 2026-12-12). After a choice that is back, the
        // stored rules have it.
        let _turn = self.hearing_changes.lock().await;
        // (Listened to before the change is asked for, as in `set_notifying`.)
        let mut brought = self.notification_settings().await.subscribe_to_changes();
        if matches!(action, Restore::Default) {
            let modes = self
                .room_notifications(&room)
                .await
                .ok_or(Error::NotificationsUnknown)?;
            if action.done(modes) {
                if !self.server_has_room_choice(room.room_id()).await? {
                    return Ok(modes.default);
                }
                // The SDK can only delete rules it has seen. If sync caught up
                // during the request, carry on with the ordinary reset below.
                self.room_notifications(&room)
                    .await
                    .and_then(|m| m.choice)
                    .ok_or(Error::NotificationsUnknown)?;
            }
        }
        let mut tries = 0;
        loop {
            let settings = self.client.notification_settings().await;
            let change = match action {
                Restore::Default => {
                    settings
                        .delete_user_defined_room_rules(room.room_id())
                        .await
                }
                Restore::Unmute => {
                    settings
                        .unmute_room(room.room_id(), encrypted.into(), one_to_one.into())
                        .await
                }
            };
            match change {
                Ok(()) => break,
                // The SDK takes away the room's own rules as the rules it has stored have
                // them, and those can be a step behind the server: muting it put its rule in
                // and then took the one for how much was heard before away, and sync can bring
                // the rules between the two. Taking that one away again fails (it is gone).
                // Looked at again once the rules come: unmuted by then, or tried again.
                Err(NotificationSettingsError::UnableToRemovePushRule) if tries < 5 => {
                    tries += 1;
                    let _ = timeout(brought.recv(), RULES_WAIT).await;
                    if let Some(modes) = self.room_notifications(&room).await
                        && action.done(modes)
                    {
                        return Ok(modes.effective());
                    }
                }
                Err(e) => return Err(e.into()),
            }
        }
        let back = timeout(
            async {
                loop {
                    if let Some(modes) = self.room_notifications(&room).await
                        && action.done(modes)
                    {
                        return Some(modes.effective());
                    }
                    if let Err(RecvError::Closed) = brought.recv().await {
                        return None;
                    }
                }
            },
            CHOICE_WAIT,
        )
        .await;
        match back {
            Ok(Some(now)) => Ok(now),
            _ => Err(Error::ChoiceNotBack),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Notifying, Restore, RoomNotifications};

    #[test]
    fn following_the_default_is_distinct_from_choosing_the_same_mode() {
        for default in [Notifying::All, Notifying::Mentions] {
            for choice in [
                None,
                Some(Notifying::All),
                Some(Notifying::Mentions),
                Some(Notifying::Mute),
            ] {
                let modes = RoomNotifications { default, choice };
                assert_eq!(modes.effective(), choice.unwrap_or(default));
                assert_eq!(Restore::Default.done(modes), choice.is_none());
                assert_eq!(Restore::Unmute.done(modes), choice != Some(Notifying::Mute));
            }
        }
    }

    #[test]
    fn a_muted_default_completes_reset_but_not_unmute() {
        let modes = RoomNotifications {
            default: Notifying::Mute,
            choice: None,
        };
        assert!(Restore::Default.done(modes));
        assert!(!Restore::Unmute.done(modes));
    }
}
