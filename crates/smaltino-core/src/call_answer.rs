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
    Error, Result, ring_end::sticky_event, rings::now_ms, rooms::typed_sticky_memberships,
};

const ROOM_SLOT: &str = "m.call#room";

/// Only an active canonical membership from the sender of this particular ring
/// establishes that the caller can see a stable answer. Older clients also send
/// references, but theirs point to state events.
pub(crate) async fn can_answer_stably(
    room: &Room,
    caller: &UserId,
    reference: &EventId,
) -> Result<bool> {
    let now = now_ms();
    let mut live = active_joins(room, caller, now).peekable();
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
    let active = || active_joins(room, caller, now_ms()).any(|join| join.continues(&origin));
    if !active() {
        return Ok(false);
    }

    Ok(stable_room(room).await? && active())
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
    Err(Error::Call(
        "You don’t have permission to start a call in this room.".to_owned(),
    ))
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
    let request = get_state_event_for_key::v3::Request::new(
        room.room_id().to_owned(),
        StateEventType::from(vermiculatum::STABLE_SLOT_EVENT_TYPE),
        ROOM_SLOT.to_owned(),
    );
    let response = match room.client().send(request).await {
        Ok(response) => response,
        Err(error) if matches!(error.client_api_error_kind(), Some(ErrorKind::NotFound)) => {
            return Ok(false);
        }
        Err(error) => return Err(error.into()),
    };
    let slot = response
        .into_content()
        .deserialize_as_unchecked::<Value>()?;
    let encryption = room.latest_encryption_state().await?;
    let features = unstable_features(&room.client()).await?;
    let on = |flag: &str| features.get(flag) == Some(&true);
    eligible_room(
        &slot,
        &encryption,
        on("org.matrix.msc4143.stable") && has_sticky_events(&features),
        on("org.matrix.msc4195.stable"),
    )
}

/// Whether the homeserver keeps sticky events (MSC4354), without which a stable membership
/// (MSC4143) puts nobody in a call. Only one that says `org.matrix.msc4354` false has none
/// (unless it says `org.matrix.msc4354.stable` true), as vermiculatum decides it: the lab's
/// Synapse 1.166 says so beside `org.matrix.msc4143.stable`, and takes an `m.rtc.member`
/// with a sticky duration as an ordinary event that no client counts. Lattice names no
/// MSC4354 flag at all beside the stable ones of MSC4143 and MSC4195, and keeps sticky events.
pub(crate) fn has_sticky_events(features: &BTreeMap<String, bool>) -> bool {
    features.get("org.matrix.msc4354.stable") == Some(&true)
        || features.get("org.matrix.msc4354") != Some(&false)
}

/// What the homeserver said of each of its unstable features in `/versions`, on or off. The
/// SDK's list of them ([`Client::unstable_features`]) holds only those that are on, which
/// does not tell a feature turned off from one never named; the whole answer is in the SDK's
/// store, where the SDK keeps it for a signed-in client and renews it as it does that list.
pub(crate) async fn unstable_features(client: &Client) -> Result<BTreeMap<String, bool>> {
    // (Asks the server where the SDK has no answer yet.)
    let on = client.unstable_features().await?;
    let kept = client
        .state_store()
        .get_kv_data(StateStoreDataKey::SupportedVersions)
        .await
        .ok()
        .flatten()
        .and_then(StateStoreDataValue::into_supported_versions);
    Ok(match kept {
        Some(answer) => answer.into_data().unstable_features,
        // (Not kept: what is on is all that is known.)
        None => on
            .iter()
            .map(|flag| (flag.as_str().to_owned(), true))
            .collect(),
    })
}

fn eligible_room(
    slot: &Value,
    encryption: &EncryptionState,
    stable_members: bool,
    stable_transport: bool,
) -> Result<bool> {
    if slot["status"] != "open" || slot["application"]["type"] != "m.call" {
        return Err(Error::Call("Calls are disabled in this room.".to_owned()));
    }
    Ok(matches!(encryption, EncryptionState::NotEncrypted) && stable_members && stable_transport)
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
        if event.sender != caller.as_str() || event.content["slot_id"] != ROOM_SLOT {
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
        content["slot_id"] = json!(ROOM_SLOT);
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
        evt.content["slot_id"] = json!("m.call#ROOM");
        assert!(Join::read(&evt, caller()).is_none());
        evt.content["slot_id"] = json!(ROOM_SLOT);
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

    fn features(said: &[(&str, bool)]) -> BTreeMap<String, bool> {
        said.iter()
            .map(|(flag, on)| ((*flag).to_owned(), *on))
            .collect()
    }

    #[test]
    fn stable_membership_needs_sticky_events_on_the_homeserver() {
        // Said to be on, in either name.
        assert!(has_sticky_events(&features(&[(
            "org.matrix.msc4354",
            true
        )])));
        assert!(has_sticky_events(&features(&[(
            "org.matrix.msc4354.stable",
            true
        )])));
        // Not named at all: what Lattice says, stable MatrixRTC with no MSC4354 flag. It
        // keeps sticky events.
        assert!(has_sticky_events(&features(&[
            ("org.matrix.msc4143.stable", true),
            ("org.matrix.msc4195.stable", true),
        ])));
        assert!(has_sticky_events(&features(&[])));
        // Said to be off: what the lab's Synapse 1.166 says, stable MatrixRTC with sticky
        // events turned off.
        assert!(!has_sticky_events(&features(&[
            ("org.matrix.msc4143.stable", true),
            ("org.matrix.msc4354", false),
        ])));
        assert!(!has_sticky_events(&features(&[
            ("org.matrix.msc4354", false),
            ("org.matrix.msc4354.stable", false),
        ])));
        // The stable name said to be on wins.
        assert!(has_sticky_events(&features(&[
            ("org.matrix.msc4354", false),
            ("org.matrix.msc4354.stable", true),
        ])));
    }

    /// The SDK's own list of unstable features drops those said to be off; the answer it
    /// keeps does not, which is what tells the lab Synapse from Lattice.
    #[tokio::test]
    async fn a_feature_said_to_be_off_is_told_from_one_not_named() {
        use matrix_sdk::{SessionMeta, SessionTokens, authentication::matrix::MatrixSession};
        use wiremock::{
            Mock, MockServer, ResponseTemplate,
            matchers::{method, path},
        };
        for (said, sticky) in [
            // Lattice.
            (
                json!({"org.matrix.msc4143.stable": true, "org.matrix.msc4195.stable": true}),
                true,
            ),
            // The lab Synapse 1.166.
            (
                json!({"org.matrix.msc4143": false, "org.matrix.msc4143.stable": true,
                    "org.matrix.msc4354": false}),
                false,
            ),
            // asaroton.
            (
                json!({"org.matrix.msc4143.stable": true, "org.matrix.msc4195.stable": true,
                    "org.matrix.msc4354": true}),
                true,
            ),
        ] {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .and(path("/_matrix/client/versions"))
                .respond_with(
                    ResponseTemplate::new(200)
                        .set_body_json(json!({"versions": ["v1.11"], "unstable_features": said})),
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
            let answer = unstable_features(&client).await.unwrap();
            assert_eq!(
                answer.get("org.matrix.msc4143.stable"),
                Some(&true),
                "{said}"
            );
            assert_eq!(has_sticky_events(&answer), sticky, "{said}");
            // (Asked once: the second look reads what the SDK kept. The client's own tasks
            // ask other things of the server meanwhile.)
            assert_eq!(unstable_features(&client).await.unwrap(), answer);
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
                "{said}: {asked:?}"
            );
        }
    }

    /// A room of version 11 made by `creator`, in which this device is `@me:example.org`, on a
    /// homeserver with stable calls and sticky events, an open call slot and no encryption,
    /// whose current power levels are `levels`.
    async fn plain_room(creator: &str, levels: ResponseTemplate) -> (MockServer, Room) {
        use std::time::Duration;

        use matrix_sdk::{
            SessionMeta, SessionTokens, authentication::matrix::MatrixSession, config::SyncSettings,
        };
        let server = MockServer::start().await;
        let versions = json!({"versions": ["v1.11"], "unstable_features": {
            "org.matrix.msc4143.stable": true, "org.matrix.msc4195.stable": true}});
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
            let (_server, room) = plain_room(creator, levels).await;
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

    #[test]
    fn a_stable_answer_requires_an_open_slot_plain_room_and_both_stable_server_features() {
        let open = json!({"status":"open", "application":{"type":"m.call"}});
        assert!(eligible_room(&open, &EncryptionState::NotEncrypted, true, true).unwrap());
        for encryption in [EncryptionState::Encrypted, EncryptionState::Unknown] {
            assert!(!eligible_room(&open, &encryption, true, true).unwrap());
        }
        for capabilities in [(true, false), (false, true), (false, false)] {
            assert!(
                !eligible_room(
                    &open,
                    &EncryptionState::NotEncrypted,
                    capabilities.0,
                    capabilities.1
                )
                .unwrap()
            );
        }
        let closed = json!({"status":"closed", "application":{"type":"m.call"}});
        assert!(eligible_room(&closed, &EncryptionState::NotEncrypted, true, true).is_err());
    }
}
