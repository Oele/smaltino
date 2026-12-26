//! A call through a silence of one of those in it: nothing of theirs reaches the homeserver for
//! a while (all of it waits at the lab proxy), so that the homeserver sends the leave it holds
//! for them, while the SFU has them still, as after a network that fails for a moment or a
//! homeserver that is busy. No media here: the tests say whom the SFU has, as the apps do.
//!
//! On the lab Synapse, which has no SFU, the proxy names one that is not there (nothing
//! connects to it), and it holds no leave for anyone (MSC4140), so the test sends that leave
//! in its place.

use std::time::Instant;

use matrix_sdk::ruma::{EventId, RoomId};
use serde_json::Value;
use smaltino_core::{CallAway, CallKey, CallMember, CallStanding, Subscription};

use super::*;

/// Longer than two looks for the other by a call of two, and the patience it has besides.
const A_WHILE: Duration = Duration::from_secs(14);
/// Within what a hang-up ends the call at the other side.
const AT_ONCE: Duration = Duration::from_secs(3);

/// Someone in the call, on a device of their own behind a proxy of their own.
struct Caller {
    app: App,
    proxy: Proxy,
    rooms: watch::Receiver<Vec<RoomSummary>>,
    rings: watch::Receiver<Vec<Vec<Ring>>>,
    missed: watch::Receiver<Vec<Ring>>,
    call: Option<CallHandle>,
    heard: watch::Receiver<Vec<CallUpdate>>,
    _subscriptions: (RoomListHandle, [Subscription; 2]),
}

impl Caller {
    async fn new(lab: &str, store: &StoreConfig, name: &str) -> Self {
        let sfu = lab_sfu(lab).await;
        let proxy = Proxy::start(lab);
        if !sfu.there {
            SfuNamed::AsSpecified.rules(&proxy, &sfu).await;
        }
        register(lab, name, "outage-secret-1").await;
        let (app, syncing, rooms) = syncing(store, proxy.url(), name, "outage-secret-1").await;
        let (to_rings, rings) = collecting::<Vec<Ring>>();
        let (to_missed, missed) = collecting::<Ring>();
        let ringing = [
            app.subscribe_rings(to_rings),
            app.subscribe_missed_calls(to_missed),
        ];
        Self {
            app,
            proxy,
            rooms,
            rings,
            missed,
            call: None,
            heard: collecting::<CallUpdate>().1,
            _subscriptions: (syncing, ringing),
        }
    }

    fn id(&self) -> &str {
        self.app.user_id()
    }

    fn call(&self) -> &CallHandle {
        self.call.as_ref().expect("in a call")
    }

    async fn join(&mut self, room: &str) {
        let (call, heard) = in_a_call(&self.app, room).await.expect("an SFU to call by");
        self.call = Some(call);
        self.heard = heard;
    }

    /// The call as this device was told of it last.
    fn told(&self) -> (Vec<CallMember>, Vec<CallAway>, Option<String>) {
        told(&self.heard.borrow()).unwrap_or_default()
    }

    /// Whether the call is over here.
    fn ended(&self) -> bool {
        self.heard
            .borrow()
            .iter()
            .any(|u| matches!(u, CallUpdate::Ended { .. }))
    }

    /// Waits until this device is told of a call that `check` finds as it should be.
    async fn sees(
        &mut self,
        what: &str,
        check: impl Fn(&[CallMember], &[CallAway], Option<&str>) -> bool,
    ) {
        wait_for(&mut self.heard, what, |all| {
            let (members, away, left) = told(all)?;
            check(&members, &away, left.as_deref()).then_some(())
        })
        .await;
    }

    /// Tells, as the app does, that the SFU has `others`.
    fn at_sfu(&self, others: &[&str]) {
        let (members, ..) = self.told();
        let there = others
            .iter()
            .map(|who| {
                members
                    .iter()
                    .find(|m| m.user_id == *who)
                    .and_then(|m| m.identities.first().cloned())
                    .expect("an identity on the SFU")
            })
            .collect();
        self.call().at_sfu(Some(there));
    }

    /// Our own keys for the media, in the order they came.
    fn own_keys(&self) -> Vec<CallKey> {
        self.keys(|key| key.own)
    }

    fn keys(&self, which: impl Fn(&CallKey) -> bool) -> Vec<CallKey> {
        self.heard
            .borrow()
            .iter()
            .filter_map(|u| match u {
                CallUpdate::Key { key } => Some(key.clone()),
                _ => None,
            })
            .filter(|key| which(key))
            .collect()
    }

    /// The last request the proxy has noted.
    async fn so_far(&self) -> u64 {
        self.proxy.log(&json!({})).await.last().map_or(0, |p| p.id)
    }

    /// How many messages went to a device of `whom` alone (a key to the media does) since
    /// request `since`.
    async fn sent_to(&self, whom: &str, since: u64) -> usize {
        self.proxy
            .log(&json!({
                "method": "PUT", "path": "/sendToDevice/", "token": token(&self.app),
                "body": whom.replace('.', r"\."), "since": since,
            }))
            .await
            .len()
    }

    /// Nothing of this device's reaches the homeserver from now on, until the rule returned is
    /// taken out: it waits, as on a network that says nothing.
    async fn falls_silent(&self) -> u64 {
        self.proxy
            .add(&json!({ "action": "stall", "token": token(&self.app) }))
            .await
    }

    /// The homeserver has ended this device's membership of the call in `room`, not having heard
    /// from it; or is not one that does, and the test does it.
    async fn given_up(&self, lab: &str, room: &str) {
        let at = format!("{lab}/_matrix/client/v3/rooms/{room}/state");
        let http = reqwest::Client::new();
        let theirs = async || {
            let state: Vec<serde_json::Value> = http
                .get(&at)
                .bearer_auth(token(&self.app))
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            state
                .into_iter()
                .find(|e| {
                    e["type"] == vermiculatum::room_state::EVENT_TYPE && e["sender"] == self.id()
                })
                .expect("a membership of the call")
        };
        if !common::advertises(lab, "org.matrix.msc4140").await {
            let key = theirs().await["state_key"].as_str().unwrap().to_owned();
            let mut put = reqwest::Url::parse(&at).unwrap();
            put.path_segments_mut()
                .unwrap()
                .extend([vermiculatum::room_state::EVENT_TYPE, &key]);
            http.put(put)
                .bearer_auth(token(&self.app))
                .json(&json!({}))
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
        }
        let started = Instant::now();
        while theirs().await["content"] != json!({}) {
            assert!(
                started.elapsed() < Duration::from_secs(40),
                "still in the call for the homeserver"
            );
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        eprintln!(
            "{:>6} ms  given up by the homeserver",
            started.elapsed().as_millis()
        );
    }
}

/// Who is in the call, who of them is waited for, and who left it, as was told last.
fn told(all: &[CallUpdate]) -> Option<(Vec<CallMember>, Vec<CallAway>, Option<String>)> {
    all.iter().rev().find_map(|u| match u {
        CallUpdate::Members {
            members,
            away,
            left,
            ..
        } => Some((
            members.clone(),
            away.clone(),
            left.as_ref().map(|left| left.user_id.clone()),
        )),
        _ => None,
    })
}

/// `ann` and `bob` in a call of two, in an encrypted conversation of theirs: she called, he
/// answered, the keys of both are with the other, and the SFU has both.
async fn talking(ann: &mut Caller, bob: &mut Caller) -> String {
    let (room, _) = ringing(ann, bob).await;
    bob.app.dismiss_ring(&room);
    bob.join(&room).await;
    let (ann_id, bob_id) = (ann.id().to_owned(), bob.id().to_owned());
    for (one, other) in [(ann, bob_id), (bob, ann_id)] {
        one.sees("both in the call", |members, away, _| {
            members.len() == 2 && away.is_empty()
        })
        .await;
        has_key_of(one, &other, 0).await;
        one.at_sfu(&[&other]);
    }
    room
}

/// `ann` calls `bob` in an encrypted conversation of theirs, and he is rung.
async fn ringing(ann: &mut Caller, bob: &mut Caller) -> (String, Ring) {
    let room = ann.app.start_direct_chat(bob.id()).await.unwrap();
    in_room(bob, &room, 2).await;
    in_room(ann, &room, 2).await;
    wait_until_known(&ann.app, &bob.app).await;
    wait_until_known(&bob.app, &ann.app).await;
    ann.join(&room).await;
    let ring = wait_for(&mut bob.rings, "the ring at bob", |all| {
        all.last()?.first().cloned()
    })
    .await;
    (room, ring)
}

/// Takes `who` into `room`, or waits until they are in it, with `people` in it.
async fn in_room(who: &mut Caller, room: &str, people: u64) {
    let invited = wait_for(&mut who.rooms, "the room, or its invitation", |rooms| {
        find(rooms, room).map(|r| r.membership == Membership::Invited)
    })
    .await;
    if invited {
        who.app.join_room(room).await.unwrap();
    }
    wait_for(&mut who.rooms, "everybody in the room", |rooms| {
        find(rooms, room)
            .filter(|r| r.membership == Membership::Joined && r.member_count == people)
            .map(|_| ())
    })
    .await;
}

/// Waits until `one` has more than `had` keys to the media of `whom`.
async fn has_key_of(one: &mut Caller, whom: &str, had: usize) {
    wait_for(&mut one.heard, "a key to the other's media", |all| {
        let keys = all.iter().filter(|u| match u {
            CallUpdate::Key { key } => key.user_id == whom,
            _ => false,
        });
        (keys.count() > had).then_some(())
    })
    .await;
}

/// Waits until the call is over at the device `heard` is of, without trouble.
async fn over(heard: &mut watch::Receiver<Vec<CallUpdate>>) {
    wait_for(heard, "the end of the call", |all| {
        all.iter().find_map(|u| match u {
            CallUpdate::Ended { problem } => {
                assert_eq!(*problem, None, "ended with trouble");
                Some(())
            }
            _ => None,
        })
    })
    .await;
}

/// `who` hangs up, as the apps do: out of the call, and off the SFU at once. `other` is told that
/// they left within [`AT_ONCE`] of the homeserver having it and of the SFU's word, and the call is
/// over. (`other`'s own leave has to be answered first: a busy homeserver's time is not counted.)
/// `sfu_after`: how much later the other's app hears it of the SFU.
async fn hangs_up(who: &Caller, other: &mut Caller, sfu_after: Duration) {
    let mut theirs = who.heard.clone();
    who.call().leave();
    let (known, told) = tokio::join!(
        async {
            over(&mut theirs).await;
            Instant::now()
        },
        async {
            tokio::time::sleep(sfu_after).await;
            other.at_sfu(&[]);
            let of_sfu = Instant::now();
            other
                .sees("told that they left", |_, _, left| left == Some(who.id()))
                .await;
            (of_sfu, Instant::now())
        }
    );
    let took = told.1.saturating_duration_since(known.max(told.0));
    println!("NOTED: told {took:.1?} after the hang-up was known");
    assert!(took < AT_ONCE, "it took {took:?}");
    over(&mut other.heard).await;
    let (_, away, left) = other.told();
    assert_eq!(
        (away.len(), left.as_deref()),
        (0, Some(who.id())),
        "said to have left"
    );
}

/// Ann's device falls silent in a call of two, and the homeserver ends her membership of it. The
/// SFU has her still, so Bob is told that she is waited for, not that she left, and his call
/// goes on. She is no member of it meanwhile: she gets no key of his. Heard again, she is back,
/// with his new key; and when she then hangs up, his call ends at once.
///
/// (With a homeserver that was busy for ten seconds, the other side hung up though both heard
/// each other: 23 December 2026.)
#[tokio::test(flavor = "multi_thread")]
async fn a_call_of_two_outlasts_the_others_silence() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let mut ann = Caller::new(&lab, &store, &format!("silentann{run}")).await;
    let mut bob = Caller::new(&lab, &store, &format!("silentbob{run}")).await;
    let room = talking(&mut ann, &mut bob).await;
    let (his, hers) = (bob.own_keys().len(), ann.keys(|key| !key.own).len());

    let silence = ann.falls_silent().await;
    let since = bob.so_far().await;
    ann.given_up(&lab, &room).await;
    let ann_id = ann.id().to_owned();
    bob.sees("ann waited for", |members, away, left| {
        members.len() == 2
            && away.iter().map(|a| a.user_id.as_str()).eq([&*ann_id])
            && left.is_none()
    })
    .await;
    let away = bob.told().1;
    assert!(away[0].name.is_some(), "by her name: {away:?}");
    tokio::time::sleep(A_WHILE).await;
    assert!(!bob.ended(), "bob's call ended: {:?}", bob.heard.borrow());
    let (members, away, left) = bob.told();
    assert_eq!((members.len(), away.len(), left), (2, 1, None));
    // Encryption goes by the membership alone: his key is a new one, which she does not get.
    assert!(
        bob.own_keys().len() > his,
        "his key was replaced as she went"
    );
    assert_eq!(bob.sent_to(&ann_id, since).await, 0, "a key sent to her");

    ann.proxy.remove(silence).await;
    let back = Instant::now();
    bob.sees("ann back", |members, away, left| {
        members.len() == 2 && away.is_empty() && left.is_none()
    })
    .await;
    println!("NOTED: ann was back after {:.1?}", back.elapsed());
    assert!(back.elapsed() < Duration::from_secs(20));
    ann.sees("both in it, at ann", |members, away, _| {
        members.len() == 2 && away.is_empty()
    })
    .await;
    let bob_id = bob.id().to_owned();
    has_key_of(&mut ann, &bob_id, hers).await;
    assert!(bob.sent_to(&ann_id, since).await > 0, "his key, now");
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(!bob.ended() && !ann.ended(), "the call goes on");

    hangs_up(&ann, &mut bob, Duration::from_millis(400)).await;
}

/// Ann's device falls silent for twelve seconds, as while a homeserver restarts: shorter than her
/// homeserver holds the leave it has for her. Nothing comes of it: she stays in the call, and no
/// key is replaced, so that both hear each other all along. (Held for eight seconds, as it was,
/// it ended her membership.)
#[tokio::test(flavor = "multi_thread")]
async fn a_shorter_silence_changes_nothing_in_a_call() {
    let Some(lab) = lab_url() else { return };
    if !common::advertises(&lab, "org.matrix.msc4140").await {
        eprintln!("skipped: this homeserver holds no leave for anyone");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let mut ann = Caller::new(&lab, &store, &format!("shortann{run}")).await;
    let mut bob = Caller::new(&lab, &store, &format!("shortbob{run}")).await;
    talking(&mut ann, &mut bob).await;
    // (Their keys, exchanged as they joined, are at rest.)
    tokio::time::sleep(Duration::from_secs(2)).await;
    let (his, hers) = (bob.own_keys().len(), ann.own_keys().len());
    let told = bob.heard.borrow().len();

    let silence = ann.falls_silent().await;
    tokio::time::sleep(Duration::from_secs(12)).await;
    ann.proxy.remove(silence).await;
    tokio::time::sleep(Duration::from_secs(10)).await;
    for update in &bob.heard.borrow()[told..] {
        if let CallUpdate::Members {
            members,
            away,
            left,
            ..
        } = update
        {
            assert!(
                members.len() == 2 && away.is_empty() && left.is_none(),
                "bob was told of it: {update:?}"
            );
        }
    }
    assert!(!bob.ended() && !ann.ended(), "the call goes on");
    assert_eq!(
        (bob.own_keys().len(), ann.own_keys().len()),
        (his, hers),
        "a key was replaced"
    );
    hangs_up(&ann, &mut bob, Duration::from_millis(400)).await;
}

/// Ann's device falls silent for good, as one that crashed: once the SFU has lost her as well,
/// Bob's call ends, and not before.
#[tokio::test(flavor = "multi_thread")]
async fn who_does_not_come_back_to_a_call_of_two_is_gone() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let mut ann = Caller::new(&lab, &store, &format!("goneann{run}")).await;
    let mut bob = Caller::new(&lab, &store, &format!("gonebob{run}")).await;
    let room = talking(&mut ann, &mut bob).await;

    ann.falls_silent().await;
    ann.given_up(&lab, &room).await;
    bob.sees("ann waited for", |_, away, _| away.len() == 1)
        .await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(!bob.ended(), "the SFU has her still");
    bob.at_sfu(&[]);
    let lost = Instant::now();
    bob.sees("told that she left", |_, _, left| left == Some(ann.id()))
        .await;
    assert!(lost.elapsed() < AT_ONCE, "it took {:?}", lost.elapsed());
    over(&mut bob.heard).await;
}

/// In a larger call someone who falls silent keeps their place while the SFU has them, and gets
/// no key while they are no member of it, though the others do. Removed from the room meanwhile,
/// they are gone whatever the SFU says; and the call goes on without them.
#[tokio::test(flavor = "multi_thread")]
async fn who_falls_silent_in_a_larger_call_keeps_their_place_but_gets_no_key() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let mut ann = Caller::new(&lab, &store, &format!("placeann{run}")).await;
    let mut bob = Caller::new(&lab, &store, &format!("placebob{run}")).await;
    let mut cas = Caller::new(&lab, &store, &format!("placecas{run}")).await;
    let (ann_id, bob_id, cas_id) = (
        ann.id().to_owned(),
        bob.id().to_owned(),
        cas.id().to_owned(),
    );
    let room = bob
        .app
        .create_room(
            Some("Quarry"),
            &[ann_id.clone(), cas_id.clone()],
            true,
            None,
        )
        .await
        .unwrap();
    for who in [&mut ann, &mut cas, &mut bob] {
        // (Invited, one is in it once the others are.)
        let invited = wait_for(&mut who.rooms, "the room, or its invitation", |rooms| {
            find(rooms, &room).map(|r| r.membership == Membership::Invited)
        })
        .await;
        if invited {
            who.app.join_room(&room).await.unwrap();
        }
    }
    for who in [&mut bob, &mut ann, &mut cas] {
        in_room(who, &room, 3).await;
    }
    for (one, other) in [(&ann, &bob), (&ann, &cas), (&bob, &cas)] {
        wait_until_known(&one.app, &other.app).await;
        wait_until_known(&other.app, &one.app).await;
    }
    for who in [&mut bob, &mut ann, &mut cas] {
        who.join(&room).await;
    }
    for (one, others) in [
        (&mut bob, [&*ann_id, &*cas_id]),
        (&mut ann, [&*bob_id, &*cas_id]),
        (&mut cas, [&*ann_id, &*bob_id]),
    ] {
        one.sees("all three in the call", |members, _, _| members.len() == 3)
            .await;
        for other in others {
            has_key_of(one, other, 0).await;
        }
        one.at_sfu(&others);
    }

    ann.falls_silent().await;
    let since = bob.so_far().await;
    let his = bob.own_keys().len();
    ann.given_up(&lab, &room).await;
    for one in [&mut bob, &mut cas] {
        one.sees("ann waited for", |members, away, left| {
            members.len() == 3 && away.len() == 1 && left.is_none()
        })
        .await;
    }
    tokio::time::sleep(A_WHILE).await;
    let (members, away, left) = bob.told();
    assert_eq!((members.len(), away.len(), left), (3, 1, None));
    assert!(bob.own_keys().len() > his, "his key was replaced");
    assert!(
        bob.sent_to(&cas_id, since).await > 0,
        "the new one is cas's"
    );
    assert_eq!(bob.sent_to(&ann_id, since).await, 0, "and not ann's");

    bob.app.remove_member(&room, &ann_id).await.unwrap();
    let removed = Instant::now();
    for one in [&mut bob, &mut cas] {
        one.sees("ann gone", |members, away, left| {
            members.len() == 2 && away.is_empty() && left == Some(&*ann_id)
        })
        .await;
    }
    assert!(
        removed.elapsed() < Duration::from_secs(5),
        "it took {:?}",
        removed.elapsed()
    );
    assert!(!bob.ended() && !cas.ended(), "the others go on");
}

/// Ann's device falls silent while it rings Bob, and the homeserver ends her membership of the
/// call: his ring is over, a missed call. Heard again, she is back in it and rings him once
/// more, for what is left of the ring's time, and says that it is the same call. He answers
/// that, and the conversation says once what became of the call.
#[tokio::test(flavor = "multi_thread")]
async fn a_ring_goes_on_after_the_callers_silence() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let mut ann = Caller::new(&lab, &store, &format!("ringsann{run}")).await;
    let mut bob = Caller::new(&lab, &store, &format!("ringsbob{run}")).await;
    let (room, first) = ringing(&mut ann, &mut bob).await;
    assert_eq!(first.goes_on_from, None);
    ann.at_sfu(&[]);

    let silence = ann.falls_silent().await;
    ann.given_up(&lab, &room).await;
    let missed = wait_for(&mut bob.missed, "a missed call", |all| all.first().cloned()).await;
    assert_eq!(missed.event_id, first.event_id);
    ann.proxy.remove(silence).await;
    let back = Instant::now();
    let again = wait_for(&mut bob.rings, "bob rung again", |all| {
        let ring = all.last()?.first()?;
        (ring.event_id != first.event_id).then(|| ring.clone())
    })
    .await;
    println!("NOTED: bob was rung again after {:.1?}", back.elapsed());
    assert!(back.elapsed() < Duration::from_secs(20));
    assert!(again.rings && again.video == Some(false));
    assert_eq!(again.caller.user_id, ann.id());
    assert_eq!(again.goes_on_from.as_deref(), Some(&*first.event_id));
    // (The homeserver's clock and this one can differ by a moment.)
    assert!(
        again.until <= first.until + 2_000,
        "for what is left: {} and {}",
        first.until,
        again.until
    );

    bob.join(&room).await;
    for one in [&mut ann, &mut bob] {
        one.sees("both in the call", |members, away, _| {
            members.len() == 2 && away.is_empty()
        })
        .await;
    }
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(bob.missed.borrow().len(), 1, "missed no second time");
    assert!(ann.rings.borrow().iter().all(Vec::is_empty), "ann not rung");
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let _timeline = bob.app.open_timeline(&room, on_items).await.unwrap();
    wait_for(&mut items, "the one call, going on", |items| {
        let calls: Vec<_> = items
            .iter()
            .filter_map(|item| match item {
                TimelineItem::Event {
                    body: EventBody::Call { standing },
                    ..
                } => Some(*standing),
                _ => None,
            })
            .collect();
        (calls == [CallStanding::Started, CallStanding::Ongoing]).then_some(())
    })
    .await;
}

/// In a room of three Ann's ring to Bob was missed. Cas rings him, and says that it goes on
/// from hers: it is a ring of its own, and hers stays missed.
#[tokio::test(flavor = "multi_thread")]
async fn a_ring_goes_on_from_no_one_elses() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let mut ann = Caller::new(&lab, &store, &format!("hersann{run}")).await;
    let mut bob = Caller::new(&lab, &store, &format!("hersbob{run}")).await;
    let mut cas = Caller::new(&lab, &store, &format!("herscas{run}")).await;
    let (room, first) = ringing(&mut ann, &mut bob).await;
    ann.app.invite(&room, cas.id()).await.unwrap();
    in_room(&mut cas, &room, 3).await;
    ann.call().leave();
    let missed = wait_for(&mut bob.missed, "a missed call", |all| all.first().cloned()).await;
    assert_eq!(missed.event_id, first.event_id);

    let room_id = <&RoomId>::try_from(&*room).unwrap();
    let id = <&EventId>::try_from(&*first.event_id).unwrap();
    let anns = ann.app.client().get_room(room_id).unwrap();
    let first_event = anns.event(id, None).await.unwrap();
    let mut content: Value = first_event.raw().get_field("content").unwrap().unwrap();
    let kind: String = first_event.raw().get_field("type").unwrap().unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    content["sender_ts"] = json!(u64::try_from(now.unwrap().as_millis()).unwrap());
    content["net.oele.smaltino.goes_on_from"] = json!(first.event_id);
    if let Some(content) = content.as_object_mut() {
        content.remove("m.relates_to");
    }
    for (from, whose) in [(&cas, None), (&ann, Some(&*first.event_id))] {
        let hers = from.app.client().get_room(room_id).unwrap();
        let sent = hers.send_raw(&kind, content.clone()).await.unwrap();
        let event_id = sent.response.event_id.to_string();
        let ring = wait_for(&mut bob.rings, "bob rung", |all| {
            let mut rings = all.iter().flatten().rev();
            rings.find(|ring| ring.event_id == event_id).cloned()
        })
        .await;
        assert_eq!(ring.caller.user_id, from.id());
        assert_eq!(ring.goes_on_from.as_deref(), whose);
    }
}

/// Bob declines while Ann's device is silent: back, she does not ring him again.
#[tokio::test(flavor = "multi_thread")]
async fn a_ring_declined_during_the_callers_silence_is_over() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let mut ann = Caller::new(&lab, &store, &format!("noann{run}")).await;
    let mut bob = Caller::new(&lab, &store, &format!("nobob{run}")).await;
    let (room, first) = ringing(&mut ann, &mut bob).await;
    let silence = ann.falls_silent().await;
    bob.app.decline_ring(&room).await.unwrap();
    ann.given_up(&lab, &room).await;
    ann.proxy.remove(silence).await;
    wait_for(&mut ann.heard, "the decline", |all| {
        all.iter()
            .any(|u| matches!(u, CallUpdate::Declined { .. }))
            .then_some(())
    })
    .await;
    // (She is back in the call by now, where an app would leave: alone and declined.)
    tokio::time::sleep(Duration::from_secs(8)).await;
    let rung = bob.rings.borrow().clone();
    assert!(
        rung.iter().flatten().all(|r| r.event_id == first.event_id),
        "rung again: {rung:?}"
    );
    assert!(bob.missed.borrow().is_empty(), "declined, not missed");

    // Nor does his device ring for a ring that goes on from it: sent before word of his decline.
    let room_id = <&RoomId>::try_from(&*room).unwrap();
    let hers = ann.app.client().get_room(room_id).unwrap();
    let id = <&EventId>::try_from(&*first.event_id).unwrap();
    let first_event = hers.event(id, None).await.unwrap();
    let mut content: Value = first_event.raw().get_field("content").unwrap().unwrap();
    let kind: String = first_event.raw().get_field("type").unwrap().unwrap();
    content["net.oele.smaltino.goes_on_from"] = json!(first.event_id);
    let sent = hers.send_raw(&kind, content).await.unwrap();
    let again = sent.response.event_id;
    let bobs = bob.app.client().get_room(room_id).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while bobs.load_or_fetch_event(&again, None).await.is_err() {
        assert!(Instant::now() < deadline, "the second ring never came");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    tokio::time::sleep(Duration::from_secs(3)).await;
    let rung = bob.rings.borrow().clone();
    assert!(
        rung.iter().flatten().all(|r| r.event_id == first.event_id),
        "rang for a call declined: {rung:?}"
    );
    assert!(bob.missed.borrow().is_empty());
}
