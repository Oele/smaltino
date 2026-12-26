//! A request to verify that reaches a device before the device knows who asks: the asker's
//! keys are not there yet, or the key to the message itself is not. The device takes it up as
//! soon as it can, and the one who asked notices nothing of it.
//!
//! The ordinary way there is the best reason to verify somebody again: they have started over,
//! with a new identity on a new device. (What the SDK's crypto machine does with such a request
//! is tried out without a server in `src/verification.rs`.)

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
    /// it cannot take up yet.
    async fn asked_too_early(&mut self, proxy: &Proxy) {
        let before = requests(&self.ada_items.borrow()).len();
        self.ada
            .request_verification_of_person(self.ben_id.as_str())
            .await
            .unwrap();
        let asked = wait_for(&mut self.ada_items, "asked to verify again", |items| {
            requests(items).get(before).cloned()
        })
        .await;
        let brings_it = brought(&self.ben, &regex(&asked));
        let delivered = proxy
            .wait_for("the request, at the new device", &brings_it, |answers| {
                answers.iter().find(|a| a.state == "done").map(|a| a.id)
            })
            .await;
        let next = json!({
            "path": SYNC, "body": ROOM_LIST, "token": token(&self.ben), "since": delivered,
        });
        proxy
            .wait_for("the new device done with that answer", &next, |next| {
                (!next.is_empty()).then_some(())
            })
            .await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(*self.ben_stage.borrow(), Verification::Idle);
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
        two.asked_too_early(&proxy).await;
        if ignored {
            two.ben
                .set_ignored(two.ada_id.as_str(), true)
                .await
                .unwrap();
        } else {
            two.ada.end_verification().await;
            // (Its end on its way to the new device.)
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        proxy.remove(two.untold).await;
        // By now her devices would be known, had it gone on asking for them, and are known all
        // the same, asked for here.
        tokio::time::sleep(Duration::from_secs(5)).await;
        let encryption = two.ben.client().encryption();
        encryption.request_user_identity(&two.ada_id).await.unwrap();
        wait_until_known(&two.ben, &two.ada).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        let saw = two.ben_saw.borrow().clone();
        assert_eq!(saw, [Verification::Idle], "ignored: {ignored}");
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
    tokio::time::sleep(Duration::from_millis(500)).await;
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

/// `id` as a regular expression that finds it.
fn regex(id: &str) -> String {
    id.replace('$', r"\$").replace('.', r"\.")
}
