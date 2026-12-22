//! How a room is run: who may come in, who may read what was said before, the address
//! it goes by, whether it is encrypted, and who may do what in it. All of it is part of
//! the room's state, and those whom its rules let change that, change it here.

use std::time::Duration;

use matrix_sdk::timeout::timeout;
use matrix_sdk::{
    Room, RoomDisplayName,
    deserialized_responses::SyncOrStrippedState,
    ruma::{
        OwnedRoomId, RoomOrAliasId, RoomVersionId,
        events::{
            SyncStateEvent,
            room::join_rules::{AllowRule, Restricted},
            space::{child::SpaceChildEventContent, parent::SpaceParentEventContent},
        },
    },
};
use matrix_sdk::{
    ruma::{
        Int, RoomAliasId, UserId,
        api::client::room::Visibility,
        events::{
            MessageLikeEventType, StateEventType, TimelineEventType,
            room::{
                history_visibility::HistoryVisibility,
                join_rules::JoinRule,
                power_levels::{RoomPowerLevels, RoomPowerLevelsEventContent, UserPowerLevel},
            },
        },
    },
    sleep::sleep,
};
use serde::{Deserialize, Serialize};

use crate::{App, Error, Result, Role, posting::message_type};

/// How often, and how far apart, a change is looked for in what sync has brought.
const KNOWN_CHECKS: u32 = 50;
const KNOWN_CHECK_INTERVAL: Duration = Duration::from_millis(100);

/// Who may come into a room.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Joining {
    /// Only those who are invited.
    Invited,
    /// Anyone who knows the room's address or finds it.
    Anyone,
    /// Anyone may ask; someone in the room lets them in.
    Asking,
    /// The members of a space, without being invited (join rule `restricted`, room version
    /// 8 and later): the space the settings name ([`RoomSettings::joining_space`]). As a
    /// room made in a space is made.
    SpaceMembers,
    /// The members of a space, without being invited; anyone else may ask (join rule
    /// `knock_restricted`, room version 10 and later).
    AskingOrSpaceMembers,
    /// A rule this does not offer, such as a space rule that names no space: shown, and
    /// left as it is unless another is chosen.
    Other,
}

/// Who may read what was said in a room before.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum History {
    /// Members, from the moment they joined.
    SinceJoined,
    /// Members, from the moment they were invited.
    SinceInvited,
    /// Members, all of it, also what was said before they came.
    Everything,
    /// Anyone, all of it, also without being in the room.
    Anyone,
}

impl History {
    /// What the room's history visibility says, in these words. (One the server made up
    /// itself, or none, is read as Matrix's default: everything, for members.)
    pub(crate) fn of(visibility: &HistoryVisibility) -> Self {
        match visibility {
            HistoryVisibility::Joined => Self::SinceJoined,
            HistoryVisibility::Invited => Self::SinceInvited,
            HistoryVisibility::WorldReadable => Self::Anyone,
            _ => Self::Everything,
        }
    }
}

/// The role it takes to do each thing in a room.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Levels {
    /// To write messages.
    pub say: Role,
    /// To invite someone.
    pub invite: Role,
    /// To take someone out of the room.
    pub remove: Role,
    /// To ban someone.
    pub ban: Role,
    /// To delete what others wrote.
    pub delete: Role,
    /// To change the room's name, topic and picture.
    pub describe: Role,
    /// To change everything else about the room, these settings among it.
    pub settings: Role,
}

/// How a room is run, and what of that the user may change.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
// Each is a question of its own with a yes or a no for an answer.
#[allow(clippy::struct_excessive_bools)]
pub struct RoomSettings {
    pub joining: Joining,
    /// The space whose members may join without being invited, by its name: the one the
    /// room's rule names, where it lets the members of a space in (several, their names
    /// with commas between), else the one such a rule would name (the space the room is
    /// in). None where there is none: then neither choice is offered.
    pub joining_space: Option<String>,
    /// The rules of who may join that this room can be given, in the order they are
    /// offered: asking from room version 7, the members of a space from 8, and the members
    /// of a space or anyone who asks from 10; those for a space only where there is a space
    /// to name.
    pub joining_choices: Vec<Joining>,
    pub history: History,
    /// The address the room goes by, such as `#pottery:example.org`, if it has one.
    pub address: Option<String>,
    /// Whether the homeserver lists the room for anyone to find.
    pub listed: bool,
    pub encrypted: bool,
    pub levels: Levels,
    pub may_set_joining: bool,
    pub may_set_history: bool,
    pub may_set_address: bool,
    /// Whether the user may switch encryption on; it cannot be switched off again.
    pub may_encrypt: bool,
    /// Whether the user may change the levels, and with them other people's roles.
    pub may_set_levels: bool,
    /// The room's version, where known.
    pub version: Option<String>,
    /// The version an upgrade would move the room to, where one is to be had.
    pub upgrade_to: Option<String>,
    /// Whether the user may upgrade the room.
    pub may_upgrade: bool,
}

/// The role that a power level amounts to: the least one that has it.
fn role_for(level: Int) -> Role {
    match i64::from(level) {
        ..=0 => Role::Member,
        1..=50 => Role::Moderator,
        _ => Role::Admin,
    }
}

/// The level it takes to write a message in a room: the one the room names for the kind of
/// event a message goes out as there (`m.room.encrypted` in an encrypted room,
/// `m.room.message` in another), else the one for every message (`events_default`). The
/// same rule as the box to write in follows (`posting.rs`).
fn say_level(levels: &RoomPowerLevels, encrypted: bool) -> Int {
    levels.for_message(message_type(encrypted))
}

/// Puts the level it takes to write a message where [`say_level`] reads it: in the level
/// the room names for the kind of event sent, where it names one, else in `events_default`.
/// In an encrypted room, a level the room names for plain messages is kept in step: it
/// says the same, to those who read it.
fn set_say_level(levels: &mut RoomPowerLevels, encrypted: bool, say: Int) {
    match levels.events.get_mut(&message_type(encrypted).into()) {
        Some(level) => *level = say,
        None => levels.events_default = say,
    }
    if encrypted
        && let Some(level) = levels
            .events
            .get_mut(&TimelineEventType::from(MessageLikeEventType::RoomMessage))
    {
        *level = say;
    }
}

/// The power level a role stands for.
fn level_of(role: Role) -> i64 {
    match role {
        Role::Member => 0,
        Role::Moderator => 50,
        Role::Admin | Role::Creator => 100,
    }
}

/// Who may come into a room, by its rule as this device has it. A rule for the members of
/// a space that names no space lets nobody in by it: another kind of rule.
pub(crate) fn joining_of(room: &matrix_sdk::Room) -> Joining {
    match room.join_rule() {
        Some(JoinRule::Public) => Joining::Anyone,
        Some(JoinRule::Invite) | None => Joining::Invited,
        Some(JoinRule::Knock) => Joining::Asking,
        Some(JoinRule::Restricted(rule)) if !spaces_in(&rule.allow).is_empty() => {
            Joining::SpaceMembers
        }
        Some(JoinRule::KnockRestricted(rule)) if !spaces_in(&rule.allow).is_empty() => {
            Joining::AskingOrSpaceMembers
        }
        Some(_) => Joining::Other,
    }
}

/// The rules of who may join that a room of `version` can be given, in the order they are
/// offered: by invitation and for anyone always; asking from version 7 (and where the
/// version is not known, as it was always offered); where there is a space to name
/// (`space`), its members from version 8, and its members or asking from version 10.
pub(crate) fn joining_choices(version: Option<&RoomVersionId>, space: bool) -> Vec<Joining> {
    let rules = version
        .and_then(RoomVersionId::rules)
        .map(|rules| rules.authorization);
    let mut choices = vec![Joining::Invited, Joining::Anyone];
    if rules.as_ref().is_none_or(|rules| rules.knocking) {
        choices.push(Joining::Asking);
    }
    if space
        && rules
            .as_ref()
            .is_some_and(|rules| rules.restricted_join_rule)
    {
        choices.push(Joining::SpaceMembers);
    }
    if space && rules.is_some_and(|rules| rules.knock_restricted_join_rule) {
        choices.push(Joining::AskingOrSpaceMembers);
    }
    choices
}

/// The spaces (rooms) whose members an allow list lets in.
fn spaces_in(allow: &[AllowRule]) -> Vec<OwnedRoomId> {
    allow
        .iter()
        .filter_map(|rule| match rule {
            AllowRule::RoomMembership(membership) => Some(membership.room_id.clone()),
            _ => None,
        })
        .collect()
}

/// The allow list a rule for the members of a space has in `room`: the one its rule has
/// now, where that names a space, which a change between the two rules keeps as it is;
/// else one for the space the room is in ([`space_of`]). Empty where there is none.
async fn space_allow(room: &Room) -> Vec<AllowRule> {
    if let Some(JoinRule::Restricted(rule) | JoinRule::KnockRestricted(rule)) = room.join_rule()
        && !spaces_in(&rule.allow).is_empty()
    {
        return rule.allow;
    }
    space_of(room)
        .await
        .map_or_default(|space| vec![AllowRule::room_membership(space)])
}

/// The space a room is in: the one it says it belongs to (`m.space.parent`, the canonical
/// one first), else one the user is in that holds it among its rooms (`m.space.child`), as
/// the room list shows it under that space. A link taken away (no servers to join through)
/// counts for none.
async fn space_of(room: &Room) -> Option<OwnedRoomId> {
    let mut parents: Vec<(bool, OwnedRoomId)> = room
        .get_state_events_static::<SpaceParentEventContent>()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|raw| match raw.deserialize() {
            Ok(SyncOrStrippedState::Sync(SyncStateEvent::Original(event)))
                if !event.content.via.is_empty() =>
            {
                Some((event.content.canonical, event.state_key))
            }
            _ => None,
        })
        .collect();
    parents.sort_by_key(|(canonical, _)| !canonical);
    if let Some((_, parent)) = parents.into_iter().next() {
        return Some(parent);
    }
    for space in room.client().joined_space_rooms() {
        if let Ok(Some(raw)) = space
            .get_state_event_static_for_key::<SpaceChildEventContent, _>(room.room_id())
            .await
            && let Ok(SyncOrStrippedState::Sync(SyncStateEvent::Original(child))) =
                raw.deserialize()
            && !child.content.via.is_empty()
        {
            return Some(space.room_id().to_owned());
        }
    }
    None
}

/// How long the settings of a room wait for the server to name a space the user is not in.
const SPACE_NAME_WAIT: Duration = Duration::from_secs(3);

/// What spaces are called, as the user would see them: each by its name where this device
/// knows the space, else as the server tells it, else by its ID; with commas between.
async fn spaces_named(client: &matrix_sdk::Client, spaces: &[OwnedRoomId]) -> Option<String> {
    let mut names = Vec::new();
    for space in spaces {
        // Its own name, else the one the SDK worked out (from its address, say).
        let known = client.get_room(space).and_then(|room| {
            room.name()
                .filter(|name| !name.trim().is_empty())
                .or_else(|| match room.cached_display_name()? {
                    RoomDisplayName::Empty => None,
                    name => Some(name.to_string()),
                })
        });
        let name = match known {
            Some(name) => Some(name),
            None => timeout(
                client.get_room_preview(<&RoomOrAliasId>::from(&**space), Vec::new()),
                SPACE_NAME_WAIT,
            )
            .await
            .ok()
            .and_then(Result::ok)
            .and_then(|preview| preview.name),
        };
        let name = name.filter(|name| !name.trim().is_empty());
        names.push(crate::bidi::cleaned(
            name.unwrap_or_else(|| space.to_string()),
        ));
    }
    (!names.is_empty()).then(|| names.join(", "))
}

/// How long the settings of a room wait for the server to say whether the room is listed.
const LISTED_WAIT: Duration = Duration::from_secs(5);

impl App {
    /// How a room is run, and what of that the user may change. Whether it is listed is
    /// asked of the server; the rest is the room's state as this device has it.
    pub async fn room_settings(&self, room_id: &str) -> Result<RoomSettings> {
        let room = self.room(room_id)?;
        let levels = room.power_levels_or_default().await;
        let own = room.own_user_id();
        let may = |what: StateEventType| levels.user_can_send_state(own, what);
        let describe = [
            StateEventType::RoomName,
            StateEventType::RoomTopic,
            StateEventType::RoomAvatar,
        ]
        .into_iter()
        .map(|what| levels.for_state(what))
        .max()
        .unwrap_or(levels.state_default);
        let encrypted = room.encryption_state().is_encrypted();
        // The space whose members may join, or would, by what the room says of it.
        let spaces = spaces_in(&space_allow(&room).await);
        let joining_space = spaces_named(&self.client, &spaces).await;
        // The one thing here that the server has to be asked for (but for the name of a
        // space the user is not in). The settings are not kept waiting for it: a server
        // that is slow to say counts as "not listed", which the next look corrects.
        let privacy = room.privacy_settings();
        let listed = timeout(privacy.get_room_visibility(), LISTED_WAIT)
            .await
            .is_ok_and(|asked| asked.is_ok_and(|listed| listed == Visibility::Public));
        Ok(RoomSettings {
            joining: joining_of(&room),
            joining_choices: joining_choices(room.version().as_ref(), !spaces.is_empty()),
            joining_space,
            history: History::of(&room.history_visibility_or_default()),
            address: room.canonical_alias().map(|alias| alias.to_string()),
            listed,
            encrypted,
            levels: Levels {
                say: role_for(say_level(&levels, encrypted)),
                invite: role_for(levels.invite),
                remove: role_for(levels.kick),
                ban: role_for(levels.ban),
                delete: role_for(levels.redact),
                describe: role_for(describe),
                settings: role_for(levels.state_default),
            },
            may_set_joining: may(StateEventType::RoomJoinRules),
            may_set_history: may(StateEventType::RoomHistoryVisibility),
            may_set_address: may(StateEventType::RoomCanonicalAlias),
            may_encrypt: !encrypted && may(StateEventType::RoomEncryption),
            may_set_levels: may(StateEventType::RoomPowerLevels),
            version: room.version().map(|v| v.to_string()),
            upgrade_to: if room.successor_room().is_none() {
                self.upgrade_to(room.room_id()).await
            } else {
                None
            },
            may_upgrade: room.successor_room().is_none() && may(StateEventType::RoomTombstone),
        })
    }

    /// Waits until this device has a change of a room's settings back from sync, as far
    /// as `settled` can tell: asking for the settings before then would tell the old story.
    async fn settings_settled(&self, room_id: &str, settled: impl Fn(&RoomSettings) -> bool) {
        for _ in 0..KNOWN_CHECKS {
            if self
                .room_settings(room_id)
                .await
                .is_ok_and(|now| settled(&now))
            {
                break;
            }
            sleep(KNOWN_CHECK_INTERVAL).await;
        }
    }

    /// Says who may come into a room. `Other` is no rule to set, and neither is one the room
    /// is not offered ([`RoomSettings::joining_choices`]). The members of a space are those
    /// of the space the room's rule names already, where it names one, else of the space
    /// the room is in.
    pub async fn set_joining(&self, room_id: &str, joining: Joining) -> Result<()> {
        let room = self.room(room_id)?;
        let rule = match joining {
            Joining::Invited => JoinRule::Invite,
            Joining::Anyone => JoinRule::Public,
            Joining::Asking => JoinRule::Knock,
            Joining::SpaceMembers | Joining::AskingOrSpaceMembers => {
                let allow = space_allow(&room).await;
                if !joining_choices(room.version().as_ref(), !allow.is_empty()).contains(&joining) {
                    return Err(Error::NotASetting);
                }
                if joining == Joining::SpaceMembers {
                    JoinRule::Restricted(Restricted::new(allow))
                } else {
                    JoinRule::KnockRestricted(Restricted::new(allow))
                }
            }
            Joining::Other => return Err(Error::NotASetting),
        };
        room.privacy_settings().update_join_rule(rule).await?;
        self.settings_settled(room_id, |now| now.joining == joining)
            .await;
        Ok(())
    }

    /// Says who may read what was said in a room before. It holds for what is said from
    /// now on: what was said under another rule stays under that one.
    pub async fn set_history(&self, room_id: &str, history: History) -> Result<()> {
        let visibility = match history {
            History::SinceJoined => HistoryVisibility::Joined,
            History::SinceInvited => HistoryVisibility::Invited,
            History::Everything => HistoryVisibility::Shared,
            History::Anyone => HistoryVisibility::WorldReadable,
        };
        self.room(room_id)?
            .privacy_settings()
            .update_room_history_visibility(visibility)
            .await?;
        self.settings_settled(room_id, |now| now.history == history)
            .await;
        Ok(())
    }

    /// Gives a room an address, such as `#pottery:example.org` on the user's own server,
    /// or takes its address away with none. The address it had is given up.
    pub async fn set_address(&self, room_id: &str, address: Option<&str>) -> Result<()> {
        let room = self.room(room_id)?;
        let settings = room.privacy_settings();
        let before = room.canonical_alias();
        let wanted = match address.map(str::trim).filter(|a| !a.is_empty()) {
            Some(address) => Some(
                <&RoomAliasId>::try_from(address)
                    .map_err(|_| Error::NotARoomAddress(address.to_owned()))?
                    .to_owned(),
            ),
            None => None,
        };
        if wanted == before {
            return Ok(());
        }
        if let Some(alias) = &wanted {
            settings.publish_room_alias_in_room_directory(alias).await?;
        }
        settings
            .update_canonical_alias(wanted.clone(), Vec::new())
            .await?;
        if let Some(old) = before {
            // Best effort: the address no longer names the room either way.
            if let Err(e) = settings.remove_room_alias_from_room_directory(&old).await {
                tracing::warn!("the old address {old} could not be given up: {e}");
            }
        }
        let wanted = wanted.map(|alias| alias.to_string());
        self.settings_settled(room_id, |now| now.address == wanted)
            .await;
        Ok(())
    }

    /// Has the homeserver list a room for anyone to find, or not.
    pub async fn set_listed(&self, room_id: &str, listed: bool) -> Result<()> {
        let visibility = if listed {
            Visibility::Public
        } else {
            Visibility::Private
        };
        self.room(room_id)?
            .privacy_settings()
            .update_room_visibility(visibility)
            .await?;
        Ok(())
    }

    /// Switches encryption on in a room. It cannot be switched off again.
    pub async fn encrypt_room(&self, room_id: &str) -> Result<()> {
        self.room(room_id)?.enable_encryption().await?;
        self.settings_settled(room_id, |now| now.encrypted).await;
        Ok(())
    }

    /// Says which role it takes to do each thing in a room. What it takes to write goes
    /// where the room keeps it ([`set_say_level`]); the rest of the power levels stay as
    /// they are.
    pub async fn set_levels(&self, room_id: &str, levels: Levels) -> Result<()> {
        let room = self.room(room_id)?;
        let level = |role| Int::try_from(level_of(role)).map_err(|_| Error::NotASetting);
        let describe = level(levels.describe)?;
        let mut power_levels = room.power_levels().await.map_err(matrix_sdk::Error::from)?;
        set_say_level(
            &mut power_levels,
            room.encryption_state().is_encrypted(),
            level(levels.say)?,
        );
        power_levels.invite = level(levels.invite)?;
        power_levels.kick = level(levels.remove)?;
        power_levels.ban = level(levels.ban)?;
        power_levels.redact = level(levels.delete)?;
        for what in [
            StateEventType::RoomName,
            StateEventType::RoomTopic,
            StateEventType::RoomAvatar,
        ] {
            power_levels.events.insert(what.into(), describe);
        }
        power_levels.state_default = level(levels.settings)?;
        let content =
            RoomPowerLevelsEventContent::try_from(power_levels).map_err(matrix_sdk::Error::from)?;
        room.send_state_event(content).await?;
        self.settings_settled(room_id, |now| now.levels == levels)
            .await;
        Ok(())
    }

    /// Gives someone in a room a role: member, moderator or admin. Nobody is made the
    /// room's creator, and the rules of the room decide whom the user may raise or lower.
    pub async fn set_role(&self, room_id: &str, user_id: &str, role: Role) -> Result<()> {
        if role == Role::Creator {
            return Err(Error::NotASetting);
        }
        let user = <&UserId>::try_from(user_id)?;
        let room = self.room(room_id)?;
        let level = Int::try_from(level_of(role)).map_err(|_| Error::NotASetting)?;
        room.update_power_levels(vec![(user, level)]).await?;
        for _ in 0..KNOWN_CHECKS {
            let now = room.power_levels_or_default().await;
            if matches!(now.for_user(user), UserPowerLevel::Int(has) if has == level) {
                break;
            }
            sleep(KNOWN_CHECK_INTERVAL).await;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::{
        RoomVersionId,
        events::room::power_levels::{
            RoomPowerLevels, RoomPowerLevelsEventContent, RoomPowerLevelsSource,
        },
        int, owned_user_id,
    };

    use super::{level_of, role_for, say_level, set_say_level};
    use crate::Role;

    /// The power levels of a room of version 11, from their JSON.
    fn levels(json: &serde_json::Value) -> RoomPowerLevels {
        let content: RoomPowerLevelsEventContent = serde_json::from_value(json.clone()).unwrap();
        let rules = RoomVersionId::V11.rules().unwrap();
        RoomPowerLevels::new(
            RoomPowerLevelsSource::Original(content),
            &rules.authorization,
            [owned_user_id!("@creator:lab")],
        )
    }

    #[test]
    fn what_it_takes_to_write_is_kept_where_the_room_keeps_it() {
        // Named for nothing: every message, read and set.
        let mut plain = levels(&serde_json::json!({ "events_default": 50 }));
        assert_eq!(say_level(&plain, false), int!(50));
        assert_eq!(say_level(&plain, true), int!(50));
        set_say_level(&mut plain, true, int!(0));
        assert_eq!(plain.events_default, int!(0));
        assert!(plain.events.is_empty());

        // Named for plain messages: read and set there in a room that is not encrypted;
        // in an encrypted one what goes out takes the default, which is set, and the
        // level for plain messages is kept in step.
        let named = serde_json::json!({ "events": { "m.room.message": 50 } });
        let mut open = levels(&named);
        assert_eq!(say_level(&open, false), int!(50));
        set_say_level(&mut open, false, int!(100));
        assert_eq!(
            (
                open.events_default,
                open.for_message("m.room.message".into())
            ),
            (int!(0), int!(100))
        );
        let mut sealed = levels(&named);
        assert_eq!(say_level(&sealed, true), int!(0));
        set_say_level(&mut sealed, true, int!(100));
        assert_eq!(
            (
                sealed.events_default,
                sealed.for_message("m.room.message".into())
            ),
            (int!(100), int!(100))
        );

        // Named for encrypted messages: read and set there in an encrypted room.
        let mut sealed = levels(&serde_json::json!({ "events": { "m.room.encrypted": 50 } }));
        assert_eq!(say_level(&sealed, true), int!(50));
        assert_eq!(say_level(&sealed, false), int!(0));
        set_say_level(&mut sealed, true, int!(0));
        assert_eq!(
            (
                sealed.events_default,
                sealed.for_message("m.room.encrypted".into())
            ),
            (int!(0), int!(0))
        );
    }

    #[test]
    fn a_level_amounts_to_the_least_role_that_has_it() {
        assert_eq!(role_for(int!(-5)), Role::Member);
        assert_eq!(role_for(int!(0)), Role::Member);
        assert_eq!(role_for(int!(1)), Role::Moderator);
        assert_eq!(role_for(int!(50)), Role::Moderator);
        assert_eq!(role_for(int!(51)), Role::Admin);
        assert_eq!(role_for(int!(100)), Role::Admin);
        for role in [Role::Member, Role::Moderator, Role::Admin] {
            assert_eq!(role_for(level_of(role).try_into().unwrap()), role);
        }
    }
}

#[cfg(test)]
mod joining_tests {
    use matrix_sdk::ruma::RoomVersionId;

    use super::joining_choices;
    use crate::Joining::{Anyone, Asking, AskingOrSpaceMembers, Invited, SpaceMembers};

    /// Each rule is offered from the room version that knows it: asking from 7, the members
    /// of a space from 8, asking or the members of a space from 10; the two for a space
    /// only where there is a space to name.
    #[test]
    fn a_rule_is_offered_from_the_room_version_that_knows_it() {
        let offered = |version: RoomVersionId, space| joining_choices(Some(&version), space);
        assert_eq!(offered(RoomVersionId::V6, true), [Invited, Anyone]);
        assert_eq!(offered(RoomVersionId::V7, true), [Invited, Anyone, Asking]);
        assert_eq!(
            offered(RoomVersionId::V8, true),
            [Invited, Anyone, Asking, SpaceMembers]
        );
        assert_eq!(
            offered(RoomVersionId::V9, true),
            [Invited, Anyone, Asking, SpaceMembers]
        );
        for version in [RoomVersionId::V10, RoomVersionId::V11, RoomVersionId::V12] {
            assert_eq!(
                offered(version.clone(), true),
                [Invited, Anyone, Asking, SpaceMembers, AskingOrSpaceMembers]
            );
            assert_eq!(offered(version, false), [Invited, Anyone, Asking]);
        }
    }

    /// A room whose version is not known, or not one the SDK knows the rules of, is
    /// offered what it always was, and nothing for a space.
    #[test]
    fn an_unknown_room_version_is_offered_what_it_always_was() {
        assert_eq!(joining_choices(None, true), [Invited, Anyone, Asking]);
        let custom = RoomVersionId::try_from("org.example.custom").unwrap();
        assert_eq!(
            joining_choices(Some(&custom), true),
            [Invited, Anyone, Asking]
        );
    }
}
