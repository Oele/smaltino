//! A request to verify that reaches a device before the device knows who asks: the asker's
//! keys are not there yet, or the key to the message itself is not. The device takes it up as
//! soon as it can, and the one who asked notices nothing of it.
//!
//! The ordinary way there is the best reason to verify somebody again: they have started over,
//! with a new identity on a new device. (What the SDK's crypto machine does with such a request
//! is tried out without a server in `src/verification_early_tests.rs`.)

use matrix_sdk::ruma::OwnedUserId;
use smaltino_core::Subscription;

use super::*;

const ADAS: &str = "ada-secret-1";
const BENS: &str = "ben-secret-1";

/// Ada, who had verified Ben; and Ben, who has started over with a new identity on a device
/// made a moment ago, behind the proxy, which is not told of Ada's devices yet.
struct StartedOver {
    ada: App,
    ada_id: OwnedUserId,
    /// The conversation of the two.
    room: String,
    ada_stage: watch::Receiver<Verification>,
    /// All that Ada has been shown of a verification since she had verified Ben.
    ada_saw: watch::Receiver<Vec<Verification>>,
    ada_items: watch::Receiver<Vec<TimelineItem>>,
    ben: App,
    ben_id: OwnedUserId,
    ben_stage: watch::Receiver<Verification>,
    ben_saw: watch::Receiver<Vec<Verification>>,
    /// The rule that keeps Ada's devices from Ben's new one.
    untold: u64,
    _kept: (Vec<Subscription>, [RoomListHandle; 2], TimelineHandle),
}

/// The requests to verify in a conversation, the first one first.
fn requests(items: &[TimelineItem]) -> Vec<String> {
    let mut requests = Vec::new();
    for item in items {
        if let TimelineItem::Event {
            body: EventBody::VerificationRequest,
            event_id: Some(id),
            ..
        } = item
        {
            requests.push(id.clone());
        }
    }
    requests
}

/// Waits until both are done, having seen the same emoji and said so.
async fn verify(
    (asker, asker_stage): (&App, &mut watch::Receiver<Verification>),
    (accepter, accepter_stage): (&App, &mut watch::Receiver<Verification>),
) {
    let (one, other) = accept_until_comparing(accepter, accepter_stage, asker_stage).await;
    assert_eq!(one, other);
    asker.confirm_verification().await.unwrap();
    accepter.confirm_verification().await.unwrap();
    for stage in [asker_stage, accepter_stage] {
        wait_for(stage, "done", |stage| {
            (*stage == Verification::Done).then_some(())
        })
        .await;
    }
}

/// Waits until `app` holds the identity of `user` as verified, or as one that was.
async fn stands(app: &App, user: &UserId, verified: bool) {
    let started = std::time::Instant::now();
    loop {
        let identity = app.client().encryption().get_user_identity(user).await;
        let found = identity.unwrap().is_some_and(|identity| {
            identity.is_verified() == verified && identity.has_verification_violation() != verified
        });
        if found {
            return;
        }
        assert!(
            started.elapsed() < TIMEOUT,
            "{user} never stood as verified: {verified}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn started_over(lab: &str, proxy: &Proxy, dirs: &[tempfile::TempDir; 2]) -> StartedOver {
    // (Another pair for each test of the program: they run side by side.)
    static PAIRS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let run = common::run();
    let pair = PAIRS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let (ada_name, ben_name) = (
        format!("earlyada{pair}{run}"),
        format!("earlyben{pair}{run}"),
    );
    let ada_id = register(lab, &ada_name, ADAS).await;
    let ben_id = register(lab, &ben_name, BENS).await;
    let store = store_in(&dirs[0]);
    let (ada, ada_sub, mut ada_rooms) = syncing(&store, lab, &ada_name, ADAS).await;
    let (old, _old_sub, mut old_rooms) = syncing(&store, lab, &ben_name, BENS).await;
    for app in [&ada, &old] {
        let (_sub, mut state) = security(app);
        wait_for(&mut state, "the device trusted", is_trusted).await;
    }

    // Their conversation, and Ada verifies Ben.
    let room = ada.start_direct_chat(ben_id.as_str()).await.unwrap();
    wait_for(&mut old_rooms, "the invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    old.join_room(&room).await.unwrap();
    wait_for(&mut ada_rooms, "the conversation of two", |rooms| {
        find(rooms, &room).filter(|room| room.is_direct).map(|_| ())
    })
    .await;
    let (on_items, ada_items) = channel::<Vec<TimelineItem>>();
    let ada_timeline = ada.open_timeline(&room, on_items).await.unwrap();
    let (ada_sub_stage, mut ada_stage) = verification(&ada);
    let (_old_sub_stage, mut old_stage) = verification(&old);
    wait_until_known(&ada, &old).await;
    wait_until_known(&old, &ada).await;
    ada.request_verification_of_person(ben_id.as_str())
        .await
        .unwrap();
    verify((&ada, &mut ada_stage), (&old, &mut old_stage)).await;
    stands(&ada, &ben_id, true).await;
    ada.end_verification().await;
    old.end_verification().await;

    // Ben's new device. What it hears of Ada's keys is without her devices.
    let untold = json!({
        "action": "strip", "path": "/keys/query$", "member": ["device_keys", ada_id],
    });
    let untold = proxy.add(&untold).await;
    let (ben, ben_sub, mut ben_rooms) =
        syncing(&store_in(&dirs[1]), proxy.url(), &ben_name, BENS).await;
    match ben.reset_identity().await.unwrap() {
        smaltino_core::IdentityReset::Password => {}
        other => panic!("the lab's servers ask for the password before a reset, not {other:?}"),
    }
    ben.confirm_identity_reset(Some(BENS.to_owned()))
        .await
        .unwrap();
    let (_sub, mut state) = security(&ben);
    wait_for(&mut state, "the new device vouches for Ben", |s| {
        s.as_ref()
            .filter(|s| s.device == DeviceTrust::Verified)
            .map(|_| ())
    })
    .await;
    wait_for(&mut ben_rooms, "the conversation, on it", |rooms| {
        find(rooms, &room)
            .filter(|room| room.membership == Membership::Joined)
            .map(|_| ())
    })
    .await;
    // Ada is told that Ben is not who he was, and knows his new device.
    stands(&ada, &ben_id, false).await;
    wait_until_known(&ada, &ben).await;
    let (ben_sub_stage, ben_stage) = verification(&ben);
    let (on_stage, ben_saw) = collecting::<Verification>();
    let ben_seeing = ben.subscribe_verification(on_stage);
    let (on_stage, ada_saw) = collecting::<Verification>();
    let ada_seeing = ada.subscribe_verification(on_stage);
    StartedOver {
        ada,
        ada_id,
        room,
        ada_stage,
        ada_saw,
        ada_items,
        ben,
        ben_id,
        ben_stage,
        ben_saw,
        untold,
        _kept: (
            vec![ada_sub_stage, ben_sub_stage, ben_seeing, ada_seeing],
            [ada_sub, ben_sub],
            ada_timeline,
        ),
    }
}

impl StartedOver {
    /// Ada asks to verify again, and Ben's device is done with the answer that brings it, which
    /// it cannot take up yet. The ID of what she asked with.
    async fn asked_too_early(&mut self, proxy: &Proxy) -> String {
        let before = requests(&self.ada_items.borrow()).len();
        self.ada
            .request_verification_of_person(self.ben_id.as_str())
            .await
            .unwrap();
        let asked = wait_for(&mut self.ada_items, "asked to verify again", |items| {
            requests(items).get(before).cloned()
        })
        .await;
        heard(proxy, &self.ben, &asked).await;
        assert_eq!(*self.ben_stage.borrow(), Verification::Idle);
        asked
    }

    /// Ada gives up what she asked with `asked`, and Ben's device has heard that too.
    async fn given_up(&self, lab: &str, proxy: &Proxy, asked: &str) {
        self.ada.end_verification().await;
        let latest = format!("rooms/{}/messages?dir=b&limit=1", self.room);
        let hers = token(&self.ada);
        let started = std::time::Instant::now();
        let end = loop {
            let answer = api(lab, &hers, reqwest::Method::GET, &latest, json!({})).await;
            let id = answer["chunk"][0]["event_id"].as_str().unwrap_or_default();
            if !id.is_empty() && id != asked {
                break id.to_owned();
            }
            assert!(started.elapsed() < TIMEOUT, "she never said its end");
            tokio::time::sleep(Duration::from_millis(50)).await;
        };
        heard(proxy, &self.ben, &end).await;
    }

    /// Ben's new device is not asked to verify, though it knows Ada's devices by now.
    async fn never_asked(&self, proxy: &Proxy, what: &str) {
        proxy.remove(self.untold).await;
        // By now her devices would be known, had it gone on asking for them, and are known all
        // the same, asked for here.
        tokio::time::sleep(Duration::from_secs(5)).await;
        let encryption = self.ben.client().encryption();
        encryption
            .request_user_identity(&self.ada_id)
            .await
            .unwrap();
        wait_until_known(&self.ben, &self.ada).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        let saw = self.ben_saw.borrow().clone();
        assert_eq!(saw, [Verification::Idle], "{what}");
    }

    /// The request is on Ben's new device without having been asked again, and the two verify
    /// each other. Ada was told of nothing but that.
    async fn verified_again(&mut self) {
        wait_for(
            &mut self.ben_stage,
            "the request taken up on the new device",
            |stage| {
                matches!(stage, Verification::Requested { user_id, .. } if *user_id == self.ada_id)
                    .then_some(())
            },
        )
        .await;
        verify(
            (&self.ada, &mut self.ada_stage),
            (&self.ben, &mut self.ben_stage),
        )
        .await;
        stands(&self.ada, &self.ben_id, true).await;
        let asked = requests(&self.ada_items.borrow());
        assert_eq!(asked.len(), 2, "asked once each time: {asked:?}");
        for saw in [&self.ada_saw, &self.ben_saw] {
            let saw = saw.borrow();
            let cancelled = |stage: &Verification| matches!(stage, Verification::Cancelled { .. });
            assert!(!saw.iter().any(cancelled), "{saw:?}");
        }
    }
}

/// Someone verified starts over, with a new identity on a new device, and is asked to verify
/// again at once, by someone whose devices that new device has not heard of. The SDK drops such a
/// request ("Could not retrieve the device data for the incoming verification request"), and
/// the one who asked waited for good. Kept, it is taken up as soon as those devices are known.
#[tokio::test(flavor = "multi_thread")]
async fn who_starts_over_is_verified_again_the_first_time() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    let mut two = started_over(&lab, &proxy, &dirs).await;
    two.asked_too_early(&proxy).await;
    proxy.remove(two.untold).await;
    two.verified_again().await;
}

/// The same, with the key that the request is encrypted with behind it too: Ada makes a new one
/// for the new device, and it travels on the other connection. The device used to turn such a
/// request away, and Ada's asked again by itself; then the sync brought the first one again,
/// now that it could be read, and the SDK called both off.
#[tokio::test(flavor = "multi_thread")]
async fn who_starts_over_is_verified_again_the_first_time_with_its_key_late_too() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    let mut two = started_over(&lab, &proxy, &dirs).await;
    let key = brings_a_key(&two.ben);
    let held = proxy
        .add(&with(&key, json!({ "action": "hold", "times": 1 })))
        .await;
    two.asked_too_early(&proxy).await;
    proxy
        .wait_for("the key to the request, kept", &key, one_held)
        .await;
    proxy.release(held).await;
    // Read now, and still nobody that the device knows.
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(*two.ben_stage.borrow(), Verification::Idle);
    proxy.remove(two.untold).await;
    two.verified_again().await;
}

/// A request that waits for its asker's keys shows nothing where the user ignores the asker
/// meanwhile, nor where the asker calls it off meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_that_waits_for_its_askers_keys_is_forgotten_when_it_is_over() {
    async fn over(ignored: bool) {
        let Some(lab) = lab_url() else { return };
        let proxy = Proxy::start(&lab);
        let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
        let mut two = started_over(&lab, &proxy, &dirs).await;
        let asked = two.asked_too_early(&proxy).await;
        if ignored {
            two.ben
                .set_ignored(two.ada_id.as_str(), true)
                .await
                .unwrap();
        } else {
            two.given_up(&lab, &proxy, &asked).await;
        }
        two.never_asked(&proxy, &format!("ignored: {ignored}"))
            .await;
    }
    tokio::join!(over(true), over(false));
}

/// A request that the one who asked has given up, and asked again by itself, comes by a second
/// time with the sync, as it does when a room is opened: the request asked after it goes on. (The
/// SDK took the first one for a new one by then, and called both off.)
#[tokio::test(flavor = "multi_thread")]
async fn a_request_that_comes_by_again_does_not_end_the_one_asked_after_it() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let mut pair = pair(&lab, &proxy, &dir, ["warda", "yannis"], BOTH).await;
    pair.wanda
        .request_verification_of_person(&pair.yusuf_id)
        .await
        .unwrap();
    let room = pair.joined().await;
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let _timeline = pair.wanda.open_timeline(&room, on_items).await.unwrap();
    wait_for(&mut pair.yusuf_stage, "the first request", |stage| {
        matches!(stage, Verification::Requested { is_self: false, .. }).then_some(())
    })
    .await;

    // His answer cannot be read in time: she calls the first one off and asks again.
    let key = brings_a_key(&pair.wanda);
    let held = proxy
        .add(&with(&key, json!({ "action": "hold", "times": 1 })))
        .await;
    pair.yusuf.accept_verification().await.unwrap();
    proxy
        .wait_for("the key to his answer, kept", &key, one_held)
        .await;
    // (On her side first: read in time, it would be taken up.)
    let his = token(&pair.yusuf);
    let latest = format!("rooms/{room}/messages?dir=b&limit=1");
    let latest = api(&lab, &his, reqwest::Method::GET, &latest, json!({})).await;
    let latest = &latest["chunk"][0];
    assert_eq!(latest["sender"], pair.yusuf_id.as_str(), "{latest}");
    let answer = latest["event_id"].as_str().unwrap();
    heard(&proxy, &pair.wanda, answer).await;
    proxy.release(held).await;
    let first = wait_for(&mut items, "asked again", |items| {
        let asked = requests(items);
        (asked.len() == 2).then(|| asked[0].clone())
    })
    .await;
    for stage in [&mut pair.wanda_stage, &mut pair.yusuf_stage] {
        wait_for(stage, "emoji for the second request", emoji_shown).await;
    }

    // The first one comes by again, in the place of what she says.
    let access = token(&pair.yusuf);
    let event = format!("rooms/{room}/event/{first}");
    let event = api(&lab, &access, reqwest::Method::GET, &event, json!({})).await;
    let of_the_room = brought(&pair.yusuf, &regex(&room));
    let again = json!({
        "action": "set", "member": ["rooms", room, "timeline"], "json": [event], "times": 1,
    });
    proxy.add(&with(&of_the_room, again)).await;
    say(&pair.wanda, &room, "are they the same?").await;
    let came = proxy
        .wait_for("the first one, again", &of_the_room, |answers| {
            answers
                .iter()
                .find(|a| a.fault.as_deref() == Some("set") && a.state == "done")
                .map(|a| a.id)
        })
        .await;
    let next = json!({ "path": SYNC, "body": ROOM_LIST, "token": access, "since": came });
    proxy
        .wait_for("that answer dealt with", &next, |next| {
            (!next.is_empty()).then_some(())
        })
        .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    pair.compare_to_the_end().await;
}

/// Waits until `app` is done with the answer of its room list that brings the event `id`.
async fn heard(proxy: &Proxy, app: &App, id: &str) {
    let delivered = proxy
        .wait_for(
            "the event delivered",
            &brought(app, &regex(id)),
            |answers| answers.iter().find(|a| a.state == "done").map(|a| a.id),
        )
        .await;
    let next = json!({
        "path": SYNC, "body": ROOM_LIST, "token": token(app), "since": delivered,
    });
    proxy
        .wait_for("that answer dealt with", &next, |next| {
            (!next.is_empty()).then_some(())
        })
        .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
}

/// How often `app` has asked for the keys of `user`.
async fn asked_for_keys(proxy: &Proxy, app: &App, user: &str) -> usize {
    let asked = json!({ "path": "/keys/query$", "token": token(app), "body": regex(user) });
    proxy.log(&asked).await.len()
}

/// Sends `content` to `room` as an event of `kind`, encrypted where the room is.
async fn send_raw(app: &App, room: &str, kind: &str, content: serde_json::Value) -> String {
    let id = matrix_sdk::ruma::RoomId::parse(room).expect("a room ID");
    let room = app.client().get_room(&id).expect("the room");
    let sent = room.send_raw(kind, content).await.unwrap();
    sent.response.event_id.to_string()
}

/// A cancellation of the request `flow` as some app might write it.
fn cancellation(flow: &str, code: &str) -> serde_json::Value {
    json!({
        "code": code, "reason": "said by somebody",
        "m.relates_to": { "rel_type": "m.reference", "event_id": flow },
    })
}

/// A request from a device that its server never shows is not a way to have this device ask for
/// keys without a pause: not where every answer has a device in it that was not in the one before
/// (a server of ill will can do that; here the proxy does), nor by asking to verify over and over.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_never_comes_is_asked_for_now_and_then() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (bo, eve) = (format!("earlybo{run}"), format!("earlyeve{run}"));
    let bo_id = register(&lab, &bo, BENS).await;
    let eve_id = register(&lab, &eve, ADAS).await;
    let (here, _here_sub, _here_rooms) = syncing(&store, proxy.url(), &bo, BENS).await;
    let (_sub, mut state) = security(&here);
    wait_for(&mut state, "the device trusted", is_trusted).await;
    let mut kept = Vec::new();
    let mut devices = Vec::new();
    for _ in 0..2 {
        let (app, sub, _rooms) = syncing(&store, &lab, &eve, ADAS).await;
        wait_until_reachable(&lab, &app).await;
        devices.push(app.device_id().to_owned());
        kept.push((app, sub));
    }
    // Of her two devices each answer has the one that the last had not.
    for n in 0..300 {
        let without = json!({
            "action": "strip", "times": 1, "path": "/keys/query$", "token": token(&here),
            "body": regex(eve_id.as_str()), "member": ["device_keys", eve_id, devices[n % 2]],
        });
        proxy.add(&without).await;
    }

    let access = token(&kept[0].0);
    let ask = async |id: String| {
        let now = matrix_sdk::ruma::MilliSecondsSinceUnixEpoch::now();
        let content = json!({
            "from_device": "NOWHERE", "transaction_id": id, "methods": ["m.sas.v1"],
            "timestamp": now,
        });
        let body = json!({ "messages": { bo_id.as_str(): { here.device_id(): content } } });
        let path = format!("sendToDevice/m.key.verification.request/{id}");
        api(&lab, &access, reqwest::Method::PUT, &path, body).await;
    };
    ask(format!("first{run}")).await;
    tokio::time::sleep(Duration::from_secs(10)).await;
    let asked = asked_for_keys(&proxy, &here, eve_id.as_str()).await;
    eprintln!("asked for her keys {asked} times in ten seconds");
    assert!((1..=5).contains(&asked), "asked {asked} times");

    for n in 0..20 {
        ask(format!("more{n}{run}")).await;
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let more = asked_for_keys(&proxy, &here, eve_id.as_str()).await - asked;
    eprintln!("and {more} times more over twenty requests");
    assert!(more <= 3, "asked {more} times more");
}

/// While the app is paused nothing is asked of the server for a request that waits; it is
/// taken up once the app is back.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_waits_through_a_pause_in_silence() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    let mut two = started_over(&lab, &proxy, &dirs).await;
    two.asked_too_early(&proxy).await;
    two.ben.pause().await.unwrap();
    let before = asked_for_keys(&proxy, &two.ben, two.ada_id.as_str()).await;
    tokio::time::sleep(Duration::from_secs(12)).await;
    let after = asked_for_keys(&proxy, &two.ben, two.ada_id.as_str()).await;
    assert_eq!(after - before, 0, "asked for keys while paused");
    proxy.remove(two.untold).await;
    two.ben.resume().await.unwrap();
    two.verified_again().await;
}

/// Another request, from a device of the same person that never becomes known, does not take the
/// place of the one that waits: that one comes up once its device is known.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_waits_beside_one_of_another_device() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    let mut two = started_over(&lab, &proxy, &dirs).await;
    two.asked_too_early(&proxy).await;
    let another = json!({
        "msgtype": "m.key.verification.request", "body": "asks to verify", "to": two.ben_id,
        "from_device": "NOWHERE", "methods": ["m.sas.v1"],
    });
    let another = send_raw(&two.ada, &two.room, "m.room.message", another).await;
    heard(&proxy, &two.ben, &another).await;
    assert_eq!(*two.ben_stage.borrow(), Verification::Idle);
    proxy.remove(two.untold).await;
    wait_for(&mut two.ben_stage, "the first request", |stage| {
        matches!(stage, Verification::Requested { is_self: false, .. }).then_some(())
    })
    .await;
    verify(
        (&two.ada, &mut two.ada_stage),
        (&two.ben, &mut two.ben_stage),
    )
    .await;
}

/// The one who asked calls it off and writes on while the other device, on which the request
/// waits, is out of reach. That has a room delivered in full from then on, not its latest
/// event alone: so it hears of the end too, and does not ask its user to verify.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_called_off_while_the_device_was_away_does_not_come_up() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    let mut two = started_over(&lab, &proxy, &dirs).await;
    two.asked_too_early(&proxy).await;
    let away = json!({ "action": "fail", "path": SYNC, "token": token(&two.ben) });
    let away = proxy.add(&away).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    two.ada.end_verification().await;
    // (She had verified who he was before he started over: nothing goes to him until that is
    // settled.)
    two.ada
        .withdraw_verification(two.ben.user_id())
        .await
        .unwrap();
    let later = say(&two.ada, &two.room, "later, then").await;
    proxy.remove(away).await;
    heard(&proxy, &two.ben, &later).await;
    two.never_asked(&proxy, "called off while it was away")
        .await;
}

/// Ada and Ben in a conversation, each on a device that can vouch for people, and neither
/// verified; and the recovery key of Ben, for a second device of his.
struct Friends {
    ada: App,
    ben: App,
    ben_name: String,
    ben_id: OwnedUserId,
    recovery: String,
    room: String,
    _kept: [RoomListHandle; 2],
}

impl Friends {
    async fn new(lab: &str, dir: &tempfile::TempDir, names: [&str; 2]) -> Self {
        let run = common::run();
        let [ada_name, ben_name] = names.map(|name| format!("{name}{run}"));
        register(lab, &ada_name, ADAS).await;
        let ben_id = register(lab, &ben_name, BENS).await;
        let store = store_in(dir);
        let (ada, ada_sub, _ada_rooms) = syncing(&store, lab, &ada_name, ADAS).await;
        let (ben, ben_sub, mut ben_rooms) = syncing(&store, lab, &ben_name, BENS).await;
        for app in [&ada, &ben] {
            let (_sub, mut state) = security(app);
            wait_for(&mut state, "the device trusted", is_trusted).await;
        }
        let recovery = ben.new_recovery_key().await.unwrap();
        let room = ada.start_direct_chat(ben_id.as_str()).await.unwrap();
        wait_for(&mut ben_rooms, "the invitation", |rooms| {
            find(rooms, &room).map(|_| ())
        })
        .await;
        ben.join_room(&room).await.unwrap();
        wait_until_known(&ada, &ben).await;
        wait_until_known(&ben, &ada).await;
        Self {
            ada,
            ben,
            ben_name,
            ben_id,
            recovery,
            room,
            _kept: [ada_sub, ben_sub],
        }
    }

    /// Ben signs in on another device, which has the conversation by then.
    async fn another_device(&self, lab: &str, dir: &tempfile::TempDir) -> (App, RoomListHandle) {
        let (new, sub, mut rooms) = syncing(&store_in(dir), lab, &self.ben_name, BENS).await;
        wait_for(&mut rooms, "the conversation, on the new device", |rooms| {
            find(rooms, &self.room).map(|_| ())
        })
        .await;
        (new, sub)
    }
}

/// A verification that went on on another device of the user's does not come up on one that signs
/// in after it, where all of it is read late: its keys come from the backup.
#[tokio::test(flavor = "multi_thread")]
async fn a_verification_done_on_another_device_does_not_come_up() {
    let Some(lab) = lab_url() else { return };
    let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    let friends = Friends::new(&lab, &dirs[0], ["oldada", "oldben"]).await;
    let (ada, old, room) = (&friends.ada, &friends.ben, &friends.room);
    let (_ada_sub_stage, mut ada_stage) = verification(ada);
    let (_old_sub_stage, mut old_stage) = verification(old);
    ada.request_verification_of_person(friends.ben_id.as_str())
        .await
        .unwrap();
    verify((ada, &mut ada_stage), (old, &mut old_stage)).await;
    let started = std::time::Instant::now();
    while backed_up_sessions(&lab, &token(old), room).await < 2 {
        assert!(started.elapsed() < TIMEOUT, "the keys in the backup");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    let (new, _new_sub) = friends.another_device(&lab, &dirs[1]).await;
    let (on_stage, saw) = collecting::<Verification>();
    let _seeing = new.subscribe_verification(on_stage);
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let _timeline = new.open_timeline(room, on_items).await.unwrap();
    new.recover(&friends.recovery).await.unwrap();
    wait_for(&mut items, "the request, readable", |items| {
        (requests(items).len() == 1).then_some(())
    })
    .await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(saw.borrow().clone(), [Verification::Idle]);
}

/// A request comes up on both devices of the one who is asked. Answered on one of them, it is over
/// on the other too, which says so as it does for a device of one's own; and the verification goes
/// on.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_answered_on_one_device_is_over_on_the_other() {
    let Some(lab) = lab_url() else { return };
    let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    let friends = Friends::new(&lab, &dirs[0], ["bothada", "bothben"]).await;
    let (ada, old) = (&friends.ada, &friends.ben);
    let (new, _new_sub) = friends.another_device(&lab, &dirs[1]).await;
    new.recover(&friends.recovery).await.unwrap();
    let (_sub, mut state) = security(&new);
    wait_for(&mut state, "the new device trusted", is_trusted).await;
    // (Nothing has had the new one ask for Ada's devices yet.)
    let ada_id = ada.client().user_id().unwrap().to_owned();
    let encryption = new.client().encryption();
    encryption.request_user_identity(&ada_id).await.unwrap();
    wait_until_known(ada, &new).await;
    wait_until_known(&new, ada).await;
    wait_until_known(&new, old).await;

    let (_ada_sub, mut ada_stage) = verification(ada);
    let (_old_sub, mut old_stage) = verification(old);
    let (_new_sub, mut new_stage) = verification(&new);
    ada.request_verification_of_person(friends.ben_id.as_str())
        .await
        .unwrap();
    for stage in [&mut old_stage, &mut new_stage] {
        wait_for(stage, "the request, on both devices", |stage| {
            matches!(stage, Verification::Requested { is_self: false, .. }).then_some(())
        })
        .await;
    }
    verify((ada, &mut ada_stage), (old, &mut old_stage)).await;
    let reason = wait_for(
        &mut new_stage,
        "over on the other device",
        |stage| match stage {
            Verification::Cancelled {
                reason,
                by_us: false,
            } => Some(reason.clone()),
            _ => None,
        },
    )
    .await;
    assert_eq!(reason, "Another device has answered");
    new.end_verification().await;
    assert_eq!(*ada_stage.borrow(), Verification::Done);
}

/// A third person in the room knows the ID of the request too. What they say of it, read late,
/// ends nothing between the two; nor does it have one of them ask again.
#[tokio::test(flavor = "multi_thread")]
async fn a_verification_is_not_ended_by_somebody_else() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    let mut pair = pair(&lab, &proxy, &dirs[0], ["fenna", "gideon"], BOTH).await;
    let eve = format!("thirdeve{}", common::run());
    let eve_id = register(&lab, &eve, ADAS).await;
    let (eve, _eve_sub, mut eve_rooms) = syncing(&store_in(&dirs[1]), &lab, &eve, ADAS).await;

    pair.wanda
        .request_verification_of_person(&pair.yusuf_id)
        .await
        .unwrap();
    let room = pair.joined().await;
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let _timeline = pair.wanda.open_timeline(&room, on_items).await.unwrap();
    wait_for(&mut pair.yusuf_stage, "the request", |stage| {
        matches!(stage, Verification::Requested { is_self: false, .. }).then_some(())
    })
    .await;
    let flow = wait_for(&mut items, "the request's ID", |items| {
        requests(items).first().cloned()
    })
    .await;
    pair.wanda.invite(&room, eve_id.as_str()).await.unwrap();
    wait_for(&mut eve_rooms, "the third's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    eve.join_room(&room).await.unwrap();
    for app in [&pair.wanda, &pair.yusuf] {
        wait_until_known(&eve, app).await;
        wait_until_known(app, &eve).await;
    }

    // Her word for its end comes before its key.
    let key = brings_a_key(&pair.yusuf);
    let held = proxy
        .add(&with(&key, json!({ "action": "hold", "times": 1 })))
        .await;
    let kind = "m.key.verification.cancel";
    let said = send_raw(&eve, &room, kind, cancellation(&flow, "m.user")).await;
    proxy.wait_for("its key, kept", &key, one_held).await;
    heard(&proxy, &pair.yusuf, &said).await;
    proxy.release(held).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    let stage = pair.yusuf_stage.borrow().clone();
    assert!(matches!(stage, Verification::Requested { .. }), "{stage:?}");

    // He declines, and she says that it was for something he could not read.
    pair.yusuf.end_verification().await;
    wait_for(&mut pair.wanda_stage, "declined", |stage| {
        matches!(stage, Verification::Cancelled { by_us: false, .. }).then_some(())
    })
    .await;
    let unread = cancellation(&flow, "net.oele.smaltino.unread");
    let said = send_raw(&eve, &room, kind, unread).await;
    heard(&proxy, &pair.wanda, &said).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    let stage = pair.wanda_stage.borrow().clone();
    assert!(matches!(stage, Verification::Cancelled { .. }), "{stage:?}");
    assert_eq!(requests(&items.borrow()).len(), 1, "asked again");
}

/// Both ask at once: hers waits on his new device for her keys while he asks her himself. His
/// goes on, and the two verify each other. (Fetching her keys for his took hers up, the SDK
/// ended both, and he was left waiting for an answer to nothing.)
#[tokio::test(flavor = "multi_thread")]
async fn who_asks_somebody_whose_request_waits_is_answered() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    let mut two = started_over(&lab, &proxy, &dirs).await;
    two.asked_too_early(&proxy).await;
    proxy.remove(two.untold).await;
    two.ben
        .request_verification_of_person(two.ada_id.as_str())
        .await
        .unwrap();
    wait_for(&mut two.ada_stage, "his request, at hers", |stage| {
        matches!(stage, Verification::Requested { user_id, .. } if *user_id == two.ben_id)
            .then_some(())
    })
    .await;
    verify(
        (&two.ben, &mut two.ben_stage),
        (&two.ada, &mut two.ada_stage),
    )
    .await;
    stands(&two.ada, &two.ben_id, true).await;
}

/// A Smaltino of before 26 December 2026 turns away a request that it could read only late, and
/// says so: it is asked again, by itself.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_that_an_older_smaltino_turns_away_is_asked_again() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let mut pair = pair(&lab, &proxy, &dir, ["willa", "yan"], 1).await;
    pair.wanda
        .request_verification_of_person(&pair.yusuf_id)
        .await
        .unwrap();
    let room = pair.joined().await;
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let _timeline = pair.wanda.open_timeline(&room, on_items).await.unwrap();
    wait_for(&mut pair.yusuf_stage, "the request", |stage| {
        matches!(stage, Verification::Requested { is_self: false, .. }).then_some(())
    })
    .await;
    let flow = wait_for(&mut items, "the request's ID", |items| {
        requests(items).first().cloned()
    })
    .await;

    // The reason first, and then the end, as it did.
    let unread = cancellation(&flow, "net.oele.smaltino.unread");
    send_raw(&pair.yusuf, &room, "m.key.verification.cancel", unread).await;
    pair.yusuf.end_verification().await;
    wait_for(&mut items, "asked again", |items| {
        (requests(items).len() == 2).then_some(())
    })
    .await;
    wait_for(&mut pair.yusuf_stage, "the second request", |stage| {
        matches!(stage, Verification::Requested { is_self: false, .. }).then_some(())
    })
    .await;
    pair.yusuf.accept_verification().await.unwrap();
    pair.compare_to_the_end().await;
}

/// `id` as a regular expression that finds it.
fn regex(id: &str) -> String {
    id.replace('$', r"\$").replace('.', r"\.")
}
