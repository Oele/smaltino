//! Joining a room that the server takes long over, as it does over a large room on another
//! server (`src/joins.rs`): with a proxy between the core and the homeserver
//! (`scripts/lab-proxy.py`) that lets the request wait, or answers what a proxy or a busy
//! server says meanwhile. No room elsewhere is joined for it.
//!
//! They run like the tests in `lab.rs`, when `SMALTINO_LAB_URL` is set, and need `python3`.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use smaltino_core::{App, Failure, Membership, RoomListHandle, RoomSummary, StoreConfig};
use tokio::sync::watch;

mod common;
use common::{
    Proxy, api_create_public_room, api_login, find, lab_url, register, syncing, token, wait_for,
};

/// The request to join, as the `path` of a proxy rule: by address or ID, or by invitation.
const JOIN: &str = r"/(?:rooms/[^/?]+/join|join/[^/?]+)(?:\?.*)?$";
/// What a proxy before a homeserver says when its own time is up: no Matrix error.
const TIME_UP: &str = "<html><h1>504 Gateway Time-out</h1></html>";
const PASSWORD: &str = "joins-secret-1";

/// Someone signed in through a proxy, and a public room of someone else's.
struct Joining {
    lab: String,
    proxy: Proxy,
    app: App,
    _rooms: RoomListHandle,
    list: watch::Receiver<Vec<RoomSummary>>,
    /// The room's owner, over the plain API.
    host: String,
    room: String,
    address: String,
    _dir: tempfile::TempDir,
}

/// `waited`, which has to come to an end within a minute.
async fn within<R>(what: &str, waited: impl Future<Output = R>) -> R {
    tokio::time::timeout(Duration::from_mins(1), waited)
        .await
        .unwrap_or_else(|_| panic!("no end to {what} within a minute"))
}

/// `who` makes the names of the test's users and room its own.
async fn joining(who: &str) -> Option<Joining> {
    let lab = lab_url()?;
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (host_name, guest_name) = (format!("jhost{who}{run}"), format!("jguest{who}{run}"));
    let host_id = register(&lab, &host_name, PASSWORD).await;
    register(&lab, &guest_name, PASSWORD).await;
    let host = api_login(&lab, &host_name, PASSWORD).await;
    let alias = format!("large-{who}-{run}");
    let room = api_create_public_room(&lab, &host, &format!("Large {who} {run}"), &alias).await;
    let address = format!("#{alias}:{}", host_id.server_name());
    let (app, rooms, list) = syncing(&store, proxy.url(), &guest_name, PASSWORD).await;
    Some(Joining {
        lab,
        proxy,
        app,
        _rooms: rooms,
        list,
        host,
        room,
        address,
        _dir: dir,
    })
}

impl Joining {
    /// The requests to join that the proxy saw, by what each was answered.
    async fn asked(&self) -> Vec<Option<u16>> {
        let joins = json!({ "path": JOIN, "token": token(&self.app) });
        let passed = self.proxy.log_settled(&joins).await;
        passed.iter().map(|p| p.status).collect()
    }

    /// Joins the room by its address; with an end to it, where it would go on for long.
    async fn join(&self) -> Result<String, smaltino_core::Error> {
        within("the join", self.app.join(&self.address)).await
    }

    async fn rule(&self, mut rule: Value) -> u64 {
        rule["path"] = json!(JOIN);
        rule["token"] = json!(token(&self.app));
        self.proxy.add(&rule).await
    }

    /// Joins as the user behind the core's back: what the server does of a join it was asked
    /// for, while the core's own request is told something else.
    async fn joined_at_the_server(&self) {
        self.post(&token(&self.app), &format!("join/{}", self.room), json!({}))
            .await;
    }

    async fn post(&self, token: &str, path: &str, body: Value) -> Value {
        let answer = reqwest::Client::new()
            .post(format!("{}/_matrix/client/v3/{path}", self.lab))
            .bearer_auth(token)
            .json(&body)
            .send()
            .await
            .expect("lab server reachable");
        assert!(answer.status().is_success(), "{path}: {}", answer.status());
        answer.json().await.expect("a JSON response")
    }

    async fn in_the_list(&mut self) -> RoomSummary {
        let room = self.room.clone();
        wait_for(&mut self.list, "the room in the list", |rooms| {
            find(rooms, &room)
                .filter(|r| r.membership == Membership::Joined)
                .cloned()
        })
        .await
    }
}

/// A room looked at before it is joined that the server cannot tell of in time, as it asks
/// servers that do not answer: given up after some twenty seconds, for the app to say so. The
/// room can be joined all the same.
#[tokio::test(flavor = "multi_thread")]
async fn a_preview_that_does_not_come_is_given_up() {
    let Some(mut it) = joining("preview").await else {
        return;
    };
    let telling = json!({ "action": "stall", "path": "summary", "token": token(&it.app) });
    it.proxy.add(&telling).await;
    let begun = Instant::now();
    let seen = tokio::time::timeout(Duration::from_secs(28), it.app.room_preview(&it.address))
        .await
        .expect("an end to the looking within 28 s");
    let took = begun.elapsed();
    assert!(
        matches!(seen, Err(smaltino_core::Error::RoomNotTold)),
        "{seen:?}"
    );
    assert!(took > Duration::from_secs(15), "given up after {took:?}");

    assert_eq!(it.join().await.unwrap(), it.room);
    it.in_the_list().await;
}

/// A join the server takes longer over than the half minute that other requests get: waited
/// for, with one request, not failed and not asked again.
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_join_is_waited_for() {
    let Some(mut it) = joining("slow").await else {
        return;
    };
    it.rule(json!({ "action": "stall", "seconds": 34 })).await;
    let begun = Instant::now();
    let joined = it.join().await;
    let took = begun.elapsed();
    assert_eq!(joined.unwrap(), it.room);
    assert!(took > Duration::from_secs(33), "joined after {took:?}");
    assert_eq!(it.asked().await, [Some(200)]);
    it.in_the_list().await;
}

/// A server that says a join is in progress already (an earlier request of this user's, given
/// up by a page loaded anew): no failure, asked again until it is through.
#[tokio::test(flavor = "multi_thread")]
async fn a_join_in_progress_is_asked_about_until_it_is_through() {
    let Some(mut it) = joining("again").await else {
        return;
    };
    it.rule(json!({
        "action": "answer", "status": 403, "times": 2,
        "json": { "errcode": "M_FORBIDDEN", "error": "a join to this room is already in progress" },
    }))
    .await;
    assert_eq!(it.join().await.unwrap(), it.room);
    assert_eq!(it.asked().await, [Some(403), Some(403), Some(200)]);
    it.in_the_list().await;
}

/// A proxy whose time is up while the server goes on joining: no failure. Asked again, the
/// server says that the user is in the room.
#[tokio::test(flavor = "multi_thread")]
async fn a_proxy_that_gives_up_first_is_no_refusal() {
    let Some(mut it) = joining("proxy").await else {
        return;
    };
    it.rule(json!({ "action": "drop", "status": 504, "times": 1, "json": TIME_UP }))
        .await;
    assert_eq!(it.join().await.unwrap(), it.room);
    let asked = it.asked().await;
    assert_eq!(asked.first(), Some(&Some(504)), "{asked:?}");
    it.in_the_list().await;
}

/// The same where the proxy gives up every time: sync brings the room, which ends the join.
#[tokio::test(flavor = "multi_thread")]
async fn a_join_whose_answer_never_comes_ends_with_sync() {
    let Some(mut it) = joining("sync").await else {
        return;
    };
    it.rule(json!({ "action": "answer", "status": 504, "json": TIME_UP }))
        .await;
    let (joined, ()) = tokio::join!(it.join(), async {
        it.proxy
            .wait_for("the proxy giving up", &json!({ "path": JOIN }), |asked| {
                asked.iter().any(|a| a.status == Some(504)).then_some(())
            })
            .await;
        it.joined_at_the_server().await;
    });
    assert_eq!(joined.unwrap(), it.room);
    let asked = it.asked().await;
    assert!(asked.iter().all(|a| *a != Some(200)), "{asked:?}");
    it.in_the_list().await;
}

/// The same for an invitation to talk, which the user accepts: the conversation is listed as
/// one of two, which the server's answer would have led to.
#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_accepted_without_an_answer_is_still_a_direct_chat() {
    let Some(mut it) = joining("direct").await else {
        return;
    };
    let guest = it.app.user_id().to_owned();
    let made = json!({ "preset": "trusted_private_chat", "is_direct": true, "invite": [guest] });
    let host = it.host.clone();
    it.room = it.post(&host, "createRoom", made).await["room_id"]
        .as_str()
        .expect("a room ID")
        .to_owned();
    let room = it.room.clone();
    wait_for(&mut it.list, "the invitation", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited && r.inviter.is_some())
            .map(|_| ())
    })
    .await;
    it.rule(json!({ "action": "answer", "status": 504, "json": TIME_UP }))
        .await;
    let (joined, ()) = tokio::join!(within("the join", it.app.join_room(&it.room)), async {
        it.proxy
            .wait_for("the proxy giving up", &json!({ "path": JOIN }), |asked| {
                asked.iter().any(|a| a.status == Some(504)).then_some(())
            })
            .await;
        it.joined_at_the_server().await;
    });
    joined.unwrap();
    wait_for(&mut it.list, "a conversation of two", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Joined && r.is_direct)
            .map(|_| ())
    })
    .await;
}

/// A conversation of two that was just made is one before any sync says so: an app shows it
/// with what such a conversation has, not with a room's settings, and asked for once more it is
/// the same one. (Until sync had brought back what the SDK wrote down of it, it was a room of
/// two, and asking again made another.)
#[tokio::test(flavor = "multi_thread")]
async fn a_conversation_of_two_is_one_before_sync_says_so() {
    let Some(mut it) = joining("made").await else {
        return;
    };
    let peer = register(&it.lab, &format!("jpeer{}", common::run()), PASSWORD).await;
    let sync = json!({ "action": "hold", "path": "/sync", "token": token(&it.app) });
    it.proxy.add(&sync).await;
    let room = it.app.start_direct_chat(peer.as_str()).await.unwrap();
    let made = wait_for(
        &mut it.list,
        "the conversation of two, without a sync",
        |rooms| find(rooms, &room).filter(|r| r.is_direct).cloned(),
    )
    .await;
    assert_eq!(made.direct_with.as_deref(), Some(peer.as_str()));
    let again = it.app.start_direct_chat(peer.as_str()).await.unwrap();
    assert_eq!(again, room, "a second conversation with the same person");
}

/// What the homeserver itself says of a join is told at once, and it is not asked again: a room
/// one may not join, and one that it could not join through any server; also after a proxy gave
/// up on the request before.
#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_is_told_at_once() {
    let Some(it) = joining("refused").await else {
        return;
    };
    let host = it.host.clone();
    let made = json!({ "name": "Shut", "preset": "private_chat" });
    let shut = it.post(&host, "createRoom", made).await["room_id"]
        .as_str()
        .expect("a room ID")
        .to_owned();
    let begun = Instant::now();
    let refused = it.app.join(&shut).await.expect_err("not invited");
    assert!(
        matches!(refused.failure(), Failure::Refused(Some(_))),
        "{refused:?}"
    );
    assert_eq!(it.asked().await.len(), 1);

    let nowhere = json!({ "errcode": "M_UNKNOWN", "error": "no server could be reached" });
    let gone = it
        .rule(json!({ "action": "answer", "status": 502, "json": nowhere }))
        .await;
    let refused = it.join().await.expect_err("no server left");
    assert_eq!(
        refused.failure(),
        Failure::Refused(Some("no server could be reached".to_owned()))
    );
    assert_eq!(it.asked().await.len(), 2);
    assert!(
        begun.elapsed() < Duration::from_secs(5),
        "told after {:?}",
        begun.elapsed()
    );

    it.proxy.remove(gone).await;
    it.rule(json!({ "action": "answer", "status": 504, "times": 1, "json": TIME_UP }))
        .await;
    it.rule(json!({ "action": "answer", "status": 502, "json": nowhere }))
        .await;
    let refused = it
        .app
        .join(&it.address)
        .await
        .expect_err("refused in the end");
    assert!(
        matches!(refused.failure(), Failure::Refused(Some(_))),
        "{refused:?}"
    );
    assert_eq!(it.asked().await.len(), 4);
}
