//! Choose a stable call membership for a referenced answer, or for a restricted caller or
//! answerer.

use std::{collections::BTreeMap, time::Duration};

use matrix_sdk::{
    Client, EncryptionState, Room,
    ruma::{
        EventId, UserId,
        api::{client::state::get_state_event_for_key, error::ErrorKind},
        events::{
            MessageLikeEventType, StateEventType,
            room::power_levels::{
                RoomPowerLevels, RoomPowerLevelsEventContent, RoomPowerLevelsSource,
            },
        },
    },
    store::{StateStoreDataKey, StateStoreDataValue},
};
use serde_json::Value;
use vermiculatum::sticky::{self, StickyEvent};

use crate::{
    Error, Result, clock,
    ring_end::sticky_event,
    rooms::{ROOM_CALL_SLOT_IDS, slot_state_of, typed_sticky_memberships},
};

/// Only an active canonical membership from the sender of this particular ring
/// establishes that the caller can see a stable answer. Older clients also send
/// references, but theirs point to state events.
pub(crate) async fn can_answer_stably(
    room: &Room,
    caller: &UserId,
    reference: &EventId,
) -> Result<bool> {
    let clock = clock::of(&room.client());
    let mut live = active_joins(room, caller, clock.now()).peekable();
    if live.peek().is_none() {
        return Ok(false);
    }
    let origin = if let Some(join) = live.find(|join| join.event_id == reference.as_str()) {
        join
    } else {
        // A legitimate refresh replaces the original event under its sticky key.
        // Look up that exact event in the same room and compare the membership
        // identity, including the particular device and call member ID.
        let fetched =
            matrix_sdk::timeout::timeout(room.event(reference, None), Duration::from_secs(3)).await;
        let Ok(Ok(event)) = fetched else {
            return Ok(false);
        };
        let raw: Value = event.raw().deserialize_as_unchecked()?;
        if raw["type"] != sticky::STABLE_EVENT_TYPE
            || raw["event_id"] != reference.as_str()
            || raw
                .get("room_id")
                .is_some_and(|id| id != room.room_id().as_str())
        {
            return Ok(false);
        }
        let Some(join) = sticky_event(&raw).and_then(|event| Join::read(&event, caller)) else {
            return Ok(false);
        };
        join
    };
    let active = || active_joins(room, caller, clock.now()).any(|join| join.continues(&origin));
    if !active() {
        return Ok(false);
    }

    Ok(stable_room(room).await? && active())
}

/// Whether the user may start a call in `room`, or join one, by the room's power levels as
/// this device holds them, for the apps to offer it or not. As [`must_start_stably`] decides
/// it with what the server says at that moment: where the existing membership is refused, a
/// stable one can still do, in an unencrypted room whose call slot is open. (What the
/// homeserver can do is not asked here: at worst a call is offered that cannot be.) Power
/// levels that are not known say nothing against it.
pub(crate) async fn may_call(room: &Room) -> bool {
    let Ok(levels) = room.power_levels().await else {
        return true;
    };
    let own = room.own_user_id();
    levels.user_can_send_state(own, StateEventType::CallMember)
        || (levels
            .user_can_send_message(own, MessageLikeEventType::from(sticky::STABLE_EVENT_TYPE))
            && matches!(room.encryption_state(), EncryptionState::NotEncrypted)
            && slot_state_of(room, ROOM_CALL_SLOT_IDS[0]).await == vermiculatum::SlotState::Open)
}

/// Start in the existing format unless current room authorization makes it
/// impossible. The homeserver still authorizes each individual event.
pub(crate) async fn must_start_stably(room: &Room) -> Result<bool> {
    let Some(levels) = current_power_levels(room).await else {
        return Ok(false);
    };
    let own = room.own_user_id();
    if levels.user_can_send_state(own, StateEventType::CallMember) {
        return Ok(false);
    }
    if levels.user_can_send_message(own, MessageLikeEventType::from(sticky::STABLE_EVENT_TYPE))
        && stable_room(room).await?
    {
        return Ok(true);
    }
    Err(Error::Call(crate::words::t(
        "You don’t have permission to start a call in this room.",
    )))
}

/// Answer in the stable format, whatever the ring references, where current room
/// authorization refuses this member the existing state membership and the room can carry a
/// stable one: decided before joining, not on the homeserver's refusal. A caller in the
/// existing format (Element X 26.11, with Element Call 0.28) rings from room state that the
/// answerer may not write; a homeserver without the sliding-sync sticky-events extension
/// (Lattice 0.2.42) can drop a stable caller's membership that came in one answer with the
/// ring, so that [`can_answer_stably`] finds no live join. Where the existing format is
/// allowed, or nothing tells, the answer stays as it was: the homeserver still decides.
pub(crate) async fn must_answer_stably(room: &Room) -> Result<bool> {
    let Some(levels) = current_power_levels(room).await else {
        return Ok(false);
    };
    if levels.user_can_send_state(room.own_user_id(), StateEventType::CallMember) {
        return Ok(false);
    }
    stable_room(room).await
}

/// Resolve the server's current power-level event using the room version and
/// creators. A partial room or an unavailable event gives no evidence that
/// this member cannot send the existing state membership. A room without one has
/// the specification's defaults, under which state takes 50 and only the creators
/// have more than 0.
async fn current_power_levels(room: &Room) -> Option<RoomPowerLevels> {
    let rules = room.version()?.rules()?;
    let creators = room.creators()?;
    let request = get_state_event_for_key::v3::Request::new(
        room.room_id().to_owned(),
        StateEventType::RoomPowerLevels,
        String::new(),
    );
    let levels = match matrix_sdk::timeout::timeout(
        async { room.client().send(request).await },
        Duration::from_secs(3),
    )
    .await
    .ok()?
    {
        Ok(response) => response
            .into_content()
            .deserialize_as_unchecked::<RoomPowerLevelsEventContent>()
            .ok()?
            .into(),
        Err(error) if matches!(error.client_api_error_kind(), Some(ErrorKind::NotFound)) => {
            RoomPowerLevelsSource::None
        }
        Err(_) => return None,
    };
    Some(RoomPowerLevels::new(levels, &rules.authorization, creators))
}

async fn stable_room(room: &Room) -> Result<bool> {
    // The local state can be partial or stale immediately after waking. Read
    // the current canonical slot before setting the stable wire format.
    let mut slot = None;
    for state_key in ROOM_CALL_SLOT_IDS {
        let request = get_state_event_for_key::v3::Request::new(
            room.room_id().to_owned(),
            StateEventType::from(vermiculatum::STABLE_SLOT_EVENT_TYPE),
            state_key.to_owned(),
        );
        match room.client().send(request).await {
            Ok(response) => {
                slot = Some(
                    response
                        .into_content()
                        .deserialize_as_unchecked::<Value>()?,
                );
                break;
            }
            Err(error) if matches!(error.client_api_error_kind(), Some(ErrorKind::NotFound)) => {}
            Err(error) => return Err(error.into()),
        }
    }
    let Some(slot) = slot else {
        return Ok(false);
    };
    let encryption = room.latest_encryption_state().await?;
    let versions = server_versions(&room.client()).await?;
    eligible_room(&slot, &encryption, has_sticky_events(&versions))
}

/// The first version of the specification with sticky events (MSC4354) and the core of
/// `MatrixRTC` (MSC4143): Matrix 1.20, of 17 December 2026.
const STICKY_EVENTS_VERSION: (u32, u32) = (1, 20);

/// The parameter that makes an event sticky as Matrix 1.20 has it.
const STABLE_STICKY_PARAMETER: &str = "sticky_duration_ms";
/// The same under MSC4354's prefix.
const MSC4354_STICKY_PARAMETER: &str = "org.matrix.msc4354.sticky_duration_ms";

/// Whether the homeserver keeps sticky events (MSC4354), without which a stable membership
/// (`m.rtc.member`, MSC4143) puts nobody in a call: where [`sticky_parameter`] names one.
pub(crate) fn has_sticky_events(versions: &Versions) -> bool {
    sticky_parameter(versions).is_some()
}

/// The parameter that makes an event sticky on this homeserver, or `None` where it keeps no
/// sticky events. Decided exactly as Vermiculatum decides it before it sends a sticky event
/// (`sticky_parameter_of` in vermiculatum-matrix-sdk, since aa1a746), so that a call is never
/// set to a sticky membership that Vermiculatum then refuses to send, nor kept from one that
/// it would send. By what the homeserver's `/versions` says, in this order:
///
/// 1. `org.matrix.msc4354` true: the parameter with MSC4354's prefix, also where it lists
///    Matrix 1.20 (as cluephone.org and asaroton.oele.net do since 18 December 2026);
/// 2. else Matrix 1.20 or later in `versions` (where sticky events are specified), or
///    `org.matrix.msc4354.stable` true, or `org.matrix.msc4143.stable` true where
///    `org.matrix.msc4354` is not false: the stable `sticky_duration_ms`;
/// 3. else none.
///
/// Sending is Vermiculatum's; the parameter is worked out here too so that the tests show
/// the two agree. Matrix 1.20 counts even where `org.matrix.msc4354` is false: that false
/// then only says the prefixed form is off. Below 1.20 it is what the lab's Synapse 1.166
/// says beside `org.matrix.msc4143.stable`: it takes an `m.rtc.member` sent with a sticky
/// duration as an ordinary event, which no client counts. Lattice names no MSC4354 flag at
/// all beside the stable ones of MSC4143 and MSC4195, and keeps sticky events.
fn sticky_parameter(versions: &Versions) -> Option<&'static str> {
    let msc4354 = versions.unstable_features.get("org.matrix.msc4354");
    let stable = versions.lists(STICKY_EVENTS_VERSION)
        || versions.on("org.matrix.msc4354.stable")
        || (versions.on("org.matrix.msc4143.stable") && msc4354 != Some(&false));
    if msc4354 == Some(&true) {
        Some(MSC4354_STICKY_PARAMETER)
    } else if stable {
        Some(STABLE_STICKY_PARAMETER)
    } else {
        None
    }
}

/// What the homeserver answered to `/versions`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Versions {
    /// The versions of the specification it lists, as it wrote them (`v1.20`): the SDK's own
    /// list of them leaves out those it does not know yet.
    pub(crate) versions: Vec<String>,
    /// What it said of each of its unstable features, on or off.
    pub(crate) unstable_features: BTreeMap<String, bool>,
}

impl Versions {
    /// Whether it says this unstable feature is on.
    pub(crate) fn on(&self, feature: &str) -> bool {
        self.unstable_features.get(feature) == Some(&true)
    }

    /// Whether it lists `v{major}.{minor}` or a later version, as Vermiculatum reads them
    /// (`has_version`): only `vX.Y` with two whole numbers counts.
    fn lists(&self, (major, minor): (u32, u32)) -> bool {
        self.versions.iter().any(|version| {
            let Some((listed_major, listed_minor)) = version
                .strip_prefix('v')
                .and_then(|version| version.split_once('.'))
            else {
                return false;
            };
            match (listed_major.parse::<u32>(), listed_minor.parse::<u32>()) {
                (Ok(listed_major), Ok(listed_minor)) => {
                    (listed_major, listed_minor) >= (major, minor)
                }
                _ => false,
            }
        })
    }
}

/// What the homeserver answered to `/versions`, all of it. The SDK's own lists of it
/// ([`Client::supported_versions`]) hold only the unstable features that are on, which does
/// not tell a feature turned off from one never named, and only the versions of the
/// specification that it knows of (not yet Matrix 1.20); the whole answer is in the SDK's
/// store, where the SDK keeps it for a signed-in client and renews it as it does those lists.
pub(crate) async fn server_versions(client: &Client) -> Result<Versions> {
    // (Asks the server where the SDK has no answer yet.)
    let supported = client.supported_versions().await?;
    let kept = client
        .state_store()
        .get_kv_data(StateStoreDataKey::SupportedVersions)
        .await
        .ok()
        .flatten()
        .and_then(StateStoreDataValue::into_supported_versions);
    Ok(match kept {
        Some(answer) => {
            let answer = answer.into_data();
            Versions {
                versions: answer.versions,
                unstable_features: answer.unstable_features,
            }
        }
        // (Not kept: what the SDK knows of is all that is known.)
        None => Versions {
            versions: supported
                .versions
                .iter()
                .filter_map(|version| version.as_str())
                .map(str::to_owned)
                .collect(),
            unstable_features: supported
                .features
                .iter()
                .map(|flag| (flag.as_str().to_owned(), true))
                .collect(),
        },
    })
}

/// Whether a call in a room with this call slot and encryption can be in the stable format,
/// on a homeserver that keeps sticky events (`stable_members`, [`has_sticky_events`]).
///
/// Whether the homeserver hands out `LiveKit` tokens itself (MSC4195, not in Matrix 1.20)
/// does not count: that only says where the SFU's token comes from, which Vermiculatum finds
/// for both kinds of membership alike (the homeserver first, then the token service the
/// transport or the well-known names). As Vermiculatum decides.
fn eligible_room(slot: &Value, encryption: &EncryptionState, stable_members: bool) -> Result<bool> {
    if slot["status"] != "open" || slot["application"]["type"] != "m.call" {
        return Err(Error::Call(crate::words::t(
            "Calls are disabled in this room.",
        )));
    }
    Ok(matches!(encryption, EncryptionState::NotEncrypted) && stable_members)
}

fn active_joins(room: &Room, caller: &UserId, now: u64) -> impl Iterator<Item = Join> {
    typed_sticky_memberships(room, now)
        .filter_map(move |(kind, event)| Join::live(&kind.to_string(), &event, caller, now))
}

struct Join {
    event_id: String,
    sent: u64,
    key: String,
    device: String,
    member: String,
}

impl Join {
    fn live(kind: &str, event: &StickyEvent, caller: &UserId, now: u64) -> Option<Self> {
        if kind != sticky::STABLE_EVENT_TYPE || event.sticky_until <= now {
            return None;
        }
        Self::read(event, caller)
    }

    fn read(event: &StickyEvent, caller: &UserId) -> Option<Self> {
        let slot_id = event.content["slot_id"].as_str()?;
        if event.sender != caller.as_str() || !ROOM_CALL_SLOT_IDS.contains(&slot_id) {
            return None;
        }
        let key = event.sticky_key()?.to_owned();
        let mut roster = sticky::Roster::default();
        roster.extend([event.clone()]);
        let member = roster
            .members(&vermiculatum::Slot::room_call(), event.origin_server_ts)
            .into_iter()
            .next()?;
        // (No device is fine: the accepted MSC4143 names none, only `member.id`, which is
        // new for every join. Where one is named, a renewal has to name the same.)
        if key.is_empty() || member.user_id != caller.as_str() || member.member_id.is_empty() {
            return None;
        }
        Some(Self {
            event_id: event.event_id.clone(),
            sent: event.origin_server_ts,
            key,
            device: member.device_id,
            member: member.member_id,
        })
    }

    fn continues(&self, origin: &Self) -> bool {
        self.sent >= origin.sent
            && self.key == origin.key
            && self.device == origin.device
            && self.member == origin.member
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{method, path, path_regex},
    };

    use super::*;

    const CALLER: &str = "@alice:example.org";

    fn caller() -> &'static UserId {
        <&UserId>::try_from(CALLER).unwrap()
    }

    fn joined(device: &str, member: &str) -> StickyEvent {
        let mut content = sticky::join_content(
            CALLER,
            device,
            member,
            &vermiculatum::Slot::room_call(),
            &[],
            Some("m.audio"),
        );
        content["slot_id"] = json!("m.call#room");
        content["sticky_key"] = json!(member);
        content
            .as_object_mut()
            .unwrap()
            .remove("msc4354_sticky_key");
        StickyEvent {
            event_id: "$join".to_owned(),
            event_type: sticky::EventType::Stable,
            sender: CALLER.to_owned(),
            origin_server_ts: 100,
            sticky_duration_ms: 60_000,
            sticky_until: 60_100,
            content,
        }
    }

    #[test]
    fn only_a_current_canonical_join_from_the_caller_can_select_a_stable_answer() {
        let mut evt = joined("PHONE", "one");
        assert!(Join::live(sticky::STABLE_EVENT_TYPE, &evt, caller(), 60_099).is_some());
        assert!(Join::live(sticky::STABLE_EVENT_TYPE, &evt, caller(), 60_100).is_none());
        assert!(Join::live(sticky::EVENT_TYPE, &evt, caller(), 100).is_none());
        assert!(Join::live(vermiculatum::room_state::EVENT_TYPE, &evt, caller(), 100).is_none());
        assert!(
            Join::live(
                sticky::STABLE_EVENT_TYPE,
                &evt,
                <&UserId>::try_from("@eve:example.org").unwrap(),
                100
            )
            .is_none()
        );
        // As Element's apps and Vermiculatum spell the room's call; another call is not it.
        evt.content["slot_id"] = json!("m.call#ROOM");
        assert!(Join::read(&evt, caller()).is_some());
        evt.content["slot_id"] = json!("m.call#other");
        assert!(Join::read(&evt, caller()).is_none());
        evt.content["slot_id"] = json!("m.call#room");
        evt.content["member"]["membership"] = json!("leave");
        assert!(Join::read(&evt, caller()).is_none());
        evt.content = json!({});
        assert!(Join::read(&evt, caller()).is_none());
    }

    #[test]
    fn a_renewal_must_identify_the_same_device_and_membership_as_the_referenced_join() {
        let origin = Join::read(&joined("PHONE", "one"), caller()).unwrap();
        let mut renewed = joined("PHONE", "one");
        renewed.event_id = "$refresh".to_owned();
        renewed.origin_server_ts += 1;
        assert!(Join::read(&renewed, caller()).unwrap().continues(&origin));
        renewed.origin_server_ts -= 2;
        assert!(!Join::read(&renewed, caller()).unwrap().continues(&origin));
        for other in [joined("PHONE", "other"), joined("LAPTOP", "one")] {
            assert!(!Join::read(&other, caller()).unwrap().continues(&origin));
        }
    }

    #[test]
    fn a_join_in_the_accepted_format_needs_no_device() {
        let mut evt = joined("PHONE", "one");
        evt.content["member"]
            .as_object_mut()
            .unwrap()
            .remove("device_id");
        let origin = Join::live(sticky::STABLE_EVENT_TYPE, &evt, caller(), 100).unwrap();
        assert_eq!(origin.device, "");
        let mut renewed = evt.clone();
        renewed.event_id = "$refresh".to_owned();
        renewed.origin_server_ts += 1;
        assert!(Join::read(&renewed, caller()).unwrap().continues(&origin));
        for other in [joined("PHONE", "one"), {
            let mut other = renewed.clone();
            other.content["member"]["id"] = json!("other");
            other.content["sticky_key"] = json!("other");
            other
        }] {
            assert!(!Join::read(&other, caller()).unwrap().continues(&origin));
        }
        evt.content["member"]["id"] = json!("");
        evt.content["sticky_key"] = json!("");
        assert!(Join::read(&evt, caller()).is_none());
    }

    /// A `/versions` answer: these versions of the specification, these unstable features.
    fn said(versions: &[&str], features: &[(&str, bool)]) -> Versions {
        Versions {
            versions: versions.iter().map(|&version| version.to_owned()).collect(),
            unstable_features: features
                .iter()
                .map(|&(flag, on)| (flag.to_owned(), on))
                .collect(),
        }
    }

    /// Sticky events as Vermiculatum (aa1a746) decides them before it sends one, and with
    /// which parameter: each `/versions` answer of its own tests, and of the homeservers we
    /// know.
    #[test]
    #[allow(clippy::too_many_lines)] // one answer after the other
    fn sticky_events_are_where_vermiculatum_sends_them() {
        const BEFORE: &[&str] = &["r0.6.1", "v1.11"];
        const PREFIXED: Option<&str> = Some(MSC4354_STICKY_PARAMETER);
        const STABLE: Option<&str> = Some(STABLE_STICKY_PARAMETER);
        let cases: &[(&str, Versions, Option<&str>)] = &[
            // MSC4354's own flag on: the prefixed parameter, with or without anything else.
            (
                "MSC4354 on",
                said(BEFORE, &[("org.matrix.msc4354", true)]),
                PREFIXED,
            ),
            (
                "the lab asaroton",
                said(
                    &["v1.17", "v1.18", "v1.19"],
                    &[
                        ("org.matrix.msc4140", true),
                        ("org.matrix.msc4143", true),
                        ("org.matrix.msc4143.stable", true),
                        ("org.matrix.msc4195.stable", true),
                        ("org.matrix.msc4354", true),
                    ],
                ),
                PREFIXED,
            ),
            // ... also with Matrix 1.20 listed: cluephone.org and asaroton.oele.net since
            // 18 December 2026.
            (
                "asaroton in production",
                said(
                    &["v1.17", "v1.18", "v1.19", "v1.20"],
                    &[
                        ("org.matrix.msc4140", true),
                        ("org.matrix.msc4143", true),
                        ("org.matrix.msc4143.stable", true),
                        ("org.matrix.msc4195.stable", true),
                        ("org.matrix.msc4354", true),
                    ],
                ),
                PREFIXED,
            ),
            (
                "MSC4354 on, MSC4143 not stable",
                said(
                    BEFORE,
                    &[("org.matrix.msc4143", true), ("org.matrix.msc4354", true)],
                ),
                PREFIXED,
            ),
            (
                "MSC4354 on beside its stable names",
                said(
                    BEFORE,
                    &[
                        ("org.matrix.msc4354", true),
                        ("org.matrix.msc4354.stable", true),
                    ],
                ),
                PREFIXED,
            ),
            // The stable names of MSC4354.
            (
                "MSC4354 stable",
                said(BEFORE, &[("org.matrix.msc4354.stable", true)]),
                STABLE,
            ),
            (
                "MSC4354 stable, prefixed off",
                said(
                    BEFORE,
                    &[
                        ("org.matrix.msc4354", false),
                        ("org.matrix.msc4354.stable", true),
                    ],
                ),
                STABLE,
            ),
            // MSC4143's stable names, where MSC4354 is not said to be off: Lattice.
            (
                "Lattice",
                said(
                    BEFORE,
                    &[
                        ("org.matrix.msc4143.stable", true),
                        ("org.matrix.msc4195.stable", true),
                    ],
                ),
                STABLE,
            ),
            // ... and where it is: the lab's Synapse 1.166, sticky events turned off.
            (
                "Synapse 1.166",
                said(
                    &["v1.16", "v1.17"],
                    &[
                        ("org.matrix.msc4140", false),
                        ("org.matrix.msc4143", false),
                        ("org.matrix.msc4143.stable", true),
                        ("org.matrix.msc4195.stable", true),
                        ("org.matrix.msc4354", false),
                    ],
                ),
                None,
            ),
            (
                "MSC4354 and its stable names off",
                said(
                    BEFORE,
                    &[
                        ("org.matrix.msc4143.stable", true),
                        ("org.matrix.msc4354", false),
                        ("org.matrix.msc4354.stable", false),
                    ],
                ),
                None,
            ),
            // Below 1.20, a homeserver that names none of them has none.
            ("nothing named", said(BEFORE, &[]), None),
            (
                "MSC4143 unstable alone",
                said(
                    BEFORE,
                    &[
                        ("org.matrix.msc4143", true),
                        ("org.matrix.msc4195.stable", true),
                    ],
                ),
                None,
            ),
            (
                "MSC4143 stable said off",
                said(BEFORE, &[("org.matrix.msc4143.stable", false)]),
                None,
            ),
            // Matrix 1.20 or later, where MSC4354's own flag is not on: the stable parameter,
            // whatever else the flags say.
            (
                "Matrix 1.20, no flags",
                said(&["v1.19", "v1.20"], &[]),
                STABLE,
            ),
            (
                "Matrix 1.20, the flags of MSC4143 alone",
                said(&["v1.20"], &[("org.matrix.msc4195.stable", true)]),
                STABLE,
            ),
            (
                "Matrix 1.20, prefixed form off",
                said(&["v1.20"], &[("org.matrix.msc4354", false)]),
                STABLE,
            ),
            (
                "Matrix 1.21, prefixed form off",
                said(&["v1.21"], &[("org.matrix.msc4354", false)]),
                STABLE,
            ),
            (
                "Matrix 1.20, everything off",
                said(
                    &["v1.20"],
                    &[
                        ("org.matrix.msc4143.stable", false),
                        ("org.matrix.msc4354", false),
                        ("org.matrix.msc4354.stable", false),
                    ],
                ),
                STABLE,
            ),
            ("Matrix 2.0", said(&["v2.0"], &[]), STABLE),
            // Versions that are not 1.20 or later, or not read as versions at all.
            ("Matrix 1.19", said(&["r0.6.1", "v1.19"], &[]), None),
            ("Matrix 1.2", said(&["v1.2"], &[]), None),
            ("v1.x", said(&["v1.x"], &[]), None),
            ("1.20 without its v", said(&["1.20"], &[]), None),
            ("no versions", said(&[], &[]), None),
            (
                "Matrix 1.19, prefixed form off",
                said(&["v1.19"], &[("org.matrix.msc4354", false)]),
                None,
            ),
        ];
        for (what, versions, parameter) in cases {
            assert_eq!(
                sticky_parameter(versions),
                *parameter,
                "{what}: {versions:?}"
            );
            assert_eq!(
                has_sticky_events(versions),
                parameter.is_some(),
                "{what}: {versions:?}"
            );
        }
    }

    /// The SDK's own lists drop the unstable features said to be off, and the versions of the
    /// specification it does not know yet (Matrix 1.20); the answer it keeps does not, which
    /// is what tells the lab Synapse from Lattice, and a homeserver of Matrix 1.20 from one of
    /// before.
    #[tokio::test]
    async fn the_whole_versions_answer_is_read() {
        use matrix_sdk::{SessionMeta, SessionTokens, authentication::matrix::MatrixSession};
        use wiremock::{
            Mock, MockServer, ResponseTemplate,
            matchers::{method, path},
        };
        for (versions, features, sticky) in [
            // Lattice.
            (
                json!(["v1.11"]),
                json!({"org.matrix.msc4143.stable": true, "org.matrix.msc4195.stable": true}),
                true,
            ),
            // The lab Synapse 1.166.
            (
                json!(["v1.11"]),
                json!({"org.matrix.msc4143": false, "org.matrix.msc4143.stable": true,
                    "org.matrix.msc4354": false}),
                false,
            ),
            // asaroton.
            (
                json!(["v1.11"]),
                json!({"org.matrix.msc4143.stable": true, "org.matrix.msc4195.stable": true,
                    "org.matrix.msc4354": true}),
                true,
            ),
            // asaroton in production since 18 December 2026: Matrix 1.20 and all the flags.
            (
                json!(["v1.19", "v1.20"]),
                json!({"org.matrix.msc4143.stable": true, "org.matrix.msc4195.stable": true,
                    "org.matrix.msc4354": true}),
                true,
            ),
            // A homeserver of Matrix 1.20 that no longer names the flags of what it now has
            // under the specified names, and says the prefixed form of sticky events is off.
            (
                json!(["v1.19", "v1.20"]),
                json!({"org.matrix.msc4195.stable": true, "org.matrix.msc4354": false}),
                true,
            ),
        ] {
            let server = MockServer::builder().start().await;
            Mock::given(method("GET"))
                .and(path("/_matrix/client/versions"))
                .respond_with(
                    ResponseTemplate::new(200).set_body_json(
                        json!({"versions": versions, "unstable_features": features}),
                    ),
                )
                .mount(&server)
                .await;
            let client = Client::builder()
                .homeserver_url(server.uri())
                .build()
                .await
                .unwrap();
            client
                .restore_session(MatrixSession {
                    meta: SessionMeta {
                        user_id: matrix_sdk::ruma::owned_user_id!("@me:example.org"),
                        device_id: "MINE".into(),
                    },
                    tokens: SessionTokens {
                        access_token: "fixture".into(),
                        refresh_token: None,
                    },
                })
                .await
                .unwrap();
            let answer = server_versions(&client).await.unwrap();
            assert_eq!(
                serde_json::to_value(&answer.versions).unwrap(),
                versions,
                "{features}"
            );
            assert_eq!(
                serde_json::to_value(&answer.unstable_features).unwrap(),
                features,
                "{features}"
            );
            assert_eq!(has_sticky_events(&answer), sticky, "{versions} {features}");
            // (Asked once: the second look reads what the SDK kept. The client's own tasks
            // ask other things of the server meanwhile.)
            assert_eq!(server_versions(&client).await.unwrap(), answer);
            let asked: Vec<String> = server
                .received_requests()
                .await
                .unwrap()
                .iter()
                .map(|request| request.url.path().to_owned())
                .collect();
            assert_eq!(
                asked
                    .iter()
                    .filter(|asked| *asked == "/_matrix/client/versions")
                    .count(),
                1,
                "{features}: {asked:?}"
            );
        }
    }

    /// The slot of the room's call is open under one of its two state keys: as Element's apps
    /// and Vermiculatum spell it, or as MSC4196 does. Under neither, the room has none.
    #[tokio::test]
    async fn the_slot_is_read_under_either_spelling() {
        let missing = |key: &'static str| {
            Mock::given(method("GET"))
                .and(path_regex(format!(
                    "/state/m\\.rtc\\.slot/m\\.call(#|%23){key}$"
                )))
                .respond_with(
                    ResponseTemplate::new(404)
                        .set_body_json(json!({"errcode": "M_NOT_FOUND", "error": "No such state"})),
                )
                .with_priority(1)
        };
        for (without, stable) in [
            (vec![], true),
            (vec!["ROOM"], true),
            (vec!["room"], true),
            (vec!["ROOM", "room"], false),
        ] {
            let levels = ResponseTemplate::new(200).set_body_json(json!({}));
            let (server, room) = plain_room(CALLER, levels, stable_calls()).await;
            for key in &without {
                missing(key).mount(&server).await;
            }
            assert_eq!(
                stable_room(&room).await.unwrap(),
                stable,
                "without {without:?}"
            );
        }
    }

    /// What a homeserver with stable calls and sticky events answers to `/versions`, as
    /// Lattice does.
    fn stable_calls() -> Value {
        json!({"versions": ["v1.11"], "unstable_features": {
            "org.matrix.msc4143.stable": true, "org.matrix.msc4195.stable": true}})
    }

    /// A room of version 11 made by `creator`, in which this device is `@me:example.org`, on a
    /// homeserver that answers `versions` to `/versions`, with an open call slot and no
    /// encryption, whose current power levels are `levels`.
    async fn plain_room(
        creator: &str,
        levels: ResponseTemplate,
        versions: Value,
    ) -> (MockServer, Room) {
        use std::time::Duration;

        use matrix_sdk::{
            SessionMeta, SessionTokens, authentication::matrix::MatrixSession, config::SyncSettings,
        };
        let server = MockServer::builder().start().await;
        let state = |what: &str| {
            path_regex(format!(
                "/rooms/[^/]+/state/{}(/|$)",
                what.replace('.', r"\.")
            ))
        };
        let not_found = ResponseTemplate::new(404)
            .set_body_json(json!({"errcode": "M_NOT_FOUND", "error": "No such state"}));
        Mock::given(method("GET"))
            .and(path("/_matrix/client/versions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(versions))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(state("m.room.power_levels"))
            .respond_with(levels)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(state(vermiculatum::STABLE_SLOT_EVENT_TYPE))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"status": "open", "application": {"type": "m.call"}})),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(state("m.room.encryption"))
            .respond_with(not_found)
            .mount(&server)
            .await;
        let state_event = |kind: &str, sender: &str, key: &str, content: Value| {
            json!({"type": kind, "sender": sender, "state_key": key, "content": content,
                "event_id": format!("${kind}{key}"), "origin_server_ts": 10})
        };
        let joined =
            |user: &str| state_event("m.room.member", user, user, json!({"membership": "join"}));
        Mock::given(method("GET"))
            .and(path("/_matrix/client/v3/sync"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "next_batch": "sync",
                "rooms": {"join": {ROOM: {
                    "state": {"events": [
                        state_event("m.room.create", creator, "", json!({"room_version": "11"})),
                        joined(creator),
                        joined(ME),
                    ]},
                    "timeline": {"events": [], "limited": false, "prev_batch": "old"},
                    "summary": {"m.joined_member_count": 2},
                }}},
            })))
            .mount(&server)
            .await;
        let client = Client::builder()
            .homeserver_url(server.uri())
            .build()
            .await
            .unwrap();
        client
            .restore_session(MatrixSession {
                meta: SessionMeta {
                    user_id: matrix_sdk::ruma::owned_user_id!("@me:example.org"),
                    device_id: "MINE".into(),
                },
                tokens: SessionTokens {
                    access_token: "fixture".into(),
                    refresh_token: None,
                },
            })
            .await
            .unwrap();
        client
            .sync_once(SyncSettings::default().timeout(Duration::ZERO))
            .await
            .unwrap();
        let room = client
            .get_room(<&matrix_sdk::ruma::RoomId>::try_from(ROOM).unwrap())
            .unwrap();
        (server, room)
    }

    const ME: &str = "@me:example.org";
    const OTHER: &str = "@other:example.org";
    const ROOM: &str = "!kiln:example.org";

    /// Whether a member writes call.member state follows the room's power levels as the
    /// specification gives them: state takes `state_default`, 50 where the power-levels
    /// event does not say, and 50 too in a room with no power-levels event at all, where
    /// only its creators have more than 0. A member who may not write it starts and answers
    /// in the stable format; one who may keeps the existing one.
    #[tokio::test]
    async fn call_state_takes_fifty_where_the_power_levels_do_not_say() {
        let levels = |content: Value| ResponseTemplate::new(200).set_body_json(content);
        let none = || {
            ResponseTemplate::new(404)
                .set_body_json(json!({"errcode": "M_NOT_FOUND", "error": "No such state"}))
        };
        for (what, creator, levels, stable) in [
            (
                "no state_default, me at 0",
                OTHER,
                levels(json!({"users": {OTHER: 100}})),
                true,
            ),
            (
                "no state_default, me at 50",
                OTHER,
                levels(json!({"users": {OTHER: 100, ME: 50}})),
                false,
            ),
            (
                "state_default 0, me at 0",
                OTHER,
                levels(json!({"users": {OTHER: 100}, "state_default": 0})),
                false,
            ),
            ("no power levels, made by another", OTHER, none(), true),
            ("no power levels, made by me", ME, none(), false),
        ] {
            let (_server, room) = plain_room(creator, levels, stable_calls()).await;
            assert_eq!(
                must_start_stably(&room).await.unwrap(),
                stable,
                "starting: {what}"
            );
            assert_eq!(
                must_answer_stably(&room).await.unwrap(),
                stable,
                "answering: {what}"
            );
        }
    }

    /// Where room state is refused, a call starts and is answered in a stable sticky
    /// membership exactly where Vermiculatum sends sticky events (see
    /// [`sticky_events_are_where_vermiculatum_sends_them`]), and is refused where it does not:
    /// a homeserver of Matrix 1.20 has them, also where it names no flag of MSC4143 or
    /// MSC4354, or says the prefixed form is off.
    #[tokio::test]
    async fn a_restricted_member_calls_stably_where_vermiculatum_sends_sticky_events() {
        let restricted =
            || ResponseTemplate::new(200).set_body_json(json!({"users": {OTHER: 100}}));
        let transport = ("org.matrix.msc4195.stable", true);
        for (what, versions, features, sticky) in [
            (
                "Matrix 1.20, no flags",
                json!(["v1.11", "v1.20"]),
                vec![transport],
                true,
            ),
            (
                "Matrix 1.20, not even MSC4195's",
                json!(["v1.11", "v1.20"]),
                vec![],
                true,
            ),
            (
                "Matrix 1.20, prefixed form off",
                json!(["v1.11", "v1.20"]),
                vec![transport, ("org.matrix.msc4354", false)],
                true,
            ),
            (
                "MSC4354 on, MSC4143 not stable",
                json!(["v1.11"]),
                vec![transport, ("org.matrix.msc4354", true)],
                true,
            ),
            (
                "Synapse 1.166",
                json!(["v1.11", "v1.17"]),
                vec![
                    transport,
                    ("org.matrix.msc4143.stable", true),
                    ("org.matrix.msc4354", false),
                ],
                false,
            ),
            (
                "Matrix 1.19, no flags",
                json!(["v1.11", "v1.19"]),
                vec![transport],
                false,
            ),
        ] {
            let features: serde_json::Map<String, Value> = features
                .into_iter()
                .map(|(flag, on)| (flag.to_owned(), json!(on)))
                .collect();
            let said = json!({"versions": versions, "unstable_features": features});
            let (_server, room) = plain_room(OTHER, restricted(), said).await;
            assert_eq!(
                must_answer_stably(&room).await.unwrap(),
                sticky,
                "answering: {what}"
            );
            let started = must_start_stably(&room).await;
            if sticky {
                assert!(started.unwrap(), "starting: {what}");
            } else {
                assert!(
                    matches!(started, Err(Error::Call(_))),
                    "starting: {what}: {started:?}"
                );
            }
        }
    }

    #[test]
    fn a_stable_answer_requires_an_open_slot_plain_room_and_sticky_events() {
        let open = json!({"status":"open", "application":{"type":"m.call"}});
        assert!(eligible_room(&open, &EncryptionState::NotEncrypted, true).unwrap());
        for encryption in [EncryptionState::Encrypted, EncryptionState::Unknown] {
            assert!(!eligible_room(&open, &encryption, true).unwrap());
        }
        assert!(!eligible_room(&open, &EncryptionState::NotEncrypted, false).unwrap());
        let closed = json!({"status":"closed", "application":{"type":"m.call"}});
        assert!(eligible_room(&closed, &EncryptionState::NotEncrypted, true).is_err());
    }
}
