use std::{collections::HashSet, sync::Arc};

use futures_util::StreamExt;
use matrix_sdk::{
    Room, RoomMemberships,
    room::{RoomMember, RoomMemberRole},
    ruma::{
        UserId,
        events::{
            StateEventType,
            room::{
                member::{MembershipState, SyncRoomMemberEvent},
                power_levels::SyncRoomPowerLevelsEvent,
            },
        },
    },
};
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::{App, Callback, Error, Joining, Membership, Result, Subscription, settings::History};

/// What someone may do in a room, in the usual three steps. The person who made a room of
/// a newer kind stands above those and cannot be demoted.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Creator,
    Admin,
    Moderator,
    Member,
}

/// Someone who is in a room or invited to it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Member {
    pub user_id: String,
    pub display_name: Option<String>,
    /// `mxc://` URI.
    pub avatar_url: Option<String>,
    /// `Joined` or `Invited`.
    pub membership: Membership,
    pub role: Role,
    /// Whether this is the signed-in user.
    pub is_own: bool,
    /// Whether the signed-in user may take this person out of the room, which for someone
    /// invited means taking the invitation back.
    pub removable: bool,
    /// Whether the signed-in user has verified this person. `None` when nothing can be
    /// said: for the user themselves, for someone whose keys are not known, and on a
    /// device that is not verified itself and so cannot vouch for anyone.
    pub verified: Option<bool>,
}

/// A room looked at closely: what it is called, what it is about, who is in it, and what
/// the signed-in user may change.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
// Four separate facts for an interface to draw, not the states of one thing.
#[allow(clippy::struct_excessive_bools)]
pub struct RoomDetails {
    pub id: String,
    /// The name the room was given. A room without one is listed under the names of the
    /// people in it.
    pub name: Option<String>,
    pub topic: Option<String>,
    /// The address the room goes by, such as `#pottery:example.org`, if it has one: shown
    /// under its name, as Element X shows it.
    pub address: Option<String>,
    /// `mxc://` URI of the room's own picture; a conversation between two shows the other
    /// person's instead, in the room list.
    pub avatar_url: Option<String>,
    /// Those who joined, then those invited; within each, by role and then by name.
    pub members: Vec<Member>,
    /// False while only the members that happened to be known are listed; the full list
    /// is being fetched and follows.
    pub members_complete: bool,
    /// Those banned from the room, by name.
    pub banned: Vec<Banned>,
    /// Who may read what was said before: in an encrypted room where members read all of
    /// it, whoever invites someone hands them the keys to it as well (MSC4268), which the
    /// info says under the room's name, as Element X does.
    pub history: History,
    pub can_rename: bool,
    pub can_change_topic: bool,
    pub can_invite: bool,
    pub can_set_picture: bool,
    /// Who may come into the room: where anyone may ask (`Joining::Asking`), those who may
    /// invite see who asks, from the room's info as over its conversation.
    pub joining: Joining,
}

/// Someone who is banned from a room.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Banned {
    pub user_id: String,
    pub display_name: Option<String>,
    /// `mxc://` URI.
    pub avatar_url: Option<String>,
    /// What was given as the reason for the ban, if anything.
    pub reason: Option<String>,
    /// Whether the signed-in user may lift the ban.
    pub can_unban: bool,
}

/// How someone stands to a room, whether they are in it or not: what the panel about a
/// person needs for someone who left, was removed or was banned.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Standing {
    /// `None` for someone the room has never heard of.
    pub membership: Option<Membership>,
    /// The name and picture they had in the room when last seen there.
    pub display_name: Option<String>,
    /// `mxc://` URI.
    pub avatar_url: Option<String>,
    /// Whether the signed-in user may ban this person from the room. Someone who is not
    /// in the room can be banned too: they then cannot come back.
    pub can_ban: bool,
    /// Whether this person is banned and the signed-in user may lift that.
    pub can_unban: bool,
    /// What was given as the reason, for someone banned.
    pub reason: Option<String>,
    /// Whether the signed-in user ignores this person: nothing they write is shown, in
    /// any room.
    pub ignored: bool,
}

/// The reason given with what last happened to someone, if any was.
fn reason_of(member: &RoomMember) -> Option<String> {
    member
        .event()
        .reason()
        .filter(|reason| !reason.trim().is_empty())
        .map(str::to_owned)
}

fn member(member: &RoomMember, removable: bool, verified: Option<bool>) -> Member {
    Member {
        user_id: member.user_id().to_string(),
        display_name: member
            .display_name()
            .map(|name| crate::bidi::cleaned(name.to_owned())),
        avatar_url: member.avatar_url().map(ToString::to_string),
        membership: if *member.membership() == MembershipState::Invite {
            Membership::Invited
        } else {
            Membership::Joined
        },
        role: match member.suggested_role_for_power_level() {
            RoomMemberRole::Creator => Role::Creator,
            RoomMemberRole::Administrator => Role::Admin,
            RoomMemberRole::Moderator => Role::Moderator,
            RoomMemberRole::User => Role::Member,
        },
        is_own: member.is_account_user(),
        removable,
        verified,
    }
}

/// Up to this many members, each one's identity is looked up for `Member::verified`.
const MAX_MEMBERS_FOR_IDENTITIES: usize = 200;
/// How many members' keys are fetched, per look at a room, when they are not known yet.
const MAX_IDENTITY_FETCHES: usize = 20;

/// The details, and whether this device can vouch for anyone (then `Member::verified`
/// is `None` only for those whose keys are not known).
async fn details(room: &Room, members_complete: bool) -> Result<(RoomDetails, bool)> {
    let own_user = room.own_user_id();
    let power_levels = room.power_levels_or_default().await;
    let encryption = room.client().encryption();
    let present = room
        .members_no_sync(RoomMemberships::JOIN | RoomMemberships::INVITE)
        .await?;
    let can_vouch = present.len() <= MAX_MEMBERS_FOR_IDENTITIES
        && encryption
            .cross_signing_status()
            .await
            .is_some_and(|status| status.has_user_signing);
    let mut members = Vec::with_capacity(present.len());
    for m in &present {
        let removable =
            m.user_id() != own_user && power_levels.user_can_kick_user(own_user, m.user_id());
        let verified = if can_vouch && m.user_id() != own_user {
            encryption
                .get_user_identity(m.user_id())
                .await
                .ok()
                .flatten()
                .map(|identity| identity.is_verified())
        } else {
            None
        };
        members.push(member(m, removable, verified));
    }
    members.sort_by_cached_key(|m| {
        (
            m.membership != Membership::Joined,
            m.role,
            m.display_name
                .as_deref()
                .unwrap_or(&m.user_id)
                .to_lowercase(),
            m.user_id.clone(),
        )
    });
    let mut banned: Vec<Banned> = room
        .members_no_sync(RoomMemberships::BAN)
        .await?
        .iter()
        .map(|m| Banned {
            user_id: m.user_id().to_string(),
            display_name: m
                .display_name()
                .map(|name| crate::bidi::cleaned(name.to_owned())),
            avatar_url: m.avatar_url().map(ToString::to_string),
            reason: reason_of(m),
            can_unban: power_levels.user_can_unban_user(own_user, m.user_id()),
        })
        .collect();
    banned.sort_by_cached_key(|b| {
        (
            b.display_name
                .as_deref()
                .unwrap_or(&b.user_id)
                .to_lowercase(),
            b.user_id.clone(),
        )
    });
    let may_set = |state| power_levels.user_can_send_state(own_user, state);
    let details = RoomDetails {
        id: room.room_id().to_string(),
        name: room
            .name()
            .filter(|name| !name.is_empty())
            .map(crate::bidi::cleaned),
        topic: room.topic().filter(|topic| !topic.is_empty()),
        address: room.canonical_alias().map(|alias| alias.to_string()),
        avatar_url: room.avatar_url().map(|url| url.to_string()),
        members,
        members_complete,
        banned,
        history: History::of(&room.history_visibility_or_default()),
        can_rename: may_set(StateEventType::RoomName),
        can_change_topic: may_set(StateEventType::RoomTopic),
        can_invite: power_levels.user_can_invite(own_user),
        can_set_picture: may_set(StateEventType::RoomAvatar),
        joining: crate::settings::joining_of(room),
    };
    Ok((details, can_vouch))
}

/// How often, and how far apart, the sender of an invitation is looked for before it is
/// declined and they are ignored.
const INVITER_CHECKS: u32 = 50;
const INVITER_INTERVAL: std::time::Duration = std::time::Duration::from_millis(100);

impl App {
    /// Calls `on_update` with a room's details now and whenever they change. The first
    /// call lists the members this device happens to know; the full list is fetched from
    /// the server and follows.
    pub fn subscribe_room_details(
        &self,
        room_id: &str,
        on_update: Callback<RoomDetails>,
    ) -> Result<Subscription> {
        let room = self.room(room_id)?;
        let client = self.client.clone();
        Ok(Subscription::spawn(async move {
            // Name, topic and the number of members are part of what sync keeps up to
            // date about a room. Who the members are, and what they may do, comes as
            // events of the room.
            let changed = Arc::new(Notify::new());
            let on_event = |changed: Arc<Notify>| move || changed.notify_one();
            let _members =
                client.event_handler_drop_guard(client.add_room_event_handler(room.room_id(), {
                    let notify = on_event(changed.clone());
                    move |_: SyncRoomMemberEvent| {
                        notify();
                        async {}
                    }
                }));
            let _power_levels =
                client.event_handler_drop_guard(client.add_room_event_handler(room.room_id(), {
                    let notify = on_event(changed.clone());
                    move |_: SyncRoomPowerLevelsEvent| {
                        notify();
                        async {}
                    }
                }));
            let mut info = room.subscribe_info();
            // Whether someone is verified is part of the details too.
            let mut identities =
                std::pin::pin!(client.encryption().user_identities_stream().await.ok());
            let mut identity_changed = async || {
                let update = match identities.as_mut().as_pin_mut() {
                    Some(mut stream) => stream.next().await,
                    None => None,
                };
                // Without a stream, or once it ends, this arm never fires.
                if update.is_none() {
                    std::future::pending::<()>().await;
                }
            };

            let mut last = None;
            // Whose keys are not known yet is asked about once, so that it can be said
            // whether they are verified: the server does not always tell of someone's
            // devices by itself (Synapse not over sliding sync), and the SDK's own
            // fetching waits for the encryption sync's next request.
            let mut asked: HashSet<String> = HashSet::new();
            let encryption = client.encryption();
            let mut report = async |complete: bool| match details(&room, complete).await {
                Ok((details, can_vouch)) => {
                    let unknown: Vec<String> = if can_vouch {
                        details
                            .members
                            .iter()
                            .filter(|m| m.verified.is_none() && !m.is_own)
                            .map(|m| m.user_id.clone())
                            .filter(|user| asked.insert(user.clone()))
                            .take(MAX_IDENTITY_FETCHES)
                            .collect()
                    } else {
                        Vec::new()
                    };
                    if last.as_ref() != Some(&details) {
                        last = Some(details.clone());
                        on_update(details);
                    }
                    for user in unknown {
                        if let Ok(user) = UserId::parse(&user)
                            && let Err(e) = encryption.request_user_identity(&user).await
                        {
                            tracing::debug!("could not fetch the keys of {user}: {e}");
                        }
                    }
                }
                Err(e) => tracing::warn!("could not read the details of a room: {e}"),
            };
            report(false).await;
            let complete = match room.sync_members().await {
                Ok(()) => true,
                Err(e) => {
                    tracing::warn!("could not fetch the members of a room: {e}");
                    false
                }
            };
            loop {
                report(complete).await;
                tokio::select! {
                    () = changed.notified() => {}
                    next = info.next() => if next.is_none() { break },
                    () = identity_changed() => {}
                }
            }
        }))
    }

    /// Gives a room a name, or with an empty one takes its name away.
    pub async fn set_room_name(&self, room_id: &str, name: &str) -> Result<()> {
        self.room(room_id)?.set_name(name.trim().to_owned()).await?;
        Ok(())
    }

    /// Gives a room a picture.
    pub async fn set_room_picture(&self, room_id: &str, mime: &str, bytes: Vec<u8>) -> Result<()> {
        let mime = mime.parse().map_err(|_| Error::BadMime(mime.to_owned()))?;
        self.room(room_id)?
            .upload_avatar(&mime, bytes, None)
            .await?;
        Ok(())
    }

    /// Says what a room is about; an empty topic clears it.
    pub async fn set_room_topic(&self, room_id: &str, topic: &str) -> Result<()> {
        self.room(room_id)?.set_room_topic(topic.trim()).await?;
        Ok(())
    }

    /// Takes someone out of a room, or takes back their invitation to it.
    pub async fn remove_member(&self, room_id: &str, user_id: &str) -> Result<()> {
        self.room(room_id)?
            .kick_user(<&UserId>::try_from(user_id)?, None)
            .await?;
        Ok(())
    }

    /// Bans someone from a room: out of it if they are in it, and not able to come back.
    /// The reason, if one is given, is for everyone in the room to see.
    pub async fn ban_member(
        &self,
        room_id: &str,
        user_id: &str,
        reason: Option<&str>,
    ) -> Result<()> {
        let reason = reason.map(str::trim).filter(|reason| !reason.is_empty());
        self.room(room_id)?
            .ban_user(<&UserId>::try_from(user_id)?, reason)
            .await?;
        Ok(())
    }

    /// Lifts a ban. They are not in the room by that; they may join or be invited again.
    pub async fn unban_member(&self, room_id: &str, user_id: &str) -> Result<()> {
        self.room(room_id)?
            .unban_user(<&UserId>::try_from(user_id)?, None)
            .await?;
        Ok(())
    }

    /// How someone stands to a room now. Asked again after the room's details change,
    /// it follows what happens to them.
    pub async fn standing(&self, room_id: &str, user_id: &str) -> Result<Standing> {
        let room = self.room(room_id)?;
        let user = <&UserId>::try_from(user_id)?;
        let own_user = room.own_user_id();
        let power_levels = room.power_levels_or_default().await;
        // What this device knows; someone who left long ago it may have to ask about.
        let member = match room.get_member_no_sync(user).await? {
            Some(member) => Some(member),
            None => room.get_member(user).await.ok().flatten(),
        };
        let membership = member.as_ref().map(|m| match m.membership() {
            MembershipState::Join => Membership::Joined,
            MembershipState::Invite => Membership::Invited,
            MembershipState::Knock => Membership::Knocked,
            MembershipState::Ban => Membership::Banned,
            _ => Membership::Left,
        });
        let banned = membership == Some(Membership::Banned);
        Ok(Standing {
            membership,
            display_name: member
                .as_ref()
                .and_then(|m| m.display_name().map(str::to_owned)),
            avatar_url: member
                .as_ref()
                .and_then(|m| m.avatar_url().map(ToString::to_string)),
            can_ban: user != own_user && !banned && power_levels.user_can_ban_user(own_user, user),
            can_unban: banned && power_levels.user_can_unban_user(own_user, user),
            reason: member.as_ref().filter(|_| banned).and_then(reason_of),
            ignored: self.client.is_user_ignored(user).await,
        })
    }

    /// Slaps someone in a room around a bit with a large trout, as mIRC had it: the
    /// `/slap` of a message, done to them by name, which makes their app ring.
    pub async fn slap(&self, room_id: &str, user_id: &str) -> Result<()> {
        let room = self.room(room_id)?;
        let user = <&UserId>::try_from(user_id)?;
        // In its place among what is sent in the room (`turns.rs`).
        let _turn = self.take_turn(room.room_id()).await;
        let name = room
            .get_member_no_sync(user)
            .await
            .ok()
            .flatten()
            .and_then(|member| member.display_name().map(str::to_owned))
            .unwrap_or_else(|| user.localpart().to_owned());
        let at = format!("@{name}");
        let mention = crate::Mention {
            user_id: user_id.to_owned(),
            text: at.clone(),
        };
        let content = crate::timeline::compose(&format!("/slap {at}"), &[mention], &[], &[])?;
        crate::turns::queue(
            &room,
            matrix_sdk::ruma::events::room::message::RoomMessageEventContent::from(content).into(),
        )
        .await
    }

    /// Reports someone to those who run the user's homeserver, with why (Matrix 1.14). The
    /// person is not told. Returns whether the server took it: not where it does not take
    /// reports of people at all (older than Matrix 1.14: the request is not known there),
    /// which the app says, pointing to reporting one of their messages instead, which every
    /// server takes.
    pub async fn report_person(&self, user_id: &str, reason: &str) -> Result<bool> {
        let user = <&UserId>::try_from(user_id)?.to_owned();
        let sent = self
            .client
            .send(
                matrix_sdk::ruma::api::client::reporting::report_user::v3::Request::new(
                    user,
                    reason.trim().to_owned(),
                ),
            )
            .await;
        match sent {
            Ok(_) => Ok(true),
            Err(e) if not_offered(&e) => Ok(false),
            Err(e) => Err(e.into()),
        }
    }

    /// Reports a whole room to those who run the user's homeserver, with why (Matrix
    /// 1.13). Nobody in it is told.
    pub async fn report_room(&self, room_id: &str, reason: &str) -> Result<()> {
        self.room(room_id)?
            .report_room(reason.trim().to_owned())
            .await?;
        Ok(())
    }

    /// Declines an invitation and ignores who sent it, as Element's "decline and block":
    /// nothing they write is shown, and they can invite the user no more.
    pub async fn decline_and_ignore(&self, room_id: &str) -> Result<()> {
        let room = self.room(room_id)?;
        // Who sent it: the invitation's own membership event can come a moment after the
        // list says there is an invitation (seen in the lab). Nothing is declined until
        // it is known, so that it is not declined without the ignoring that was asked.
        let mut inviter = None;
        for _ in 0..INVITER_CHECKS {
            if let Ok(invite) = room.invite_details().await {
                inviter = Some(invite.inviter_id.to_string());
                break;
            }
            matrix_sdk::sleep::sleep(INVITER_INTERVAL).await;
        }
        let inviter = inviter.ok_or(Error::UnknownInviter)?;
        self.leave_room(room_id).await?;
        self.set_ignored(&inviter, true).await
    }

    /// Ignores someone, in every room: what they write is no longer shown, and they can
    /// no longer invite the user. Or stops ignoring them. They are not told either way.
    pub async fn set_ignored(&self, user_id: &str, ignored: bool) -> Result<()> {
        let user = <&UserId>::try_from(user_id)?;
        let account = self.client.account();
        if ignored {
            account.ignore_user(user).await?;
        } else {
            account.unignore_user(user).await?;
        }
        // Until this device holds the change too: who asks right after is told the new
        // state, and the timelines are filled again without them (or with them).
        crate::ignored::until_synced(&self.client, user, ignored).await;
        Ok(())
    }
}

/// Whether the server answered that it does not know the request at all: `M_UNRECOGNIZED`,
/// as the specification has a server say of an endpoint it lacks; or a plain 404 or 405
/// without a Matrix error, as something in front of an older server may say.
fn not_offered(e: &matrix_sdk::HttpError) -> bool {
    let Some(error) = e.as_client_api_error() else {
        return false;
    };
    match error.error_kind() {
        Some(kind) => matches!(kind, matrix_sdk::ruma::api::error::ErrorKind::Unrecognized),
        None => matches!(error.status_code.as_u16(), 404 | 405),
    }
}
