//! Who a call waits for: their membership of it is away, and the SFU has them still.
//!
//! A homeserver ends a device's membership of a call by itself when it has not heard from the
//! device for a while (the leave it holds for it, MSC4140), and nothing in that leave tells it
//! from one that was meant. But whoever hangs up leaves the SFU too, at once; whoever only has
//! trouble reaching their homeserver, or whose homeserver has trouble itself, is there still,
//! and is heard and seen. So the apps tell the core who the SFU has (`CallHandle::at_sfu`), and
//! someone whose membership goes while the SFU has them stays in the call for the apps: their
//! tile, their pictures, their sound. In a call of two the call goes on. Until they are back in
//! it, until the SFU has lost them as well, or for [`WAIT_AT_MOST`].
//!
//! The SFU does say why someone went (`ParticipantInfo.disconnect_reason`, in livekit-server and
//! musivum alike), but of the three client libraries only the web's hands that on (Android's
//! 2.30.0 and Swift's 2.20.1 do not), so nothing here goes by it.
//!
//! This is for what is shown and for when a call ends, and nothing else. Who is a member of the
//! call is vermiculatum's to say, by the memberships alone, and with that who gets a key: it is
//! never told of the SFU's word. To it, someone who is waited for has left: our key is replaced
//! the moment they go, and they are given the new one once they are a member again.

use std::{collections::HashSet, time::Duration};

use matrix_sdk::ruma::{UserId, events::room::member::MembershipState, time::Instant};
use serde::Serialize;
use vermiculatum::Member;

/// For how long at most someone whose membership is away counts as in the call because the SFU
/// has them still. Longer than a homeserver takes to restart, or a device to change networks.
pub(crate) const WAIT_AT_MOST: Duration = Duration::from_secs(60);

/// How often it is looked, while someone is waited for, whether they are to be waited for
/// still, as often as a call of two looks for the other. Also how long they are waited for
/// before the apps are told: on hanging up, a membership can go a moment before the SFU does.
const LOOK_AGAIN_AFTER: Duration = Duration::from_secs(1);

/// Someone in the call who is waited for: the homeserver has ended their membership of it, and
/// the SFU has them still.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct CallAway {
    /// The id their device goes by in the call, as in `CallMember`.
    pub member_id: String,
    pub user_id: String,
    /// Their display name in the room, if they have one: the room's own list of who is in its
    /// call has them no longer.
    pub name: Option<String>,
}

struct Waited {
    member: Member,
    name: Option<String>,
    since: Instant,
    /// Whether the apps are to be told that they are waited for.
    said: bool,
}

/// Whom the SFU has, and who of the call is waited for by that.
#[derive(Default)]
pub(crate) struct Waiting {
    /// The identities the SFU has, as the app told it last; none while the app is not connected
    /// to it itself, and so cannot know.
    at_sfu: Option<HashSet<String>>,
    waited: Vec<Waited>,
    look_at: Option<Instant>,
}

impl Waiting {
    /// The app tells whom the SFU has, or that it cannot know.
    pub(crate) fn at_sfu(&mut self, identities: Option<Vec<String>>) {
        self.at_sfu = identities.map(HashSet::from_iter);
    }

    /// Whether the SFU has `member`; none while that is not known.
    fn there(&self, member: &Member) -> Option<bool> {
        let at_sfu = self.at_sfu.as_ref()?;
        Some(
            member
                .livekit_identities()
                .iter()
                .any(|identity| at_sfu.contains(identity)),
        )
    }

    /// The call's list of members went from `before` to `now`: whoever is in it again is no
    /// longer waited for, and whoever (not of `own_user`) went from it while the SFU has them is
    /// from now on, unless they are out of the room.
    pub(crate) async fn change(
        &mut self,
        before: &[Member],
        now: &[Member],
        own_user: &str,
        room: &matrix_sdk::Room,
    ) {
        self.waited
            .retain(|waited| !now.iter().any(|member| same(member, &waited.member)));
        for gone in before {
            if gone.user_id != own_user
                && !now.iter().any(|member| same(member, gone))
                && self.there(gone) == Some(true)
                && let Some(name) = name_while_in(room, &gone.user_id).await
            {
                tracing::info!(
                    member_id = gone.member_id,
                    "their membership of the call is away, and the SFU has them still: waiting"
                );
                self.waited.push(Waited {
                    member: gone.clone(),
                    name,
                    since: Instant::now(),
                    said: false,
                });
                self.look_at = Some(Instant::now() + LOOK_AGAIN_AFTER);
            }
        }
    }

    /// When to [`look`](Self::look) next, while anyone is waited for.
    pub(crate) fn next_look(&self) -> Option<Instant> {
        self.look_at.filter(|_| !self.waited.is_empty())
    }

    /// Lets go of whoever is not to be waited for any more: the SFU has lost them too, they are
    /// out of the room, or it took too long. (While we do not know whom the SFU has, whoever
    /// was waited for before is still.) Returns whether what the apps are to be told changed.
    pub(crate) async fn look(&mut self, room: &matrix_sdk::Room) -> bool {
        let now = Instant::now();
        let mut changed = false;
        let mut kept = Vec::with_capacity(self.waited.len());
        for mut waited in std::mem::take(&mut self.waited) {
            let why = if self.there(&waited.member) == Some(false) {
                Some("the SFU has lost them too")
            } else if now.saturating_duration_since(waited.since) >= WAIT_AT_MOST {
                Some("it took too long")
            } else if name_while_in(room, &waited.member.user_id).await.is_none() {
                Some("they are out of the room")
            } else {
                None
            };
            if let Some(why) = why {
                tracing::info!(
                    member_id = waited.member.member_id,
                    why,
                    "no longer waiting for someone whose membership of the call is away"
                );
                changed = true;
                continue;
            }
            if !waited.said && now.saturating_duration_since(waited.since) >= LOOK_AGAIN_AFTER {
                waited.said = true;
                changed = true;
            }
            kept.push(waited);
        }
        self.waited = kept;
        self.look_at = Some(now + LOOK_AGAIN_AFTER);
        changed
    }

    /// Everybody in the call for the apps: its `members`, and whoever is waited for, longest in
    /// it first.
    pub(crate) fn with(&self, members: &[Member]) -> Vec<Member> {
        let mut all = members.to_vec();
        for Waited { member, .. } in &self.waited {
            let at = all
                .iter()
                .position(|other| other.created_ts > member.created_ts)
                .unwrap_or(all.len());
            all.insert(at, member.clone());
        }
        all
    }

    /// Whoever is waited for has been since `since`.
    #[cfg(test)]
    pub(crate) fn waited_since(&mut self, since: Instant) {
        for waited in &mut self.waited {
            waited.since = since;
        }
    }

    /// Who is to be said to be waited for.
    pub(crate) fn said(&self) -> Vec<CallAway> {
        self.waited
            .iter()
            .filter(|waited| waited.said)
            .map(|waited| CallAway {
                member_id: waited.member.member_id.clone(),
                user_id: waited.member.user_id.clone(),
                name: waited.name.clone(),
            })
            .collect()
    }
}

/// Whether two memberships are of one device.
fn same(one: &Member, other: &Member) -> bool {
    one.user_id == other.user_id
        && (one.member_id == other.member_id
            || (!one.device_id.is_empty() && one.device_id == other.device_id))
}

/// The display name `user_id` has in `room`, if any; none at all where they are known to be out
/// of the room, having left it, been removed or been banned: they are in no call of it, whatever
/// the SFU says. (Someone the room does not know of is not known to be out, as vermiculatum has
/// it.)
async fn name_while_in(room: &matrix_sdk::Room, user_id: &str) -> Option<Option<String>> {
    let user = <&UserId>::try_from(user_id).ok()?;
    let Ok(Some(member)) = room.get_member_no_sync(user).await else {
        return Some(None);
    };
    (*member.membership() == MembershipState::Join)
        .then(|| member.display_name().map(str::to_owned))
}
