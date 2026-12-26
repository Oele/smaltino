//! Redial a room that replays the previous call while opening its full timeline.
use std::time::Duration;

use matrix_sdk::{
    Client, Room, SessionMeta, SessionTokens,
    authentication::matrix::MatrixSession,
    config::SyncSettings,
    ruma::{api::MatrixVersion, owned_user_id, room_id, time::Instant},
};
use matrix_sdk_ui::sync_service::State;
use serde_json::{Value, json};
use vermiculatum::{Member, Slot, sticky};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path, path_regex, query_param},
};

use super::{Held, Seen, beginning};

const OTHER: &str = "@other:example.org";
const ROOM: &str = "!talk:example.org";

async fn old_room() -> (MockServer, Room) {
    let server = MockServer::builder().start().await;
    let client = Client::builder()
        .homeserver_url(server.uri())
        .server_versions([MatrixVersion::V1_11])
        .build()
        .await
        .unwrap();
    client
        .restore_session(MatrixSession {
            meta: SessionMeta {
                user_id: owned_user_id!("@me:example.org"),
                device_id: "MINE".into(),
            },
            tokens: SessionTokens {
                access_token: "fixture".into(),
                refresh_token: None,
            },
        })
        .await
        .unwrap();
    let joined = |user: &str| {
        json!({"type":"m.room.member","sender":user,"state_key":user,
        "event_id":format!("$joined{user}"),"origin_server_ts":10,"content":{"membership":"join"}})
    };
    Mock::given(method("GET"))
        .and(path("/_matrix/client/v3/sync"))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({"next_batch":"sync","rooms":{"join":{
                ROOM:{"state":{"events":[joined("@me:example.org"),joined(OTHER)]},
                    "timeline":{"events":[],"limited":false,"prev_batch":"old"},
                    "summary":{"m.joined_member_count":2}}
            }}}),
        ))
        .mount(&server)
        .await;
    client
        .sync_once(SyncSettings::default().timeout(Duration::ZERO))
        .await
        .unwrap();
    Mock::given(method("GET"))
        .and(path_regex(r"/messages$"))
        .and(query_param("dir", "b"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"start":"dial","chunk":[]})))
        .mount(&server)
        .await;
    let room = client.get_room(room_id!("!talk:example.org")).unwrap();
    (server, room)
}

fn remote(event_id: &str, member_id: &str, ts: u64) -> (Member, Value) {
    let slot = Slot::room_call();
    let content =
        sticky::join_content(OTHER, "SAME-DEVICE", member_id, &slot, &[], Some("m.audio"));
    let event = sticky::StickyEvent {
        event_id: event_id.to_owned(),
        event_type: sticky::EventType::Stable,
        sender: OTHER.to_owned(),
        origin_server_ts: ts,
        sticky_duration_ms: 60_000,
        sticky_until: ts + 60_000,
        content: content.clone(),
    };
    let mut roster = sticky::Roster::default();
    roster.extend([event]);
    let member = roster.members(&slot, ts).pop().unwrap();
    (
        member,
        json!({"type":sticky::STABLE_EVENT_TYPE,"content":content,"sender":OTHER,
        "origin_server_ts":ts,"event_id":event_id,"room_id":ROOM}),
    )
}

#[tokio::test]
async fn replaying_the_previous_call_does_not_hang_up_a_redial() {
    let (server, room) = old_room().await;
    let (old, _) = remote("$old", "previous", 900_000);
    // The remote homeserver's clock went backwards before the real answer.
    let (answer, event) = remote("$answer", "new", 600_000);
    let response = |chunk: Vec<Value>| {
        ResponseTemplate::new(200).set_body_json(json!({"start":"dial","chunk":chunk}))
    };
    let answered = || {
        Mock::given(method("GET"))
            .and(path_regex(r"/messages$"))
            .and(query_param("dir", "f"))
            .and(query_param("from", "dial"))
    };
    let before = answered()
        .respond_with(response(vec![]))
        .mount_as_scoped(&server)
        .await;
    let (_, mut company) = beginning(&room, None).await;
    let company = company.as_mut().expect("a new call of two");
    let own = (
        Some(room.own_user_id().to_string()),
        Some("MINE".to_owned()),
    );
    let mut seen = Seen::default();
    let mut held: Option<Held> = None;
    seen.change(vec![old], &room, &own, Some(company), &mut held)
        .await;
    seen.change(vec![], &room, &own, Some(company), &mut held)
        .await;
    assert!(
        seen.left.is_none(),
        "the previous call is shown as having just ended"
    );
    for _ in 0..2 {
        assert!(
            !company.look(&seen.members, &room).await,
            "the caller hung up before pickup"
        );
    }
    drop(before);
    answered()
        .respond_with(response(vec![event]))
        .mount(&server)
        .await;
    // The same person and device answers and leaves before the next periodic look.
    seen.change(vec![answer], &room, &own, Some(company), &mut held)
        .await;
    seen.change(vec![], &room, &own, Some(company), &mut held)
        .await;
    assert_eq!(
        seen.left.as_ref().map(|left| left.user_id.as_str()),
        Some(OTHER)
    );
    assert!(!company.look(&seen.members, &room).await);
    assert!(
        company.look(&seen.members, &room).await,
        "a real departure should hang up"
    );
}

/// A current room-state member remains a valid peer even if the historical checkpoint request
/// failed. A client entering that ongoing conversation also leaves it unannounced.
#[tokio::test]
async fn current_room_state_confirms_a_peer_without_a_history_cursor() {
    let (server, room) = old_room().await;
    let (_, mut company) = beginning(&room, None).await;
    let company = company.as_mut().unwrap();
    company.waiting.as_mut().unwrap().start = None;

    let event = json!({
        "type":"org.matrix.msc3401.call.member", "sender":OTHER,
        "state_key":"_@other:example.org_SAME-DEVICE_m.call","event_id":"$current",
        "origin_server_ts":crate::rings::now_ms().saturating_sub(20_000),
        "content":{"application":"m.call","call_id":"","scope":"m.room","device_id":"SAME-DEVICE",
            "expires":3_600_000,"focus_active":{"type":"livekit","focus_selection":"oldest_membership"},
            "foci_preferred":[]}
    });
    Mock::given(method("GET"))
        .and(path("/_matrix/client/v3/sync"))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({"next_batch":"updated","rooms":{"join":{ROOM:{"state":{"events":[event]}}}}}),
        ))
        .with_priority(1)
        .mount(&server)
        .await;
    room.client()
        .sync_once(SyncSettings::default().timeout(Duration::ZERO))
        .await
        .unwrap();
    let members = crate::rooms::call_members_as_read(&room).await.unwrap();
    assert_eq!(members.len(), 1);
    let own = (
        Some(room.own_user_id().to_string()),
        Some("MINE".to_owned()),
    );
    let mut seen = Seen::default();
    let mut held = None;
    seen.change(members, &room, &own, Some(company), &mut held)
        .await;
    assert!(company.waiting.is_none());
    assert_eq!(seen.members.len(), 1);
    // A genuinely ongoing remote membership predating our own start is preserved.
    assert!(beginning(&room, None).await.0.is_none());
}

/// The other's membership in the call, in room state, as of a moment ago: `content` says
/// whether they are in it, or have left (empty).
fn membership_of_the_other(event_id: &str, content: &Value) -> Value {
    json!({
        "type":"org.matrix.msc3401.call.member", "sender":OTHER,
        "state_key":"_@other:example.org_SAME-DEVICE_m.call","event_id":event_id,
        "origin_server_ts":crate::rings::now_ms().saturating_sub(20_000),
        "content":content
    })
}

fn in_the_call() -> Value {
    json!({"application":"m.call","call_id":"","scope":"m.room","device_id":"SAME-DEVICE",
        "expires":3_600_000,"focus_active":{"type":"livekit","focus_selection":"oldest_membership"},
        "foci_preferred":[]})
}

/// Who is in the call, as the room's state says.
async fn members(room: &Room) -> Vec<Member> {
    crate::rooms::call_members_as_read(room).await.unwrap()
}

/// Has the next sync bring `event` into the room's state, and syncs. (Answered once, not by
/// a scoped mock: wiremock sorts its mocks by priority and then takes a scoped one away by
/// where it stood before, which left the first answer in place and took away another.)
async fn synced(server: &MockServer, room: &Room, event: Value, batch: &str) {
    Mock::given(method("GET"))
        .and(path("/_matrix/client/v3/sync"))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({"next_batch":batch,"rooms":{"join":{ROOM:{"state_after":{"events":[event]}}}}}),
        ))
        .with_priority(1)
        .up_to_n_times(1)
        .mount(server)
        .await;
    room.client()
        .sync_once(SyncSettings::default().timeout(Duration::ZERO))
        .await
        .unwrap();
}

/// A homeserver that this device could not reach for a while may have ended the other's
/// membership by their delayed leave, as it comes back; they put it back as soon as they get
/// through again. A call of two waits for them a while once the homeserver is reached again,
/// and ends on a leave of theirs after that as ever. (The web's `@lab-restart` test: both
/// sides of a call of two left it after the homeserver was gone for five seconds.)
#[tokio::test]
async fn a_call_of_two_waits_for_the_other_after_the_homeserver_was_out_of_reach() {
    let (server, room) = old_room().await;
    let (_, mut company) = beginning(&room, None).await;
    let company = company.as_mut().expect("a new call of two");
    company.waiting = None;
    let own = (
        Some(room.own_user_id().to_string()),
        Some("MINE".to_owned()),
    );
    let mut seen = Seen::default();
    let mut held: Option<Held> = None;

    // The other is in the call.
    synced(
        &server,
        &room,
        membership_of_the_other("$in", &in_the_call()),
        "in",
    )
    .await;
    seen.change(members(&room).await, &room, &own, Some(company), &mut held)
        .await;
    assert_eq!(seen.members.len(), 1);
    assert!(!company.look(&seen.members, &room).await);

    // The homeserver is out of reach, and comes back having sent their delayed leave.
    company.reach(&State::Offline);
    synced(
        &server,
        &room,
        membership_of_the_other("$lapsed", &json!({})),
        "lapsed",
    )
    .await;
    seen.change(members(&room).await, &room, &own, Some(company), &mut held)
        .await;
    assert_eq!(seen.members, [] as [Member; 0]);
    for _ in 0..3 {
        assert!(
            !company.look(&seen.members, &room).await,
            "hung up while the homeserver was out of reach"
        );
    }
    company.reach(&State::Running);
    for _ in 0..3 {
        assert!(
            !company.look(&seen.members, &room).await,
            "hung up before the other could put their membership back"
        );
    }

    // They put it back.
    synced(
        &server,
        &room,
        membership_of_the_other("$back", &in_the_call()),
        "back",
    )
    .await;
    seen.change(members(&room).await, &room, &own, Some(company), &mut held)
        .await;
    assert_eq!(seen.members.len(), 1);
    assert!(!company.look(&seen.members, &room).await);

    // Long after the homeserver came back, they leave: the call ends, two looks later.
    company.patient_until = Some(Instant::now());
    synced(
        &server,
        &room,
        membership_of_the_other("$left", &json!({})),
        "left",
    )
    .await;
    seen.change(members(&room).await, &room, &own, Some(company), &mut held)
        .await;
    assert!(!company.look(&seen.members, &room).await);
    assert!(
        company.look(&seen.members, &room).await,
        "a real leave should hang up"
    );
}

/// The other in the call, by the identity they go by on an SFU that a token service lets them
/// into (which a transport has to name, for them to have one).
const AT_SFU: &str = "@other:example.org:SAME-DEVICE";

fn in_the_call_at_an_sfu() -> Value {
    let mut content = in_the_call();
    content["foci_preferred"] =
        json!([{"type":"livekit","livekit_service_url":"https://sfu.example.org"}]);
    content
}

/// A call of two in which the other's membership is about to go, with who is in it so far.
struct Two {
    server: MockServer,
    room: Room,
    own: (Option<String>, Option<String>),
    company: super::Company,
    seen: Seen,
    held: Option<Held>,
}

impl Two {
    async fn talking() -> Self {
        let (server, room) = old_room().await;
        let (_, company) = beginning(&room, None).await;
        let mut company = company.expect("a new call of two");
        company.waiting = None;
        let own = (
            Some(room.own_user_id().to_string()),
            Some("MINE".to_owned()),
        );
        let mut two = Self {
            server,
            room,
            own,
            company,
            seen: Seen::default(),
            held: None,
        };
        two.seen.waiting.at_sfu(Some(vec![AT_SFU.to_owned()]));
        two.member("$in", &in_the_call_at_an_sfu()).await;
        assert_eq!(two.told(), (1, 0, false));
        assert!(!two.ends().await);
        two
    }

    /// Their membership is `content` from now on.
    async fn member(&mut self, event_id: &str, content: &Value) {
        let event = membership_of_the_other(event_id, content);
        synced(&self.server, &self.room, event, event_id).await;
        let now = members(&self.room).await;
        self.seen
            .change(
                now,
                &self.room,
                &self.own,
                Some(&mut self.company),
                &mut self.held,
            )
            .await;
    }

    /// The app tells whom the SFU has.
    async fn at_sfu(&mut self, identities: Option<&[&str]>) {
        self.seen
            .waiting
            .at_sfu(identities.map(|all| all.iter().map(|&one| one.to_owned()).collect()));
        self.look().await;
    }

    async fn look(&mut self) {
        self.seen
            .look(
                &self.room,
                &self.own,
                Some(&mut self.company),
                &mut self.held,
            )
            .await;
    }

    /// What the apps are told: how many are in the call, how many of them are waited for, and
    /// whether someone is said to have left it.
    fn told(&self) -> (usize, usize, bool) {
        let held = self.held.as_ref().expect("a list for the apps");
        (held.members.len(), held.away.len(), held.left.is_some())
    }

    async fn ends(&mut self) -> bool {
        self.company.look(&self.seen.present(), &self.room).await
    }
}

/// The homeserver has not heard from the other for a while and ends their membership, while the
/// SFU has them still: they stay in the call, waited for, and it goes on. Once they are back it
/// is as before. They are no member of the call meanwhile, for whatever goes by that.
#[tokio::test]
async fn someone_the_sfu_has_still_is_waited_for() {
    let mut two = Two::talking().await;
    two.member("$lapsed", &json!({})).await;
    assert_eq!(two.seen.members, [] as [Member; 0], "no member of the call");
    assert_eq!(two.told(), (1, 0, false), "not said yet");
    for _ in 0..3 {
        assert!(!two.ends().await, "hung up on someone who is still there");
    }
    let looked = two.seen.waiting.next_look().expect("a look to come");
    tokio::time::sleep(looked.saturating_duration_since(Instant::now())).await;
    two.look().await;
    assert_eq!(two.told(), (1, 1, false), "waited for");
    // Our own connection to the SFU shakes: whether they are there is not known then, and says
    // nothing.
    two.at_sfu(None).await;
    assert_eq!(two.told(), (1, 1, false), "waited for still");
    assert!(!two.ends().await);

    two.at_sfu(Some(&[AT_SFU])).await;
    two.member("$back", &in_the_call_at_an_sfu()).await;
    assert_eq!(two.seen.members.len(), 1);
    assert_eq!(two.told(), (1, 0, false), "back");
    assert_eq!(two.seen.waiting.next_look(), None, "nobody to look for");
}

/// Whoever hangs up leaves the SFU too: the call of two ends then, two looks later, whichever of
/// the two is heard of first.
#[tokio::test]
async fn someone_gone_from_the_sfu_too_has_left() {
    for sfu_first in [true, false] {
        let mut two = Two::talking().await;
        if sfu_first {
            two.at_sfu(Some(&[])).await;
            assert_eq!(two.told(), (1, 0, false), "a member all the same");
            two.member("$left", &json!({})).await;
        } else {
            two.member("$left", &json!({})).await;
            two.at_sfu(Some(&["@someone:example.org:ELSE"])).await;
        }
        assert_eq!(two.told(), (0, 0, true), "left, the SFU first: {sfu_first}");
        assert!(
            two.company.next_look <= Instant::now(),
            "looked for at once"
        );
        assert!(!two.ends().await);
        assert!(two.ends().await, "a real departure should hang up");
    }
}

/// While we are not connected to the SFU ourselves, a membership that goes is a leave, as it
/// was before the SFU was asked.
#[tokio::test]
async fn without_word_from_the_sfu_a_leave_is_a_leave() {
    let mut two = Two::talking().await;
    two.at_sfu(None).await;
    two.member("$left", &json!({})).await;
    assert_eq!(two.told(), (0, 0, true));
    assert!(!two.ends().await);
    assert!(two.ends().await);
}

/// Whoever is removed from the room is gone from its call, whatever the SFU says: also when that
/// comes while they are waited for.
#[tokio::test]
async fn someone_removed_from_the_room_is_not_waited_for() {
    let removed = json!({"type":"m.room.member","sender":"@me:example.org","state_key":OTHER,
        "event_id":"$removed","origin_server_ts":20,"content":{"membership":"ban"}});
    // Removed first.
    let mut two = Two::talking().await;
    synced(&two.server, &two.room, removed.clone(), "removed").await;
    two.member("$lapsed", &json!({})).await;
    assert_eq!(two.told(), (0, 0, true), "removed, then their membership");
    // Waited for first.
    let mut two = Two::talking().await;
    two.member("$lapsed", &json!({})).await;
    assert_eq!(two.told(), (1, 0, false));
    synced(&two.server, &two.room, removed, "removed").await;
    two.look().await;
    assert_eq!(two.told(), (0, 0, true), "removed while waited for");
}

/// Nobody is waited for without end.
#[tokio::test]
async fn waiting_ends_after_a_while() {
    let mut two = Two::talking().await;
    two.member("$lapsed", &json!({})).await;
    two.seen.waiting.waited_since(
        Instant::now()
            .checked_sub(crate::call_away::WAIT_AT_MOST)
            .unwrap(),
    );
    two.look().await;
    assert_eq!(two.told(), (0, 0, true));
}
