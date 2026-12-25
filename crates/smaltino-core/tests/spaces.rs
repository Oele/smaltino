//! Spaces (`src/spaces.rs`): what one holds, putting a room in and taking it out, its
//! settings, and leaving one with the rooms chosen. Where a server has to be slow, large or
//! gone, through the proxy (`scripts/lab-proxy.py`).
//!
//! They run like the tests in `lab.rs`, when `SMALTINO_LAB_URL` is set, and need `python3`.

use std::time::Duration;

use serde_json::{Value, json};
use smaltino_core::{
    App, Error, EventBody, Joining, LeavingRoom, Membership, Role, RoomListHandle, RoomSummary,
    StoreConfig, TimelineItem, WayBack,
};
use tokio::sync::watch;

mod common;
use common::{
    Proxy, api_create_public_room, api_create_space, api_login, channel, find, lab_url, register,
    syncing, token, wait_for,
};

const PASSWORD: &str = "spaces-secret-1";
/// The server's answer about what a space holds, as the `path` of a proxy rule.
const HIERARCHY: &str = r"/hierarchy(?:\?.*)?$";

/// Someone signed in, with their room list.
struct Someone {
    app: App,
    id: String,
    _rooms: RoomListHandle,
    list: watch::Receiver<Vec<RoomSummary>>,
    _dir: tempfile::TempDir,
}

async fn someone(lab: &str, at: &str, name: &str) -> Someone {
    let id = register(lab, name, PASSWORD).await.to_string();
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let (app, rooms, list) = syncing(&store, at, name, PASSWORD).await;
    Someone {
        app,
        id,
        _rooms: rooms,
        list,
        _dir: dir,
    }
}

impl Someone {
    /// Waits until this device has each of `rooms` as one the user is in, with its state: one
    /// that was just made or joined is on the list before sync has told anything of it.
    async fn is_in(&mut self, rooms: &[&str]) {
        wait_for(&mut self.list, "the rooms joined", |list| {
            rooms
                .iter()
                .all(|id| {
                    find(list, id)
                        .is_some_and(|r| r.membership == Membership::Joined && r.member_count > 0)
                })
                .then_some(())
        })
        .await;
    }

    async fn is_out_of(&mut self, rooms: &[&str]) {
        wait_for(&mut self.list, "the rooms left", |list| {
            rooms
                .iter()
                .all(|id| find(list, id).is_none())
                .then_some(())
        })
        .await;
    }

    /// Joins `room`, invited by `host`.
    async fn invited_by(&mut self, host: &Someone, room: &str) {
        host.app.invite(room, &self.id).await.unwrap();
        wait_for(&mut self.list, "the invitation", |list| {
            find(list, room).map(|_| ())
        })
        .await;
        self.app.join(room).await.unwrap();
        self.is_in(&[room]).await;
    }
}

/// Lists `child` in `space` over the plain API, with a link that has `content`.
async fn link(lab: &str, token: &str, space: &str, child: &str, content: Value) {
    let put = reqwest::Client::new()
        .put(format!(
            "{lab}/_matrix/client/v3/rooms/{space}/state/m.space.child/{child}"
        ))
        .bearer_auth(token)
        .json(&content)
        .send()
        .await
        .unwrap();
    assert!(put.status().is_success(), "m.space.child: {}", put.status());
}

/// A state event of a room as the server has it: the status, and its content.
async fn state(lab: &str, token: &str, room: &str, kind: &str, key: &str) -> (u16, Value) {
    let got = reqwest::Client::new()
        .get(format!(
            "{lab}/_matrix/client/v3/rooms/{room}/state/{kind}/{key}"
        ))
        .bearer_auth(token)
        .send()
        .await
        .unwrap();
    (got.status().as_u16(), got.json().await.unwrap_or_default())
}

fn server_of(user: &str) -> &str {
    user.split_once(':').unwrap().1
}

fn named<'a>(rooms: &'a [LeavingRoom], id: &str) -> &'a LeavingRoom {
    rooms
        .iter()
        .find(|room| room.id == id)
        .expect("a room that can be left too")
}

/// Holds the device's parental lock while `refused` is asked.
async fn while_locked(app: &App, refused: impl AsyncFnOnce()) {
    app.set_parental_code("24680").await.unwrap();
    app.set_parental(true, vec![], vec![]).await.unwrap();
    assert!(app.lock_parental().locked);
    refused().await;
    app.unlock_parental("24680").unwrap();
    app.set_parental(false, vec![], vec![]).await.unwrap();
}

/// Leaving a space leaves the rooms chosen and no other, not even one whose link to the space
/// is as good; and where a choice is no longer right, nothing at all.
#[tokio::test(flavor = "multi_thread")]
async fn leaving_a_space_leaves_what_was_chosen_and_nothing_else() {
    let Some(lab) = lab_url() else { return };
    let run = common::run();
    let host = register(&lab, &format!("lvhost{run}"), PASSWORD).await;
    let server = host.server_name().as_str().to_owned();
    let at = api_login(&lab, &format!("lvhost{run}"), PASSWORD).await;
    let public = async |name: &str| {
        let alias = format!("lv-{}-{run}", name.to_lowercase());
        api_create_public_room(&lab, &at, name, &alias).await
    };
    let (wheel, glaze) = (public("Wheel").await, public("Glaze").await);
    let (deep, outside, never) = (
        public("Deep").await,
        public("Outside").await,
        public("Never").await,
    );
    let inner = api_create_space(
        &lab,
        &at,
        "Inner",
        &format!("lv-inner-{run}"),
        &[&deep],
        &server,
    )
    .await;
    let space = api_create_space(
        &lab,
        &at,
        "Studio",
        &format!("lv-studio-{run}"),
        &[&wheel, &glaze, &inner, &never],
        &server,
    )
    .await;
    let mut xenia = someone(&lab, &lab, &format!("lvxenia{run}")).await;
    for room in [&space, &wheel, &glaze, &deep, &outside] {
        xenia.app.join(room).await.unwrap();
    }
    xenia
        .is_in(&[&space, &wheel, &glaze, &deep, &outside])
        .await;

    // What can be left along with it: also a room of the space inside it, which she is not
    // in herself; not that space, nor what she is not in, nor what is not in the space.
    let leaving = xenia.app.space_leaving(&space).await.unwrap();
    assert!(leaving.complete);
    assert_eq!(leaving.space.name, "Studio");
    let offered: Vec<_> = leaving.rooms.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(offered, ["Deep", "Glaze", "Wheel"]);
    assert!(
        leaving
            .rooms
            .iter()
            .all(|r| r.way_back == WayBack::Open && !r.only_admin && !r.is_space)
    );

    // A choice that is not in the space, not hers, twice the same or the space itself:
    // nothing is left, also not the one that is right.
    for wrong in [&outside, &never, &wheel, &space] {
        let chosen = [wheel.clone(), wrong.clone()];
        assert!(matches!(
            xenia.app.leave_space(&space, &chosen).await,
            Err(Error::SpaceChanged)
        ));
    }
    assert!(matches!(
        xenia.app.leave_space(&wheel, &[]).await,
        Err(Error::SpaceChanged)
    ));
    while_locked(&xenia.app, async || {
        assert!(matches!(
            xenia.app.leave_space(&space, &[]).await,
            Err(Error::ParentalControl)
        ));
        assert!(xenia.app.space_leaving(&space).await.is_err());
    })
    .await;
    xenia
        .is_in(&[&space, &wheel, &glaze, &deep, &outside])
        .await;

    let chosen = [deep.clone(), wheel.clone()];
    let gone = xenia.app.leave_space(&space, &chosen).await.unwrap();
    assert_eq!(gone.left, chosen);
    assert_eq!(gone.not_left, []);
    assert!(gone.space_left);
    xenia.is_out_of(&[&space, &wheel, &deep]).await;
    xenia.is_in(&[&glaze, &outside]).await;

    // The space alone.
    xenia.app.join(&space).await.unwrap();
    xenia.is_in(&[&space]).await;
    let alone = xenia.app.leave_space(&space, &[]).await.unwrap();
    assert!(alone.space_left && alone.left.is_empty() && alone.not_left.is_empty());
    xenia.is_out_of(&[&space]).await;
    xenia.is_in(&[&glaze, &outside]).await;
}

/// Before anything is left, each room says whether there is a way back into it, and whether
/// anyone else would run it.
#[tokio::test(flavor = "multi_thread")]
async fn what_leaving_a_space_costs_is_said_beforehand() {
    let Some(lab) = lab_url() else { return };
    let run = common::run();
    let mut abe = someone(&lab, &lab, &format!("costabe{run}")).await;
    let mut bea = someone(&lab, &lab, &format!("costbea{run}")).await;
    let app = &abe.app;
    let space = app.create_space("Club", &[]).await.unwrap();
    let inner = app.create_space("Team", &[]).await.unwrap();
    abe.is_in(&[&space, &inner]).await;
    let app = &abe.app;
    // In the space, for its members; for the members of the space inside it; open to all;
    // by invitation, with another admin and without one; and one with nobody else in it.
    let members = app.create_room(Some("Members"), &[], false, Some(&space));
    let members = members.await.unwrap();
    let team = app.create_room(Some("For team"), &[], false, Some(&inner));
    let team = team.await.unwrap();
    let open = app
        .create_room(Some("Open"), &[], false, None)
        .await
        .unwrap();
    let shared = app.create_room(Some("Shared"), &[], false, None);
    let shared = shared.await.unwrap();
    let own = app
        .create_room(Some("Own"), &[], false, None)
        .await
        .unwrap();
    let alone = app.create_room(Some("Alone"), &[], false, None);
    let alone = alone.await.unwrap();
    abe.is_in(&[&members, &team, &open, &shared, &own, &alone])
        .await;
    let at = token(&abe.app);
    let via = json!({ "via": [server_of(&abe.id)] });
    for child in [&open, &shared, &own, &alone, &inner] {
        link(&lab, &at, &space, child, via.clone()).await;
    }
    abe.app.set_joining(&open, Joining::Anyone).await.unwrap();
    for room in [&members, &team, &open, &shared, &own, &inner] {
        bea.invited_by(&abe, room).await;
    }
    abe.app
        .set_role(&shared, &bea.id, Role::Admin)
        .await
        .unwrap();
    let costs = async |app: &App| {
        // (The state and the numbers of a room come with sync.)
        for _ in 0..100 {
            let leaving = app.space_leaving(&space).await.unwrap();
            if leaving.rooms.len() == 7
                && leaving
                    .rooms
                    .iter()
                    .all(|room| room.id == alone || room.members == 2)
            {
                return leaving;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("the rooms of the space never came");
    };
    let leaving = costs(&abe.app).await;
    let said = |id: &str| {
        let room = named(&leaving.rooms, id);
        (room.way_back, room.only_admin)
    };
    assert_eq!(said(&members), (WayBack::Invited, true));
    assert_eq!(said(&team), (WayBack::Open, true));
    assert_eq!(named(&leaving.rooms, &team).through, vec![inner.clone()]);
    assert_eq!(said(&open), (WayBack::Open, true));
    assert_eq!(said(&shared), (WayBack::Invited, false));
    assert_eq!(said(&own), (WayBack::Invited, true));
    assert_eq!(said(&alone), (WayBack::Gone, false));
    let last = leaving.rooms.last().unwrap();
    assert!(last.is_space && last.id == inner);
    assert_eq!(leaving.space.way_back, WayBack::Gone);
    assert_eq!(leaving.space.id, space);

    // Someone who runs nothing is nobody's only admin.
    bea.invited_by(&abe, &space).await;
    let hers = bea.app.space_leaving(&space).await.unwrap();
    assert!(hers.rooms.iter().all(|room| !room.only_admin));
    assert_eq!(hers.space.way_back, WayBack::Invited);

    // The space inside it can be left along with it, after its rooms.
    let chosen = [inner.clone(), team.clone()];
    let gone = abe.app.leave_space(&space, &chosen).await.unwrap();
    assert_eq!(gone.left, [team.clone(), inner.clone()]);
    assert!(gone.space_left);
    abe.is_out_of(&[&space, &inner, &team]).await;
    abe.is_in(&[&members, &open, &shared, &own, &alone]).await;
}

/// A room the server does not let go of is named; the others go on, and the space is kept,
/// so that it can be tried again from there.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_that_cannot_be_left_is_named_and_the_others_go_on() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let run = common::run();
    let mut kim = someone(&lab, proxy.url(), &format!("stuckkim{run}")).await;
    let space = kim.app.create_space("Studio", &[]).await.unwrap();
    kim.is_in(&[&space]).await;
    let mut rooms = Vec::new();
    for name in ["First", "Second", "Third"] {
        let room = kim.app.create_room(Some(name), &[], false, Some(&space));
        rooms.push(room.await.unwrap());
    }
    kim.is_in(&[&rooms[0], &rooms[1], &rooms[2]]).await;
    let refusal = json!({
        "action": "answer", "method": "POST", "path": format!("/rooms/{}/leave", rooms[1].replace('!', "(?:!|%21)")),
        "status": 403, "json": { "errcode": "M_FORBIDDEN", "error": "Not this one" },
    });
    let rule = proxy.add(&refusal).await;
    let tried = kim.app.leave_space(&space, &rooms).await.unwrap();
    assert_eq!(tried.left, [rooms[0].clone(), rooms[2].clone()]);
    assert_eq!(tried.not_left.len(), 1);
    assert_eq!(tried.not_left[0].name, "Second");
    assert_eq!(
        tried.not_left[0].problem,
        "Your server refused this. It said: Not this one"
    );
    assert!(!tried.space_left);
    kim.is_out_of(&[&rooms[0], &rooms[2]]).await;
    kim.is_in(&[&space, &rooms[1]]).await;

    // Tried again once it works: the rest goes, and the space.
    proxy.remove(rule).await;
    let again = kim.app.leave_space(&space, &rooms[1..2]).await.unwrap();
    assert!(again.space_left && again.not_left.is_empty());
    kim.is_out_of(&[&space, &rooms[1]]).await;
}

/// A room that was left on another device while others were being left, and to which an
/// invitation came since: the invitation is not declined.
#[tokio::test(flavor = "multi_thread")]
async fn leaving_a_space_declines_no_invitation_that_came_meanwhile() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let run = common::run();
    let host = someone(&lab, &lab, &format!("mwhost{run}")).await;
    let name = format!("mwguest{run}");
    let mut guest = someone(&lab, proxy.url(), &name).await;
    let other = api_login(&lab, &name, PASSWORD).await;
    let space = host.app.create_space("Studio", &[]).await.unwrap();
    guest.invited_by(&host, &space).await;
    let mut rooms = Vec::new();
    for name in ["First", "Second"] {
        let room = host.app.create_room(Some(name), &[], false, Some(&space));
        let room = room.await.unwrap();
        guest.invited_by(&host, &room).await;
        rooms.push(room);
    }
    // The answer to the first leave waits, while the second room is left elsewhere and she
    // is invited to it again.
    let hold = proxy
        .add(&json!({ "action": "hold", "method": "POST", "path": "/leave$", "times": 1 }))
        .await;
    let (gone, ()) = tokio::join!(guest.app.leave_space(&space, &rooms), async {
        let leave = json!({ "path": "/leave$" });
        proxy
            .wait_for("the first room left", &leave, |asked| {
                asked
                    .iter()
                    .any(|r| r.state == "held" && r.upstream == Some(200))
                    .then_some(())
            })
            .await;
        let left = reqwest::Client::new()
            .post(format!("{lab}/_matrix/client/v3/rooms/{}/leave", rooms[1]))
            .bearer_auth(&other)
            .json(&json!({}))
            .send()
            .await
            .unwrap();
        assert!(left.status().is_success());
        host.app.invite(&rooms[1], &guest.id).await.unwrap();
        proxy.remove(hold).await;
    });
    let gone = gone.unwrap();
    assert!(gone.space_left && gone.not_left.is_empty(), "{gone:?}");
    let member = "m.room.member";
    let (_, now) = state(&lab, &token(&host.app), &rooms[1], member, &guest.id).await;
    assert_eq!(now["membership"], "invite");
    wait_for(&mut guest.list, "the new invitation", |list| {
        (find(list, &rooms[1])?.membership == Membership::Invited).then_some(())
    })
    .await;
}

/// The page of a space shows one level. The list's filter and what can be left with the space
/// still go through the spaces inside it, also those not joined.
#[tokio::test(flavor = "multi_thread")]
async fn a_space_home_lists_only_immediate_children() {
    let Some(lab) = lab_url() else { return };
    let run = common::run();
    let owner = format!("kiln{run}");
    let user = register(&lab, &owner, PASSWORD).await;
    let at = api_login(&lab, &owner, PASSWORD).await;
    let server = user.server_name().as_str();
    let direct = api_create_public_room(&lab, &at, "Gallery", &format!("gallery-{run}")).await;
    let nested = api_create_public_room(&lab, &at, "Workshop", &format!("workshop-{run}")).await;
    let sub = api_create_space(
        &lab,
        &at,
        "Studio",
        &format!("home-studio-{run}"),
        &[&nested],
        server,
    )
    .await;
    let root = api_create_space(
        &lab,
        &at,
        "Pottery",
        &format!("pottery-{run}"),
        &[&direct, &sub],
        server,
    )
    .await;
    let mut guest = someone(&lab, &lab, &format!("homeguest{run}")).await;
    guest.app.join(&root).await.unwrap();
    guest.is_in(&[&root]).await;
    let app = &guest.app;

    let home = app.space_home(&root, None).await.unwrap();
    assert_eq!(home.space.id, root);
    assert_eq!(home.space.name.as_deref(), Some("Pottery"));
    assert!(home.space.joined);
    assert_eq!(home.more, None);
    let ids = |rooms: &[smaltino_core::PublicRoom]| -> Vec<String> {
        rooms.iter().map(|room| room.id.clone()).collect()
    };
    assert_eq!(ids(&home.rooms), std::slice::from_ref(&direct));
    assert_eq!(ids(&home.subspaces), std::slice::from_ref(&sub));
    assert!(!home.subspaces[0].joined);
    let next = app.space_home(&sub, None).await.unwrap();
    assert_eq!(next.space.id, sub);
    assert_eq!(next.subspaces, vec![]);
    assert_eq!(ids(&next.rooms), std::slice::from_ref(&nested));
    assert!(!next.rooms[0].joined);
    assert_eq!(app.join(&next.rooms[0].id).await.unwrap(), nested);
    guest.is_in(&[&nested]).await;
    let app = &guest.app;
    assert!(app.space_home(&sub, None).await.unwrap().rooms[0].joined);
    let all = app.space_rooms(&root).await.unwrap();
    assert_eq!(all.len(), 2);
    assert!(all.iter().any(|r| r.id == direct && !r.joined));
    assert!(all.iter().any(|r| r.id == nested && r.joined));
    // Its page follows a space by its ID, as the list has it; the conversations hold none.
    let follow = |ids: Option<Vec<String>>| {
        let (tell, told) = watch::channel(Vec::new());
        let on_update = Box::new(move |list: smaltino_core::RoomList| {
            tell.send_replace(list.rooms);
        });
        let handle = app.subscribe_filtered_rooms(vec![], ids, "", on_update);
        (handle, told)
    };
    let (_followed, mut asked) = follow(Some(vec![root.clone(), nested.clone(), direct.clone()]));
    let (_every, mut conversations) = follow(None);
    for (list, spaces) in [(&mut asked, 1), (&mut conversations, 0)] {
        let rooms = wait_for(list, "the rooms followed", |list| {
            find(list, &nested).map(|_| list.clone())
        })
        .await;
        assert_eq!(rooms.iter().filter(|room| room.is_space).count(), spaces);
        assert_eq!(rooms.len(), 1 + spaces);
    }
    // A room is no space, and has no such page.
    assert!(app.space_home(&nested, None).await.is_err());
    while_locked(app, async || {
        assert!(matches!(
            app.space_home(&root, None).await,
            Err(Error::ParentalControl)
        ));
    })
    .await;
}

/// Two spaces that hold each other, and a room that both hold: everything once, no end that
/// never comes, and both can be left.
#[tokio::test(flavor = "multi_thread")]
async fn spaces_that_hold_each_other_are_gone_through_once() {
    let Some(lab) = lab_url() else { return };
    let run = common::run();
    let mut ada = someone(&lab, &lab, &format!("circle{run}")).await;
    let one = ada.app.create_space("One", &[]).await.unwrap();
    let two = ada.app.create_space("Two", &[]).await.unwrap();
    let room = ada.app.create_room(Some("Kiln"), &[], false, None);
    let room = room.await.unwrap();
    ada.is_in(&[&one, &two, &room]).await;
    let at = token(&ada.app);
    let via = json!({ "via": [server_of(&ada.id)] });
    for (space, child) in [
        (&one, &two),
        (&two, &one),
        (&one, &one),
        (&one, &room),
        (&two, &room),
    ] {
        link(&lab, &at, space, child, via.clone()).await;
    }
    let app = &ada.app;
    let told = app.space_rooms(&one).await.unwrap();
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].id, room);
    let home = app.space_home(&two, None).await.unwrap();
    assert_eq!((home.rooms.len(), home.subspaces.len()), (1, 1));
    // (Sync brings the links a moment later; the server's answer has them already.)
    let leaving = app.space_leaving(&one).await.unwrap();
    let offered: Vec<_> = leaving.rooms.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(offered, [room.as_str(), two.as_str()]);
    let chosen = [two.clone(), room.clone()];
    let gone = app.leave_space(&one, &chosen).await.unwrap();
    assert!(gone.space_left && gone.not_left.is_empty());
    ada.is_out_of(&[&one, &two, &room]).await;
}

/// A chunk of the server's answer about what a space holds.
fn chunk(id: &str, name: &str, space: bool, children: &[String]) -> Value {
    let mut room = json!({
        "room_id": id, "name": name, "num_joined_members": 3, "join_rule": "public",
        "world_readable": false, "guest_can_join": false,
        "children_state": children.iter().map(|child| json!({
            "type": "m.space.child", "state_key": child, "sender": "@far:away.example",
            "origin_server_ts": 1, "content": { "via": ["away.example"] },
        })).collect::<Vec<_>>(),
    });
    if space {
        room["room_type"] = json!("m.space");
    }
    room
}

/// A large space comes in parts, each room once, with the names other servers chose cut and
/// on one line; one that repeats itself is given up, and one that fails says so.
#[tokio::test(flavor = "multi_thread")]
async fn a_large_space_comes_in_parts() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let run = common::run();
    let mut ivo = someone(&lab, proxy.url(), &format!("large{run}")).await;
    let space = ivo.app.create_space("Large", &[]).await.unwrap();
    ivo.is_in(&[&space]).await;
    let ids: Vec<String> = (0..5).map(|n| format!("!r{n}:away.example")).collect();
    let long = format!("Long\n\u{202E}name {}", "x".repeat(400));
    let first = json!({ "rooms": [
        chunk(&space, "Large", true, &ids),
        chunk(&ids[0], &long, false, &[]),
        chunk(&ids[1], "Inside", true, &["!deeper:away.example".to_owned()]),
        // (More than was asked for: what the space inside it holds.)
        chunk("!deeper:away.example", "Deeper", false, &[]),
    ], "next_batch": "part2" });
    let second = json!({ "rooms": [
        chunk(&ids[0], "Again", false, &[]),
        chunk(&ids[2], "Second", false, &[]),
        chunk("!stranger:away.example", "Never listed", false, &[]),
    ], "next_batch": "part3" });
    let answer = |path: &str, json: &Value| json!({ "action": "answer", "method": "GET", "path": path, "json": json });
    let start = proxy.add(&answer(r"/hierarchy\?(?!.*from=)", &first)).await;
    let part2 = proxy.add(&answer("/hierarchy.*from=part2", &second)).await;
    let app = &ivo.app;
    let home = app.space_home(&space, None).await.unwrap();
    assert_eq!(home.rooms.len(), 1);
    let name = home.rooms[0].name.clone().unwrap();
    assert!(name.starts_with("Long name x") && name.ends_with('…'));
    // (Two hundred characters of it, less the one that turns the line around, and the "…".)
    assert_eq!(name.chars().count(), 200);
    assert_eq!(home.subspaces.len(), 1);
    assert_eq!(home.subspaces[0].id, ids[1]);
    assert_eq!(home.more.as_deref(), Some("part2"));
    let more = app.space_home(&space, Some("part2")).await.unwrap();
    assert_eq!(more.space, home.space);
    assert_eq!(more.rooms.len(), 1);
    assert_eq!(more.rooms[0].id, ids[2]);
    assert_eq!(more.more.as_deref(), Some("part3"));
    // The same part can be asked for again, after a failure on the way.
    let once_more = app.space_home(&space, Some("part2")).await.unwrap();
    assert_eq!(once_more, more);
    // One that was never read has to start anew.
    assert!(matches!(
        app.space_home(&space, Some("part9")).await,
        Err(Error::SpaceChanged)
    ));

    // The filter of the list goes through all parts, and does not go round for ever.
    let round = json!({ "rooms": [], "next_batch": "part2" });
    let part3 = proxy.add(&answer("/hierarchy.*from=part3", &round)).await;
    assert!(matches!(
        app.space_rooms(&space).await,
        Err(Error::RepeatedSpacePage)
    ));
    proxy.remove(part3).await;
    let end = json!({ "rooms": [chunk(&ids[4], "Last", false, &[])] });
    let part3 = proxy.add(&answer("/hierarchy.*from=part3", &end)).await;
    let all = app.space_rooms(&space).await.unwrap();
    let told: Vec<_> = all.iter().map(|room| room.id.as_str()).collect();
    assert_eq!(
        told,
        [
            ids[0].as_str(),
            "!deeper:away.example",
            ids[2].as_str(),
            "!stranger:away.example",
            ids[4].as_str()
        ]
    );
    for rule in [start, part2, part3] {
        proxy.remove(rule).await;
    }
}

/// Leaving does not wait for a server that does not say what the space holds: what this
/// device knows is offered, and that it may not be all is said.
#[tokio::test(flavor = "multi_thread")]
async fn a_space_can_be_left_while_the_server_does_not_say_what_it_holds() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let run = common::run();
    let mut ria = someone(&lab, proxy.url(), &format!("slowria{run}")).await;
    let space = ria.app.create_space("Slow", &[]).await.unwrap();
    ria.is_in(&[&space]).await;
    let room = ria.app.create_room(Some("Kiln"), &[], false, Some(&space));
    let room = room.await.unwrap();
    ria.is_in(&[&room]).await;
    // (The link to the room comes with sync, as the leave below needs: waited for with the
    // server's own answer refused, so that this is what the device knows itself.)
    let refused = json!({
        "action": "answer", "method": "GET", "path": HIERARCHY,
        "status": 403, "json": { "errcode": "M_FORBIDDEN", "error": "Not now" },
    });
    let refused = proxy.add(&refused).await;
    let known = async || {
        let leaving = ria.app.space_leaving(&space).await.unwrap();
        leaving.rooms.iter().any(|r| r.id == room)
    };
    while !known().await {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    proxy.remove(refused).await;
    let stall = proxy
        .add(&json!({ "action": "stall", "method": "GET", "path": HIERARCHY }))
        .await;
    let since = std::time::Instant::now();
    let leaving = ria.app.space_leaving(&space).await.unwrap();
    assert!(since.elapsed() < Duration::from_secs(20));
    assert!(!leaving.complete);
    assert_eq!(leaving.rooms.len(), 1);
    assert_eq!(leaving.rooms[0].id, room);
    let gone = ria.app.leave_space(&space, std::slice::from_ref(&room));
    let gone = tokio::time::timeout(Duration::from_secs(10), gone).await;
    assert!(gone.unwrap().unwrap().space_left);
    ria.is_out_of(&[&space, &room]).await;
    proxy.remove(stall).await;
}

/// A room that exists already is listed in a space without letting the space's members in,
/// and is taken out again without anyone leaving it.
#[tokio::test(flavor = "multi_thread")]
async fn adding_an_existing_room_changes_only_the_space() {
    let Some(lab) = lab_url() else { return };
    let run = common::run();
    let mut abe = someone(&lab, &lab, &format!("linkabe{run}")).await;
    let mut bea = someone(&lab, &lab, &format!("linkbea{run}")).await;
    let space = abe.app.create_space("Potters", &[]).await.unwrap();
    let room = abe.app.create_room(Some("Kiln"), &[], true, None);
    let room = room.await.unwrap();
    let dm = abe.app.start_direct_chat(&bea.id).await.unwrap();
    wait_for(&mut abe.list, "the space, the room and the chat", |list| {
        (find(list, &space)?.is_space
            && !find(list, &room)?.is_direct
            && find(list, &dm)?.is_direct)
            .then_some(())
    })
    .await;
    while_locked(&abe.app, async || {
        assert_eq!(abe.app.spaces_to_add_to().await, Vec::<String>::new());
        assert!(matches!(
            abe.app.add_room_to_space(&space, &room).await,
            Err(Error::ParentalControl)
        ));
        assert!(matches!(
            abe.app.remove_room_from_space(&space, &room).await,
            Err(Error::ParentalControl)
        ));
    })
    .await;
    for (parent, child) in [(&room, &dm), (&space, &space), (&space, &dm)] {
        assert!(matches!(
            abe.app.add_room_to_space(parent, child).await,
            Err(Error::SpaceChanged)
        ));
    }

    // A member who does not run the space cannot put anything in it, nor take it out.
    bea.invited_by(&abe, &space).await;
    let other = bea.app.create_room(Some("Glazes"), &[], false, None);
    let other = other.await.unwrap();
    bea.is_in(&[&other]).await;
    assert!(matches!(
        bea.app.add_room_to_space(&space, &other).await,
        Err(Error::SpaceChanged)
    ));
    assert_eq!(abe.app.space_rooms(&space).await.unwrap(), vec![]);

    let at = token(&abe.app);
    abe.app.add_room_to_space(&space, &room).await.unwrap();
    let listed = abe.app.space_rooms(&space).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, room);
    assert!(listed[0].joined);
    assert!(matches!(
        abe.app.add_room_to_space(&space, &room).await,
        Err(Error::SpaceChanged)
    ));
    assert!(
        bea.app.join(&room).await.is_err(),
        "the room is still by invitation only"
    );
    assert_eq!(
        state(&lab, &at, &room, "m.space.parent", &space).await.0,
        404
    );
    assert!(matches!(
        bea.app.remove_room_from_space(&space, &room).await,
        Err(Error::SpaceChanged)
    ));

    // Out of the space, he is in it still, and it can be put back.
    abe.app.remove_room_from_space(&space, &room).await.unwrap();
    assert_eq!(abe.app.space_rooms(&space).await.unwrap(), vec![]);
    abe.is_in(&[&room]).await;
    abe.app.add_room_to_space(&space, &room).await.unwrap();
    assert_eq!(abe.app.space_rooms(&space).await.unwrap().len(), 1);

    // One made in the space says so itself, and no longer once it is taken out.
    let made = abe
        .app
        .create_room(Some("Made here"), &[], false, Some(&space));
    let made = made.await.unwrap();
    abe.is_in(&[&made]).await;
    let parent = "m.space.parent";
    let (_, link) = state(&lab, &at, &made, parent, &space).await;
    assert!(link["via"].is_array());
    abe.app.remove_room_from_space(&space, &made).await.unwrap();
    let (_, link) = state(&lab, &at, &made, parent, &space).await;
    assert!(link.get("via").is_none());
    let held = abe.app.space_rooms(&space).await.unwrap();
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].id, room);
}

/// What the server says of a room last, before a space's members learn of it, is whether the
/// user is still in it: it may have been left on another device a moment before.
#[tokio::test(flavor = "multi_thread")]
async fn adding_a_room_stops_when_it_was_left_meanwhile() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let run = common::run();
    let name = format!("lateadd{run}");
    let mut ada = someone(&lab, proxy.url(), &name).await;
    let other = api_login(&lab, &name, PASSWORD).await;
    let space = ada.app.create_space("Studio", &[]).await.unwrap();
    let room = ada.app.create_room(Some("Kiln"), &[], false, None);
    let room = room.await.unwrap();
    ada.is_in(&[&space, &room]).await;
    // Keep this device's membership stale. Only a fresh server read can see the leave.
    ada.app.stop_sync().await;
    let read = "/state/m[.]space[.]child/";
    let hold = proxy
        .add(&json!({ "action": "hold", "method": "GET", "path": read }))
        .await;
    let (result, ()) = tokio::join!(ada.app.add_room_to_space(&space, &room), async {
        proxy
            .wait_for(
                "the space's link asked for",
                &json!({ "path": read }),
                |reads| {
                    reads
                        .iter()
                        .any(|r| r.rule == Some(hold) && r.state == "held")
                        .then_some(())
                },
            )
            .await;
        let left = reqwest::Client::new()
            .post(format!("{lab}/_matrix/client/v3/rooms/{room}/leave"))
            .bearer_auth(&other)
            .json(&json!({}))
            .send()
            .await
            .unwrap();
        assert!(left.status().is_success());
        proxy.remove(hold).await;
    });
    assert!(matches!(result, Err(Error::SpaceChanged)));
    let writes = proxy.log(&json!({ "method": "PUT", "path": read })).await;
    assert!(writes.is_empty(), "the space must not learn the room's ID");
}

/// A space is run as a room is, but for what goes for conversations; and only by who is in it.
#[tokio::test(flavor = "multi_thread")]
async fn space_settings_keep_message_levels_and_require_current_membership() {
    let Some(lab) = lab_url() else { return };
    let run = common::run();
    let mut potter = someone(&lab, &lab, &format!("pottersettings{run}")).await;
    let space = potter.app.create_space("Pottery", &[]).await.unwrap();
    potter.is_in(&[&space]).await;
    let app = &potter.app;

    // (Synapse can tell of a room while it is still making it: who may do what comes after.)
    let mut initial = app.room_settings(&space).await.unwrap().levels;
    for _ in 0..100 {
        if initial.say == Role::Admin {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        initial = app.room_settings(&space).await.unwrap().levels;
    }
    assert_eq!(initial.say, Role::Admin);
    let mut changes = initial;
    changes.invite = if initial.invite == Role::Moderator {
        Role::Member
    } else {
        Role::Moderator
    };
    changes.say = Role::Member;
    changes.delete = if initial.delete == Role::Admin {
        Role::Member
    } else {
        Role::Admin
    };
    changes.topic = Role::Admin;
    app.set_levels(&space, initial, changes).await.unwrap();
    let saved = app.room_settings(&space).await.unwrap().levels;
    assert_eq!((saved.invite, saved.topic), (changes.invite, Role::Admin));
    assert_eq!((saved.name, saved.avatar), (initial.name, initial.avatar));
    assert_eq!((saved.say, saved.delete), (initial.say, initial.delete));

    app.set_room_name(&space, "Studio").await.unwrap();
    app.set_joining(&space, Joining::Anyone).await.unwrap();
    wait_for(&mut potter.list, "the renamed space", |list| {
        (find(list, &space)?.name == "Studio").then_some(())
    })
    .await;
    let app = &potter.app;
    while_locked(app, async || {
        for result in [
            app.set_room_name(&space, "Hidden").await,
            app.set_room_topic(&space, "Hidden").await,
            app.set_joining(&space, Joining::Invited).await,
            app.set_levels(&space, saved, initial).await,
            app.reset_levels(&space).await,
        ] {
            assert!(matches!(result, Err(Error::ParentalControl)));
        }
    })
    .await;
    let after = app.room_settings(&space).await.unwrap();
    assert_eq!(after.joining, Joining::Anyone);
    assert_eq!(after.levels, saved);
    assert!(app.leave_space(&space, &[]).await.unwrap().space_left);
    potter.is_out_of(&[&space]).await;
    assert!(matches!(
        potter.app.set_room_topic(&space, "Late").await,
        Err(Error::SpaceChanged)
    ));
}

/// Only what was changed on the page is written: a level between the roles stays what it was,
/// and what another device changed meanwhile is not undone.
#[tokio::test(flavor = "multi_thread")]
async fn setting_one_role_leaves_the_other_levels_alone() {
    let Some(lab) = lab_url() else { return };
    let run = common::run();
    let mut mies = someone(&lab, &lab, &format!("levels{run}")).await;
    let room = mies.app.create_room(Some("Kiln"), &[], false, None);
    let room = room.await.unwrap();
    mies.is_in(&[&room]).await;
    let at = token(&mies.app);
    let kind = "m.room.power_levels";
    let (_, mut levels) = state(&lab, &at, &room, kind, "").await;
    levels["kick"] = json!(75);
    levels["events"]["m.room.topic"] = json!(60);
    let put = reqwest::Client::new()
        .put(format!(
            "{lab}/_matrix/client/v3/rooms/{room}/state/{kind}/"
        ))
        .bearer_auth(&at)
        .json(&levels)
        .send()
        .await
        .unwrap();
    assert!(put.status().is_success());
    let app = &mies.app;
    let mut now = app.room_settings(&room).await.unwrap().levels;
    for _ in 0..100 {
        if now.remove == Role::Admin {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        now = app.room_settings(&room).await.unwrap().levels;
    }
    assert_eq!(now.remove, Role::Admin);
    let mut wanted = now;
    wanted.invite = Role::Moderator;
    wanted.settings = Role::Admin;
    app.set_levels(&room, now, wanted).await.unwrap();
    let (_, after) = state(&lab, &at, &room, kind, "").await;
    assert_eq!(after["invite"], 50);
    assert_eq!(after["state_default"], 100);
    assert_eq!(after["kick"], 75);
    assert_eq!(after["events"]["m.room.topic"], 60);
    assert_eq!(after["events"]["m.room.name"], 50);
    assert_eq!(app.room_settings(&room).await.unwrap().levels, wanted);

    // Put back, that level goes too, and the topic's with it; a level that the page does not
    // show, and who has which role, stay. (A server may leave out what is the usual.)
    app.reset_levels(&room).await.unwrap();
    let (_, reset) = state(&lab, &at, &room, kind, "").await;
    let level = |what: &str, usual: i64| reset[what].as_i64().unwrap_or(usual);
    assert_eq!((level("kick", 50), level("invite", 0)), (50, 0));
    assert_eq!(level("state_default", 50), 50);
    for what in ["m.room.name", "m.room.topic", "m.room.avatar"] {
        assert_eq!(
            reset["events"][what].as_i64().unwrap_or(50),
            50,
            "{what}: {reset}"
        );
    }
    assert_eq!(reset["users"], after["users"]);
    assert_eq!(
        reset["events"]["m.room.tombstone"],
        after["events"]["m.room.tombstone"]
    );
}

const PICTURE: &[u8] = include_bytes!("../../../tests/fixtures/picture.png");

/// The packs offered in `room` for a message, those that rooms hold: each by the picture in
/// it, and the space it comes through.
async fn offered(app: &App, room: &str) -> Vec<(String, Option<String>)> {
    let packs = app.emoticon_packs(room).await.unwrap();
    packs
        .into_iter()
        .filter(|pack| pack.room_id.is_some())
        .map(|pack| (pack.images[0].name.clone(), pack.space))
        .collect()
}

/// The packs of a room's space, and of that space's space, are offered in the room to who is
/// in those too: after the room's own, saying where they come from. In a room made in the
/// space, and in one added to it.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn the_packs_of_a_rooms_spaces_are_offered_in_it() {
    let Some(lab) = lab_url() else { return };
    let run = common::run();
    let mut ada = someone(&lab, &lab, &format!("packada{run}")).await;
    let mut ben = someone(&lab, &lab, &format!("packben{run}")).await;
    let guild = ada.app.create_space("Guild", &[]).await.unwrap();
    let kiln = ada.app.create_space("Kiln", &[]).await.unwrap();
    ada.is_in(&[&guild, &kiln]).await;
    let shelf = ada
        .app
        .create_room(Some("Shelf"), &[], false, Some(&kiln))
        .await
        .unwrap();
    // One that was added to the space, and says nothing of a space itself.
    let attic = ada.app.create_room(Some("Attic"), &[], false, None);
    let attic = attic.await.unwrap();
    ada.is_in(&[&shelf, &attic]).await;
    ada.app.add_room_to_space(&kiln, &attic).await.unwrap();

    let at = token(&ada.app);
    let put = async |room: &str, kind: &str, key: &str, content: Value| {
        let put = reqwest::Client::new()
            .put(format!(
                "{lab}/_matrix/client/v3/rooms/{room}/state/{kind}/{key}"
            ))
            .bearer_auth(&at)
            .json(&content)
            .send()
            .await
            .unwrap();
        assert!(put.status().is_success(), "{kind}: {}", put.status());
    };
    let picture = ada
        .app
        .upload_for_pack("image/png", PICTURE.to_vec())
        .await
        .unwrap();
    let pack = |name: &str| json!({ "images": { name: { "url": picture } } });
    put(&shelf, "m.room.image_pack", "", pack("bowl")).await;
    put(&kiln, "m.room.image_pack", "clay", pack("flame")).await;
    // As packs were called before Matrix had them.
    put(&guild, "im.ponies.room_emotes", "old", pack("seal")).await;
    // The kiln says it is in the guild, which does not list it: ada runs both.
    let via = json!({ "via": [server_of(&ada.id)], "canonical": true });
    put(&kiln, "m.space.parent", &guild, via).await;

    let own = ("bowl".to_owned(), None);
    let of = |name: &str, space: &str| (name.to_owned(), Some(space.to_owned()));
    let all = [own.clone(), of("flame", "Kiln"), of("seal", "Guild")];
    let until = async |app: &App, room: &str, expected: &[(String, Option<String>)]| {
        for _ in 0..100 {
            if offered(app, room).await == expected {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert_eq!(offered(app, room).await, expected);
    };
    until(&ada.app, &shelf, &all).await;
    until(&ada.app, &attic, &all[1..]).await;

    // Ben is in the room alone; then in its space; then in the space above it as well.
    ben.invited_by(&ada, &shelf).await;
    until(&ben.app, &shelf, &all[..1]).await;
    ben.invited_by(&ada, &kiln).await;
    until(&ben.app, &shelf, &all[..2]).await;
    ben.invited_by(&ada, &guild).await;
    until(&ben.app, &shelf, &all).await;
    let packs = ben.app.image_packs(&shelf).await.unwrap();
    assert!(
        packs[1..]
            .iter()
            .all(|pack| !pack.may_change && !pack.everywhere)
    );
    assert_eq!(packs[2].room_id.as_deref(), Some(kiln.as_str()));

    // One is written by its name, as the room's own.
    let (tell, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = ben.app.open_timeline(&shelf, tell).await.unwrap();
    timeline
        .send_message("so hot :flame: :bowl:", &[])
        .await
        .unwrap();
    wait_for(&mut items, "the message with both pictures", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                body: EventBody::Text { html, .. },
                ..
            } => (html.as_deref()?.matches("data-mx-emoticon").count() == 2).then_some(()),
            _ => None,
        })
    })
    .await;

    // What is allowed under the parental lock is this room, not its spaces.
    ben.app.set_parental_code("24680").await.unwrap();
    ben.app
        .set_parental(true, vec![shelf.clone()], vec![])
        .await
        .unwrap();
    assert!(ben.app.lock_parental().locked);
    assert_eq!(offered(&ben.app, &shelf).await, all[..1]);
    ben.app.unlock_parental("24680").unwrap();
    ben.app.set_parental(false, vec![], vec![]).await.unwrap();

    // Taken along, a pack is no longer there because of the space: first, once, everywhere.
    let elsewhere = ben.app.create_room(Some("Notes"), &[], false, None);
    let elsewhere = elsewhere.await.unwrap();
    assert_eq!(offered(&ben.app, &elsewhere).await, []);
    ben.app
        .set_pack_everywhere(&kiln, "clay", true)
        .await
        .unwrap();
    let along = ("flame".to_owned(), None);
    assert_eq!(
        offered(&ben.app, &shelf).await,
        [along.clone(), own.clone(), of("seal", "Guild")]
    );
    assert_eq!(offered(&ben.app, &elsewhere).await, [along]);
    ben.app
        .set_pack_everywhere(&kiln, "clay", false)
        .await
        .unwrap();
    assert_eq!(offered(&ben.app, &shelf).await, all);

    // Out of the space, its packs are gone, and with it the way to the one above.
    assert!(ben.app.leave_space(&kiln, &[]).await.unwrap().space_left);
    ben.is_out_of(&[&kiln]).await;
    until(&ben.app, &shelf, &all[..1]).await;
}
