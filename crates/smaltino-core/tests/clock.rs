//! A device whose clock is wrong beside its homeserver's (`src/clock.rs`): a call rings on it, a
//! place shared for a while lasts as long, and what came while nobody looked stands under its
//! line. And one whose clock is right, for which nothing is any different.
//!
//! They run like the tests in `lab.rs`, when `SMALTINO_LAB_URL` is set. The clock is put wrong
//! for one app of the process alone (`App::put_clock_wrong`).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use matrix_sdk::ruma::{OwnedUserId, RoomId};
use serde_json::json;
use smaltino_core::{
    App, CallStatus, CallUpdate, EventBody, Membership, Ring, RoomListHandle, RoomSummary,
    StoreConfig, TimelineItem,
};
use tokio::sync::watch;

mod common;
use common::{
    channel, collecting, find, lab_url, offers_calls, register, sign_in, text_of, wait_for,
};

const PASSWORD: &str = "clock-secret-1";

const MINUTE: i64 = 60_000;

/// The right time, which the lab server's clock has as well: it runs on this machine.
fn right_now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    i64::try_from(since.as_millis()).unwrap()
}

fn signed(ms: u64) -> i64 {
    i64::try_from(ms).unwrap()
}

/// Someone syncing on a device whose clock is so many milliseconds ahead, or behind.
struct Someone {
    app: App,
    id: OwnedUserId,
    off: i64,
    rooms: watch::Receiver<Vec<RoomSummary>>,
    _list: RoomListHandle,
}

impl Someone {
    async fn new(store: &StoreConfig, lab: &str, name: &str, off: i64) -> Self {
        let name = format!("clock{name}{}", common::run());
        let id = register(lab, &name, PASSWORD).await;
        let app = sign_in(store, lab, &name, PASSWORD).await;
        app.put_clock_wrong(off);
        let (on_rooms, rooms) = channel::<Vec<RoomSummary>>();
        let list = app.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
        app.start_sync().await;
        Self {
            app,
            id,
            off,
            rooms,
            _list: list,
        }
    }

    /// What time it is by this device's clock.
    fn now(&self) -> i64 {
        right_now() + self.off
    }

    fn sdk_room(&self, room: &str) -> matrix_sdk::Room {
        let room = RoomId::parse(room).unwrap();
        self.app.client().get_room(&room).unwrap()
    }

    /// The homeserver's clock is known here, as it is once they have written something or two
    /// (one's own joining says it too: `clock.rs`): in a room of their own, out of the way.
    async fn knows_the_time(&self) {
        let known = || (self.app.clock_behind_by() + self.off).abs() < 1_500;
        if known() {
            return;
        }
        let notes = self.app.create_room(Some("Notes"), &[], false, None);
        let notes = self.sdk_room(&notes.await.unwrap());
        for n in 0..5 {
            let note = json!({ "msgtype": "m.text", "body": format!("note {n}") });
            notes.send_raw("m.room.message", note).await.unwrap();
            for _ in 0..40 {
                if known() {
                    eprintln!("NOTED: {} ms ahead, known after {n} notes", self.off);
                    return;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
        let behind = self.app.clock_behind_by();
        panic!("{} ms ahead, taken for {behind} ms behind", self.off);
    }
}

/// Two people in a room of theirs, the first of whom made it.
async fn two(
    store: &StoreConfig,
    lab: &str,
    names: (&str, i64),
    others: (&str, i64),
) -> (Someone, Someone, String) {
    let mut first = Someone::new(store, lab, names.0, names.1).await;
    let mut second = Someone::new(store, lab, others.0, others.1).await;
    let room = first
        .app
        .create_room(Some("Sundial"), &[second.id.to_string()], false, None)
        .await
        .unwrap();
    wait_for(&mut second.rooms, "the invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    second.app.join_room(&room).await.unwrap();
    for (one, whose) in [(&mut first, "the first"), (&mut second, "the second")] {
        wait_for(
            &mut one.rooms,
            &format!("both in the room, at {whose}"),
            |rooms| {
                find(rooms, &room)
                    .filter(|r| r.member_count == 2 && r.membership == Membership::Joined)
                    .map(|_| ())
            },
        )
        .await;
    }
    (first, second, room)
}

fn store_in(dir: &tempfile::TempDir) -> StoreConfig {
    StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    }
}

/// How long a ring here lasts.
const RINGS_FOR: i64 = 15_000;

/// Someone calls whose clock is right, by a ring that lasts [`RINGS_FOR`], and it rings on a
/// device whose clock is `off`, for as long as it should. (`tag`: each test registers its own.)
async fn a_ring_on_a_device_with_its_clock(off: i64, tag: &str) {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let (caller, answerer, room_id) = two(
        &store,
        &lab,
        (&format!("cas{tag}"), 0),
        (&format!("dot{tag}"), off),
    )
    .await;
    let (to_rings, mut rings) = collecting::<Vec<Ring>>();
    let _ringing = answerer.app.subscribe_rings(to_rings);
    let (to_missed, missed) = collecting::<Ring>();
    let _missing = answerer.app.subscribe_missed_calls(to_missed);
    let room = caller.sdk_room(&room_id);
    let device = room.client().device_id().unwrap().to_string();
    // In the call by the room's state, with nothing else of one: no SFU is asked.
    room.send_state_event_raw(
        "org.matrix.msc3401.call.member",
        &format!("_{}_{device}", caller.id),
        json!({
            "application": "m.call", "call_id": "", "scope": "m.room", "device_id": device,
            "expires": 3_600_000,
            "focus_active": { "type": "livekit", "focus_selection": "oldest_membership" },
            "foci_preferred": [{
                "type": "livekit", "livekit_service_url": "https://sfu.example",
                "livekit_alias": room_id,
            }],
        }),
    )
    .await
    .unwrap();
    let sent = right_now();
    let ring = room
        .send_raw(
            "org.matrix.msc4075.rtc.notification",
            json!({
                "sender_ts": sent, "lifetime": RINGS_FOR, "notification_type": "ring",
                "m.mentions": { "room": true },
            }),
        )
        .await
        .unwrap()
        .response
        .event_id;
    let on = wait_for(&mut rings, "the ring", |all| {
        all.last()?.iter().find(|on| on.event_id == ring).cloned()
    })
    .await;
    let until = signed(on.until);
    if off == 0 {
        assert_eq!(until, sent + RINGS_FOR, "just as it says");
    } else {
        // (By as much as the answer that brought it was under way, it may be out.)
        let out = until - (sent + RINGS_FOR + off);
        assert!((-50..2_000).contains(&out), "{out} ms out");
    }
    assert!(until > answerer.now(), "over before it rang");
    assert!(missed.borrow().is_empty());
    // It is over when it says so.
    wait_for(&mut rings, "the ring over", |all| {
        all.last().filter(|on| on.is_empty()).map(|_| ())
    })
    .await;
    let late = answerer.now() - until;
    assert!((0..5_000).contains(&late), "{late} ms after its time");
    answerer.knows_the_time().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_rings_on_a_device_whose_clock_is_a_minute_ahead() {
    Box::pin(a_ring_on_a_device_with_its_clock(MINUTE, "ahead")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_rings_no_longer_on_a_device_whose_clock_is_behind() {
    Box::pin(a_ring_on_a_device_with_its_clock(-15_000, "behind")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_rings_as_it_did_on_a_device_whose_clock_is_right() {
    Box::pin(a_ring_on_a_device_with_its_clock(0, "right")).await;
}

/// The text of each message, and `"(new)"` for the line above what is new.
fn texts_and_new_line(items: &[TimelineItem]) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| match item {
            TimelineItem::ReadMarker { .. } => Some("(new)".to_owned()),
            other => text_of(other).map(str::to_owned),
        })
        .collect()
}

fn sent_as(items: &[TimelineItem], wanted: &str) -> Option<String> {
    items.iter().find_map(|item| match item {
        TimelineItem::Event {
            event_id: Some(id), ..
        } if text_of(item) == Some(wanted) => Some(id.clone()),
        _ => None,
    })
}

/// A conversation that stays open while the app is put away, on a device whose clock is `off`:
/// what came in just before the reader is back stands under the line above what is new, and what
/// comes in before their eyes does not.
async fn a_line_on_a_device_with_its_clock(off: i64, tag: &str) {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let (writer, reader, room) = two(
        &store,
        &lab,
        (&format!("wil{tag}"), 0),
        (&format!("rob{tag}"), off),
    )
    .await;
    let (on_written, _written) = channel::<Vec<TimelineItem>>();
    let writing = writer.app.open_timeline(&room, on_written).await.unwrap();
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let reading = reader.app.open_timeline(&room, on_items).await.unwrap();
    writing.send_text("one").await.unwrap();
    let one = wait_for(&mut items, "the first", |items| sent_as(items, "one")).await;
    reader.knows_the_time().await;

    // Put away, as the apps do it, and back three seconds after the next came.
    reading.watching(false);
    reading.mark_left_at(&one).await.unwrap();
    reader.app.pause().await.unwrap();
    writing.send_text("two").await.unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    reading.watching(true);
    reader.app.resume().await.unwrap();
    let two = wait_for(&mut items, "the second, under the line", |items| {
        (texts_and_new_line(items) == ["one", "(new)", "two"]).then_some(())?;
        sent_as(items, "two")
    })
    .await;
    // What comes in now is seen to come in: the line stays where it is.
    writing.send_text("three").await.unwrap();
    wait_for(&mut items, "the third, the line where it was", |items| {
        (texts_and_new_line(items) == ["one", "(new)", "two", "three"]).then_some(())
    })
    .await;

    // Left after the second and back at once: the third is new. Left at the end and back, what
    // comes before the reader's eyes has no line above it.
    let three = wait_for(&mut items, "the third, sent", |items| {
        sent_as(items, "three")
    })
    .await;
    reading.watching(false);
    reading.mark_left_at(&two).await.unwrap();
    reading.watching(true);
    wait_for(&mut items, "the line above the third", |items| {
        (texts_and_new_line(items) == ["one", "two", "(new)", "three"]).then_some(())
    })
    .await;
    reading.watching(false);
    reading.mark_left_at(&three).await.unwrap();
    reading.watching(true);
    writing.send_text("four").await.unwrap();
    wait_for(&mut items, "the fourth, under no line", |items| {
        (texts_and_new_line(items) == ["one", "two", "three", "four"]).then_some(())
    })
    .await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let shown = texts_and_new_line(&items.borrow());
    assert_eq!(shown, ["one", "two", "three", "four"], "a line came later");
}

#[tokio::test(flavor = "multi_thread")]
async fn what_came_before_one_is_back_is_new_where_the_clock_is_behind() {
    Box::pin(a_line_on_a_device_with_its_clock(-15_000, "behind")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_seen_to_come_in_is_not_new_where_the_clock_is_ahead() {
    Box::pin(a_line_on_a_device_with_its_clock(MINUTE, "ahead")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_new_is_as_it_was_where_the_clock_is_right() {
    Box::pin(a_line_on_a_device_with_its_clock(0, "right")).await;
}

/// The share in a conversation: whether it goes on, and until when.
fn share(items: &[TimelineItem]) -> Option<(bool, i64)> {
    items.iter().rev().find_map(|item| match item {
        TimelineItem::Event {
            body: EventBody::LiveLocation { live, until, .. },
            ..
        } => Some((*live, signed(*until))),
        _ => None,
    })
}

/// Someone whose clock is twenty minutes ahead shares their place for a quarter of an hour, and
/// it lasts just that: for them, for one whose clock is right, and for one whose clock is
/// twenty minutes behind, each by their own clock.
#[tokio::test(flavor = "multi_thread")]
async fn a_shared_place_lasts_as_long_whatever_the_clocks_say() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let (walker, behind, room) =
        two(&store, &lab, ("sam", 20 * MINUTE), ("bea", -20 * MINUTE)).await;
    let mut right = Someone::new(&store, &lab, "ron", 0).await;
    walker.app.invite(&room, right.id.as_str()).await.unwrap();
    wait_for(&mut right.rooms, "the invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    right.app.join_room(&room).await.unwrap();
    let people = [&walker, &behind, &right];
    let mut shown = Vec::new();
    for one in people {
        let (on_items, items) = channel::<Vec<TimelineItem>>();
        let timeline = one.app.open_timeline(&room, on_items).await.unwrap();
        one.knows_the_time().await;
        shown.push((timeline, items));
    }

    walker.app.start_sharing_location(&room, 15).await.unwrap();
    let quarter = 15 * MINUTE;
    let about = |one: &Someone, until: i64| {
        let out = until - (one.now() + quarter);
        assert!(
            (-6_000..=2_000).contains(&out),
            "{out} ms out, {} ms off",
            one.off
        );
    };
    let shares = walker.app.sharing_location().await.unwrap();
    assert_eq!(shares.len(), 1, "{shares:?}");
    about(&walker, signed(shares[0].until));
    for (one, (_timeline, items)) in people.into_iter().zip(&mut shown) {
        let until = wait_for(items, "the share", |items| {
            share(items).filter(|(on, _)| *on).map(|(_, until)| until)
        })
        .await;
        about(one, until);
    }
    // A place goes with it all the while.
    walker
        .app
        .share_location_now(&room, 52.370_2, 4.895_1, None)
        .await
        .unwrap();
    walker.app.stop_sharing_location(&room).await.unwrap();
    for (_timeline, items) in &mut shown {
        wait_for(items, "the share over", |items| {
            share(items).filter(|(on, _)| !on).map(|_| ())
        })
        .await;
    }
    assert_eq!(walker.app.sharing_location().await.unwrap(), []);
}

/// In a call with someone whose clock is a minute ahead, each sees the other's emoji. (Where
/// the homeserver offers calls.)
#[tokio::test(flavor = "multi_thread")]
async fn an_emoji_shows_in_a_call_on_a_device_whose_clock_is_a_minute_ahead() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let (one, other, room) = two(&store, &lab, ("eef", 0), ("fay", MINUTE)).await;
    if !offers_calls(&one.app).await {
        eprintln!("SKIPPED: this homeserver offers no calls");
        return;
    }
    let (to_one, mut one_heard) = collecting::<CallUpdate>();
    let ones = one.app.join_call(&room, to_one).await.unwrap();
    let (to_other, mut other_heard) = collecting::<CallUpdate>();
    let others = other.app.join_call(&room, to_other).await.unwrap();
    for heard in [&mut one_heard, &mut other_heard] {
        wait_for(heard, "both in the call", |all| {
            let joined = all.iter().any(|update| {
                matches!(
                    update,
                    CallUpdate::Status {
                        status: CallStatus::Joined
                    }
                )
            });
            all.iter()
                .rev()
                .find_map(|update| match update {
                    CallUpdate::Members { members, .. } => Some(members.len()),
                    _ => None,
                })
                .filter(|members| joined && *members == 2)
        })
        .await;
    }
    for (call, emoji) in [(&ones, "👍"), (&others, "🎉")] {
        call.react(emoji).await.unwrap();
        for heard in [&mut one_heard, &mut other_heard] {
            wait_for(heard, emoji, |all| {
                let shown = |update: &CallUpdate| {
                    matches!(update, CallUpdate::Gestures { emoji: shown, .. }
                        if shown.iter().any(|shown| shown.emoji == emoji))
                };
                all.iter().any(shown).then_some(())
            })
            .await;
        }
    }
    others.leave();
    ones.leave();
}

/// A message that asks for an effect plays it on a device whose clock is `off`, and no longer
/// than a minute after it was sent.
async fn an_effect_on_a_device_with_its_clock(off: i64, tag: &str) {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let (writer, reader, room) = two(
        &store,
        &lab,
        (&format!("fee{tag}"), 0),
        (&format!("gus{tag}"), off),
    )
    .await;
    let (on_written, _written) = channel::<Vec<TimelineItem>>();
    let writing = writer.app.open_timeline(&room, on_written).await.unwrap();
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let _reading = reader.app.open_timeline(&room, on_items).await.unwrap();
    // (Nothing was sent from the reader's device yet, by which it would know the time.)
    writing.send_text("fired at last 🎉").await.unwrap();
    let until = wait_for(&mut items, "the message with its effect", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                effect: Some(_),
                effect_until,
                ..
            } => Some(effect_until.expect("until when it plays")),
            _ => None,
        })
    })
    .await;
    let here = right_now() + off;
    let left = signed(until) - here;
    assert!(
        (20_000..=MINUTE + 3_000).contains(&left),
        "{left} ms left to play it in, on a clock {off} ms off"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_effect_plays_where_the_clock_is_a_minute_ahead() {
    Box::pin(an_effect_on_a_device_with_its_clock(MINUTE, "ahead")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_effect_plays_no_longer_where_the_clock_is_behind() {
    Box::pin(an_effect_on_a_device_with_its_clock(-10 * MINUTE, "behind")).await;
}
